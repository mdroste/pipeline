//! The lease one conversation holds while a turn of it runs, shared by every
//! Pipeline process that opens the same store.
use crate::workbench::store::{Store, WorkbenchError, WorkbenchResult};

/// API and Claude workers and the Codex turn registry hold this lease for
/// the lifetime of a submission. A crash releases the OS lock.
pub(in crate::workbench) fn session_lease(
    store: &Store,
    session: &str,
) -> WorkbenchResult<Option<SessionLease>> {
    Ok(match try_session_lease(store, session)? {
        LeaseAttempt::Acquired(lease) => Some(lease),
        LeaseAttempt::HeldHere | LeaseAttempt::HeldElsewhere => None,
    })
}

/// A held conversation lease. Dropping it releases the OS lock.
pub(crate) struct SessionLease {
    file: Option<std::fs::File>,
    path: std::path::PathBuf,
}

impl Drop for SessionLease {
    fn drop(&mut self) {
        let mut held = held_here();
        if let Some(file) = self.file.take() {
            let _ = file.unlock();
        }
        held.remove(&self.path);
    }
}

/// Who holds a conversation lease that could not be taken.
pub(crate) enum LeaseAttempt {
    Acquired(SessionLease),
    /// This process: a reconciliation, or a turn that is just finishing.
    HeldHere,
    /// Another Pipeline instance.
    HeldElsewhere,
}

/// Lock files whose lease this process holds. They change only together with
/// the OS lock, so a refusal can tell this process's own holder from another
/// instance.
static HELD_HERE: std::sync::Mutex<std::collections::BTreeSet<std::path::PathBuf>> =
    std::sync::Mutex::new(std::collections::BTreeSet::new());

fn held_here() -> std::sync::MutexGuard<'static, std::collections::BTreeSet<std::path::PathBuf>> {
    HELD_HERE.lock().unwrap_or_else(|e| e.into_inner())
}

pub(crate) fn try_session_lease(store: &Store, session: &str) -> WorkbenchResult<LeaseAttempt> {
    let key = crate::sha256::hex(session.as_bytes());
    let path = store.root_path().join(format!(".turn-{key}.lock"));
    let file = std::fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(&path)
        .map_err(|e| WorkbenchError::storage("Failed to open conversation lease", e))?;
    let mut held = held_here();
    match file.try_lock() {
        Ok(()) => {
            held.insert(path.clone());
            Ok(LeaseAttempt::Acquired(SessionLease {
                file: Some(file),
                path,
            }))
        }
        Err(std::fs::TryLockError::WouldBlock) if held.contains(&path) => {
            Ok(LeaseAttempt::HeldHere)
        }
        Err(std::fs::TryLockError::WouldBlock) => Ok(LeaseAttempt::HeldElsewhere),
        Err(std::fs::TryLockError::Error(e)) => Err(WorkbenchError::storage(
            "Failed to check conversation lease",
            e,
        )),
    }
}

#[cfg(test)]
mod lease_tests;
