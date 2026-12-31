//! Crash recovery for private trees installed before the SQLite backup commits.
//! The destination writer lock covers both journal updates and reconciliation.
//! Only fixed trees and validated About you files are allowed. The unique change record is copied in
//! the same SQLite transaction as the restored project and session records.
use super::{root_identity, Store, WorkbenchError, WorkbenchResult};
use rusqlite::{Connection, TransactionBehavior};
use serde::{Deserialize, Serialize};
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};

pub(in crate::workbench) const MAX_ARCHIVE_BYTES: u64 = 2 * 1024 * 1024 * 1024;
pub(in crate::workbench) const MAX_ARCHIVE_ENTRIES: usize = 20_000;

/// The refusal a researcher sees when the destination already holds data.
pub(in crate::workbench) const NOT_EMPTY: &str = "This research data folder already has projects, conversations (including deleted ones), saved settings, or files in Trash under Disk use, and restoring a backup would replace them. To restore, open Settings → Data and storage → Research data folder, choose an empty folder, restart Pipeline, and restore there.";

/// Restore replaces the whole database, so anything a researcher saved here
/// refuses it: settings such as conversation titles and Dropbox sync, and files
/// in Trash, whose records the restore would drop. Timing samples are
/// diagnostics, not research, and do not count.
pub(in crate::workbench) fn require_empty(store: &Store) -> WorkbenchResult<()> {
    let current = store.connection()?;
    let occupied: i64 = current
        .query_row(
            "SELECT (SELECT COUNT(*) FROM workspaces)+(SELECT COUNT(*) FROM sessions)+(SELECT COUNT(*) FROM workspace_configs)+(SELECT COUNT(*) FROM presets)+(SELECT COUNT(*) FROM recipe_definitions)+(SELECT COUNT(*) FROM research_evaluations)+(SELECT COUNT(*) FROM preferences)+(SELECT COUNT(*) FROM sync_config)+(SELECT COUNT(*) FROM storage_trash WHERE state='trashed')",
            [],
            |row| row.get(0),
        )
        .map_err(|error| WorkbenchError::storage("Failed to check import collisions", error))?;
    if occupied > 0 {
        return Err(WorkbenchError::invalid(NOT_EMPTY));
    }
    Ok(())
}

const JOURNAL: &str = ".restore-pending.json";

fn failed(error: impl std::fmt::Display) -> WorkbenchError {
    WorkbenchError::storage("Could not reconcile an interrupted restore", error)
}

#[derive(Serialize, Deserialize)]
pub(in crate::workbench) enum Tree {
    Copies,
    Conversations,
}

impl Tree {
    fn path(&self, root: &Path) -> WorkbenchResult<PathBuf> {
        match self {
            Self::Copies => Ok(root.join("project-copies")),
            Self::Conversations => {
                let jobs = root.join("jobs");
                if !fs::symlink_metadata(&jobs).map_err(failed)?.is_dir() {
                    return Err(failed("Invalid conversation files folder"));
                }
                Ok(jobs.join("conversations"))
            }
        }
    }
}

#[derive(Serialize, Deserialize)]
struct Installed {
    tree: Tree,
    identity: String,
    digest: String,
}

#[derive(Serialize, Deserialize)]
struct Journal {
    operation: String,
    installed: Vec<Installed>,
    #[serde(default)]
    profile: Vec<ProfileFile>,
    #[serde(default)]
    created_profile: bool,
    #[serde(default)]
    created_writing: bool,
}

#[derive(Serialize, Deserialize)]
struct ProfileFile {
    relative: String,
    identity: String,
    digest: String,
}

fn profile_folder(root: &Path) -> WorkbenchResult<PathBuf> {
    crate::researcher::folder_beside(root).ok_or_else(|| failed("Missing About you folder"))
}

fn ensure_directory(path: &Path) -> WorkbenchResult<bool> {
    match fs::create_dir(path) {
        Ok(()) => {
            sync_folder(path.parent().unwrap());
            Ok(true)
        }
        Err(e)
            if e.kind() == std::io::ErrorKind::AlreadyExists
                && fs::symlink_metadata(path).is_ok_and(|meta| meta.is_dir()) =>
        {
            Ok(false)
        }
        Err(e) => Err(failed(e)),
    }
}

impl ProfileFile {
    fn unchanged(&self, path: &Path, limit: u64) -> WorkbenchResult<bool> {
        let meta = match fs::symlink_metadata(path) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(false),
            other => other.map_err(failed)?,
        };
        if !meta.is_file() || meta.len() > limit || root_identity(path)? != self.identity {
            return Ok(false);
        }
        let file = crate::safety::open_regular_file(path).map_err(failed)?;
        let (hash, _) = crate::sha256::reader(file.take(limit + 1)).map_err(failed)?;
        Ok(hash == self.digest)
    }

    fn rollback(&self, folder: &Path) -> WorkbenchResult<()> {
        let (_, _, limit) = crate::researcher::backup::part(&self.relative)
            .ok_or_else(|| failed("Unknown About you file"))?;
        let path = folder.join(&self.relative);
        let parent = path.parent().unwrap();
        if !fs::symlink_metadata(folder).is_ok_and(|m| m.is_dir())
            || !fs::symlink_metadata(parent).is_ok_and(|m| m.is_dir())
            || !self.unchanged(&path, limit)?
        {
            eprintln!(
                "Left {} in place after an interrupted About you restore",
                self.relative
            );
            return Ok(());
        }
        // Another editor can replace the file outside the store gate. Move it
        // first, then verify again before removing only the restored version.
        let holding = tempfile::Builder::new()
            .prefix(".interrupted-restore-")
            .tempdir_in(parent)
            .map_err(failed)?
            .keep();
        let moved = holding.join("file");
        crate::safety::rename_retrying(&path, &moved).map_err(failed)?;
        sync_folder(parent);
        if !self.unchanged(&moved, limit)? && fs::hard_link(&moved, &path).is_err() {
            eprintln!("Preserved changed About you file at {}", moved.display());
            return Ok(());
        }
        fs::remove_file(&moved).map_err(failed)?;
        fs::remove_dir(holding).map_err(failed)?;
        sync_folder(parent);
        Ok(())
    }
}

fn sync_folder(path: &Path) {
    #[cfg(unix)]
    if let Ok(file) = fs::File::open(path) {
        crate::safety::sync_landed(&file);
    }
    #[cfg(not(unix))]
    let _ = path;
}

/// Include empty folders and each file's name and digest. A changed folder,
/// special file or unreadable name must never be treated as disposable.
fn digest(root: &Path) -> WorkbenchResult<String> {
    let mut pending = vec![root.to_owned()];
    let mut records = Vec::new();
    let mut left = MAX_ARCHIVE_BYTES;
    while let Some(folder) = pending.pop() {
        for entry in fs::read_dir(&folder).map_err(failed)? {
            if records.len() >= MAX_ARCHIVE_ENTRIES * 64 {
                return Err(failed("Too many files in the restore folder"));
            }
            let entry = entry.map_err(failed)?;
            let path = entry.path();
            let name = path
                .strip_prefix(root)
                .map_err(failed)?
                .to_str()
                .ok_or_else(|| failed("Unrecognized file name"))?
                .to_owned();
            let kind = entry.file_type().map_err(failed)?;
            let hash = if kind.is_dir() {
                pending.push(path);
                String::new()
            } else if kind.is_file() {
                let file = crate::safety::open_regular_file(&path).map_err(failed)?;
                let (hash, size) = crate::sha256::reader(file.take(left + 1)).map_err(failed)?;
                left = left
                    .checked_sub(size)
                    .ok_or_else(|| failed("Restore folder grew"))?;
                hash
            } else {
                return Err(failed("Unexpected file in the restore folder"));
            };
            records.push((name, hash));
        }
    }
    records.sort_unstable();
    let mut hasher = crate::sha256::Hasher::new();
    serde_json::to_writer(&mut hasher, &records).map_err(failed)?;
    Ok(hasher.hex())
}

impl Journal {
    fn pending(&self) -> bool {
        !self.installed.is_empty() || !self.profile.is_empty()
    }

    fn rollback(&self, root: &Path) -> WorkbenchResult<()> {
        if !self.profile.is_empty() {
            let folder = profile_folder(root)?;
            // Sample records went in last and must disappear first.
            for file in self.profile.iter().rev() {
                file.rollback(&folder)?;
            }
            if self.created_writing && fs::symlink_metadata(&folder).is_ok_and(|m| m.is_dir()) {
                let _ = fs::remove_dir(folder.join("writing"));
            }
            if self.created_profile {
                let _ = fs::remove_dir(folder);
            }
        }
        for entry in &self.installed {
            let path = entry.tree.path(root)?;
            match fs::symlink_metadata(&path) {
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
                Err(e) => return Err(failed(e)),
                Ok(meta) if !meta.is_dir() => continue,
                _ => {}
            }
            if root_identity(&path)? != entry.identity {
                // An unrelated replacement must stay exactly where it is.
                continue;
            }
            let parent = path.parent().unwrap();
            // Move out of the live namespace first. Only remove an unchanged
            // tree with the recorded identity. Preserve any unexpected edits.
            let holding = tempfile::Builder::new()
                .prefix(".interrupted-restore-")
                .tempdir_in(parent)
                .map_err(failed)?
                .keep();
            let moved = holding.join("files");
            crate::safety::rename_retrying(&path, &moved).map_err(failed)?;
            sync_folder(parent);
            if root_identity(&moved)? == entry.identity
                && digest(&moved).is_ok_and(|hash| hash == entry.digest)
            {
                fs::remove_dir_all(&holding).map_err(failed)?;
            } else {
                eprintln!(
                    "Preserved changed files from an interrupted restore at {}",
                    holding.display()
                );
            }
        }
        remove_journal(root)
    }
}

fn remove_journal(root: &Path) -> WorkbenchResult<()> {
    fs::remove_file(root.join(JOURNAL)).map_err(failed)?;
    sync_folder(root);
    Ok(())
}

/// Called at startup. A running restore owns the database write lock, so the
/// journal must be checked again after acquiring it.
pub(super) fn recover_restore(store: &Store, db: &mut Connection) -> WorkbenchResult<()> {
    if !store
        .root_path()
        .join(JOURNAL)
        .try_exists()
        .map_err(failed)?
    {
        return Ok(());
    }
    let tx = db
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(failed)?;
    reconcile(store, &tx)?;
    tx.commit().map_err(failed)
}

fn reconcile(store: &Store, db: &Connection) -> WorkbenchResult<()> {
    let root = store.root_path();
    let path = root.join(JOURNAL);
    if !path.try_exists().map_err(failed)? {
        return Ok(());
    }
    let file = crate::safety::open_regular_file(&path).map_err(failed)?;
    // Two trees, two notes, and up to three files per writing sample.
    let journal: Journal = serde_json::from_reader(file.take(64 * 1024)).map_err(failed)?;
    let completed: bool = db.query_row(
        "SELECT EXISTS(SELECT 1 FROM change_log WHERE operation_id=?1 AND action='archive_restored')",
        [&journal.operation], |row| row.get(0),
    ).map_err(failed)?;
    if completed {
        return remove_journal(root);
    }
    require_empty(store)?;
    journal.rollback(root)
}

pub(in crate::workbench) struct Attempt<'a> {
    root: &'a Path,
    journal: Journal,
}

impl<'a> Attempt<'a> {
    /// Caller holds the destination writer lock through commit or Drop.
    pub(in crate::workbench) fn new(store: &'a Store) -> WorkbenchResult<Self> {
        let root = store.root_path();
        let db = store.connection()?;
        reconcile(store, &db)?;
        Ok(Self {
            root,
            journal: Journal {
                operation: crate::workbench::ids::random("restore").map_err(failed)?,
                installed: Vec::new(),
                profile: Vec::new(),
                created_profile: false,
                created_writing: false,
            },
        })
    }

    fn save_journal(&self) -> WorkbenchResult<()> {
        let mut journal = tempfile::NamedTempFile::new_in(self.root).map_err(failed)?;
        serde_json::to_writer(&mut journal, &self.journal).map_err(failed)?;
        crate::safety::sync_file(journal.as_file()).map_err(failed)?;
        crate::safety::persist_file(journal, self.root.join(JOURNAL))
            .map_err(|e| failed(e.error))?;
        sync_folder(self.root);
        Ok(())
    }

    /// The staged file was validated against the manifest. Record its final
    /// identity *before* publishing, and never replace a concurrent save.
    pub(in crate::workbench) fn publish_profile(
        &mut self,
        relative: &str,
        source: &Path,
        digest: &str,
    ) -> WorkbenchResult<()> {
        let (_, sample, limit) = crate::researcher::backup::part(relative)
            .ok_or_else(|| failed("Unknown About you file"))?;
        let folder = profile_folder(self.root)?;
        self.journal.created_profile |= ensure_directory(&folder)?;
        let path = folder.join(relative);
        let parent = path.parent().unwrap();
        if sample.is_some() {
            self.journal.created_writing |= ensure_directory(parent)?;
        }
        let mut temp = tempfile::NamedTempFile::new_in(parent).map_err(failed)?;
        let mut input = crate::safety::open_regular_file(source)
            .map_err(failed)?
            .take(limit + 1);
        if std::io::copy(&mut input, &mut temp).map_err(failed)? > limit {
            return Err(failed("The About you file grew while restoring"));
        }
        crate::safety::sync_file(temp.as_file()).map_err(failed)?;
        self.journal.profile.push(ProfileFile {
            relative: relative.into(),
            identity: root_identity(temp.path())?,
            digest: digest.into(),
        });
        self.save_journal()?;
        match fs::hard_link(temp.path(), &path) {
            Ok(()) => drop(temp),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
                return Err(failed(format!(
                    "A local copy of {relative} appeared during restore."
                )));
            }
            // Some exFAT and network volumes have neither hard links nor
            // exclusive rename. Reserve the name while the store gate keeps
            // About you saves out. Journal the reservation as well, so either
            // side of publication can be cleaned up.
            Err(_) => {
                let reservation = fs::File::create_new(&path).map_err(failed)?;
                let placeholder = ProfileFile {
                    relative: relative.into(),
                    identity: root_identity(&path)?,
                    digest: crate::sha256::hex([]),
                };
                self.journal.profile.push(placeholder);
                self.save_journal()?;
                drop(reservation);
                if !self.journal.profile.last().unwrap().unchanged(&path, 0)? {
                    return Err(failed(format!(
                        "A local copy of {relative} changed during restore."
                    )));
                }
                crate::safety::persist_file(temp, &path).map_err(|e| failed(e.error))?;
            }
        }
        sync_folder(parent);
        Ok(())
    }

    pub(in crate::workbench) fn publish(
        &mut self,
        temp: tempfile::TempDir,
        tree: Tree,
    ) -> WorkbenchResult<()> {
        let target = tree.path(self.root)?;
        self.journal.installed.push(Installed {
            tree,
            identity: root_identity(temp.path())?,
            digest: digest(temp.path())?,
        });
        self.save_journal()?;
        crate::safety::rename_retrying(temp.path(), &target).map_err(failed)?;
        sync_folder(target.parent().unwrap());
        #[cfg(test)]
        interrupt(target.file_name().unwrap().to_str().unwrap());
        Ok(())
    }

    pub(in crate::workbench) fn mark(&self, imported: &Connection) -> WorkbenchResult<()> {
        if self.journal.pending() {
            imported.execute(
                "INSERT INTO change_log(operation_id,entity_type,entity_id,action,details_json,created_at) VALUES(?1,'archive',?1,'archive_restored','{}',?2)",
                rusqlite::params![self.journal.operation, crate::workbench::ids::now_millis()],
            ).map_err(failed)?;
        }
        Ok(())
    }

    pub(in crate::workbench) fn commit(mut self) {
        if self.journal.pending() {
            self.journal.installed.clear();
            self.journal.profile.clear();
            // Another process may have recovered the committed journal already.
            let _ = remove_journal(self.root);
        }
    }
}

impl Drop for Attempt<'_> {
    fn drop(&mut self) {
        if self.journal.pending() {
            let _ = self.journal.rollback(self.root);
        }
    }
}

#[cfg(test)]
pub(in crate::workbench) fn interrupt(step: &str) {
    if std::env::var("PIPELINE_TEST_RESTORE_INTERRUPT").as_deref() == Ok(step) {
        std::process::exit(92);
    }
}
