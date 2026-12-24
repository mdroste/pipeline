// --- Pipeline ---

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

fn run_lock() -> std::sync::MutexGuard<'static, RunLock> {
    RUN_LOCK.lock().unwrap_or_else(|e| e.into_inner())
}

/// True while this process holds the run lock in either mode. Run recovery
/// consults it so a History refresh never rewrites a run this process is
/// executing.
pub fn pipeline_is_running() -> bool {
    let lock = run_lock();
    lock.exclusive || lock.shared > 0
}

fn lock_run_file() -> Result<std::fs::File, String> {
    let file = crate::runs::open_run_lock(&crate::runs::run_lock_path()?)?;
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
enum GuardMode {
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

/// Holds the run lock for History maintenance. Unlike a [`PipelineGuard`] it
/// owns no run scope, so dropping it stops nothing.
pub struct MaintenanceGuard(());

/// Take the run lock for History maintenance, or `None` when any job in this
/// process or another Pipeline process holds it. Maintenance goes through the
/// same in-process lock as runs, so a run that starts meanwhile is told what
/// is happening instead of blaming another process.
pub fn try_enter_maintenance() -> Option<MaintenanceGuard> {
    let mut lock = run_lock();
    lock.enter(GuardMode::Exclusive, lock_run_file).ok()?;
    lock.maintenance = true;
    Some(MaintenanceGuard(()))
}

impl Drop for MaintenanceGuard {
    fn drop(&mut self) {
        run_lock().leave(GuardMode::Exclusive);
    }
}

/// RAII guard that cleans up the current run scope on drop (including panics)
/// and releases its hold on the run lock.
pub(super) struct PipelineGuard {
    mode: GuardMode,
}

/// Take the run lock exclusively: no review run or other exclusive job may be
/// active, and none can start until this guard drops.
pub(super) fn acquire_pipeline_guard() -> Result<PipelineGuard, String> {
    run_lock().enter(GuardMode::Exclusive, lock_run_file)?;
    Ok(PipelineGuard {
        mode: GuardMode::Exclusive,
    })
}

/// Take one shared run slot. Any number of slots coexist; they wait only for
/// exclusive jobs (batches, automations, history maintenance).
pub(super) fn acquire_run_slot() -> Result<PipelineGuard, String> {
    run_lock().enter(GuardMode::Shared, lock_run_file)?;
    Ok(PipelineGuard {
        mode: GuardMode::Shared,
    })
}

/// How often a waiting command-line batch tries for the lock again.
const SLOT_RETRY: std::time::Duration = std::time::Duration::from_secs(3);

/// A run slot for the next file of a command-line batch, which releases the
/// lock between files. The app may take it then, so wait for the app to finish
/// instead of failing the file. Stopping the batch ends the wait.
pub(super) async fn wait_for_run_slot(
    app: &crate::emit::EventBus,
) -> Result<PipelineGuard, String> {
    wait_for_slot(app, SLOT_RETRY, acquire_run_slot).await
}

async fn wait_for_slot<T>(
    app: &crate::emit::EventBus,
    every: std::time::Duration,
    mut acquire: impl FnMut() -> Result<T, String>,
) -> Result<T, String> {
    let mut told = false;
    loop {
        match acquire() {
            Err(error) if error.contains("already running") => {
                if !std::mem::replace(&mut told, true) {
                    crate::pipeline::logging::emit(
                        app,
                        "Waiting for another Pipeline review to finish…".into(),
                    );
                }
            }
            answer => return answer,
        }
        crate::cancellation::await_or_cancel(tokio::time::sleep(every), None).await?;
    }
}

/// Run an exclusive job (run comparison, calibration drafting) in a
/// scope of its own, holding the pipeline guard until the job ends. The
/// guard then drops inside that scope, so its cleanup stops only the job's
/// own child processes, and `cancel_pipeline` can reach the job.
pub(super) async fn run_exclusive<T>(
    key: &str,
    job: impl std::future::Future<Output = Result<T, String>>,
) -> Result<T, String> {
    let guard = acquire_pipeline_guard()?;
    let run = crate::run_scope::ActiveScope::begin(key);
    let scope = run.scope().clone();
    crate::run_scope::scoped(scope, async move {
        let _run = run;
        let _guard = guard;
        job.await
    })
    .await
}

impl Drop for PipelineGuard {
    fn drop(&mut self) {
        let scope = crate::run_scope::current();
        // The shared fallback scope belongs to no job: model discovery and
        // dependency checks keep their processes there. A guard dropped
        // outside its job's scope must not stop them.
        if !scope.is_fallback() {
            scope.kill_children();
            // Stop mirroring the console to disk (also flushes/closes the file).
            scope.set_log_sink(None);
            scope.reset_pass_cancels();
        }
        run_lock().leave(self.mode);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shared_slots_coexist_and_exclude_exclusive_jobs() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("run.lock");
        let open = || {
            let file = crate::runs::open_run_lock(&path)?;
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
        let other = crate::runs::open_run_lock(&path).unwrap();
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
        let open = || crate::runs::open_run_lock(&path);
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
    #[tokio::test]
    async fn a_batch_waits_for_another_process_and_stops_when_told() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("run.lock");
        let app: crate::emit::EventBus = std::sync::Arc::new(crate::emit::NullEvents);
        let every = std::time::Duration::from_millis(5);
        let run = crate::run_scope::ActiveScope::begin("batch-wait-test");
        let held = crate::runs::open_run_lock(&path).unwrap();
        held.try_lock().unwrap();
        let mut tries = 0;
        let taken = crate::run_scope::scoped(
            run.scope().clone(),
            wait_for_slot(&app, every, || {
                tries += 1;
                if tries == 3 {
                    held.unlock().unwrap();
                }
                let file = crate::runs::open_run_lock(&path)?;
                file.try_lock()
                    .map_err(|_| "Another Pipeline process is already running a job")?;
                Ok(file)
            }),
        )
        .await;
        assert!(taken.is_ok());
        assert_eq!(tries, 3);
        // A problem that waiting can't fix is reported at once.
        let refused = wait_for_slot(&app, every, || Err::<(), _>("No such folder".to_string()));
        assert_eq!(refused.await.unwrap_err(), "No such folder");

        run.scope().request_cancel();
        let stopped = crate::run_scope::scoped(
            run.scope().clone(),
            wait_for_slot(&app, every, || Err::<(), _>("already running".to_string())),
        )
        .await;
        assert_eq!(stopped.unwrap_err(), "Pipeline cancelled");
    }
}
