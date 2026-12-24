//! Stored files travel as content-addressed copies in `Pipeline Sync/blobs/`.
//! Records carry `workspace://sync-blobs/<sha256>` for a file and
//! `workspace://sync-trees/<sha256>` for a captured source folder, whose blob
//! is a manifest of the folder's files. Copies are streamed, never read whole.
//! Only the copying before a pass reads and copies files; the pass, which
//! holds the database and every conversation, uses what that copying
//! remembered and reports the files it could not copy. Incoming files are
//! copied the same way, ahead of the pass that applies their records.
use super::protocol::hash_id;
use super::transport::{publish, read_bounded, safe_directory};
use super::{err, Store, WorkbenchError, WorkbenchResult};
use crate::workbench::release::FoldedPaths;
use crate::workbench::store::is_left_out_reference;
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs;
use std::io::{Read, Write};
use std::path::{Component, Path, PathBuf};
use std::time::UNIX_EPOCH;

pub const BLOB_PREFIX: &str = "workspace://sync-blobs/";
pub const TREE_PREFIX: &str = "workspace://sync-trees/";
/// Covers every writer: execution input snapshots go up to 256 MiB.
pub const MAX_BLOB_BYTES: u64 = 256 * 1024 * 1024;
const MAX_TREE_FILES: usize = 1_000;
const MAX_MANIFEST_BYTES: u64 = 4 * 1024 * 1024;
/// Columns whose value must be a stored file. Failing to export one leaves
/// the whole record out of the pass; other text is left as it is.
pub const REFERENCE_COLUMNS: [&str; 2] = ["storage_reference", "text_reference"];
/// Bytes of files not yet remembered that one pass reads to export them.
/// More wait for the next pass, so a large library's first upload takes
/// several short passes instead of one that holds the database throughout.
const MAX_EXPORT_BYTES: u64 = 256 * 1024 * 1024;
/// The error code of a record whose stored files wait for a later pass.
pub const WAITING: &str = "sync_waiting_for_files";

/// A stored file as copying last saw it: path, size and modification time.
type FileIdentity = (String, u64, i64);
/// Where one copying went: the data folder's and the Dropbox folder's `blobs`.
type CopyFolders = (PathBuf, PathBuf);
type CopyFailures = BTreeMap<CopyFolders, BTreeMap<FileIdentity, String>>;
/// At most this many copy failures are kept between passes.
const MAX_FAILED_COPIES: usize = 4096;
/// Why the latest copying before a pass could not copy a file, by the folders
/// it copied between. The pass itself copies nothing new, so it reports these
/// rather than calling the file waiting. Each copying starts afresh, so a file
/// it did not reach, such as one left for a later budget, waits rather than
/// showing an old reason, and a reason never outlives a change of Dropbox
/// folder. An entry applies only while the file is unchanged.
static FAILED_COPIES: std::sync::Mutex<CopyFailures> = std::sync::Mutex::new(BTreeMap::new());

fn failed_copies() -> std::sync::MutexGuard<'static, CopyFailures> {
    FAILED_COPIES
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn waiting() -> WorkbenchError {
    WorkbenchError {
        code: WAITING.into(),
        message: "its saved files will be copied to Dropbox in the next sync".into(),
        retryable: true,
        recovery: None,
        transient: true,
    }
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Manifest {
    files: Vec<ManifestFile>,
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct ManifestFile {
    path: String,
    sha256: String,
    size: u64,
}

fn hex(hasher: Sha256) -> String {
    format!("{:x}", hasher.finalize())
}

fn modified_ns(metadata: &fs::Metadata) -> i64 {
    metadata
        .modified()
        .ok()
        .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
        .map_or(0, |time| time.as_nanos() as i64)
}

/// Remembers that the file at `path`, as `metadata` describes it, holds the
/// content named by `hash`, so exporting it again reads nothing.
fn remember(
    connection: &Connection,
    path: &Path,
    metadata: &fs::Metadata,
    hash: &str,
) -> WorkbenchResult<()> {
    connection
        .execute(
            "INSERT INTO sync_blob_exports(local_path,size_bytes,modified_ns,sha256) VALUES(?1,?2,?3,?4) ON CONFLICT(local_path) DO UPDATE SET size_bytes=excluded.size_bytes,modified_ns=excluded.modified_ns,sha256=excluded.sha256",
            params![
                path.to_string_lossy(),
                metadata.len() as i64,
                modified_ns(metadata),
                hash
            ],
        )
        .map_err(err)?;
    Ok(())
}

/// The content remembered for the file at `path`, when it is unchanged since.
fn remembered(
    connection: &Connection,
    path: &Path,
    metadata: &fs::Metadata,
) -> WorkbenchResult<Option<String>> {
    connection
        .query_row(
            "SELECT sha256 FROM sync_blob_exports WHERE local_path=?1 AND size_bytes=?2 AND modified_ns=?3",
            params![
                path.to_string_lossy(),
                metadata.len() as i64,
                modified_ns(metadata)
            ],
            |row| row.get(0),
        )
        .optional()
        .map_err(err)
}

/// Streams `source` into `sink` (when given) and returns its SHA-256.
fn copy_hashing(
    source: &Path,
    limit: u64,
    mut sink: Option<&mut fs::File>,
) -> WorkbenchResult<(String, u64)> {
    let metadata = fs::symlink_metadata(source).map_err(err)?;
    if !metadata.is_file() || metadata.file_type().is_symlink() {
        return Err(WorkbenchError::invalid("it is a link or special file"));
    }
    if metadata.len() > limit {
        return Err(WorkbenchError::invalid(format!(
            "it is larger than the {} MiB sync limit",
            limit / (1024 * 1024)
        )));
    }
    let mut file = crate::safety::open_regular_file(source)
        .map_err(err)?
        .take(limit + 1);
    let mut hasher = Sha256::new();
    let mut buffer = vec![0u8; 64 * 1024];
    let mut size = 0u64;
    loop {
        let read = file.read(&mut buffer).map_err(err)?;
        if read == 0 {
            break;
        }
        size += read as u64;
        hasher.update(&buffer[..read]);
        if let Some(sink) = sink.as_deref_mut() {
            sink.write_all(&buffer[..read]).map_err(err)?;
        }
    }
    if size > limit {
        return Err(WorkbenchError::invalid("it grew beyond the sync limit"));
    }
    Ok((hex(hasher), size))
}

/// Whether `path` already holds the content named by `hash`.
fn holds(path: &Path, hash: &str, size: u64) -> WorkbenchResult<bool> {
    match fs::symlink_metadata(path) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(err(error)),
        Ok(metadata) if !metadata.is_file() || metadata.file_type().is_symlink() => Err(
            WorkbenchError::invalid("a file in the sync folder is a link or folder"),
        ),
        Ok(metadata) => {
            Ok(metadata.len() == size && copy_hashing(path, MAX_BLOB_BYTES, None)?.0 == hash)
        }
    }
}

/// Copies `source` to `destination` through a temporary file, verifying the
/// copy against `hash`. `replace` allows overwriting a damaged destination,
/// which is only safe inside Pipeline's private storage.
fn copy_verified(
    source: &Path,
    destination: &Path,
    hash: &str,
    size: u64,
    replace: bool,
) -> WorkbenchResult<()> {
    let parent = destination
        .parent()
        .ok_or_else(|| WorkbenchError::invalid("Invalid sync destination."))?;
    match holds(destination, hash, size) {
        Ok(true) => return Ok(()),
        Ok(false) => {}
        Err(_) if replace => {}
        Err(error) => return Err(error),
    }
    if !replace && destination.exists() {
        return Err(WorkbenchError::invalid("a different file with the same name is already in the Dropbox folder; repair the Dropbox folder"));
    }
    let mut temp = tempfile::NamedTempFile::new_in(parent).map_err(err)?;
    let (copied, copied_size) = copy_hashing(source, MAX_BLOB_BYTES, Some(temp.as_file_mut()))?;
    if copied != hash || copied_size != size {
        return Err(WorkbenchError::invalid(
            "the file changed or failed its checksum while it was being copied",
        ));
    }
    temp.as_file().sync_all().map_err(err)?;
    if !replace && holds(destination, hash, size)? {
        return Ok(());
    }
    crate::safety::persist_file(temp, destination).map_err(err)?;
    Ok(())
}

/// Exports one pass's stored files, remembering what it has already copied.
/// It takes the connection per call. The copying before a pass reads and
/// copies within a budget; the pass, which holds the database and every
/// conversation, uses a remembered-only exporter that reads no file.
pub struct Exporter {
    local: PathBuf,
    canonical_local: PathBuf,
    remote: PathBuf,
    present: HashSet<String>,
    /// Each stored path worked out this pass: its portable reference, or why
    /// it can't sync. Capture reuses what the copying before it found.
    resolved: HashMap<String, Result<String, String>>,
    /// Bytes read this pass to export files that were not yet remembered.
    spent: u64,
    /// Read no file: one not remembered as already in Dropbox waits for the
    /// copying before the next pass, or reports why that copying failed.
    remembered_only: bool,
}

impl Exporter {
    /// The exporter for the copying before a pass.
    pub fn new(store: &Store, root: &Path) -> WorkbenchResult<Self> {
        Self::with_mode(store, root, false)
    }

    /// The exporter for the pass itself, which copies nothing new.
    pub fn remembered_only(store: &Store, root: &Path) -> WorkbenchResult<Self> {
        Self::with_mode(store, root, true)
    }

    fn with_mode(store: &Store, root: &Path, remembered_only: bool) -> WorkbenchResult<Self> {
        let local = store.root_path().join("blobs");
        fs::create_dir_all(&local).map_err(err)?;
        let canonical_local = local.canonicalize().map_err(err)?;
        let remote = root.join("blobs");
        // One listing per pass replaces a check of every file in Dropbox.
        let present = fs::read_dir(&remote)
            .map_err(err)?
            .flatten()
            .filter_map(|entry| entry.file_name().into_string().ok())
            .filter(|name| hash_id(name))
            .collect();
        if !remembered_only {
            // This copying replaces what earlier ones found for this data
            // folder, into this Dropbox folder or a former one.
            let mut failed = failed_copies();
            failed.retain(|(from, _), _| from != &local);
            failed.insert((local.clone(), remote.clone()), BTreeMap::new());
        }
        Ok(Self {
            local,
            canonical_local,
            remote,
            present,
            resolved: HashMap::new(),
            spent: 0,
            remembered_only,
        })
    }

    /// True when the file needs first access to a later pass's budget.
    /// Capture reports other errors on the record that refers to the file.
    pub fn prefetch_deferred(&mut self, connection: &Connection, text: &str) -> bool {
        self.reference(connection, text)
            .is_err_and(|error| error.code == WAITING)
    }

    /// Replaces stored-file paths in one record with portable references.
    pub fn export(&mut self, connection: &Connection, value: &mut Value) -> WorkbenchResult<()> {
        let Some(map) = value.as_object_mut() else {
            return Ok(());
        };
        for (key, field) in map.iter_mut() {
            if REFERENCE_COLUMNS.contains(&key.as_str()) {
                if let Some(next) = field
                    .as_str()
                    .map(|text| self.reference(connection, text))
                    .transpose()?
                    .flatten()
                {
                    *field = json!(next);
                }
            } else {
                // A file waiting for a later pass holds the record back even
                // here, so its local path is never published.
                transform(field, &mut |text| match self.reference(connection, text) {
                    Err(error) if error.code == WAITING => Err(error),
                    result => Ok(result.ok().flatten()),
                })?;
            }
        }
        Ok(())
    }

    fn reference(
        &mut self,
        connection: &Connection,
        text: &str,
    ) -> WorkbenchResult<Option<String>> {
        let path = Path::new(text);
        if is_left_out_reference(text) || !path.is_absolute() || !path.starts_with(&self.local) {
            return Ok(None);
        }
        if let Some(resolved) = self.resolved.get(text) {
            return resolved.clone().map(Some).map_err(WorkbenchError::invalid);
        }
        let result = self.resolve(connection, path);
        if !matches!(&result, Err(error) if error.code == WAITING) {
            self.resolved.insert(
                text.to_string(),
                result.clone().map_err(|error| error.message),
            );
        }
        result.map(Some)
    }

    fn resolve(&mut self, connection: &Connection, path: &Path) -> WorkbenchResult<String> {
        let metadata = fs::symlink_metadata(path).map_err(|_| {
            WorkbenchError::invalid("its saved file is missing from Pipeline's data folder")
        })?;
        let canonical = path.canonicalize().map_err(err)?;
        if metadata.file_type().is_symlink() || !canonical.starts_with(&self.canonical_local) {
            return Err(WorkbenchError::invalid(
                "its saved file points outside Pipeline's private storage",
            ));
        }
        if metadata.is_dir() {
            return Ok(format!("{TREE_PREFIX}{}", self.tree(connection, path)?));
        }
        Ok(format!(
            "{BLOB_PREFIX}{}",
            self.file(connection, path, &metadata)?
        ))
    }

    fn file(
        &mut self,
        connection: &Connection,
        path: &Path,
        metadata: &fs::Metadata,
    ) -> WorkbenchResult<String> {
        if !metadata.is_file() {
            return Err(WorkbenchError::invalid(
                "its saved file is not a regular file",
            ));
        }
        let size = metadata.len();
        if size > MAX_BLOB_BYTES {
            return Err(WorkbenchError::invalid(format!(
                "its saved file is larger than the {} MiB sync limit",
                MAX_BLOB_BYTES / (1024 * 1024)
            )));
        }
        let cached = remembered(connection, path, metadata)?;
        // A remembered file already in Dropbox needs no reads at all.
        if let Some(hash) = cached.as_ref().filter(|hash| self.present.contains(*hash)) {
            return Ok(hash.clone());
        }
        let identity = (
            path.to_string_lossy().into_owned(),
            size,
            modified_ns(metadata),
        );
        let folders = (self.local.clone(), self.remote.clone());
        if self.remembered_only {
            let failed = failed_copies();
            return Err(
                match failed.get(&folders).and_then(|files| files.get(&identity)) {
                    Some(reason) => WorkbenchError::invalid(reason.clone()),
                    None => waiting(),
                },
            );
        }
        if self.spent > 0 && self.spent + size > MAX_EXPORT_BYTES {
            return Err(waiting());
        }
        self.spent += size;
        let known = cached.is_some();
        let copied = (|| -> WorkbenchResult<String> {
            let hash = match cached {
                Some(hash) => hash,
                None => {
                    copy_hashing(path, MAX_BLOB_BYTES, None)
                        .map_err(|e| {
                            WorkbenchError::invalid(format!(
                                "its saved file can't be read: {}",
                                e.message
                            ))
                        })?
                        .0
                }
            };
            // An unremembered file is compared with the Dropbox copy once; a
            // remembered one missing from Dropbox is copied back.
            copy_verified(path, &self.remote.join(&hash), &hash, size, false).map_err(|e| {
                WorkbenchError::invalid(format!(
                    "its saved file couldn't be copied to Dropbox: {}",
                    e.message
                ))
            })?;
            Ok(hash)
        })();
        let hash = match copied {
            Ok(hash) => {
                if let Some(files) = failed_copies().get_mut(&folders) {
                    files.remove(&identity);
                }
                hash
            }
            Err(error) => {
                let mut failed = failed_copies();
                let files = failed.entry(folders).or_default();
                if files.len() >= MAX_FAILED_COPIES {
                    files.clear();
                }
                files.insert(identity, error.message.clone());
                return Err(error);
            }
        };
        self.present.insert(hash.clone());
        if !known {
            remember(connection, path, metadata, &hash)?;
        }
        Ok(hash)
    }

    /// Exports a captured source folder file by file, then its manifest.
    fn tree(&mut self, connection: &Connection, root: &Path) -> WorkbenchResult<String> {
        let mut files = Vec::new();
        let mut pending = vec![root.to_path_buf()];
        let mut total = 0u64;
        while let Some(directory) = pending.pop() {
            for entry in fs::read_dir(&directory).map_err(err)? {
                let path = entry.map_err(err)?.path();
                let metadata = fs::symlink_metadata(&path).map_err(err)?;
                if metadata.file_type().is_symlink() {
                    return Err(WorkbenchError::invalid("its saved folder contains a link"));
                }
                if metadata.is_dir() {
                    pending.push(path);
                    continue;
                }
                let relative = path
                    .strip_prefix(root)
                    .map_err(err)?
                    .components()
                    .map(|part| match part {
                        Component::Normal(name) => name.to_str().map(str::to_string),
                        _ => None,
                    })
                    .collect::<Option<Vec<_>>>()
                    .ok_or_else(|| {
                        WorkbenchError::invalid("its saved folder has a file name that can't sync")
                    })?
                    .join("/");
                total += metadata.len();
                if files.len() >= MAX_TREE_FILES || total > MAX_BLOB_BYTES {
                    return Err(WorkbenchError::invalid(
                        "its saved folder exceeds 1,000 files or 256 MiB",
                    ));
                }
                let sha256 = self.file(connection, &path, &metadata)?;
                files.push(ManifestFile {
                    path: relative,
                    sha256,
                    size: metadata.len(),
                });
            }
        }
        files.sort_by(|left, right| left.path.cmp(&right.path));
        let bytes = serde_json::to_vec(&Manifest { files }).map_err(err)?;
        let hash = super::protocol::digest(&bytes);
        if !self.present.contains(&hash) {
            publish(&self.remote.join(&hash), &bytes)?;
            self.present.insert(hash.clone());
        }
        Ok(hash)
    }
}

/// A file name ending for a received file, so viewers and importers that go
/// by extension treat it like the original. Portable references carry none.
fn extension(kind: &str, column: &str, value: &Value) -> Option<String> {
    if column == "text_reference" {
        return Some("txt".into());
    }
    if kind != "artifacts" || column != "storage_reference" {
        return None;
    }
    match value["media_kind"].as_str()? {
        "page_image" => Some("jpg".into()),
        "project_snapshot" => Some("project".into()),
        "capture" | "text" | "latex" | "source_tree" => None,
        other
            if (1..=10).contains(&other.len())
                && other.bytes().all(|b| b.is_ascii_alphanumeric()) =>
        {
            Some(other.to_ascii_lowercase())
        }
        _ => None,
    }
}

/// Replaces portable references in an incoming record with verified local
/// copies, and remembers each so exporting the record later reads nothing.
pub fn import(
    store: &Store,
    connection: &Connection,
    root: &Path,
    kind: &str,
    value: &mut Value,
) -> WorkbenchResult<()> {
    let destination = store.root_path().join("blobs").join("synced");
    let hints = REFERENCE_COLUMNS
        .iter()
        .map(|column| (*column, extension(kind, column, value)))
        .collect::<Vec<_>>();
    let Some(map) = value.as_object_mut() else {
        return Ok(());
    };
    for (key, field) in map.iter_mut() {
        let hint = hints
            .iter()
            .find(|(column, _)| *column == key)
            .and_then(|(_, hint)| hint.as_deref());
        transform(field, &mut |text| {
            if let Some(hash) = text.strip_prefix(BLOB_PREFIX) {
                safe_directory(&destination)?;
                return import_file(connection, root, &destination, hash, hint).map(Some);
            }
            if let Some(hash) = text.strip_prefix(TREE_PREFIX) {
                safe_directory(&destination)?;
                return import_tree(connection, root, &destination, hash).map(Some);
            }
            Ok(None)
        })?;
    }
    Ok(())
}

fn import_file(
    connection: &Connection,
    root: &Path,
    destination: &Path,
    hash: &str,
    extension: Option<&str>,
) -> WorkbenchResult<String> {
    if !hash_id(hash) {
        return Err(WorkbenchError::invalid("Invalid sync document reference."));
    }
    let name = match extension {
        Some(extension) => format!("{hash}.{extension}"),
        None => hash.to_string(),
    };
    let local = destination.join(name);
    // Already copied and checked, usually by the reading before the pass.
    if let Ok(metadata) = fs::symlink_metadata(&local) {
        if metadata.is_file() && remembered(connection, &local, &metadata)?.as_deref() == Some(hash)
        {
            return Ok(local.to_string_lossy().into_owned());
        }
    }
    let source = root.join("blobs").join(hash);
    let size = fs::symlink_metadata(&source)
        .map_err(|_| WorkbenchError::invalid("Waiting for document contents from Dropbox."))?
        .len();
    copy_verified(&source, &local, hash, size, true).map_err(|e| {
        WorkbenchError::invalid(format!(
            "A synced document isn't complete yet ({}). The existing document was kept.",
            e.message
        ))
    })?;
    let metadata = fs::symlink_metadata(&local).map_err(err)?;
    remember(connection, &local, &metadata, hash)?;
    Ok(local.to_string_lossy().into_owned())
}

fn plain_segments(path: &str) -> Option<Vec<&str>> {
    let parts = path.split('/').collect::<Vec<_>>();
    parts
        .iter()
        .all(|part| {
            !part.is_empty() && *part != "." && *part != ".." && !part.contains(['\\', ':', '\0'])
        })
        .then_some(parts)
}

fn import_tree(
    connection: &Connection,
    root: &Path,
    destination: &Path,
    hash: &str,
) -> WorkbenchResult<String> {
    if !hash_id(hash) {
        return Err(WorkbenchError::invalid("Invalid sync folder reference."));
    }
    let local = destination.join(format!("source-tree-{hash}"));
    if local.is_dir() {
        // Folders are staged and verified before they take this name.
        return Ok(local.to_string_lossy().into_owned());
    }
    let bytes = read_bounded(&root.join("blobs").join(hash), MAX_MANIFEST_BYTES)
        .map_err(|_| WorkbenchError::invalid("Waiting for a source folder from Dropbox."))?;
    if super::protocol::digest(&bytes) != hash {
        return Err(WorkbenchError::invalid(
            "A synced source folder failed its checksum. The existing document was kept.",
        ));
    }
    let manifest: Manifest = serde_json::from_slice(&bytes)
        .map_err(|_| WorkbenchError::invalid("A synced source folder list is malformed."))?;
    // Compared as macOS and Windows compare names, parent folders included,
    // so a copy there can't land two files on one name.
    let mut names = FoldedPaths::default();
    let mut total = 0u64;
    for file in &manifest.files {
        total = total.saturating_add(file.size);
        let unsafe_or_repeated =
            || WorkbenchError::invalid("A synced source folder lists an unsafe or repeated file.");
        if plain_segments(&file.path).is_none() || !hash_id(&file.sha256) {
            return Err(unsafe_or_repeated());
        }
        match names.insert(&file.path, true) {
            Ok(()) => {}
            Err((earlier, name)) if earlier == name => return Err(unsafe_or_repeated()),
            Err((earlier, name)) => {
                return Err(WorkbenchError::invalid(format!(
                    "A synced source folder has names that differ only by letter case, “{earlier}” and “{name}”, which macOS and Windows treat as the same name. The existing document was kept."
                )))
            }
        }
    }
    if manifest.files.len() > MAX_TREE_FILES || total > MAX_BLOB_BYTES {
        return Err(WorkbenchError::invalid(
            "A synced source folder is too large.",
        ));
    }
    let staged = destination.join(format!(
        ".source-tree-{hash}.pending-{}",
        crate::workbench::store::operation_suffix()?
    ));
    let result = (|| {
        for file in &manifest.files {
            let mut target = staged.clone();
            for part in plain_segments(&file.path).unwrap_or_default() {
                target.push(part);
            }
            if let Some(parent) = target.parent() {
                fs::create_dir_all(parent).map_err(err)?;
            }
            copy_verified(
                &root.join("blobs").join(&file.sha256),
                &target,
                &file.sha256,
                file.size,
                true,
            )
            .map_err(|_| {
                WorkbenchError::invalid("Waiting for a source folder's files from Dropbox.")
            })?;
        }
        fs::create_dir_all(&staged).map_err(err)?;
        match fs::rename(&staged, &local) {
            Ok(()) => Ok(true),
            Err(_) if local.is_dir() => Ok(false),
            Err(error) => Err(err(error)),
        }
    })();
    if staged.exists() {
        let _ = fs::remove_dir_all(&staged);
    }
    // Only files this import verified are remembered, not a folder another
    // import put in place first.
    if result? {
        for file in &manifest.files {
            let mut target = local.clone();
            for part in plain_segments(&file.path).unwrap_or_default() {
                target.push(part);
            }
            let metadata = fs::symlink_metadata(&target).map_err(err)?;
            remember(connection, &target, &metadata, &file.sha256)?;
        }
    }
    Ok(local.to_string_lossy().into_owned())
}

fn transform(
    value: &mut Value,
    callback: &mut impl FnMut(&str) -> WorkbenchResult<Option<String>>,
) -> WorkbenchResult<()> {
    match value {
        Value::String(text) => {
            if let Some(next) = callback(text)? {
                *text = next;
            }
        }
        Value::Array(array) => {
            for v in array {
                transform(v, callback)?;
            }
        }
        Value::Object(map) => {
            for v in map.values_mut() {
                transform(v, callback)?;
            }
        }
        _ => {}
    }
    Ok(())
}

#[cfg(test)]
#[path = "export_tests.rs"]
mod tests;
