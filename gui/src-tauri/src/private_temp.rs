//! Pipeline's own temporary folder, `cache/tmp` under the local root.
//!
//! What the app stages for itself goes here and not in the system temporary
//! folder: the document a review reads, a step's context and prompts, a
//! conversation turn's instructions, a backup being put together, a report on
//! its way to the printer. The commands a Claude conversation runs may read
//! the system temporary folder, and never the local root
//! (`workbench/claude/shell.rs`), so material staged here stays out of their
//! reach. Review calls may read it: their deny rules name only the credential
//! folders (`pipeline/claude/argv.rs`).
//!
//! Rules:
//! - `dir` and `file` are for content. A folder that a conversation's commands run in or
//!   write to comes from `scratch`, in the system temporary folder.
//! - The system never clears this place, so each process removes what earlier
//!   ones left. A process keeps its folders in one session folder and holds a
//!   lock beside it for as long as it runs. A session folder is removed only
//!   once its lock is free: a review may wait days for an allowance to reset
//!   while another Pipeline process starts.
//! - `kept` holds files handed to another application (a printed report, a
//!   copy opened in another app), which outlive the process that made them.
//!   They go by age.

use std::fs::File;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::{Duration, SystemTime};

/// How long a file handed to another application stays after its last change.
const KEPT_AGE: Duration = Duration::from_secs(3 * 24 * 60 * 60);
/// A process creates its lock file and then locks it. A file this young may
/// be between the two.
const LOCK_GRACE: Duration = Duration::from_secs(10 * 60);
const KEPT: &str = "kept";
const LOCK: &str = "lock";

/// This process's folder and the lock that says it is in use.
struct Session {
    folder: PathBuf,
    /// Held until the process ends, however it ends.
    _lock: File,
}

/// A private folder whose name starts with `prefix`, removed when the handle
/// is dropped.
pub(crate) fn dir(prefix: &str) -> io::Result<tempfile::TempDir> {
    let session = session()?;
    // Someone may have cleared the cache while the app runs.
    create_private(&session.folder)?;
    private_builder(prefix).tempdir_in(&session.folder)
}

/// A private file whose name ends in `suffix`, removed when the handle is dropped.
pub(crate) fn file(suffix: &str) -> io::Result<tempfile::NamedTempFile> {
    let session = session()?;
    create_private(&session.folder)?;
    tempfile::Builder::new()
        .suffix(suffix)
        .tempfile_in(&session.folder)
}

/// Where files handed to another application are kept for a few days.
pub(crate) fn kept() -> io::Result<PathBuf> {
    session()?;
    let kept = root()?.join(KEPT);
    create_private(&kept)?;
    Ok(kept)
}

/// A folder in the system temporary folder that only this user can read, for
/// a command to run in or write to. Nothing of another conversation, project
/// or review belongs in it.
pub(crate) fn scratch(prefix: &str) -> io::Result<tempfile::TempDir> {
    private_builder(prefix).tempdir()
}

fn private_builder(prefix: &str) -> tempfile::Builder<'_, 'static> {
    let mut builder = tempfile::Builder::new();
    builder.prefix(prefix);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        builder.permissions(std::fs::Permissions::from_mode(0o700));
    }
    builder
}

fn root() -> io::Result<PathBuf> {
    let root = crate::storage::local_root()
        .map_err(io::Error::other)?
        .join("cache")
        .join("tmp");
    create_private(&root)?;
    Ok(root)
}

fn session() -> io::Result<&'static Session> {
    static SESSION: OnceLock<Session> = OnceLock::new();
    static OPENING: std::sync::Mutex<()> = std::sync::Mutex::new(());
    if let Some(session) = SESSION.get() {
        return Ok(session);
    }
    // A failure is not remembered: a full disk may have room a minute later.
    let _opening = OPENING
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if let Some(session) = SESSION.get() {
        return Ok(session);
    }
    let root = root()?;
    let session = open_session(&root)?;
    // Leftovers can be large; removing them must not delay a review.
    let _ = std::thread::Builder::new()
        .name("private-temp-sweep".into())
        .spawn(move || sweep(&root, SystemTime::now()));
    Ok(SESSION.get_or_init(|| session))
}

fn open_session(root: &Path) -> io::Result<Session> {
    let (lock, path) = tempfile::Builder::new()
        .prefix("session-")
        .suffix(&format!(".{LOCK}"))
        .tempfile_in(root)?
        .keep()
        .map_err(|error| error.error)?;
    // Some network folders have no locks. The sweep cannot take one there
    // either, and leaves what it cannot lock.
    let _ = lock.try_lock();
    let folder = path.with_extension("");
    create_private(&folder)?;
    Ok(Session {
        folder,
        _lock: lock,
    })
}

/// Create the folder for this user alone. Other accounts on a shared computer
/// must not read a staged document.
fn create_private(folder: &Path) -> io::Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::{DirBuilderExt as _, PermissionsExt as _};
        std::fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(folder)?;
        let metadata = std::fs::symlink_metadata(folder)?;
        if !metadata.is_dir() {
            return Err(io::Error::other(
                "Pipeline's temporary folder is a link, not a folder",
            ));
        }
        if metadata.permissions().mode() & 0o077 != 0 {
            std::fs::set_permissions(folder, std::fs::Permissions::from_mode(0o700))?;
        }
        Ok(())
    }
    #[cfg(not(unix))]
    {
        std::fs::create_dir_all(folder)
    }
}

fn changed(path: &Path) -> Option<SystemTime> {
    std::fs::symlink_metadata(path)
        .and_then(|metadata| metadata.modified())
        .ok()
}

/// An unreadable date, or one in the future, counts as recent.
fn is_older(changed: Option<SystemTime>, age: Duration, now: SystemTime) -> bool {
    changed
        .and_then(|changed| now.duration_since(changed).ok())
        .is_some_and(|passed| passed >= age)
}

/// When a kept file was last changed. A copy sits in a folder of its own, and
/// saving the copy in place does not change the folder's date.
fn kept_changed(path: &Path) -> Option<SystemTime> {
    let own = changed(path);
    if !std::fs::symlink_metadata(path).is_ok_and(|metadata| metadata.is_dir()) {
        return own;
    }
    std::fs::read_dir(path)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|entry| changed(&entry.path()))
        .chain(own)
        .max()
}

/// Remove a file, a link itself, or a folder with everything in it.
fn remove(path: &Path) -> io::Result<()> {
    match std::fs::symlink_metadata(path) {
        Ok(metadata) if metadata.is_dir() => std::fs::remove_dir_all(path),
        Ok(_) => std::fs::remove_file(path),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error),
    }
}

/// Remove the session folders of processes that have ended, and kept files
/// nobody changed for days.
fn sweep(root: &Path, now: SystemTime) {
    let Ok(entries) = std::fs::read_dir(root) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if entry.file_name() == KEPT {
            for file in std::fs::read_dir(&path).into_iter().flatten().flatten() {
                if is_older(kept_changed(&file.path()), KEPT_AGE, now) {
                    let _ = remove(&file.path());
                }
            }
        } else if path.extension().is_some_and(|extension| extension == LOCK) {
            if is_older(changed(&path), LOCK_GRACE, now) {
                sweep_session(&path);
            }
        } else if !path.with_extension(LOCK).exists() && is_older(changed(&path), KEPT_AGE, now) {
            // Nothing says whose this was.
            let _ = remove(&path);
        }
    }
}

fn sweep_session(lock_path: &Path) {
    let Ok(lock) = File::options().read(true).write(true).open(lock_path) else {
        return;
    };
    if lock.try_lock().is_err() {
        return;
    }
    // The lock file goes last, so a folder that could not be removed is tried
    // again next time.
    if remove(&lock_path.with_extension("")).is_ok() {
        drop(lock);
        let _ = std::fs::remove_file(lock_path);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DAY: Duration = Duration::from_secs(24 * 60 * 60);

    #[cfg(unix)]
    fn mode(path: &Path) -> u32 {
        use std::os::unix::fs::PermissionsExt as _;
        std::fs::metadata(path).unwrap().permissions().mode() & 0o777
    }

    #[test]
    fn content_is_staged_under_the_local_root_and_removed_with_its_handle() {
        let root = crate::storage::local_root()
            .unwrap()
            .join("cache")
            .join("tmp");
        let folder = dir("pipeline_run_inputs_").unwrap();
        let path = folder.path().to_path_buf();
        assert!(path.starts_with(&root), "{}", path.display());
        let name = path.file_name().unwrap().to_string_lossy().into_owned();
        assert!(name.starts_with("pipeline_run_inputs_"), "{name}");
        #[cfg(unix)]
        for private in [&root, path.parent().unwrap(), &path] {
            assert_eq!(mode(private), 0o700, "{}", private.display());
        }
        drop(folder);
        assert!(!path.exists());
        assert!(kept().unwrap().starts_with(&root));
    }

    #[test]
    fn a_cleared_cache_is_made_again() {
        let session = session().unwrap().folder.clone();
        let _ = dir("pipeline_first_").unwrap();
        // Other tests stage files here at the same time, so an empty folder
        // is as far as this can go.
        let _ = std::fs::remove_dir(&session);
        assert!(dir("pipeline_second_").unwrap().path().is_dir());
    }

    #[test]
    fn a_command_folder_is_in_the_system_folder_and_closed_to_others() {
        let folder = scratch("pipeline-command-").unwrap();
        assert!(folder.path().starts_with(std::env::temp_dir()));
        #[cfg(unix)]
        assert_eq!(mode(folder.path()), 0o700);
    }

    #[cfg(unix)]
    #[test]
    fn a_folder_left_open_to_others_is_closed_again() {
        use std::os::unix::fs::PermissionsExt as _;
        let parent = tempfile::tempdir().unwrap();
        let folder = parent.path().join("tmp");
        std::fs::create_dir(&folder).unwrap();
        std::fs::set_permissions(&folder, std::fs::Permissions::from_mode(0o755)).unwrap();
        create_private(&folder).unwrap();
        assert_eq!(mode(&folder), 0o700);

        let link = parent.path().join("link");
        std::os::unix::fs::symlink(&folder, &link).unwrap();
        assert!(create_private(&link).is_err());
    }

    #[test]
    fn a_running_process_keeps_its_files_however_old_they_are() {
        let root = tempfile::tempdir().unwrap();
        let running = open_session(root.path()).unwrap();
        let ended = open_session(root.path()).unwrap();
        for session in [&running, &ended] {
            let inputs = session.folder.join("pipeline_run_inputs_1");
            std::fs::create_dir(&inputs).unwrap();
            std::fs::write(inputs.join("paper.pdf"), b"pdf").unwrap();
        }
        let ended_folder = ended.folder.clone();
        drop(ended);

        // A lock file this young may not be locked yet.
        sweep(root.path(), SystemTime::now());
        assert!(ended_folder.exists());

        sweep(root.path(), SystemTime::now() + 30 * DAY);
        assert!(running
            .folder
            .join("pipeline_run_inputs_1/paper.pdf")
            .exists());
        assert!(!ended_folder.exists());
        assert!(!ended_folder.with_extension(LOCK).exists());
    }

    #[test]
    fn kept_files_go_days_after_their_last_change() {
        let root = tempfile::tempdir().unwrap();
        let kept = root.path().join(KEPT);
        let copy = kept.join("pipeline-artifact-1");
        std::fs::create_dir_all(&copy).unwrap();
        std::fs::write(kept.join("pipeline_report_1.html"), b"report").unwrap();
        let edited = copy.join("table.csv");
        std::fs::write(&edited, b"a,b").unwrap();

        // The copy was saved again in place two days after both were made.
        let now = SystemTime::now();
        File::options()
            .write(true)
            .open(&edited)
            .unwrap()
            .set_modified(now + 2 * DAY)
            .unwrap();
        sweep(root.path(), now + 2 * DAY);
        assert!(kept.join("pipeline_report_1.html").exists());
        sweep(root.path(), now + 4 * DAY);
        assert!(!kept.join("pipeline_report_1.html").exists());
        assert!(edited.exists(), "the copy was changed two days ago");
        sweep(root.path(), now + 6 * DAY);
        assert!(!copy.exists());
        assert!(kept.exists());
    }

    #[cfg(unix)]
    #[test]
    fn the_sweep_removes_a_link_and_not_what_it_points_to() {
        let root = tempfile::tempdir().unwrap();
        let outside = tempfile::tempdir().unwrap();
        std::fs::write(outside.path().join("keep.txt"), b"keep").unwrap();
        let link = root.path().join("link");
        std::os::unix::fs::symlink(outside.path(), &link).unwrap();
        let ended = open_session(root.path()).unwrap().folder;
        std::os::unix::fs::symlink(outside.path(), ended.join("inside")).unwrap();

        sweep(root.path(), SystemTime::now() + 4 * DAY);

        assert!(std::fs::symlink_metadata(&link).is_err());
        assert!(!ended.exists());
        assert!(outside.path().join("keep.txt").exists());
    }
}
