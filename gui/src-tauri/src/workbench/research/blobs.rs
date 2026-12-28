//! Copies a file into Workspace's private storage under the name of its hash.
//! A link or a special file is refused, here and in `hash_file`, which is why
//! project packages have a different one.
use super::{new_id, WorkbenchError, WorkbenchResult, MAX_IMPORT_BYTES};
use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

fn ensure_safe_regular_file(path: &Path) -> WorkbenchResult<u64> {
    if !path.is_absolute() {
        return Err(WorkbenchError::invalid("Paper path must be absolute"));
    }
    let metadata = fs::symlink_metadata(path)
        .map_err(|error| WorkbenchError::storage("Failed to inspect paper input", error))?;
    if !metadata.file_type().is_file() || metadata.len() > MAX_IMPORT_BYTES {
        return Err(WorkbenchError::invalid(
            "Paper input must be a regular file no larger than 200 MiB",
        ));
    }
    Ok(metadata.len())
}

pub(super) fn hash_file(path: &Path) -> WorkbenchResult<(String, u64)> {
    let size = ensure_safe_regular_file(path)?;
    // Opened without following a link or blocking on a FIFO swapped in since
    // the check above.
    let file = crate::safety::open_regular_file(path)
        .map_err(|error| WorkbenchError::storage("Failed to open paper input", error))?;
    let (hash, read) = crate::sha256::reader(file.take(MAX_IMPORT_BYTES + 1))
        .map_err(|error| WorkbenchError::storage("Failed to hash paper input", error))?;
    if read > MAX_IMPORT_BYTES {
        return Err(WorkbenchError::invalid(
            "Paper input changed beyond the 200 MiB limit while reading",
        ));
    }
    Ok((hash, size))
}

pub(super) fn copy_immutable(
    source: &Path,
    destination: &Path,
    expected_hash: &str,
) -> WorkbenchResult<()> {
    copy_immutable_within(source, destination, expected_hash, MAX_IMPORT_BYTES)
}

/// A staged copy or folder that is removed unless it was published. Staged
/// copies keep their `.pending` suffix, which storage cleanup reports as staging.
pub(super) struct Staged(pub(super) Option<PathBuf>);

impl Staged {
    pub(super) fn new(path: PathBuf) -> Self {
        Self(Some(path))
    }

    pub(super) fn published(mut self) {
        self.0 = None;
    }
}

impl Drop for Staged {
    fn drop(&mut self) {
        let Some(path) = self.0.take() else {
            return;
        };
        match fs::symlink_metadata(&path) {
            Ok(metadata) if metadata.is_dir() => {
                let _ = fs::remove_dir_all(&path);
            }
            Ok(_) => {
                let _ = fs::remove_file(&path);
            }
            Err(_) => {}
        }
    }
}

#[cfg(test)]
thread_local! {
    /// Makes the next staged copy fail after it has written its bytes.
    pub(super) static FAIL_NEXT_COPY: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Paper and source imports cap at their import limit. Host execution brings its
/// own limits, because a run's inputs and outputs are not imports.
pub(super) fn copy_immutable_within(
    source: &Path,
    destination: &Path,
    expected_hash: &str,
    limit: u64,
) -> WorkbenchResult<()> {
    publish_copy(source, destination, expected_hash, limit).map(|_| ())
}

/// An approved input must match even when an earlier capture left a file
/// under the expected name. Newly published bytes were checked during copy.
pub(super) fn copy_approved_input(
    source: &Path,
    destination: &Path,
    expected_hash: &str,
    size: u64,
) -> WorkbenchResult<()> {
    if let Publication::Existing = publish_copy(source, destination, expected_hash, size)? {
        let file = crate::safety::open_regular_file(destination)
            .map_err(|e| WorkbenchError::storage("Failed to open saved input", e))?;
        let (hash, bytes) = crate::sha256::reader(file.take(size.saturating_add(1)))
            .map_err(|e| WorkbenchError::storage("Failed to check saved input", e))?;
        if bytes != size || hash != expected_hash {
            return Err(WorkbenchError::invalid(
                "The saved input does not match the approved file",
            ));
        }
    }
    Ok(())
}

enum Publication {
    Existing,
    Created,
}

fn publish_copy(
    source: &Path,
    destination: &Path,
    expected_hash: &str,
    limit: u64,
) -> WorkbenchResult<Publication> {
    if destination.exists() {
        return Ok(Publication::Existing);
    }
    let pending = destination.with_extension(format!("{}.pending", new_id("capture")?));
    // The caller checked the source; it is reopened without following a link
    // or blocking on a FIFO swapped in since, and its hash is checked below.
    let mut input = crate::safety::open_regular_file(source)
        .map_err(|error| WorkbenchError::storage("Failed to open snapshot source", error))?;
    // Declared before the file, so the handle is closed before any removal.
    let staged = Staged(Some(pending.clone()));
    let mut output = fs::File::create(&pending)
        .map_err(|error| WorkbenchError::storage("Failed to create snapshot", error))?;
    let mut hasher = crate::sha256::Hasher::new();
    let mut total = 0u64;
    let mut buffer = [0u8; 64 * 1024];
    loop {
        let count = input
            .read(&mut buffer)
            .map_err(|error| WorkbenchError::storage("Failed to read snapshot", error))?;
        if count == 0 {
            break;
        }
        total += count as u64;
        if total > limit {
            return Err(WorkbenchError::invalid(format!(
                "The file grew beyond the {} MiB limit while it was being saved",
                limit / (1024 * 1024)
            )));
        }
        hasher.update(&buffer[..count]);
        output
            .write_all(&buffer[..count])
            .map_err(|error| WorkbenchError::storage("Failed to write snapshot", error))?;
    }
    crate::safety::sync_file(&output)
        .map_err(|error| WorkbenchError::storage("Failed to sync snapshot", error))?;
    #[cfg(test)]
    if FAIL_NEXT_COPY.with(|fail| fail.replace(false)) {
        return Err(WorkbenchError::invalid(
            "The file changed while it was being saved; try again",
        ));
    }
    let actual: String = hasher.hex();
    if actual != expected_hash {
        return Err(WorkbenchError::invalid(
            "The file changed while it was being saved; try again",
        ));
    }
    // Windows renames only a closed file.
    drop(output);
    match fs::rename(&pending, destination) {
        Ok(()) => {
            staged.published();
            Ok(Publication::Created)
        }
        // Another capture published first.
        Err(_) if destination.exists() => Ok(Publication::Existing),
        Err(error) => Err(WorkbenchError::storage("Failed to publish snapshot", error)),
    }
}
