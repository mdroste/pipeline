//! Stopping a run or one of its passes, independent of IPC wrappers.

/// How long units get to stop after the run is cancelled. A provider call
/// keeps five seconds to reap its children and the unit then journals what it
/// received, so a unit still running after this is ignoring cancellation.
pub(crate) const UNIT_STOP_GRACE: std::time::Duration = std::time::Duration::from_secs(10);

/// Whether a specific pass (step key, e.g. "technical/claude") of the current
/// run was cancelled by the user.
pub fn is_pass_cancelled(pass_key: &str) -> bool {
    crate::run_scope::current().is_pass_cancelled(pass_key)
}

/// Whether the run executing on this task was cancelled.
pub fn is_cancelled() -> bool {
    crate::run_scope::current().is_cancelled()
}

/// Recognize only the cancellation errors Pipeline itself creates. Provider
/// messages are untrusted prose and may legitimately contain words such as
/// "cancelled" (for example, a cancelled subscription); those remain ordinary
/// failures and must not bypass retries or acquire shell interrupt status.
pub fn is_pipeline_cancellation_error(error: &str) -> bool {
    if error == "Pipeline cancelled" || error.starts_with("Pipeline cancelled during ") {
        return true;
    }
    error
        .strip_prefix("Pass '")
        .and_then(|value| value.strip_suffix("' cancelled"))
        .is_some_and(|pass_key| {
            !pass_key.is_empty() && !pass_key.contains('\n') && !pass_key.contains('\r')
        })
}

/// Resolve when the current run or the supplied pass is cancelled. A watch
/// channel avoids lost wakeups if cancellation races with request dispatch.
pub async fn wait_for_cancellation(pass_key: Option<&str>) {
    let scope = crate::run_scope::current();
    let mut signal = scope.subscribe();
    loop {
        if scope.is_cancelled() || pass_key.is_some_and(|key| scope.is_pass_cancelled(key)) {
            return;
        }
        if signal.changed().await.is_err() {
            return;
        }
    }
}

/// Poll an operation and the run/pass cancellation signal together without
/// requiring Tokio's optional macro feature. Dropping the operation future is
/// safe only for operations whose resources have their own RAII cleanup.
pub async fn await_or_cancel<F, T>(future: F, pass_key: Option<&str>) -> Result<T, String>
where
    F: std::future::Future<Output = T>,
{
    use std::future::Future as _;
    let mut operation = std::pin::pin!(future);
    let mut cancellation = std::pin::pin!(wait_for_cancellation(pass_key));
    std::future::poll_fn(|cx| {
        if let std::task::Poll::Ready(value) = operation.as_mut().poll(cx) {
            return std::task::Poll::Ready(Ok(value));
        }
        if cancellation.as_mut().poll(cx).is_ready() {
            return std::task::Poll::Ready(Err(match pass_key {
                Some(key) => format!("Pass '{key}' cancelled"),
                None => "Pipeline cancelled".to_string(),
            }));
        }
        std::task::Poll::Pending
    })
    .await
}

pub fn stop_scopes(scopes: Vec<std::sync::Arc<crate::run_scope::RunScope>>) {
    for scope in scopes {
        scope.cancel();
    }
}

/// Cancel one pass: mark it cancelled (so it won't retry) and kill its
/// subprocesses. Other passes in the wave keep running. `run_key` names the
/// run; without it the pass is cancelled in the calling run, or, from outside
/// any run, in every active run (pass keys repeat across runs).
pub async fn cancel_pass(pass_key: String, run_key: Option<String>) -> Result<(), String> {
    let targets = match run_key {
        Some(key) => {
            vec![crate::run_scope::find(&key).ok_or("That review is no longer running")?]
        }
        None => {
            let current = crate::run_scope::current();
            if current.is_fallback() {
                crate::run_scope::all()
            } else {
                vec![current]
            }
        }
    };
    for scope in targets {
        scope.cancel_pass(&pass_key);
    }
    Ok(())
}

/// The next finished unit of a `JoinSet`, or `None` when none remain. Once the
/// run is cancelled, units have `grace` to stop on their own and report what
/// they spent, counted from the first wait that sees the cancellation (held in
/// `stop_by`). `Err` means a unit outlasted it: a unit that ignores
/// cancellation must not hold the run open, so the caller stops the rest.
pub async fn join_next_until_stopped<T: 'static>(
    tasks: &mut tokio::task::JoinSet<T>,
    stop_by: &mut Option<tokio::time::Instant>,
    grace: std::time::Duration,
) -> Result<Option<Result<T, tokio::task::JoinError>>, String> {
    let deadline = match *stop_by {
        Some(deadline) => deadline,
        None => match await_or_cancel(tasks.join_next(), None).await {
            Ok(next) => return Ok(next),
            Err(_) => *stop_by.insert(tokio::time::Instant::now() + grace),
        },
    };
    tokio::time::timeout_at(deadline, tasks.join_next())
        .await
        .map_err(|_| "Pipeline cancelled".to_string())
}

#[cfg(test)]
mod tests {
    use super::is_pipeline_cancellation_error;

    #[tokio::test]
    async fn a_ready_review_operation_wins_over_cancellation() {
        let run = crate::run_scope::ActiveScope::begin("ready-review-operation");
        run.scope().cancel();
        let result = crate::run_scope::scoped(
            run.scope().clone(),
            super::await_or_cancel(std::future::ready("finished"), None),
        )
        .await;
        assert_eq!(result.unwrap(), "finished");
    }

    /// A detached process group, as `llama-server` runs: it has null stdio and
    /// no drop guard runs at exit, so only the scope can stop it.
    #[cfg(unix)]
    #[test]
    fn stopping_runs_kills_a_detached_child_of_a_running_review() {
        use std::time::{Duration, Instant};
        let run = crate::run_scope::ActiveScope::begin("exit-stops-detached-child");
        let mut command = std::process::Command::new("/bin/sh");
        command.args(["-c", "sleep 60"]);
        crate::process::configure_isolation(&mut command);
        let mut child = command.spawn().unwrap();
        crate::run_scope::enter_blocking(run.scope().clone(), || {
            crate::process_tree::register_child_pid(child.id());
        });

        super::stop_scopes(vec![run.scope().clone()]);

        assert!(run.scope().is_cancelled());
        let started = Instant::now();
        let status = loop {
            if let Some(status) = child.try_wait().unwrap() {
                break status;
            }
            assert!(
                started.elapsed() < Duration::from_secs(5),
                "the child outlived the stop"
            );
            std::thread::sleep(Duration::from_millis(10));
        };
        assert!(!status.success());
    }

    #[test]
    fn cancellation_errors_use_pipeline_owned_messages_only() {
        assert!(is_pipeline_cancellation_error("Pipeline cancelled"));
        assert!(is_pipeline_cancellation_error(
            "Pipeline cancelled during fan-out discovery"
        ));
        assert!(is_pipeline_cancellation_error(
            "Pass 'technical/claude' cancelled"
        ));

        assert!(!is_pipeline_cancellation_error(
            "Provider request cancelled by upstream"
        ));
        assert!(!is_pipeline_cancellation_error(
            "Pipeline task was cancelled unexpectedly"
        ));
        assert!(!is_pipeline_cancellation_error("Pass '' cancelled"));
    }
}
