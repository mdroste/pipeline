//! Validated research-store restoration and retirement of imported authority.
//! Restore replaces the whole database, so it refuses a destination holding any
//! project, conversation (deleted ones included), saved setting or file in
//! Trash, and says so in the researcher's words (`NOT_EMPTY`).

use super::format::{
    ArchiveManifest, ArchiveReport, ImportArchiveRequest, MAX_ARCHIVE_BYTES, MAX_ARCHIVE_ENTRIES,
    MAX_ENTRY_BYTES, MAX_MANIFEST_BYTES,
};
use super::inspection::{
    open_archived_database, validate_database, validate_manifest, verify_retired, verify_schema,
};
use super::omissions::clear_omitted_references;
use super::{
    about_you, conversation_files, copy_entry, hash_reader, now, project_copies, safe_archive_name,
    validate_absolute_file,
};
use crate::workbench::store::{
    is_left_out_reference, record_location, resolve_reference, Store, WorkbenchError,
    WorkbenchResult, CURRENT_SCHEMA_VERSION,
};
use rusqlite::backup::{Backup, StepResult};
use rusqlite::{params, Connection};
use serde_json::json;
use sha2::{Digest as _, Sha256};
use std::collections::{HashMap, HashSet};
use std::fs::{self, File};
use std::io::{Read as _, Write as _};
use std::path::{Component, Path, PathBuf};
use std::time::Duration;

/// Blob files a restore wrote. Unless the restore finishes, they are removed:
/// the store it restores into was empty, so nothing else can use them.
#[derive(Default)]
struct InstalledBlobs(Vec<PathBuf>);

impl InstalledBlobs {
    /// Flushes the folders that gained files, so a power loss after the
    /// database commit can't lose the names its references point at.
    fn sync(&self, blob_root: &Path) {
        #[cfg(unix)]
        {
            let mut folders = std::collections::BTreeSet::new();
            for path in &self.0 {
                let mut folder = path.parent();
                while let Some(current) = folder {
                    if !current.starts_with(blob_root) || !folders.insert(current.to_path_buf()) {
                        break;
                    }
                    folder = current.parent();
                }
            }
            for folder in folders {
                if let Ok(folder) = File::open(&folder) {
                    crate::safety::sync_landed(&folder);
                }
            }
        }
        #[cfg(not(unix))]
        let _ = blob_root;
    }
}

impl Drop for InstalledBlobs {
    fn drop(&mut self) {
        for path in &self.0 {
            let _ = fs::remove_file(path);
        }
    }
}

/// Whether a stored file is named for this hash, as `<sha>` or `<sha>.<ext>`.
fn named_for_hash(path: &Path, sha256: &str) -> bool {
    path.file_name()
        .and_then(|name| name.to_str())
        .and_then(|name| name.strip_prefix(sha256))
        .is_some_and(|rest| rest.is_empty() || rest.starts_with('.'))
}

/// Writes one blob through a synced temporary file beside its destination, so
/// a crash or a full disk never leaves a partial file under its real name.
fn install_blob(
    staged: &Path,
    destination: &Path,
    blob: &super::format::BlobManifest,
) -> WorkbenchResult<()> {
    let failed = |error| WorkbenchError::storage("Failed to restore immutable blob", error);
    let folder = destination
        .parent()
        .ok_or_else(|| WorkbenchError::invalid("Archive blob path is outside blobs"))?;
    let mut temporary = tempfile::NamedTempFile::new_in(folder).map_err(failed)?;
    let mut source = File::open(staged).map_err(failed)?;
    let mut digest = Sha256::new();
    let mut buffer = vec![0u8; 64 * 1024];
    loop {
        let read = source.read(&mut buffer).map_err(failed)?;
        if read == 0 {
            break;
        }
        digest.update(&buffer[..read]);
        temporary.write_all(&buffer[..read]).map_err(failed)?;
    }
    if format!("{:x}", digest.finalize()) != blob.sha256 {
        return Err(WorkbenchError::invalid(format!(
            "Backup file {} does not match its recorded hash",
            blob.archive_path
        )));
    }
    crate::safety::sync_file(temporary.as_file()).map_err(failed)?;
    crate::safety::persist_file(temporary, destination).map_err(|error| failed(error.error))?;
    Ok(())
}

/// Copies all remaining pages in one step. Callers hold the exclusive store gate,
/// so pausing between pages would only keep everyone else waiting longer.
pub(super) fn copy_database(backup: &Backup<'_, '_>) -> rusqlite::Result<()> {
    loop {
        match backup.step(-1)? {
            StepResult::Done => return Ok(()),
            StepResult::Busy | StepResult::Locked => std::thread::sleep(Duration::from_millis(5)),
            _ => {}
        }
    }
}

/// Points retention rows at the restored blobs. Older archives kept the source
/// computer's paths here, and a row with no restored file retains nothing.
fn adopt_retained_references(imported: &Connection, root: &Path) -> WorkbenchResult<()> {
    let mut statement = imported
        .prepare("SELECT rowid,storage_reference FROM retained_blobs")
        .map_err(|error| WorkbenchError::storage("Failed to read imported retention", error))?;
    let rows = statement
        .query_map([], |row| {
            Ok((row.get::<_, i64>(0)?, row.get::<_, String>(1)?))
        })
        .map_err(|error| WorkbenchError::storage("Failed to read imported retention", error))?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|error| WorkbenchError::storage("Failed to decode imported retention", error))?;
    drop(statement);
    for (rowid, reference) in rows {
        match resolve_reference(&reference, None, root) {
            Some(path) => imported.execute(
                "UPDATE OR REPLACE retained_blobs SET storage_reference=?2 WHERE rowid=?1",
                params![rowid, path.to_string_lossy()],
            ),
            None => imported.execute("DELETE FROM retained_blobs WHERE rowid=?1", [rowid]),
        }
        .map_err(|error| WorkbenchError::storage("Failed to rebase imported retention", error))?;
    }
    Ok(())
}

/// Where a stored path inside `old` lands under `new`, keeping its relative
/// suffix. A path outside `old`, or one that climbs back out of it, has no new
/// location and keeps failing the checks that compare it to the project folder.
pub(super) fn moved_path(path: &str, old: &str, new: &str) -> Option<String> {
    let suffix = path.strip_prefix(old.trim_end_matches(['/', '\\']))?;
    if !suffix.is_empty() && !suffix.starts_with(['/', '\\']) {
        return None;
    }
    let mut moved = PathBuf::from(new);
    for component in suffix.split(['/', '\\']).filter(|part| !part.is_empty()) {
        if component == "." || component == ".." {
            return None;
        }
        moved.push(component);
    }
    Some(moved.to_string_lossy().into_owned())
}

/// Command profiles, run receipts, and captured plans name absolute folders, so
/// they move once with their original owner, even when project roots are swapped.
fn remap_execution_paths(
    imported: &Connection,
    workspace: &str,
    old: &str,
    new: &str,
) -> WorkbenchResult<()> {
    let failed = |error| WorkbenchError::storage("Failed to remap imported command folders", error);
    for (select, update) in [
        (
            "SELECT id,cwd FROM execution_profiles WHERE workspace_id=?1",
            "UPDATE execution_profiles SET cwd=?2 WHERE id=?1",
        ),
        (
            "SELECT id,cwd FROM research_executions WHERE workspace_id=?1",
            "UPDATE research_executions SET cwd=?2 WHERE id=?1",
        ),
        (
            "SELECT id,json_extract(body_json,'$.profile.cwd') FROM desk_records WHERE kind='execution_plan' AND json_valid(body_json) AND json_type(body_json,'$.profile.cwd')='text' AND workspace_id=?1",
            // The record's identity stays its captured hash; only where its
            // folder now lives changes.
            "UPDATE desk_records SET body_json=json_set(body_json,'$.profile.cwd',?2) WHERE id=?1",
        ),
    ] {
        let rows = imported
            .prepare(select)
            .map_err(failed)?
            .query_map([workspace], |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
            })
            .map_err(failed)?
            .collect::<Result<Vec<_>, _>>()
            .map_err(failed)?;
        for (id, path) in rows {
            if let Some(moved) = moved_path(&path, old, new) {
                imported.execute(update, params![id, moved]).map_err(failed)?;
            }
        }
    }
    Ok(())
}

/// The refusal a researcher sees when the destination already holds data.
pub(super) const NOT_EMPTY: &str = "This research data folder already has projects, conversations (including deleted ones), saved settings, or files in Trash under Disk use, and restoring a backup would replace them. To restore, open Settings → Data & Storage → Research data folder, choose an empty folder, restart Pipeline, and restore there.";

/// Restore replaces the whole database, so anything a researcher saved here
/// refuses it: settings such as conversation titles and Dropbox sync, and files
/// in Trash, whose records the restore would drop. Timing samples are
/// diagnostics, not research, and do not count.
fn require_empty(store: &Store) -> WorkbenchResult<()> {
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

/// The app's store gate only excludes writers in this process. Start SQLite's
/// destination write transaction without copying a page, then read the last
/// committed state on a separate connection. The backup holds the writer lock
/// across installation and rolls back on any early return. The source is the
/// private, validated archive database with its schema already in place.
fn reserve_destination<'a, 'b>(
    store: &Store,
    source: &'a Connection,
    destination: &'b mut Connection,
) -> WorkbenchResult<Backup<'a, 'b>> {
    let backup = Backup::new(source, destination)
        .map_err(|error| WorkbenchError::storage("Failed to start archive restore", error))?;
    match backup.step(0).map_err(|error| {
        WorkbenchError::storage("Failed to reserve the research store for restore", error)
    })? {
        StepResult::More => {
            require_empty(store)?;
            Ok(backup)
        }
        _ => Err(WorkbenchError::conflict(
            "The research store is in use. Finish saving changes before restoring a backup.",
        )),
    }
}

pub fn import_archive(
    store: &Store,
    request: ImportArchiveRequest,
) -> WorkbenchResult<ArchiveReport> {
    let source_path = validate_absolute_file(&request.path, "pwrx")?;
    let archive_size = fs::metadata(&source_path)
        .map_err(|error| WorkbenchError::storage("Failed to inspect research archive", error))?
        .len();
    if archive_size > MAX_ARCHIVE_BYTES {
        return Err(WorkbenchError::invalid("Research archive exceeds 2 GiB"));
    }
    require_empty(store)?;
    let temporary = tempfile::tempdir().map_err(|error| {
        WorkbenchError::storage("Failed to create import staging directory", error)
    })?;
    let file = File::open(&source_path)
        .map_err(|error| WorkbenchError::storage("Failed to open research archive", error))?;
    let mut archive = zip::ZipArchive::new(file)
        .map_err(|error| WorkbenchError::invalid(format!("Invalid research archive: {error}")))?;
    if archive.len() > MAX_ARCHIVE_ENTRIES {
        return Err(WorkbenchError::invalid(
            "Research archive contains too many entries",
        ));
    }
    super::validate_entry_paths(&mut archive)?;
    let mut total = 0u64;
    let mut extracted_names = HashSet::with_capacity(archive.len());
    for index in 0..archive.len() {
        let mut entry = archive
            .by_index(index)
            .map_err(|error| WorkbenchError::invalid(format!("Invalid archive entry: {error}")))?;
        let name = entry
            .name()
            .map_err(|error| {
                WorkbenchError::invalid(format!("Invalid archive entry name: {error}"))
            })?
            .into_owned();
        if !safe_archive_name(&name)
            || entry.is_dir()
            || entry
                .unix_mode()
                .is_some_and(|mode| mode & 0o170000 == 0o120000)
        {
            return Err(WorkbenchError::invalid(
                "Archive contains a traversal, directory, or symbolic-link entry",
            ));
        }
        if !extracted_names.insert(name.clone()) {
            return Err(WorkbenchError::invalid(
                "Archive contains duplicate entry names",
            ));
        }
        if name == "manifest.json" && entry.size() > MAX_MANIFEST_BYTES {
            return Err(WorkbenchError::invalid("Archive manifest exceeds 4 MiB"));
        }
        if entry.size() > MAX_ENTRY_BYTES {
            return Err(WorkbenchError::invalid("Archive entry exceeds 512 MiB"));
        }
        total = total.saturating_add(entry.size());
        if total > MAX_ARCHIVE_BYTES {
            return Err(WorkbenchError::invalid(
                "Expanded research archive exceeds 2 GiB",
            ));
        }
        let destination = temporary.path().join(&name);
        if let Some(parent) = destination.parent() {
            fs::create_dir_all(parent).map_err(|error| {
                WorkbenchError::storage("Failed to create import directory", error)
            })?;
        }
        let mut output = File::create(&destination)
            .map_err(|error| WorkbenchError::storage("Failed to create import file", error))?;
        copy_entry(&mut entry, &mut output)?;
    }
    let manifest: ArchiveManifest = serde_json::from_slice(
        &fs::read(temporary.path().join("manifest.json"))
            .map_err(|error| WorkbenchError::storage("Archive manifest is missing", error))?,
    )
    .map_err(|error| WorkbenchError::invalid(format!("Invalid archive manifest: {error}")))?;
    validate_manifest(&manifest)?;
    let database_path = temporary.path().join("database/research.sqlite3");
    let mut imported = open_archived_database(&database_path)?;
    let schema: u32 = imported
        .query_row("PRAGMA user_version", [], |row| row.get(0))
        .map_err(|error| WorkbenchError::storage("Failed to read imported schema", error))?;
    if schema != manifest.store_schema_version || schema == 0 || schema > CURRENT_SCHEMA_VERSION {
        return Err(WorkbenchError::invalid(
            "Archive database schema is unsupported or does not match its manifest",
        ));
    }
    // Before anything writes to it: every statement below would fire whatever
    // triggers the archive shipped.
    verify_schema(&imported, schema)?;
    validate_database(&imported)?;
    if schema < CURRENT_SCHEMA_VERSION {
        // Migrate only the extracted copy.
        crate::workbench::store::migrate(&mut imported, schema)?;
        verify_schema(&imported, CURRENT_SCHEMA_VERSION)?;
        validate_database(&imported)?;
    }
    let session_ids = {
        let mut statement = imported
            .prepare("SELECT id FROM sessions ORDER BY id")
            .map_err(|error| {
                WorkbenchError::storage("Failed to inspect archive transcripts", error)
            })?;
        let session_ids = statement
            .query_map([], |row| row.get::<_, String>(0))
            .map_err(|error| WorkbenchError::storage("Failed to read archive transcripts", error))?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|error| {
                WorkbenchError::storage("Failed to decode archive transcripts", error)
            })?;
        session_ids
    };
    let archived_roots = {
        let mut statement = imported
            .prepare("SELECT DISTINCT root FROM workspaces WHERE root IS NOT NULL ORDER BY root")
            .map_err(|error| {
                WorkbenchError::storage("Failed to inspect archived Workspace roots", error)
            })?;
        let roots = statement
            .query_map([], |row| row.get::<_, String>(0))
            .map_err(|error| {
                WorkbenchError::storage("Failed to read archived Workspace roots", error)
            })?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|error| {
                WorkbenchError::storage("Failed to decode archived Workspace roots", error)
            })?;
        roots
    };
    let mut manifest_roots = manifest.workspace_roots.clone();
    manifest_roots.sort();
    if manifest_roots.windows(2).any(|roots| roots[0] == roots[1])
        || manifest_roots != archived_roots
    {
        return Err(WorkbenchError::invalid(
            "Archive manifest Workspace roots do not match its database",
        ));
    }
    if request.root_mappings.len() != archived_roots.len()
        || archived_roots
            .iter()
            .any(|root| !request.root_mappings.contains_key(root))
    {
        return Err(WorkbenchError::invalid(
            "Choose a new location or null for every archived Workspace root",
        ));
    }
    let mut expected_names = HashSet::from([
        "manifest.json".to_string(),
        "database/research.sqlite3".to_string(),
    ]);
    conversation_files::validate(
        &manifest.conversation_files,
        &session_ids,
        temporary.path(),
        &mut expected_names,
    )?;
    project_copies::validate(
        &manifest.project_copies,
        &imported,
        temporary.path(),
        &mut expected_names,
    )?;
    about_you::validate(&manifest.about_you, temporary.path(), &mut expected_names)?;
    for session_id in session_ids {
        expected_names.insert(format!("transcripts/{session_id}.md"));
        expected_names.insert(format!("transcripts/{session_id}.json"));
    }
    let mut original_blob_references = HashSet::with_capacity(manifest.blobs.len());
    for blob in &manifest.blobs {
        if !expected_names.insert(blob.archive_path.clone())
            || !original_blob_references.insert(blob.original_reference.clone())
        {
            return Err(WorkbenchError::invalid(
                "Archive manifest contains duplicate blob paths or references",
            ));
        }
    }
    if extracted_names != expected_names {
        return Err(WorkbenchError::invalid(
            "Archive entries do not exactly match its database and manifest",
        ));
    }
    let omitted_files = clear_omitted_references(&imported, &manifest.omitted_references)?;
    let archived_references = manifest
        .blobs
        .iter()
        .map(|blob| blob.original_reference.as_str())
        .collect::<Vec<_>>();
    for (table, column) in super::omissions::FILE_COLUMNS {
        let mut statement = imported
            .prepare(&format!(
                "SELECT {column} FROM {table} WHERE {column} IS NOT NULL"
            ))
            .map_err(|error| {
                WorkbenchError::storage("Failed to inspect archived blob references", error)
            })?;
        let references = statement
            .query_map([], |row| row.get::<_, String>(0))
            .map_err(|error| {
                WorkbenchError::storage("Failed to read archived blob references", error)
            })?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|error| {
                WorkbenchError::storage("Failed to decode archived blob references", error)
            })?;
        for reference in references {
            if is_left_out_reference(&reference) {
                continue;
            }
            let slash_prefix = format!("{reference}/");
            let backslash_prefix = format!("{reference}\\");
            if !archived_references.iter().any(|candidate| {
                *candidate == reference
                    || candidate.starts_with(&slash_prefix)
                    || candidate.starts_with(&backslash_prefix)
            }) {
                return Err(WorkbenchError::invalid(
                    format!("Archive database {table}.{column} references an immutable blob omitted from the manifest: {reference}"),
                ));
            }
        }
    }
    for blob in &manifest.blobs {
        if !safe_archive_name(&blob.archive_path) || !blob.archive_path.starts_with("blobs/") {
            return Err(WorkbenchError::invalid("Archive blob path is invalid"));
        }
        let path = temporary.path().join(&blob.archive_path);
        let metadata = fs::metadata(&path).map_err(|_| {
            WorkbenchError::invalid("Archive is missing a referenced immutable blob")
        })?;
        if metadata.len() != blob.size_bytes
            || hash_reader(File::open(&path).map_err(|error| {
                WorkbenchError::storage("Failed to validate imported blob", error)
            })?)?
                != blob.sha256
        {
            return Err(WorkbenchError::invalid(
                "Imported immutable blob failed its size or hash check",
            ));
        }
    }
    let mut mappings = Vec::with_capacity(request.root_mappings.len());
    let mut destinations = HashSet::new();
    for (old, new) in &request.root_mappings {
        if old.is_empty() {
            return Err(WorkbenchError::invalid(
                "Root remapping keys cannot be empty",
            ));
        }
        let workspace: String = imported
            .query_row("SELECT id FROM workspaces WHERE root=?1", [old], |row| {
                row.get(0)
            })
            .map_err(|error| {
                WorkbenchError::storage("Failed to validate imported root mapping", error)
            })?;
        let (new_root, new_identity) = match new {
            Some(new) => {
                let canonical = crate::workbench::store::canonical_workspace_root(
                    Path::new(new),
                    store.root_path(),
                )?;
                let identity = crate::workbench::store::root_identity(&canonical)?;
                if !destinations.insert(canonical.clone()) {
                    return Err(WorkbenchError::invalid(
                        "Choose a different destination for each archived Workspace root",
                    ));
                }
                (
                    Some(canonical.to_string_lossy().into_owned()),
                    Some(identity),
                )
            }
            None => (None, None),
        };
        mappings.push((workspace, old, new_root, new_identity));
    }
    // Validate against the original rows first, then clear uniqueness slots on
    // the private imported database. The published store never sees this state.
    let transaction = imported
        .unchecked_transaction()
        .map_err(|error| WorkbenchError::storage("Failed to start imported root mapping", error))?;
    transaction
        .execute(
            "UPDATE workspaces SET root=NULL,root_identity=NULL WHERE root IS NOT NULL",
            [],
        )
        .map_err(|error| {
            WorkbenchError::storage("Failed to prepare imported root mapping", error)
        })?;
    for (workspace, old, new_root, new_identity) in mappings {
        if let Some(new_root) = &new_root {
            remap_execution_paths(&transaction, &workspace, old, new_root)?;
        }
        transaction
            .execute(
                "UPDATE workspaces SET root=?2,root_identity=?3,missing_root_at=NULL WHERE id=?1",
                params![workspace, new_root, new_identity],
            )
            .map_err(|error| {
                WorkbenchError::storage("Failed to remap imported Workspace root", error)
            })?;
    }
    transaction.commit().map_err(|error| {
        WorkbenchError::storage("Failed to commit imported root mapping", error)
    })?;
    let mut destination = store.connection()?;
    let backup = reserve_destination(store, &imported, &mut destination)?;
    let blob_root = store.root_path().join("blobs");
    fs::create_dir_all(&blob_root)
        .map_err(|error| WorkbenchError::storage("Failed to create imported blob store", error))?;
    let mut reference_map = HashMap::new();
    // Every blob this restore writes goes again if a later step fails.
    let mut installed_blobs = InstalledBlobs::default();
    for blob in &manifest.blobs {
        let relative = Path::new(&blob.archive_path)
            .strip_prefix("blobs")
            .map_err(|_| WorkbenchError::invalid("Archive blob path is outside blobs"))?;
        let destination = blob_root.join(relative);
        if let Some(parent) = destination.parent() {
            fs::create_dir_all(parent).map_err(|error| {
                WorkbenchError::storage("Failed to create imported blob directory", error)
            })?;
        }
        let staged = temporary.path().join(&blob.archive_path);
        if destination.exists() {
            let existing = hash_reader(File::open(&destination).map_err(|error| {
                WorkbenchError::storage("Failed to inspect colliding blob", error)
            })?)?;
            if existing != blob.sha256 {
                // The store was checked to be empty, so nothing uses this file.
                // One that contradicts its own hash name is a partial copy,
                // such as an interrupted restore leaves.
                if !named_for_hash(&destination, &blob.sha256) {
                    return Err(WorkbenchError::invalid(
                        "A file in private storage has the same name as one in this backup. Run Disk use cleanup, then restore again.",
                    ));
                }
                install_blob(&staged, &destination, blob)?;
                installed_blobs.0.push(destination.clone());
            }
        } else {
            install_blob(&staged, &destination, blob)?;
            installed_blobs.0.push(destination.clone());
        }
        reference_map.insert(
            blob.original_reference.clone(),
            destination.to_string_lossy().into_owned(),
        );
    }
    installed_blobs.sync(&blob_root);
    // One transaction and one statement per column: per-blob updates scanned
    // every table once for each blob.
    let rebase = imported.unchecked_transaction().map_err(|error| {
        WorkbenchError::storage("Failed to start imported blob rebasing", error)
    })?;
    rebase
        .execute_batch(
            "DROP TABLE IF EXISTS temp.blob_map; CREATE TEMP TABLE blob_map(old TEXT PRIMARY KEY, new TEXT NOT NULL);",
        )
        .map_err(|error| WorkbenchError::storage("Failed to map imported blobs", error))?;
    {
        let mut insert = rebase
            .prepare("INSERT OR REPLACE INTO temp.blob_map(old,new) VALUES(?1,?2)")
            .map_err(|error| WorkbenchError::storage("Failed to map imported blobs", error))?;
        for (old, new) in &reference_map {
            insert
                .execute(params![old, new])
                .map_err(|error| WorkbenchError::storage("Failed to map imported blobs", error))?;
        }
    }
    for (table, column) in super::omissions::FILE_COLUMNS {
        rebase
            .execute(
                &format!("UPDATE {table} SET {column}=(SELECT m.new FROM temp.blob_map m WHERE m.old={table}.{column}) WHERE {column} IN (SELECT old FROM temp.blob_map)"),
                [],
            )
            .map_err(|error| {
                WorkbenchError::storage("Failed to rebase imported blob reference", error)
            })?;
    }
    for (table, column) in super::omissions::FILE_COLUMNS {
        let mut statement = rebase
            .prepare(&format!(
                "SELECT DISTINCT {column} FROM {table} WHERE {column} IS NOT NULL"
            ))
            .map_err(|error| {
                WorkbenchError::storage("Failed to prepare imported path rebasing", error)
            })?;
        let references = statement
            .query_map([], |row| row.get::<_, String>(0))
            .map_err(|error| WorkbenchError::storage("Failed to read imported paths", error))?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|error| WorkbenchError::storage("Failed to decode imported paths", error))?;
        drop(statement);
        for reference in references {
            if is_left_out_reference(&reference) {
                continue;
            }
            if let Ok(rest) = Path::new(&reference).strip_prefix(&blob_root) {
                // Lexical prefix checks accept `<blobs>/../x`; only plain
                // components may stay untouched.
                if rest
                    .components()
                    .all(|component| matches!(component, Component::Normal(_)))
                {
                    continue;
                }
                return Err(WorkbenchError::invalid(
                    "Imported blob reference contains traversal",
                ));
            }
            let Some(suffix) = reference.strip_prefix(&manifest.original_blob_root) else {
                return Err(WorkbenchError::invalid(
                    "Imported database contains a blob reference outside its declared blob root",
                ));
            };
            let mut rebased = blob_root.clone();
            for component in suffix
                .trim_start_matches(['/', '\\'])
                .split(['/', '\\'])
                .filter(|component| !component.is_empty())
            {
                if component == "." || component == ".." {
                    return Err(WorkbenchError::invalid(
                        "Imported blob reference contains traversal",
                    ));
                }
                rebased.push(component);
            }
            rebase
                .prepare(&format!("UPDATE {table} SET {column}=?2 WHERE {column}=?1"))
                .and_then(|mut update| {
                    update.execute(params![reference, rebased.to_string_lossy()])
                })
                .map_err(|error| {
                    WorkbenchError::storage("Failed to rebase imported blob directory", error)
                })?;
        }
    }
    rebase
        .execute_batch("DROP TABLE temp.blob_map;")
        .map_err(|error| WorkbenchError::storage("Failed to map imported blobs", error))?;
    rebase.commit().map_err(|error| {
        WorkbenchError::storage("Failed to commit imported blob rebasing", error)
    })?;
    // A restored archive must never resume another machine's sync connection,
    // even if an externally produced archive retained these tables.
    imported
        .execute_batch(
            "DELETE FROM sync_config; DELETE FROM sync_versions; DELETE FROM sync_applied; DELETE FROM sync_pruned; DELETE FROM sync_blob_exports; DELETE FROM sync_devices;",
        )
        .map_err(|error| {
            WorkbenchError::storage("Failed to clear imported sync connection", error)
        })?;
    imported.execute_batch("UPDATE discovery_roles SET enabled=0; DELETE FROM execution_plan_state; UPDATE experiment_runs SET authorized_hash=NULL; UPDATE experiment_runs SET state='attention',reason='Restored material requires execution reconciliation and new authorization' WHERE state IN ('ready','running','paused'); UPDATE scheduled_checks SET enabled=0; UPDATE research_followups SET state='attention' WHERE state IN ('queued','dispatching','running'); DELETE FROM research_fts; UPDATE research_index_state SET generation=generation+1,cursor='',byte_offset=0,complete=0;").map_err(|e|WorkbenchError::storage("Reset imported desk authority and projection",e))?;
    imported
        .execute("DELETE FROM execution_authorizations", [])
        .map_err(|error| {
            WorkbenchError::storage("Failed to retire imported host authorizations", error)
        })?;
    imported
        .execute("DELETE FROM project_operations", [])
        .map_err(|error| {
            WorkbenchError::storage("Failed to retire imported local operations", error)
        })?;
    imported
        .execute("DELETE FROM storage_trash", [])
        .map_err(|error| {
            WorkbenchError::storage("Failed to discard imported trash authority", error)
        })?;
    imported
        .execute("DELETE FROM chat_approvals", [])
        .map_err(|error| {
            WorkbenchError::storage("Failed to discard imported chat approvals", error)
        })?;
    imported.execute("UPDATE turns SET state='interrupted',terminal_at=?1,updated_at=?1,error_json=COALESCE(error_json,?2) WHERE terminal_at IS NULL", params![now(), json!({"message":"Imported unfinished turn: outcome is unknown; no work was replayed."}).to_string()])
        .map_err(|error| WorkbenchError::storage("Failed to reconcile imported unfinished turns", error))?;
    imported.execute("UPDATE conversation_tool_receipts SET state='outcome_unknown',ended_at=?1 WHERE state='running'",[now()]).map_err(|error|WorkbenchError::storage("Failed to reconcile imported conversation tools",error))?;
    let retired=imported.execute("UPDATE session_bindings SET retired_at=COALESCE(retired_at,?1), retirement_reason=COALESCE(retirement_reason,'imported_native_binding_unavailable') WHERE retired_at IS NULL",[now()]).map_err(|error| WorkbenchError::storage("Failed to retire nonportable native bindings", error))?;
    imported
        .execute(
            "UPDATE execution_profiles SET tested_at=NULL,test_status=NULL",
            [],
        )
        .map_err(|error| {
            WorkbenchError::storage("Failed to require imported profile retesting", error)
        })?;
    imported
        .execute("UPDATE context_snapshots SET body_reference=NULL", [])
        .map_err(|error| {
            WorkbenchError::storage("Failed to clear nonportable context references", error)
        })?;
    imported
        .execute("UPDATE review_handoffs SET staged_path=''", [])
        .map_err(|error| {
            WorkbenchError::storage("Failed to clear imported handoff staging paths", error)
        })?;
    verify_retired(&imported)?;
    adopt_retained_references(&imported, store.root_path())?;
    record_location(&imported, store.root_path())?;
    let mut installed_copies =
        project_copies::install(store, &manifest.project_copies, temporary.path(), &imported)?;
    let mut installed =
        conversation_files::install(store, &manifest.conversation_files, temporary.path())?;
    let mut installed_about_you = about_you::install(store, &manifest.about_you, temporary.path())?;
    copy_database(&backup)
        .map_err(|error| WorkbenchError::storage("Failed to restore archive database", error))?;
    drop(backup);
    installed_blobs.0.clear();
    installed.commit();
    installed_copies.commit();
    installed_about_you.commit();
    let mut portability_note = manifest.portability_note;
    if let Some(about_you) = installed_about_you.note.take() {
        portability_note.push_str("\n\n");
        portability_note.push_str(&about_you);
    }
    let workspace_count = destination
        .query_row("SELECT COUNT(*) FROM workspaces", [], |row| {
            row.get::<_, i64>(0)
        })
        .map_err(|error| WorkbenchError::storage("Failed to count restored Workspaces", error))?
        as usize;
    let session_count = destination
        .query_row("SELECT COUNT(*) FROM sessions", [], |row| {
            row.get::<_, i64>(0)
        })
        .map_err(|error| WorkbenchError::storage("Failed to count restored conversations", error))?
        as usize;
    Ok(ArchiveReport {
        path: source_path.to_string_lossy().into_owned(),
        workspace_count,
        session_count,
        blob_count: manifest.blobs.len(),
        bytes: archive_size,
        native_bindings_retired: retired,
        portability_note,
        omitted_files,
        left_out: Vec::new(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::workbench::store::CreateSessionRequest;

    fn save(store: &Store, title: &str) -> String {
        store
            .create_session(CreateSessionRequest {
                workspace_id: None,
                title: title.into(),
                operation_id: format!("create-{title}"),
            })
            .unwrap()
            .record
            .id
    }

    #[test]
    fn saved_defaults_or_a_deleted_project_refuse_restore_in_product_words() {
        let root = tempfile::tempdir().unwrap();
        let defaults = Store::open_at(&root.path().join("defaults")).unwrap();
        defaults
            .connection()
            .unwrap()
            .execute(
                "INSERT INTO workspace_configs(scope_key,workspace_id,schema_version,body_json,revision,updated_at) VALUES('global',NULL,1,'{}',1,'now')",
                [],
            )
            .unwrap();
        let error = require_empty(&defaults).unwrap_err();
        assert_eq!(error.message, NOT_EMPTY);
        assert!(error.message.contains("Research data folder"));
        assert!(!error.message.contains("Workspace"));

        let deleted = Store::open_at(&root.path().join("deleted")).unwrap();
        let folder = root.path().join("project");
        std::fs::create_dir(&folder).unwrap();
        deleted
            .create_workspace(crate::workbench::store::CreateWorkspaceRequest {
                name: "Old".into(),
                root: Some(folder.to_string_lossy().into_owned()),
                operation_id: "create-old".into(),
            })
            .unwrap();
        deleted
            .connection()
            .unwrap()
            .execute("UPDATE workspaces SET archived_at='now'", [])
            .unwrap();
        assert_eq!(require_empty(&deleted).unwrap_err().message, NOT_EMPTY);

        // Settings, a sync connection and files in Trash are replaced too.
        for (name, statement) in [
            (
                "preference",
                "INSERT INTO preferences(key,value_json,updated_at) VALUES('crossref_contact','\"a@b.org\"','now')",
            ),
            (
                "sync",
                "INSERT INTO sync_config(singleton,folder,device_id,device_name,enabled) VALUES(1,'/sync','device','Mac',1)",
            ),
            (
                "trash",
                "INSERT INTO storage_trash(id,category,original_path,trash_path,size_bytes,reason,moved_at,state) VALUES('t','blobs','/a','/b',1,'pruned','now','trashed')",
            ),
        ] {
            let store = Store::open_at(&root.path().join(name)).unwrap();
            store.connection().unwrap().execute(statement, []).unwrap();
            assert_eq!(require_empty(&store).unwrap_err().message, NOT_EMPTY, "{name}");
        }
        // A Trash item already deleted or restored is only history.
        let emptied = Store::open_at(&root.path().join("emptied")).unwrap();
        emptied
            .connection()
            .unwrap()
            .execute(
                "INSERT INTO storage_trash(id,category,original_path,trash_path,size_bytes,reason,moved_at,state) VALUES('t','blobs','/a','/b',1,'pruned','now','deleted')",
                [],
            )
            .unwrap();
        require_empty(&emptied).unwrap();

        // Diagnostics alone leave a folder empty.
        let samples = Store::open_at(&root.path().join("samples")).unwrap();
        samples
            .connection()
            .unwrap()
            .execute(
                "INSERT INTO performance_samples VALUES('sample','startup','ms',100,50,1,'{}','now')",
                [],
            )
            .unwrap();
        require_empty(&samples).unwrap();
    }

    #[test]
    fn a_save_during_archive_staging_refuses_restore() {
        let root = tempfile::tempdir().unwrap();
        let source = Store::open_at(&root.path().join("source")).unwrap();
        let target = Store::open_at(&root.path().join("target")).unwrap();
        let other = Store::open_at(target.root_path()).unwrap();
        let archived = save(&source, "Archived");
        require_empty(&target).unwrap();
        let saved = save(&other, "Concurrent");
        let src = source.connection().unwrap();
        let mut dest = target.connection().unwrap();
        let error = reserve_destination(&target, &src, &mut dest).err().unwrap();
        assert_eq!(error.message, NOT_EMPTY);
        assert!(target.session_snapshot(&saved).is_ok());
        assert!(target.session_snapshot(&archived).is_err());
    }

    #[test]
    fn restore_excludes_preexisting_writers_until_publication() {
        let root = tempfile::tempdir().unwrap();
        let source = Store::open_at(&root.path().join("source")).unwrap();
        let target = Store::open_at(&root.path().join("target")).unwrap();
        let other = Store::open_at(target.root_path()).unwrap();
        let writer = other.connection().unwrap();
        writer.busy_timeout(Duration::ZERO).unwrap();
        let archived = save(&source, "Archived");
        let src = source.connection().unwrap();
        let mut dest = target.connection().unwrap();
        let backup = reserve_destination(&target, &src, &mut dest).unwrap();
        let error = writer.execute_batch("BEGIN IMMEDIATE").unwrap_err();
        assert_eq!(
            error.sqlite_error_code(),
            Some(rusqlite::ErrorCode::DatabaseBusy)
        );
        // Restore finishes updating the staged database while installing files.
        src.execute("UPDATE sessions SET title='Rebased'", [])
            .unwrap();
        copy_database(&backup).unwrap();
        drop(backup);
        writer.execute_batch("BEGIN IMMEDIATE; COMMIT").unwrap();
        let saved = save(&other, "New");
        assert_eq!(
            target.session_snapshot(&archived).unwrap().session.title,
            "Rebased"
        );
        assert!(target.session_snapshot(&saved).is_ok());
    }
}
