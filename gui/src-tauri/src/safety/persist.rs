//! Replace a file without deleting the previous version on failure, and move
//! a folder into place. On Windows both retry briefly while an antivirus
//! scanner, the search indexer or a reader holds a file just written.
use std::path::Path;
use tempfile::{NamedTempFile, PersistError};

/// Windows errors for a file another process holds open: access denied,
/// sharing violation and lock violation.
#[cfg(windows)]
fn held_open(error: &std::io::Error) -> bool {
    matches!(error.raw_os_error(), Some(5 | 32 | 33))
}

/// `fs::rename`, for a folder or a file. On Windows a rename that fails because
/// a file inside is briefly held open is retried for up to two seconds; the
/// source is never touched in between, so a final failure leaves it in place.
pub fn rename_retrying(from: &Path, to: &Path) -> std::io::Result<()> {
    #[cfg(windows)]
    {
        rename_until(from, to, std::time::Duration::from_secs(2))
    }
    #[cfg(not(windows))]
    std::fs::rename(from, to)
}

#[cfg(windows)]
fn rename_until(from: &Path, to: &Path, patience: std::time::Duration) -> std::io::Result<()> {
    let started = std::time::Instant::now();
    loop {
        match std::fs::rename(from, to) {
            Ok(()) => return Ok(()),
            Err(error) if held_open(&error) && started.elapsed() < patience => {
                std::thread::sleep(
                    std::time::Duration::from_millis(20)
                        .min(patience.saturating_sub(started.elapsed())),
                );
            }
            Err(error) => return Err(error),
        }
    }
}

pub fn persist_file(
    file: NamedTempFile,
    path: impl AsRef<Path>,
) -> Result<std::fs::File, PersistError> {
    #[cfg(windows)]
    {
        persist_until(file, path.as_ref(), std::time::Duration::from_secs(2))
    }
    #[cfg(not(windows))]
    file.persist(path)
}

#[cfg(windows)]
fn persist_until(
    mut file: NamedTempFile,
    path: &Path,
    patience: std::time::Duration,
) -> Result<std::fs::File, PersistError> {
    let started = std::time::Instant::now();
    loop {
        match file.persist(path) {
            Ok(file) => return Ok(file),
            Err(error) => {
                // A reader or scanner can temporarily prevent replacement.
                // Keep both the old file and the candidate throughout retries.
                if !held_open(&error.error) || started.elapsed() >= patience {
                    return Err(error);
                }
                file = error.file;
                std::thread::sleep(
                    std::time::Duration::from_millis(20)
                        .min(patience.saturating_sub(started.elapsed())),
                );
            }
        }
    }
}

pub(crate) fn private_directory(path: &Path) -> Result<(), String> {
    std::fs::create_dir_all(path).map_err(|e| e.to_string())?;
    if std::fs::symlink_metadata(path)
        .map_err(|e| e.to_string())?
        .file_type()
        .is_symlink()
    {
        return Err("Native runtime directory must not be a symlink".into());
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o700))
            .map_err(|e| e.to_string())?;
    }
    Ok(())
}

pub(crate) fn private_write(path: &Path, bytes: &[u8]) -> Result<(), String> {
    use std::io::Write;
    let parent = path.parent().ok_or("Missing runtime file parent")?;
    let mut file = tempfile::NamedTempFile::new_in(parent).map_err(|e| e.to_string())?;
    file.write_all(bytes).map_err(|e| e.to_string())?;
    super::sync_file(file.as_file()).map_err(|e| e.to_string())?;
    persist_file(file, path).map_err(|e| e.to_string())?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[cfg(windows)]
    fn reader_without_delete_sharing(path: &Path) -> std::fs::File {
        use std::os::windows::fs::OpenOptionsExt as _;
        use windows_sys::Win32::Storage::FileSystem::{FILE_SHARE_READ, FILE_SHARE_WRITE};
        std::fs::OpenOptions::new()
            .read(true)
            .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE)
            .open(path)
            .unwrap()
    }

    #[test]
    fn a_folder_moves_into_place_with_its_contents() {
        let dir = tempfile::tempdir().unwrap();
        let staged = dir.path().join("staged");
        std::fs::create_dir(&staged).unwrap();
        std::fs::write(staged.join("data.csv"), "a,b").unwrap();
        let installed = dir.path().join("installed");
        rename_retrying(&staged, &installed).unwrap();
        assert!(!staged.exists());
        assert_eq!(
            std::fs::read_to_string(installed.join("data.csv")).unwrap(),
            "a,b"
        );
        // A missing source fails at once and changes nothing.
        assert!(rename_retrying(&staged, &dir.path().join("other")).is_err());
        assert!(!dir.path().join("other").exists());
    }

    #[cfg(windows)]
    #[test]
    fn a_folder_rename_waits_for_a_briefly_held_file() {
        let dir = tempfile::tempdir().unwrap();
        let staged = dir.path().join("staged");
        std::fs::create_dir(&staged).unwrap();
        std::fs::write(staged.join("data.csv"), "a,b").unwrap();
        let reader = reader_without_delete_sharing(&staged.join("data.csv"));
        let installed = dir.path().join("installed");
        // First prove that this host refuses the rename while it is held.
        let error = std::fs::rename(&staged, &installed).unwrap_err();
        assert!(held_open(&error), "{error:?}");
        let (release, released) = std::sync::mpsc::channel();
        let holder = std::thread::spawn(move || {
            released.recv().unwrap();
            std::thread::sleep(std::time::Duration::from_millis(40));
            drop(reader);
        });
        release.send(()).unwrap();
        rename_retrying(&staged, &installed).unwrap();
        holder.join().unwrap();
        assert!(installed.join("data.csv").exists());
    }

    #[test]
    fn replacement_publishes_the_complete_candidate() {
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("settings.json");
        std::fs::write(&target, "old").unwrap();
        let mut file = NamedTempFile::new_in(dir.path()).unwrap();
        file.write_all(b"new complete content").unwrap();
        persist_file(file, &target).unwrap();
        assert_eq!(
            std::fs::read_to_string(target).unwrap(),
            "new complete content"
        );
    }

    #[cfg(windows)]
    #[test]
    fn a_temporary_reader_does_not_lose_the_save() {
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("manifest.json");
        std::fs::write(&target, "old").unwrap();
        let reader = reader_without_delete_sharing(&target);
        let mut file = NamedTempFile::new_in(dir.path()).unwrap();
        file.write_all(b"new").unwrap();
        // First prove that the primitive encounters this host's reader lock.
        let error = file.persist(&target).unwrap_err();
        assert!(matches!(error.error.raw_os_error(), Some(5 | 32 | 33)));
        let (release, released) = std::sync::mpsc::channel();
        let holder = std::thread::spawn(move || {
            released.recv().unwrap();
            std::thread::sleep(std::time::Duration::from_millis(40));
            drop(reader);
        });
        release.send(()).unwrap();
        persist_file(error.file, &target).unwrap();
        holder.join().unwrap();
        assert_eq!(std::fs::read_to_string(target).unwrap(), "new");
    }

    #[cfg(windows)]
    #[test]
    fn a_persistent_reader_preserves_old_bytes_and_the_candidate() {
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("manifest.json");
        std::fs::write(&target, "old").unwrap();
        let reader = reader_without_delete_sharing(&target);
        let mut file = NamedTempFile::new_in(dir.path()).unwrap();
        file.write_all(b"new").unwrap();
        let failed =
            persist_until(file, &target, std::time::Duration::from_millis(40)).unwrap_err();
        assert_eq!(std::fs::read_to_string(&target).unwrap(), "old");
        assert_eq!(std::fs::read_to_string(failed.file.path()).unwrap(), "new");
        drop(reader);
        persist_file(failed.file, &target).unwrap();
    }

    #[cfg(windows)]
    #[test]
    fn an_ordinary_reader_never_loses_the_original_or_candidate() {
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("manifest.json");
        std::fs::write(&target, "old").unwrap();
        let reader = std::fs::File::open(&target).unwrap();
        let mut file = NamedTempFile::new_in(dir.path()).unwrap();
        file.write_all(b"new").unwrap();
        // Delete sharing permits rename/delete access, but replacing an open
        // destination also depends on the filesystem's rename semantics.
        // Either immediate success or a recoverable refusal must keep data.
        match file.persist(&target) {
            Ok(_) => drop(reader),
            Err(error) => {
                assert!(matches!(error.error.raw_os_error(), Some(5 | 32 | 33)));
                assert_eq!(std::fs::read_to_string(&target).unwrap(), "old");
                assert_eq!(std::fs::read_to_string(error.file.path()).unwrap(), "new");
                drop(reader);
                persist_file(error.file, &target).unwrap();
            }
        }
        assert_eq!(std::fs::read_to_string(target).unwrap(), "new");
    }
}
