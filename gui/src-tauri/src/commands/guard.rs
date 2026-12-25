//! The run lock. Reviews share it, and a batch, an automation or history maintenance
//! takes it alone. The guard also clears up what a run leaves behind.
// --- Pipeline ---

use crate::runs::run_lock::{hold, release, GuardMode};

/// RAII guard that cleans up the current run scope on drop (including panics)
/// and releases its hold on the run lock.
pub(super) struct PipelineGuard {
    mode: GuardMode,
}

/// Take the run lock exclusively: no review run or other exclusive job may be
/// active, and none can start until this guard drops.
pub(super) fn acquire_pipeline_guard() -> Result<PipelineGuard, String> {
    hold(GuardMode::Exclusive)?;
    Ok(PipelineGuard {
        mode: GuardMode::Exclusive,
    })
}

/// Take one shared run slot. Any number of slots coexist; they wait only for
/// exclusive jobs (batches, automations, history maintenance).
pub(super) fn acquire_run_slot() -> Result<PipelineGuard, String> {
    hold(GuardMode::Shared)?;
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
        release(self.mode);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
