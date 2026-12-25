//! The lock a project's files are changed under, and the locks its programs run
//! under.
use super::{err, valid_id, Store, WorkbenchError, WorkbenchResult};
use std::fs;

/// An exclusive file lock, held until this is dropped.
///
/// A program Pipeline is starting holds a copy of every open file until it has
/// loaded, and closing ours alone would leave the lock with that copy. The next
/// save or commit would then be refused for no reason, so dropping unlocks.
#[derive(Debug)]
pub struct FileLock(pub(super) fs::File);

impl FileLock {
    pub(super) fn try_new(file: fs::File) -> Option<Self> {
        file.try_lock().is_ok().then(|| Self(file))
    }
}

impl Drop for FileLock {
    fn drop(&mut self) {
        let _ = self.0.unlock();
    }
}

/// The project lock, refused at once while another operation holds it. For work
/// nobody asked for, which can leave a busy project alone; what a person or an
/// assistant asked for takes `lock_waiting`.
pub(super) fn lock(store: &Store, workspace_id: &str) -> WorkbenchResult<FileLock> {
    valid_id(workspace_id)?;
    let file = fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(
            store
                .root_path()
                .join(format!(".project-{workspace_id}.lock")),
        )
        .map_err(err)?;
    FileLock::try_new(file).ok_or_else(|| {
        WorkbenchError::conflict("Another project operation is in progress; retry when it finishes")
            .transient()
    })
}

/// The project lock, waiting up to two seconds while another operation (a
/// folder check being saved, a Git action, a save) finishes instead of failing
/// at once. Only the lock is retried, so any other conflict still surfaces
/// immediately.
pub(super) fn lock_waiting(store: &Store, workspace_id: &str) -> WorkbenchResult<FileLock> {
    let mut attempts = 0;
    loop {
        match lock(store, workspace_id) {
            Err(error) if error.code == "storage_conflict" && error.transient && attempts < 20 => {
                attempts += 1;
                std::thread::sleep(std::time::Duration::from_millis(100));
            }
            result => return result,
        }
    }
}

pub(crate) fn execution_lock(store: &Store, workspace_id: &str) -> WorkbenchResult<FileLock> {
    lock_waiting(store, workspace_id)
}

/// Held for a job's whole run, apart from the short-lived mutation lock, so that
/// a second Pipeline process cannot start a job in the same project.
pub(crate) fn job_slot(store: &Store, workspace_id: &str) -> WorkbenchResult<FileLock> {
    valid_id(workspace_id)?;
    let file = fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(
            store
                .root_path()
                .join(format!(".project-{workspace_id}.job.lock")),
        )
        .map_err(err)?;
    FileLock::try_new(file).ok_or_else(|| {
        WorkbenchError::conflict("Another Pipeline window is running a job in this project")
    })
}
