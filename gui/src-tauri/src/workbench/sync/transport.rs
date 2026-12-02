//! Dropbox transports only completed, immutable files. Never a database/WAL.
use super::protocol::{digest, hash_id, Version, MAX_RECORD_BYTES, MAX_VERSIONS};
use super::{err, Store, WorkbenchError, WorkbenchResult};
use serde_json::Value;
use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

const BLOB_PREFIX: &str = "workspace://sync-blobs/";
const MAX_BLOB_BYTES: u64 = 128 * 1024 * 1024;

pub fn prepare(store: &Store, selected: &Path) -> WorkbenchResult<PathBuf> {
    if !selected.is_absolute() || !selected.is_dir() {
        return Err(WorkbenchError::invalid(
            "Choose an existing, locally available Dropbox folder.",
        ));
    }
    let selected = selected.canonicalize().map_err(err)?;
    let root = if selected.file_name().and_then(|n| n.to_str()) == Some("Pipeline Sync") {
        selected
    } else {
        selected.join("Pipeline Sync")
    };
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
    if resolved != root {
        return Err(WorkbenchError::invalid(
            "The Pipeline Sync folder must not be a link to another folder.",
        ));
    }
    for name in ["revisions", "blobs"] {
        safe_directory(&root.join(name))?;
    }
    Ok(root)
}
fn safe_directory(path: &Path) -> WorkbenchResult<()> {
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
pub fn available(root: &Path) -> WorkbenchResult<()> {
    if !root.is_dir() {
        return Err(WorkbenchError::invalid("The Dropbox sync folder is unavailable. Reconnect it and make it available offline, then retry."));
    }
    if fs::symlink_metadata(root)
        .map_err(err)?
        .file_type()
        .is_symlink()
        || root.canonicalize().map_err(err)? != root
    {
        return Err(WorkbenchError::invalid("The configured sync folder was replaced by a link or moved. Reconnect its original location."));
    }
    for name in ["revisions", "blobs"] {
        let metadata = fs::symlink_metadata(root.join(name)).map_err(err)?;
        if !metadata.is_dir() || metadata.file_type().is_symlink() {
            return Err(WorkbenchError::invalid(
                "The Dropbox sync folder is incomplete or contains links. Nothing was imported.",
            ));
        }
    }
    Ok(())
}
fn read_bounded(path: &Path, limit: u64) -> WorkbenchResult<Vec<u8>> {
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

#[cfg(test)]
#[path = "transport_tests.rs"]
mod tests;
pub fn read_versions(
    root: &Path,
    known: &std::collections::BTreeSet<String>,
) -> WorkbenchResult<Vec<Version>> {
    available(root)?;
    let mut versions = Vec::new();
    let mut count = 0;
    let mut total_bytes = 0usize;
    for entry in fs::read_dir(root.join("revisions")).map_err(err)? {
        let path = entry.map_err(err)?.path();
        if path.extension().and_then(|s| s.to_str()) != Some("json") {
            continue;
        }
        count += 1;
        if count > MAX_VERSIONS {
            return Err(WorkbenchError::invalid("This sync folder exceeds the supported revision count. Pause sync and contact support before pruning history."));
        }
        let name = path.file_stem().and_then(|s| s.to_str()).unwrap_or("");
        if hash_id(name) && known.contains(name) {
            continue;
        }
        let bytes = read_bounded(&path, MAX_RECORD_BYTES as u64)?;
        total_bytes += bytes.len();
        if total_bytes > 256 * 1024 * 1024 {
            return Err(WorkbenchError::invalid(
                "Incoming sync history exceeds the 256 MiB processing limit.",
            ));
        }
        let version: Version = serde_json::from_slice(&bytes).map_err(|_| WorkbenchError::invalid("A Dropbox revision is incomplete or malformed. Wait for Dropbox to finish downloading, then retry."))?;
        version.validate()?;
        if !name.starts_with(&version.id) {
            return Err(WorkbenchError::invalid(
                "A Dropbox revision's filename does not match its verified contents.",
            ));
        }
        versions.push(version);
    }
    Ok(versions)
}

/// Portable references are content addressed. Only app-owned blobs are read.
pub fn export_blobs(store: &Store, root: &Path, value: &mut Value) -> WorkbenchResult<()> {
    transform(value, &mut |text| {
        let path = Path::new(text);
        let blob_root = store.root_path().join("blobs");
        if !path.is_absolute() || !path.starts_with(&blob_root) {
            return Ok(None);
        }
        let canonical_root = blob_root.canonicalize().map_err(err)?;
        let canonical = path.canonicalize().map_err(err)?;
        if !canonical.starts_with(&canonical_root) {
            return Err(WorkbenchError::invalid(
                "A document blob points outside Pipeline's private storage.",
            ));
        }
        let bytes = read_bounded(path, MAX_BLOB_BYTES)?;
        let hash = digest(&bytes);
        publish(&root.join("blobs").join(&hash), &bytes)?;
        Ok(Some(format!("{BLOB_PREFIX}{hash}")))
    })
}
pub fn import_blobs(store: &Store, root: &Path, value: &mut Value) -> WorkbenchResult<()> {
    transform(value, &mut |text| {
        let Some(hash) = text.strip_prefix(BLOB_PREFIX) else {
            return Ok(None);
        };
        if !hash_id(hash) {
            return Err(WorkbenchError::invalid("Invalid sync document reference."));
        }
        let destination = store.root_path().join("blobs").join("synced");
        safe_directory(&destination)?;
        let local = destination.join(hash);
        if local.exists() && digest(&read_bounded(&local, MAX_BLOB_BYTES)?) == hash {
            return Ok(Some(local.to_string_lossy().into_owned()));
        }
        let bytes = read_bounded(&root.join("blobs").join(hash), MAX_BLOB_BYTES)?;
        if digest(&bytes) != hash {
            return Err(WorkbenchError::invalid(
                "A synced document failed its checksum. The existing document was kept.",
            ));
        }
        publish(&local, &bytes)?;
        Ok(Some(local.to_string_lossy().into_owned()))
    })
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
