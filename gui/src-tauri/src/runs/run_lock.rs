//! The lock that keeps two jobs from changing the same review history, within
//! this process and between Pipeline processes.

use std::fs;
use std::path::{Path, PathBuf};

/// The one OS-level lock shared by the pipeline guard, incomplete-run
/// recovery, and pin release. It lives next to the active `runs/` directory so
/// a custom data folder never splits the lock between two files.
pub fn run_lock_path() -> Result<PathBuf, String> {
    Ok(crate::storage::data_root()?.join("run.lock"))
}

/// Open (creating if needed) the shared run lock without locking it.
pub fn open_run_lock(path: &Path) -> Result<fs::File, String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .map_err(|e| format!("Failed to create Pipeline data directory: {e}"))?;
    }
    fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(path)
        .map_err(|e| format!("Failed to open the Pipeline run lock: {e}"))
}

/// In-process view of the OS run lock. Queued review runs share it, so several
/// can execute at once; batches, automations, and history maintenance take it
/// exclusively. The OS file lock is held while either mode is active, so a GUI
/// and CLI process still never mutate shared run, cache, or retention state
/// concurrently.
struct RunLock {
    shared: usize,
    exclusive: bool,
    /// The exclusive holder is History maintenance (listing with recovery,
    /// or store-wide recovery), which ends on its own within moments.
    maintenance: bool,
    file: Option<std::fs::File>,
}

static RUN_LOCK: std::sync::Mutex<RunLock> = std::sync::Mutex::new(RunLock {
    shared: 0,
    exclusive: false,
    maintenance: false,
    file: None,
});

/// Said when this process's own History maintenance holds the run lock. The
/// review queue retries on any refusal; automations retry on "already
/// running".
const MAINTENANCE_BUSY: &str =
    "History maintenance is already running; Pipeline will try again in a moment";

fn state() -> std::sync::MutexGuard<'static, RunLock> {
    RUN_LOCK.lock().unwrap_or_else(|e| e.into_inner())
}

/// True while this process holds the run lock in either mode. Run recovery
/// consults it so a History refresh never rewrites a run this process is
/// executing.
pub fn pipeline_is_running() -> bool {
    let lock = state();
    lock.exclusive || lock.shared > 0
}

fn lock_run_file() -> Result<std::fs::File, String> {
    let file = open_run_lock(&run_lock_path()?)?;
    file.try_lock().map_err(|error| match error {
        std::fs::TryLockError::WouldBlock => {
            format!("Another Pipeline process is already running a job ({error})")
        }
        std::fs::TryLockError::Error(error) => {
            format!("Pipeline could not lock its review history: {error}")
        }
    })?;
    Ok(file)
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum GuardMode {
    Shared,
    Exclusive,
}

impl RunLock {
    fn enter(
        &mut self,
        mode: GuardMode,
        open: impl FnOnce() -> Result<std::fs::File, String>,
    ) -> Result<(), String> {
        match mode {
            _ if self.maintenance => return Err(MAINTENANCE_BUSY.into()),
            GuardMode::Exclusive if self.exclusive || self.shared > 0 => {
                return Err("A pipeline is already running".into());
            }
            GuardMode::Shared if self.exclusive => {
                return Err("A batch, automation, or history operation is running".into());
            }
            _ => {}
        }
        if self.file.is_none() {
            self.file = Some(open()?);
        }
        match mode {
            GuardMode::Exclusive => self.exclusive = true,
            GuardMode::Shared => self.shared += 1,
        }
        Ok(())
    }

    fn leave(&mut self, mode: GuardMode) {
        match mode {
            GuardMode::Exclusive => {
                self.exclusive = false;
                self.maintenance = false;
            }
            GuardMode::Shared => self.shared = self.shared.saturating_sub(1),
        }
        if !self.exclusive && self.shared == 0 {
            if let Some(file) = self.file.take() {
                let _ = std::fs::File::unlock(&file);
            }
        }
    }
}

/// Holds the run lock for History maintenance. Unlike a `PipelineGuard` it
/// owns no run scope, so dropping it stops nothing.
pub struct MaintenanceGuard(());

/// Take the run lock for History maintenance, or `None` when any job in this
/// process or another Pipeline process holds it. Maintenance goes through the
/// same in-process lock as runs, so a run that starts meanwhile is told what
/// is happening instead of blaming another process.
pub fn try_enter_maintenance() -> Option<MaintenanceGuard> {
    let mut lock = state();
    lock.enter(GuardMode::Exclusive, lock_run_file).ok()?;
    lock.maintenance = true;
    Some(MaintenanceGuard(()))
}

impl Drop for MaintenanceGuard {
    fn drop(&mut self) {
        state().leave(GuardMode::Exclusive);
    }
}

/// Take the run lock in this mode, or say what holds it. The caller releases
/// it with [`release`].
pub(crate) fn hold(mode: GuardMode) -> Result<(), String> {
    state().enter(mode, lock_run_file)
}

pub(crate) fn release(mode: GuardMode) {
    state().leave(mode);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shared_slots_coexist_and_exclude_exclusive_jobs() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("run.lock");
        let open = || {
            let file = open_run_lock(&path)?;
            file.try_lock().map_err(|e| e.to_string())?;
            Ok(file)
        };
        let mut lock = RunLock {
            shared: 0,
            exclusive: false,
            maintenance: false,
            file: None,
        };
        lock.enter(GuardMode::Shared, open).unwrap();
        lock.enter(GuardMode::Shared, open).unwrap();
        assert!(lock.enter(GuardMode::Exclusive, open).is_err());
        // Another process sees the OS lock while any slot is held.
        let other = open_run_lock(&path).unwrap();
        assert!(other.try_lock().is_err());
        lock.leave(GuardMode::Shared);
        assert!(lock.enter(GuardMode::Exclusive, open).is_err());
        lock.leave(GuardMode::Shared);
        assert!(lock.file.is_none());
        lock.enter(GuardMode::Exclusive, open).unwrap();
        assert!(lock.enter(GuardMode::Shared, open).is_err());
        lock.leave(GuardMode::Exclusive);
        other.try_lock().unwrap();
    }

    #[test]
    fn history_maintenance_is_named_when_it_holds_the_lock() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("run.lock");
        let open = || open_run_lock(&path);
        let mut lock = RunLock {
            shared: 0,
            exclusive: false,
            maintenance: false,
            file: None,
        };
        lock.enter(GuardMode::Exclusive, open).unwrap();
        lock.maintenance = true;
        for mode in [GuardMode::Shared, GuardMode::Exclusive] {
            let error = lock.enter(mode, open).unwrap_err();
            assert!(error.contains("History maintenance"), "{error}");
            assert!(error.contains("already running"), "{error}");
        }
        lock.leave(GuardMode::Exclusive);
        assert!(!lock.maintenance);
        lock.enter(GuardMode::Shared, open).unwrap();
        lock.leave(GuardMode::Shared);
    }
}
