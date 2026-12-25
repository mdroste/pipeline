//! Shared mechanics for non-interactive provider CLI subprocesses.
//!
//! Provider modules remain responsible for arguments and output parsing. This
//! module owns the common bounded stream capture, PID registration, and
//! timeout/termination behavior so those safety rules cannot drift apart.

use std::collections::VecDeque;
use std::future::Future;
use std::process::ExitStatus;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::io::BufReader;
use tokio::process::{Child, ChildStderr, ChildStdout};
use tokio::task::JoinHandle;

pub const MAX_STDOUT_BYTES: usize = 50_000_000;
const STDERR_TAIL_LINES: usize = 50;

tokio::task_local! {
    // Seconds of the call deadline once it has fired, zero before then. The
    // call supervisor sets it before killing the call's children, so their
    // signal exit is read as Pipeline's own timeout.
    static CALL_DEADLINE: Arc<AtomicU64>;
}

/// Run one provider call whose deadline reports through `deadline`.
pub(super) async fn with_call_deadline<F: Future>(deadline: Arc<AtomicU64>, fut: F) -> F::Output {
    CALL_DEADLINE.scope(deadline, fut).await
}

/// Record that this call's deadline fired, before anything is killed.
pub(super) fn mark_call_deadline(deadline: &AtomicU64, timeout_secs: u64) {
    deadline.store(timeout_secs.max(1), Ordering::SeqCst);
}

/// The deadline in seconds, when the call running on this task has passed it.
pub fn elapsed_call_deadline() -> Option<u64> {
    CALL_DEADLINE
        .try_with(|deadline| deadline.load(Ordering::SeqCst))
        .ok()
        .filter(|seconds| *seconds > 0)
}

pub fn log(app: &crate::emit::EventBus, line: impl Into<String>) {
    super::logging::emit(app, line.into());
}

pub fn verbose_log(app: &crate::emit::EventBus, line: impl Into<String>) {
    if crate::review_run::settings::verbose_logging() {
        log(app, line);
    }
}

/// Start a provider CLI under the current run scope and log it. On Windows
/// it joins its cleanup job before its first instruction runs
/// (`process_tree::spawn_scoped`).
pub(crate) fn spawn_tracked(
    command: &mut tokio::process::Command,
    app: &crate::emit::EventBus,
    label: &str,
) -> std::io::Result<(Child, crate::process_tree::ChildRegistration, Instant)> {
    let (child, registration) = crate::process_tree::spawn_scoped(command)?;
    log(app, format!("{label} started (PID {})", registration.pid()));
    Ok((child, registration, Instant::now()))
}

pub fn capture_stderr(
    stderr: Option<ChildStderr>,
    app: crate::emit::EventBus,
    session: Option<super::logging::LogSession>,
) -> JoinHandle<Vec<String>> {
    crate::run_scope::spawn(super::logging::with_session_opt(session, async move {
        let mut tail = VecDeque::new();
        if let Some(stderr) = stderr {
            let mut reader = BufReader::new(stderr);
            while let Ok(Some(record)) = crate::agent_runtime::io::next_bounded_line(
                &mut reader,
                super::logging::MAX_CLI_LINE_BYTES,
            )
            .await
            {
                let line = if record.truncated {
                    format!("{}… [line truncated]", record.text)
                } else {
                    record.text
                };
                if !line.trim().is_empty() {
                    verbose_log(&app, format!("[stderr] {line}"));
                    if tail.len() >= STDERR_TAIL_LINES {
                        tail.pop_front();
                    }
                    tail.push_back(line);
                }
            }
        }
        tail.into_iter().collect()
    }))
}

pub fn capture_text_stdout(
    stdout: Option<ChildStdout>,
    app: crate::emit::EventBus,
    session: Option<super::logging::LogSession>,
) -> JoinHandle<(String, bool)> {
    crate::run_scope::spawn(super::logging::with_session_opt(session, async move {
        let mut collected = String::new();
        let mut overflowed = false;
        let mut captured_lines = 0usize;
        if let Some(stdout) = stdout {
            let mut reader = BufReader::new(stdout);
            while let Ok(Some(record)) = crate::agent_runtime::io::next_bounded_line(
                &mut reader,
                super::logging::MAX_CLI_LINE_BYTES,
            )
            .await
            {
                if record.truncated {
                    if !overflowed {
                        log(&app, "ERROR: provider stdout exceeded its safety limit");
                    }
                    overflowed = true;
                    continue;
                }
                let line = record.text;
                if !overflowed {
                    let needed = line.len().saturating_add(1);
                    if needed > MAX_STDOUT_BYTES.saturating_sub(collected.len()) {
                        log(
                            &app,
                            format!("ERROR: stdout exceeded {} MB", MAX_STDOUT_BYTES / 1_000_000),
                        );
                        overflowed = true;
                        continue;
                    }
                    collected.push_str(&line);
                    collected.push('\n');
                    captured_lines += 1;
                }
                if captured_lines <= 5 && !overflowed {
                    verbose_log(&app, format!("[out] {line}"));
                }
            }
        }
        if captured_lines > 5 {
            verbose_log(&app, format!("[out] ... ({captured_lines} captured lines)"));
        }
        (collected, overflowed)
    }))
}

pub(crate) async fn wait_for_child(
    child: &mut Child,
    registration: &crate::process_tree::ChildRegistration,
    timeout_secs: u64,
    provider: &str,
    binary: &str,
    label: &str,
    app: &crate::emit::EventBus,
) -> Result<ExitStatus, String> {
    let pid = registration.pid();
    match tokio::time::timeout(Duration::from_secs(timeout_secs), child.wait()).await {
        Ok(result) => result.map_err(|error| format!("Failed waiting for {binary}: {error}")),
        Err(_) => {
            if pid > 0 {
                registration.terminate();
            }
            let _ = child.kill().await;
            let _ = tokio::time::timeout(Duration::from_secs(5), child.wait()).await;
            if crate::cancellation::is_cancelled() {
                log(app, format!("{label} cancelled"));
                return Err("Pipeline cancelled".into());
            }
            log(
                app,
                format!(
                    "ERROR: {provider} call timed out after {timeout_secs}s (PID {pid}), killing process"
                ),
            );
            Err(format!("{provider} call timed out after {timeout_secs}s"))
        }
    }
}

/// Drain both provider pipes after the leader exits. Descendants can inherit a
/// pipe and keep it open forever, so normal EOF gets a short grace period and
/// is then enforced by terminating the still-owned process group/job.
async fn wait_for_stream_tasks<A, B>(
    stdout_task: &JoinHandle<A>,
    stderr_task: &JoinHandle<B>,
    duration: Duration,
) -> bool {
    let deadline = tokio::time::Instant::now() + duration;
    loop {
        if stdout_task.is_finished() && stderr_task.is_finished() {
            return true;
        }
        if tokio::time::Instant::now() >= deadline {
            return false;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
}

pub(crate) async fn finish_streams<A, B>(
    stdout_task: JoinHandle<A>,
    stderr_task: JoinHandle<B>,
    registration: &crate::process_tree::ChildRegistration,
    provider: &str,
) -> Result<(A, B), String>
where
    A: Send + 'static,
    B: Send + 'static,
{
    let pid = registration.pid();
    if !wait_for_stream_tasks(&stdout_task, &stderr_task, Duration::from_secs(1)).await {
        if pid > 0 {
            registration.terminate();
        }
        if !wait_for_stream_tasks(&stdout_task, &stderr_task, Duration::from_secs(2)).await {
            stdout_task.abort();
            stderr_task.abort();
            if pid > 0 {
                registration.finish();
            }
            return Err(format!(
                "{provider} output pipes did not close after termination"
            ));
        }
    }
    if pid > 0 {
        registration.finish();
    }
    let stdout = stdout_task.await;
    let stderr = stderr_task.await;
    Ok((
        stdout.map_err(|error| format!("{provider} stdout reader failed: {error}"))?,
        stderr.map_err(|error| format!("{provider} stderr reader failed: {error}"))?,
    ))
}

pub fn last_stderr_hint(tail: &[String]) -> Option<String> {
    tail.iter()
        .rev()
        .find(|line| !line.trim().is_empty())
        .map(|line| line.trim().to_string())
}

pub fn emit_stderr_tail(app: &crate::emit::EventBus, tail: &[String]) {
    if tail.is_empty() {
        return;
    }
    log(
        app,
        format!(
            "ERROR: captured stderr from failed call ({} line(s)):",
            tail.len()
        ),
    );
    for line in tail {
        log(app, format!("[stderr] {line}"));
    }
}

/// Classify an unsuccessful CLI exit. Returns the cancellation error when
/// Pipeline itself stopped the call (global cancel or this call's pass), the
/// timeout error when this call's own deadline did, and a retryable
/// signal-death error when the child was killed by something else — the OOM
/// killer, a crash, or an external kill. SIGTERM's conventional 143 exit is
/// grouped with signal deaths because Pipeline's own kills also surface that
/// way; the cancellation and deadline flags distinguish them.
pub fn classify_terminated_exit(
    provider: &str,
    status: &std::process::ExitStatus,
    exit_code: i32,
) -> Option<String> {
    let pass_cancelled = crate::pipeline::logging::current_pass()
        .is_some_and(|pass| crate::cancellation::is_pass_cancelled(&pass));
    if crate::cancellation::is_cancelled() || pass_cancelled {
        return Some("Pipeline cancelled".to_string());
    }
    if let Some(seconds) = elapsed_call_deadline() {
        return Some(format!("{provider} call timed out after {seconds}s"));
    }
    if exit_code == 143 || status.code().is_none() {
        return Some(format!(
            "{provider} CLI terminated by a signal ({status}) that Pipeline did not send — \
             possibly killed by the system (out of memory) or crashed; retrying"
        ));
    }
    None
}

/// Extract a provider-neutral user-facing error hint from CLI output.
pub fn extract_error_hint(output: &str) -> Option<String> {
    let lower = output.to_lowercase();
    if lower.contains("api key") {
        Some("API key not configured. Check your API key settings.".into())
    } else if lower.contains("rate limit") || lower.contains("too many requests") {
        Some("Rate limited. Wait a moment and try again.".into())
    } else if lower.contains("overloaded") || lower.contains("capacity") {
        Some("Service overloaded. Try again in a few minutes.".into())
    } else {
        // Return first non-empty line of output as a generic hint
        output
            .lines()
            .find(|l| !l.trim().is_empty())
            .map(|l| l.trim().to_string())
    }
}
