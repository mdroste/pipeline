//! Dropbox transports only completed, immutable files. Never a database/WAL.
use super::protocol::{hash_id, Version, MAX_RECORD_BYTES};
use super::{err, Store, WorkbenchError, WorkbenchResult};
use std::collections::{BTreeSet, HashSet};
use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

const ROOT_NAME: &str = "Pipeline Sync";
/// Incoming revisions read in one pass. Later files wait for the next cycle,
/// so joining a large library takes several passes instead of failing.
const MAX_PASS_BYTES: usize = 256 * 1024 * 1024;
const MOVED: &str = "The Dropbox sync folder is unavailable. Make it available offline. If you moved or renamed your Dropbox folder, choose Reconnect folder under Manage sync in Settings → Data and storage.";

fn is_root_name(path: &Path) -> bool {
    path.file_name()
        .and_then(|name| name.to_str())
        .is_some_and(|name| name.eq_ignore_ascii_case(ROOT_NAME))
}

/// The library folder inside `selected`, spelled as it is on disk. A folder
/// another computer renamed only by case ("Pipeline sync") is the same library.
fn library_folder(selected: PathBuf) -> PathBuf {
    if is_root_name(&selected) {
        return selected;
    }
    let children = fs::read_dir(&selected)
        .map(|entries| {
            entries
                .flatten()
                .map(|entry| entry.path())
                .filter(|path| path.is_dir() && is_root_name(path))
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    children
        .iter()
        .find(|path| path.file_name().and_then(|n| n.to_str()) == Some(ROOT_NAME))
        .or_else(|| children.first())
        .cloned()
        .unwrap_or_else(|| selected.join(ROOT_NAME))
}

pub fn prepare(store: &Store, selected: &Path) -> WorkbenchResult<PathBuf> {
    if !selected.is_absolute() || !selected.is_dir() {
        return Err(WorkbenchError::invalid(
            "Choose an existing, locally available Dropbox folder.",
        ));
    }
    let root = library_folder(selected.canonicalize().map_err(err)?);
    let private = store.root_path().canonicalize().map_err(err)?;
    if root.starts_with(&private) || private.starts_with(&root) {
        return Err(WorkbenchError::invalid(
            "The sync folder must be separate from Pipeline's live research database.",
        ));
    }
    let connection = store.connection()?;
    let mut statement = connection
        .prepare("SELECT root FROM workspaces WHERE root IS NOT NULL")
        .map_err(err)?;
    for folder in statement
        .query_map([], |r| r.get::<_, String>(0))
        .map_err(err)?
    {
        if let Ok(folder) = Path::new(&folder.map_err(err)?).canonicalize() {
            if root.starts_with(&folder) || folder.starts_with(&root) {
                return Err(WorkbenchError::invalid(
                    "Choose a sync folder separate from attached project source folders.",
                ));
            }
        }
    }
    fs::create_dir_all(&root).map_err(err)?;
    let resolved = root.canonicalize().map_err(err)?;
    if !same_location(&resolved, &root) {
        return Err(WorkbenchError::invalid(
            "The Pipeline Sync folder must not be a link to another folder.",
        ));
    }
    for name in ["revisions", "blobs"] {
        safe_directory(&resolved.join(name))?;
    }
    Ok(resolved)
}
pub(super) fn safe_directory(path: &Path) -> WorkbenchResult<()> {
    if path.exists()
        && fs::symlink_metadata(path)
            .map_err(err)?
            .file_type()
            .is_symlink()
    {
        return Err(WorkbenchError::invalid(
            "A sync folder contains a symbolic link.",
        ));
    }
    fs::create_dir_all(path).map_err(err)
}

/// Whether two spellings name the same folder. Windows and macOS file names
/// ignore case, so a folder renamed only by case is still the library.
fn same_location(left: &Path, right: &Path) -> bool {
    left == right
        || (cfg!(any(windows, target_os = "macos"))
            && left
                .to_string_lossy()
                .eq_ignore_ascii_case(&right.to_string_lossy()))
}

/// Checks the library folder and returns its current spelling.
pub fn available(root: &Path) -> WorkbenchResult<PathBuf> {
    if !root.is_dir() {
        return Err(WorkbenchError::invalid(MOVED));
    }
    let canonical = root.canonicalize().map_err(err)?;
    if fs::symlink_metadata(root)
        .map_err(err)?
        .file_type()
        .is_symlink()
        || !same_location(&canonical, root)
    {
        return Err(WorkbenchError::invalid("The configured sync folder was replaced by a link or moved. Choose Reconnect folder under Manage sync in Settings → Data and storage."));
    }
    for name in ["revisions", "blobs"] {
        let metadata = fs::symlink_metadata(canonical.join(name)).map_err(err)?;
        if !metadata.is_dir() || metadata.file_type().is_symlink() {
            return Err(WorkbenchError::invalid(
                "The Dropbox sync folder is incomplete or contains links. Nothing was imported.",
            ));
        }
    }
    Ok(canonical)
}

/// Whether `candidate` holds this library: at least half of the revisions this
/// computer has already published or received are there. Revision names are
/// content hashes, so another library shares none of them.
pub fn same_library(candidate: &Path, published: &[String]) -> bool {
    let Ok(entries) = fs::read_dir(candidate.join("revisions")) else {
        return false;
    };
    let present = entries
        .flatten()
        .filter_map(|entry| entry.file_name().into_string().ok())
        .filter_map(|name| name.strip_suffix(".json").map(str::to_string))
        .collect::<HashSet<_>>();
    let found = published.iter().filter(|id| present.contains(*id)).count();
    found > 0 && found * 2 >= published.len()
}

/// Whether there is already material in the folder on first connection.
pub(super) fn holds_material(root: &Path) -> WorkbenchResult<bool> {
    for area in ["revisions", "blobs"] {
        for entry in fs::read_dir(root.join(area)).map_err(err)? {
            let entry = entry.map_err(err)?;
            if !entry.file_name().to_string_lossy().starts_with('.') {
                return Ok(true);
            }
        }
    }
    Ok(false)
}

pub(super) fn read_bounded(path: &Path, limit: u64) -> WorkbenchResult<Vec<u8>> {
    let metadata = fs::symlink_metadata(path).map_err(err)?;
    if !metadata.is_file() || metadata.file_type().is_symlink() || metadata.len() > limit {
        return Err(WorkbenchError::invalid(
            "A sync file is a link, special file, or exceeds the size limit.",
        ));
    }
    let mut bytes = Vec::new();
    fs::File::open(path)
        .map_err(err)?
        .take(limit + 1)
        .read_to_end(&mut bytes)
        .map_err(err)?;
    if bytes.len() as u64 > limit {
        return Err(WorkbenchError::invalid(
            "A sync file grew beyond its size limit.",
        ));
    }
    Ok(bytes)
}
fn already_published(path: &Path, bytes: &[u8]) -> WorkbenchResult<bool> {
    match fs::symlink_metadata(path) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(false),
        Err(error) => return Err(err(error)),
        Ok(_) => {}
    }
    if read_bounded(path, bytes.len() as u64)? != bytes {
        return Err(WorkbenchError::invalid("An immutable sync file was changed. Both local and incoming versions were retained; repair the Dropbox folder before retrying."));
    }
    Ok(true)
}
/// Not `safety::write_atomic`, because it looks for another computer's copy between
/// the flush and the rename.
pub fn publish(path: &Path, bytes: &[u8]) -> WorkbenchResult<()> {
    if already_published(path, bytes)? {
        return Ok(());
    }
    let mut temp = tempfile::NamedTempFile::new_in(path.parent().unwrap()).map_err(err)?;
    temp.write_all(bytes).map_err(err)?;
    temp.as_file().sync_all().map_err(err)?;
    // A peer may have published while we staged the file. Check again so known
    // conflicting contents are never replaced. Valid concurrent writers to a
    // content-addressed path publish identical bytes, making portable replacement
    // safe without requiring exclusive rename support (unavailable on some exFAT).
    if already_published(path, bytes)? {
        return Ok(());
    }
    crate::safety::persist_file(temp, path).map_err(err)?;
    Ok(())
}
/// Writes a file only this computer writes, replacing its earlier contents.
pub(super) fn replace(path: &Path, bytes: &[u8]) -> WorkbenchResult<()> {
    let mut temp = tempfile::NamedTempFile::new_in(path.parent().unwrap()).map_err(err)?;
    temp.write_all(bytes).map_err(err)?;
    temp.as_file().sync_all().map_err(err)?;
    crate::safety::persist_file(temp, path).map_err(err)?;
    Ok(())
}

#[cfg(test)]
#[path = "transport_tests.rs"]
mod tests;

/// What one pass read from the revisions folder.
#[derive(Default)]
pub struct Delivery {
    pub versions: Vec<Version>,
    /// Files that could not be read or verified. They are left in place and
    /// tried again next pass; nothing they contain is applied.
    pub rejected: Vec<String>,
    /// Unread revisions left for the next pass by the per-pass byte limit.
    pub deferred: usize,
}

#[cfg(test)]
thread_local! {
    pub(super) static INVENTORIES: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

pub fn read_versions(
    root: &Path,
    known: &BTreeSet<String>,
    missing: &mut HashSet<String>,
) -> WorkbenchResult<Delivery> {
    #[cfg(test)]
    INVENTORIES.set(INVENTORIES.get() + 1);
    let mut delivery = Delivery::default();
    let mut total_bytes = 0usize;
    for entry in fs::read_dir(root.join("revisions")).map_err(err)? {
        let path = entry.map_err(err)?.path();
        if path.extension().and_then(|s| s.to_str()) != Some("json") {
            continue;
        }
        let name = path.file_stem().and_then(|s| s.to_str()).unwrap_or("");
        // Dropbox keeps every revision, so this folder only grows and has no
        // count limit: a known revision costs its name, and is not read.
        if hash_id(name) {
            missing.remove(name);
            if known.contains(name) {
                continue;
            }
        }
        let size = fs::symlink_metadata(&path).map(|m| m.len()).unwrap_or(0) as usize;
        if total_bytes > 0 && total_bytes.saturating_add(size) > MAX_PASS_BYTES {
            delivery.deferred += 1;
            continue;
        }
        let file = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        match read_measured(&path, name) {
            Ok((_, actual)) if actual > MAX_PASS_BYTES - total_bytes => {
                delivery.deferred += 1;
            }
            Ok((version, actual)) => {
                total_bytes += actual;
                delivery.versions.push(version);
            }
            Err(error) => delivery.rejected.push(format!(
                "Dropbox file {file} was skipped: {}",
                error.message
            )),
        }
    }
    Ok(delivery)
}
pub(super) fn read_version(path: &Path, name: &str) -> WorkbenchResult<Version> {
    read_measured(path, name).map(|(version, _)| version)
}

fn read_measured(path: &Path, name: &str) -> WorkbenchResult<(Version, usize)> {
    let bytes = read_bounded(path, MAX_RECORD_BYTES as u64)?;
    let version: Version = serde_json::from_slice(&bytes).map_err(|_| {
        WorkbenchError::invalid(
            "it is incomplete or malformed. Wait for Dropbox to finish downloading.",
        )
    })?;
    version.validate()?;
    if !name.starts_with(&version.id) {
        return Err(WorkbenchError::invalid(
            "its filename does not match its verified contents.",
        ));
    }
    Ok((version, bytes.len()))
}
