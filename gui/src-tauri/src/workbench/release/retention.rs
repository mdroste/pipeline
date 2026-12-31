//! Disk-use reporting and recoverable retention controls for the private
//! Workspace store. Disposable build/cache material is separated from
//! evidence-linked immutable blobs; pruning moves files into a private trash
//! with a journal, and only an explicit second action deletes them. Moves to
//! and from Trash retry briefly on Windows while a file inside is held open.
mod paths;
use super::now;
use crate::workbench::runtime::turn_has_live_owner;
use crate::workbench::store::{
    is_local_reference, left_out_file, Store, WorkbenchError, WorkbenchResult, REFERENCE_COLUMNS,
};
use rusqlite::{params, TransactionBehavior};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

/// The most entries one look at the data folder visits, for Disk use and for a
/// backup choosing its files.
pub(super) const MAX_WALK_ENTRIES: usize = 200_000;
pub const DISPOSABLE: [&str; 5] = [
    "blobs_unreferenced",
    "job_scratch",
    "context_unreferenced",
    "migration_backups",
    "handoffs_unrecorded",
];

pub(super) fn err(e: impl std::fmt::Display) -> WorkbenchError {
    WorkbenchError::storage("Storage operation failed", e)
}
fn random_id(prefix: &str) -> WorkbenchResult<String> {
    let mut bytes = [0; 16];
    getrandom::fill(&mut bytes).map_err(err)?;
    Ok(format!(
        "{prefix}_{}",
        bytes.iter().map(|b| format!("{b:02x}")).collect::<String>()
    ))
}
/// One walk's entry budget. Running out stops the count, not the report: what
/// was found so far is a lower bound.
struct Walk {
    left: usize,
    partial: bool,
}
impl Walk {
    fn new() -> Self {
        Self {
            left: MAX_WALK_ENTRIES,
            partial: false,
        }
    }
    fn step(&mut self) -> bool {
        if self.left == 0 {
            self.partial = true;
            return false;
        }
        self.left -= 1;
        true
    }
}
/// A file removed while the walk ran: commands and conversations create and
/// delete temporary files all the time.
fn vanished(error: &std::io::Error) -> bool {
    error.kind() == std::io::ErrorKind::NotFound
}
/// Size of a file or directory tree, without following symlinks. `None` when
/// the path itself is gone; whatever vanishes inside it counts as nothing.
fn tree_size(path: &Path, walk: &mut Walk) -> WorkbenchResult<Option<u64>> {
    let meta = match fs::symlink_metadata(path) {
        Ok(meta) => meta,
        Err(e) if vanished(&e) => return Ok(None),
        Err(e) => return Err(err(e)),
    };
    if meta.file_type().is_symlink() {
        return Ok(Some(0));
    }
    if meta.is_file() {
        return Ok(Some(meta.len()));
    }
    let entries = match fs::read_dir(path) {
        Ok(entries) => entries,
        Err(e) if vanished(&e) => return Ok(Some(0)),
        Err(e) => return Err(err(e)),
    };
    let mut total = 0;
    for entry in entries {
        if !walk.step() {
            break;
        }
        let entry = match entry {
            Ok(entry) => entry,
            Err(e) if vanished(&e) => continue,
            Err(e) => return Err(err(e)),
        };
        total += tree_size(&entry.path(), walk)?.unwrap_or(0);
    }
    Ok(Some(total))
}
/// Immediate children of a store directory as (path, bytes). `conversations`
/// is measured against its own walk, so a model's working folders can neither
/// use up the budget of what cleanup removes nor be stopped by it.
fn children(
    dir: &Path,
    walk: &mut Walk,
    mut conversations: Option<(&Path, &mut Walk)>,
) -> WorkbenchResult<Vec<(PathBuf, u64)>> {
    if !dir.is_dir() {
        return Ok(Vec::new());
    }
    let entries = match fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(e) if vanished(&e) => return Ok(Vec::new()),
        Err(e) => return Err(err(e)),
    };
    let mut out = Vec::new();
    for entry in entries {
        let path = match entry {
            Ok(entry) => entry.path(),
            Err(e) if vanished(&e) => continue,
            Err(e) => return Err(err(e)),
        };
        let own = conversations
            .as_mut()
            .filter(|(owned, _)| *owned == path.as_path());
        let size = match own {
            Some((_, conversation_walk)) => tree_size(&path, conversation_walk)?,
            None => {
                if !walk.step() {
                    break;
                }
                tree_size(&path, walk)?
            }
        };
        if let Some(size) = size {
            out.push((path, size));
        }
    }
    out.sort();
    Ok(out)
}
/// Every stored reference, and how many could not be matched to this folder.
/// A file can only be called unused when that count is zero: a reference to the
/// old location of a moved folder says nothing about the file now sitting here.
struct References {
    paths: HashSet<PathBuf>,
    outside: usize,
}
fn references(store: &Store) -> WorkbenchResult<References> {
    let conn = store.connection()?;
    let mut refs = References {
        paths: HashSet::new(),
        outside: 0,
    };
    for (table, column) in REFERENCE_COLUMNS {
        let mut stmt = conn
            .prepare(&format!(
                "SELECT {column} FROM {table} WHERE {column} IS NOT NULL"
            ))
            .map_err(err)?;
        for row in stmt.query_map([], |r| r.get::<_, String>(0)).map_err(err)? {
            let reference = row.map_err(err)?;
            // A placeholder names no location, but the file may yet return.
            if let Some(path) = left_out_file(&reference, store.root_path()) {
                refs.paths.insert(path);
                continue;
            }
            if !is_local_reference(&reference, store.root_path()) {
                refs.outside += 1;
            }
            refs.paths.insert(PathBuf::from(reference));
        }
    }
    Ok(refs)
}
fn referenced(path: &Path, refs: &References) -> bool {
    refs.paths.contains(path) || refs.paths.iter().any(|r| r.starts_with(path))
}
/// Whether a reference could need this category's files. Temporary command
/// files and database backups are never referenced, so they stay cleanable.
fn holds_referenced_files(category: &str) -> bool {
    category.starts_with("blobs_") || category.starts_with("context_")
}
/// Why cleanup of research files is off, in the words Disk use shows and
/// refusals repeat.
fn cleanup_blocked(outside: usize) -> String {
    let locations = if outside == 1 {
        "1 saved file location points".to_string()
    } else {
        format!("{outside} saved file locations point")
    };
    format!(
        "Cleanup of research files is off. {locations} outside this research data folder, so Pipeline can't tell which files are unused. The folder may have moved or been copied without all of its files. If you still have them, restore anything in Trash, copy them here, and restart Pipeline. Temporary command files and database backups can still be removed."
    )
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StorageCategory {
    pub key: String,
    pub label: String,
    pub bytes: u64,
    pub entries: usize,
    pub disposable: bool,
    pub note: String,
    /// The count stopped early, so `bytes` and `entries` are lower bounds.
    pub partial: bool,
}
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TrashEntry {
    pub id: String,
    pub category: String,
    pub original_path: String,
    pub size_bytes: u64,
    pub reason: String,
    pub moved_at: String,
    pub state: String,
}
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StorageReport {
    pub root: String,
    pub categories: Vec<StorageCategory>,
    pub trash: Vec<TrashEntry>,
    pub active_jobs: usize,
    pub note: String,
}
struct Scan {
    items: BTreeMap<String, Vec<(PathBuf, u64)>>,
    outside: usize,
    /// The shared walk stopped early, so cleanup can't trust this listing.
    partial: bool,
    conversations_partial: bool,
    copies_partial: bool,
}
fn scan(store: &Store) -> WorkbenchResult<Scan> {
    let refs = references(store)?;
    let root = store.root_path();
    let mut budget = Walk::new();
    let mut conversation_walk = Walk::new();
    let mut copy_walk = Walk::new();
    let mut items: BTreeMap<String, Vec<(PathBuf, u64)>> = BTreeMap::new();
    items.insert(
        "project_copies".into(),
        children(&root.join("project-copies"), &mut copy_walk, None)?,
    );
    for (path, size) in children(&root.join("blobs"), &mut budget, None)? {
        let name = path.file_name().map(|n| n.to_string_lossy().into_owned());
        if name.as_deref().is_some_and(|n| n.ends_with(".pending")) {
            items
                .entry("blobs_staging".into())
                .or_default()
                .push((path, size));
        } else if referenced(&path, &refs) {
            items
                .entry("blobs_referenced".into())
                .or_default()
                .push((path, size));
        } else if refs.outside > 0 {
            items
                .entry("blobs_unchecked".into())
                .or_default()
                .push((path, size));
        } else {
            items
                .entry("blobs_unreferenced".into())
                .or_default()
                .push((path, size));
        }
    }
    let jobs = root.join("jobs");
    let conversations = jobs.join("conversations");
    for (path, size) in children(
        &jobs,
        &mut budget,
        Some((&conversations, &mut conversation_walk)),
    )? {
        let category = if path.file_name().is_some_and(|name| name == "conversations") {
            "conversation_files"
        } else {
            "job_scratch"
        };
        items.entry(category.into()).or_default().push((path, size));
    }
    for (path, size) in children(&root.join("context"), &mut budget, None)? {
        if referenced(&path, &refs) {
            items
                .entry("context_referenced".into())
                .or_default()
                .push((path, size));
        } else if refs.outside > 0 {
            items
                .entry("context_unchecked".into())
                .or_default()
                .push((path, size));
        } else {
            items
                .entry("context_unreferenced".into())
                .or_default()
                .push((path, size));
        }
    }
    // A copy with its record may be a review run's input, so only one a failed
    // send left behind, with no record, can go.
    let recorded = handoff_ids(store)?;
    for (path, size) in children(&root.join("handoffs"), &mut budget, None)? {
        let known = path
            .file_name()
            .and_then(|name| name.to_str())
            .is_some_and(|name| recorded.contains(name));
        let category = if known {
            "handoffs_recorded"
        } else {
            "handoffs_unrecorded"
        };
        items.entry(category.into()).or_default().push((path, size));
    }
    for (path, size) in children(&root.join("backups"), &mut budget, None)? {
        items
            .entry("migration_backups".into())
            .or_default()
            .push((path, size));
    }
    for (path, size) in children(&root.join("trash"), &mut budget, None)? {
        items.entry("trash".into()).or_default().push((path, size));
    }
    Ok(Scan {
        items,
        outside: refs.outside,
        partial: budget.partial,
        conversations_partial: conversation_walk.partial,
        copies_partial: copy_walk.partial,
    })
}
fn handoff_ids(store: &Store) -> WorkbenchResult<HashSet<String>> {
    let conn = store.connection()?;
    let mut stmt = conn
        .prepare("SELECT id FROM review_handoffs")
        .map_err(err)?;
    let ids = stmt
        .query_map([], |r| r.get::<_, String>(0))
        .map_err(err)?
        .collect::<Result<_, _>>()
        .map_err(err)?;
    Ok(ids)
}
/// Commands and responses running now. A turn counts only while this process
/// runs it: one that a crash left open stays open until its conversation is
/// opened again, and must not keep these files from being removed until then.
fn active_jobs(store: &Store) -> WorkbenchResult<usize> {
    let conn = store.connection()?;
    let jobs = conn
        .query_row(
            "SELECT COUNT(*) FROM research_executions WHERE outcome IN ('queued','running')",
            [],
            |r| r.get::<_, i64>(0),
        )
        .map_err(err)?;
    let mut stmt = conn
        .prepare("SELECT b.provider_thread_id,t.provider_turn_id FROM turns t JOIN session_bindings b ON b.id=t.binding_id WHERE t.terminal_at IS NULL AND t.provider_turn_id IS NOT NULL")
        .map_err(err)?;
    let open = stmt
        .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))
        .map_err(err)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(err)?;
    let running = open
        .iter()
        .filter(|(thread, turn)| turn_has_live_owner(thread, turn))
        .count();
    Ok(jobs.max(0) as usize + running)
}
pub fn list_trash(store: &Store) -> WorkbenchResult<Vec<TrashEntry>> {
    let conn = store.connection()?;
    // A durable row precedes the move. An interrupted move or restore can leave
    // the file at its original path; reconcile before offering recovery controls.
    // Production callers hold the exclusive store gate across this inspection.
    let pending = {
        let mut q = conn
            .prepare("SELECT id,original_path,trash_path FROM storage_trash WHERE state='trashed'")
            .map_err(err)?;
        let rows = q
            .query_map([], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                ))
            })
            .map_err(err)?
            .collect::<Result<Vec<_>, _>>()
            .map_err(err)?;
        rows
    };
    let mut foreign = HashSet::new();
    for (id, original, trash) in pending {
        // A row from another data folder can't be acted on here, and must not
        // take the report and every other cleanup action down with it.
        if !paths::is_local(store, Path::new(&original), Path::new(&trash)) {
            foreign.insert(id);
            continue;
        }
        paths::checked_paths(store, &id, Path::new(&original), Path::new(&trash))?;
        if !Path::new(&trash).try_exists().map_err(err)?
            && Path::new(&original).try_exists().map_err(err)?
        {
            conn.execute("UPDATE storage_trash SET state='restored',finished_at=?2 WHERE id=?1 AND state='trashed'", params![id, now()]).map_err(err)?;
        }
    }
    let mut stmt = conn.prepare("SELECT id,category,original_path,size_bytes,reason,moved_at,state FROM storage_trash WHERE state='trashed' ORDER BY moved_at DESC LIMIT 1000").map_err(err)?;
    let rows = stmt
        .query_map([], |r| {
            Ok(TrashEntry {
                id: r.get(0)?,
                category: r.get(1)?,
                original_path: r.get(2)?,
                size_bytes: r.get::<_, i64>(3)?.max(0) as u64,
                reason: r.get(4)?,
                moved_at: r.get(5)?,
                state: r.get(6)?,
            })
        })
        .map_err(err)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(err)?;
    Ok(rows
        .into_iter()
        .filter(|entry: &TrashEntry| !foreign.contains(&entry.id))
        .collect())
}
pub fn storage_report(store: &Store) -> WorkbenchResult<StorageReport> {
    let scan = scan(store)?;
    let active = active_jobs(store)?;
    fn describe(key: &str) -> (&'static str, bool, &'static str) {
        match key {
            "blobs_referenced" => (
                "Research files in use",
                false,
                "Used by your papers, sources, evidence, or conversations. Always kept.",
            ),
            "blobs_unreferenced" => ("Unused research files", true, "Nothing uses these files."),
            "blobs_unchecked" => (
                "Research files not checked",
                false,
                "Kept until Pipeline can tell whether these files are in use.",
            ),
            "blobs_staging" => ("Files being saved", false, "Incomplete saves. Always kept."),
            "job_scratch" => (
                "Temporary command files",
                true,
                "Left over from finished commands. Results you kept are stored separately.",
            ),
            "conversation_files" => (
                "Conversation working files",
                false,
                "Files for conversations with no project folder. Kept with the conversation.",
            ),
            "project_copies" => (
                "Project working copies",
                false,
                "Private edit copies, including unreviewed and generated files. Review these in the owning project's Review edits. External project folders are not counted. Always kept by cleanup.",
            ),
            "handoffs_recorded" => (
                "Review input copies",
                false,
                "Copies of papers sent to Review. A review may read them, so they are always kept.",
            ),
            "handoffs_unrecorded" => (
                "Unfinished Review input copies",
                true,
                "Left by a send to Review that did not finish. Nothing uses them.",
            ),
            "context_referenced" => (
                "Conversation context",
                false,
                "Used by saved conversations.",
            ),
            "context_unreferenced" => (
                "Unused conversation context",
                true,
                "Nothing uses these files.",
            ),
            "context_unchecked" => (
                "Conversation context not checked",
                false,
                "Kept until Pipeline can tell whether these files are in use.",
            ),
            "migration_backups" => (
                "Database backups from updates",
                true,
                "Copies saved before an update changed the database.",
            ),
            "trash" => ("Trash", false, "Items you can restore or delete."),
            _ => ("Other", false, ""),
        }
    }
    let mut categories = Vec::new();
    for key in [
        "blobs_referenced",
        "blobs_unreferenced",
        "blobs_unchecked",
        "blobs_staging",
        "job_scratch",
        "conversation_files",
        "project_copies",
        "handoffs_recorded",
        "handoffs_unrecorded",
        "context_referenced",
        "context_unreferenced",
        "context_unchecked",
        "migration_backups",
        "trash",
    ] {
        let items = scan.items.get(key).cloned().unwrap_or_default();
        if (key.ends_with("_unchecked") || key == "handoffs_unrecorded") && items.is_empty() {
            continue;
        }
        let (label, disposable, note) = describe(key);
        let disposable = disposable
            && !(scan.outside > 0 && holds_referenced_files(key))
            && !(key == "job_scratch" && active > 0);
        categories.push(StorageCategory {
            key: key.into(),
            label: label.into(),
            bytes: items.iter().map(|(_, b)| b).sum(),
            entries: items.len(),
            disposable,
            note: if key == "job_scratch" && active > 0 {
                format!(
                    "{note} You can't remove these while commands or conversations are running."
                )
            } else {
                note.into()
            },
            partial: if key == "conversation_files" {
                scan.conversations_partial
            } else if key == "project_copies" {
                scan.copies_partial
            } else {
                scan.partial
            },
        });
    }
    let note = if scan.outside > 0 {
        cleanup_blocked(scan.outside)
    } else {
        "Cleanup removes only files nothing is using. Removed files go to Trash, where you can restore them until you empty it.".to_string()
    };
    Ok(StorageReport {
        root: store.root_path().to_string_lossy().into_owned(),
        categories,
        trash: list_trash(store)?,
        active_jobs: active,
        note: if scan.partial || scan.conversations_partial || scan.copies_partial {
            format!("{note} Some folders hold too many items to count, so sizes marked \"at least\" may be larger.")
        } else {
            note
        },
    })
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PruneRequest {
    pub categories: Vec<String>,
    pub apply: bool,
    pub expected_preview_token: Option<String>,
}
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PruneEntry {
    pub category: String,
    pub path: String,
    pub bytes: u64,
}
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PrunePlan {
    pub entries: Vec<PruneEntry>,
    pub bytes: u64,
    pub applied: bool,
    pub trash_ids: Vec<String>,
    pub preview_token: String,
}

fn fingerprint_tree(
    path: &Path,
    digest: &mut crate::sha256::Hasher,
    budget: &mut usize,
) -> WorkbenchResult<()> {
    *budget = budget
        .checked_sub(1)
        .ok_or_else(|| WorkbenchError::invalid("Storage preview exceeded 200,000 entries"))?;
    // A path removed since the listing still changes the token, so applying
    // an older preview asks for a new one instead of failing.
    let missing = |digest: &mut crate::sha256::Hasher| -> WorkbenchResult<()> {
        digest.update(b"missing\0");
        digest.update(path.to_string_lossy().as_bytes());
        Ok(())
    };
    let metadata = match fs::symlink_metadata(path) {
        Ok(metadata) => metadata,
        Err(e) if vanished(&e) => return missing(digest),
        Err(e) => return Err(err(e)),
    };
    let identity = serde_json::to_vec(&(
        path.to_string_lossy(),
        metadata.len(),
        metadata
            .modified()
            .map_err(err)?
            .duration_since(std::time::UNIX_EPOCH)
            .ok()
            .map(|t| t.as_nanos()),
        metadata.is_dir(),
        metadata.file_type().is_symlink(),
    ))
    .map_err(err)?;
    digest.update((identity.len() as u64).to_le_bytes());
    digest.update(identity);
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        for value in [
            metadata.dev(),
            metadata.ino(),
            metadata.ctime() as u64,
            metadata.ctime_nsec() as u64,
        ] {
            digest.update(value.to_le_bytes());
        }
    }
    if metadata.is_dir() && !metadata.file_type().is_symlink() {
        let entries = match fs::read_dir(path) {
            Ok(entries) => entries,
            Err(e) if vanished(&e) => return missing(digest),
            Err(e) => return Err(err(e)),
        };
        let mut children = Vec::new();
        for entry in entries {
            match entry {
                Ok(entry) => children.push(entry.path()),
                Err(e) if vanished(&e) => {}
                Err(e) => return Err(err(e)),
            }
        }
        children.sort();
        for child in children {
            fingerprint_tree(&child, digest, budget)?;
        }
    }
    Ok(())
}

pub fn prune_storage(store: &Store, mut request: PruneRequest) -> WorkbenchResult<PrunePlan> {
    request.categories.sort();
    request.categories.dedup();
    for c in &request.categories {
        if !DISPOSABLE.contains(&c.as_str()) {
            return Err(WorkbenchError::invalid(format!(
                "{c} is not a disposable storage category"
            )));
        }
    }
    if request.categories.contains(&"job_scratch".to_string()) && active_jobs(store)? > 0 {
        return Err(WorkbenchError::invalid(
            "Stop or finish local jobs and Workspace turns before pruning execution scratch",
        ));
    }
    let guarded = request
        .categories
        .iter()
        .any(|category| holds_referenced_files(category));
    let scan = scan(store)?;
    if guarded && scan.outside > 0 {
        return Err(WorkbenchError::invalid(cleanup_blocked(scan.outside)));
    }
    // A preview that stopped early would not show everything cleanup could move.
    if scan.partial {
        return Err(WorkbenchError::invalid(
            "Storage inspection exceeded 200,000 entries",
        ));
    }
    let mut entries = Vec::new();
    for category in &request.categories {
        for (path, bytes) in scan.items.get(category).cloned().unwrap_or_default() {
            entries.push(PruneEntry {
                category: category.clone(),
                path: path.to_string_lossy().into_owned(),
                bytes,
            });
        }
    }
    let bytes = entries.iter().map(|e| e.bytes).sum();
    let mut digest = crate::sha256::Hasher::new();
    digest.update(b"workspace-prune-v1\0");
    digest.update(
        serde_json::to_vec(&(store.root_path(), &request.categories, &entries)).map_err(err)?,
    );
    let mut budget = MAX_WALK_ENTRIES;
    for entry in &entries {
        fingerprint_tree(Path::new(&entry.path), &mut digest, &mut budget)?;
    }
    let preview_token = digest.hex();
    if !request.apply {
        return Ok(PrunePlan {
            entries,
            bytes,
            applied: false,
            trash_ids: Vec::new(),
            preview_token,
        });
    }
    if request.expected_preview_token.as_deref() != Some(preview_token.as_str()) {
        return Err(WorkbenchError::conflict("Storage changed or no matching preview was provided. Preview deletion again; nothing was moved."));
    }
    // Resolve an earlier interrupted intent before retrying a move of that path.
    list_trash(store)?;
    let refs = references(store)?;
    if guarded && refs.outside > 0 {
        return Err(WorkbenchError::invalid(cleanup_blocked(refs.outside)));
    }
    let trash_root = store.root_path().join("trash");
    fs::create_dir_all(&trash_root).map_err(err)?;
    let mut ids = Vec::new();
    let mut conn = store.connection()?;
    for entry in &entries {
        let path = PathBuf::from(&entry.path);
        if !path.starts_with(store.root_path()) || referenced(&path, &refs) {
            return Err(WorkbenchError::invalid(
                "A referenced or foreign path was scheduled for pruning; nothing was moved",
            ));
        }
    }
    for entry in &entries {
        let path = PathBuf::from(&entry.path);
        if !path.exists() {
            continue;
        }
        let id = random_id("trash")?;
        let relative = path
            .strip_prefix(store.root_path())
            .map_err(|_| WorkbenchError::invalid("Path escaped private storage"))?;
        let destination = trash_root.join(&id).join(relative);
        paths::checked_paths(store, &id, &path, &destination)?;
        if let Some(parent) = destination.parent() {
            fs::create_dir_all(parent).map_err(err)?;
        }
        let tx = conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(err)?;
        tx.execute("INSERT INTO storage_trash(id,category,original_path,trash_path,size_bytes,reason,moved_at,state) VALUES(?1,?2,?3,?4,?5,?6,?7,'trashed')", params![id, entry.category, entry.path, destination.to_string_lossy(), entry.bytes as i64, format!("pruned {}", entry.category), now()]).map_err(err)?;
        // Never move bytes until their recovery path is durably recorded.
        tx.commit().map_err(err)?;
        crate::safety::rename_retrying(&path, &destination).map_err(err)?;
        ids.push(id);
    }
    Ok(PrunePlan {
        entries,
        bytes,
        applied: true,
        trash_ids: ids,
        preview_token,
    })
}
pub fn restore_trash(store: &Store, trash_id: &str) -> WorkbenchResult<TrashEntry> {
    let entry = list_trash(store)?
        .into_iter()
        .find(|t| t.id == trash_id)
        .ok_or_else(|| WorkbenchError::invalid("Trash entry was not found"))?;
    let trash_path: String = store
        .connection()?
        .query_row(
            "SELECT trash_path FROM storage_trash WHERE id=?1",
            [trash_id],
            |r| r.get(0),
        )
        .map_err(err)?;
    let original = PathBuf::from(&entry.original_path);
    let (directory, trash_path) =
        paths::checked_paths(store, trash_id, &original, Path::new(&trash_path))?;
    if original.exists() {
        return Err(WorkbenchError::conflict(
            "The original path exists again; resolve it before restoring",
        ));
    }
    if let Some(parent) = original.parent() {
        fs::create_dir_all(parent).map_err(err)?;
    }
    crate::safety::rename_retrying(&trash_path, &original).map_err(err)?;
    store
        .connection()?
        .execute(
            "UPDATE storage_trash SET state='restored', finished_at=?2 WHERE id=?1",
            params![trash_id, now()],
        )
        .map_err(err)?;
    let _ = fs::remove_dir_all(directory);
    Ok(TrashEntry {
        state: "restored".into(),
        ..entry
    })
}
pub fn empty_trash(store: &Store) -> WorkbenchResult<usize> {
    let outside = references(store)?.outside;
    let entries = list_trash(store)?;
    // Trash may hold the very files an unresolved reference needs, so those
    // stay put. Nothing can need a command file or a database backup.
    let (held, entries): (Vec<_>, Vec<_>) = entries
        .into_iter()
        .partition(|entry| outside > 0 && holds_referenced_files(&entry.category));
    if entries.is_empty() && !held.is_empty() {
        return Err(WorkbenchError::invalid(cleanup_blocked(outside)));
    }
    let mut removed = 0;
    for entry in entries {
        let recorded: String = store
            .connection()?
            .query_row(
                "SELECT trash_path FROM storage_trash WHERE id=?1",
                [&entry.id],
                |r| r.get(0),
            )
            .map_err(err)?;
        let (dir, _) = paths::checked_paths(
            store,
            &entry.id,
            Path::new(&entry.original_path),
            Path::new(&recorded),
        )?;
        if dir.exists() {
            fs::remove_dir_all(&dir).map_err(err)?;
        }
        store
            .connection()?
            .execute(
                "UPDATE storage_trash SET state='deleted', finished_at=?2 WHERE id=?1",
                params![entry.id, now()],
            )
            .map_err(err)?;
        removed += 1;
    }
    Ok(removed)
}

#[cfg(test)]
mod tests;
