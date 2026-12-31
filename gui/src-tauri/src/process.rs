//! Shared bounded runner for short-lived synchronous subprocess probes.
//!
//! Provider execution has an async streaming path. Startup, PATH, and managed
//! engine probes are synchronous by design, but must still have the same
//! timeout, output, process-tree, and PID cleanup guarantees.

use std::process::{Command, ExitStatus, Stdio};
use std::time::{Duration, Instant};

#[derive(Debug)]
pub struct BoundedOutput {
    pub status: ExitStatus,
    pub stdout: Vec<u8>,
    pub stderr: Vec<u8>,
    pub stdout_truncated: bool,
    pub stderr_truncated: bool,
}

pub(crate) fn configure_isolation(command: &mut Command) {
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt as _;
        command.process_group(0);
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt as _;
        command.creation_flags(0x08000000); // CREATE_NO_WINDOW
    }
}

/// Make a child that Windows refuses to load exit with its status instead of
/// waiting behind a system dialog. Children inherit this process error mode.
pub fn suppress_windows_error_dialogs() {
    #[cfg(windows)]
    {
        use windows_sys::Win32::System::Diagnostics::Debug::{
            SetErrorMode, SEM_FAILCRITICALERRORS,
        };
        // SAFETY: SetErrorMode takes a plain flag value and has no preconditions.
        unsafe {
            SetErrorMode(SEM_FAILCRITICALERRORS);
        }
    }
}

fn drain_capped<R: std::io::Read>(mut reader: R, limit: usize) -> (Vec<u8>, bool) {
    let mut kept = Vec::with_capacity(limit.min(16 * 1024));
    let mut truncated = false;
    let mut chunk = [0u8; 16 * 1024];
    loop {
        let count = match reader.read(&mut chunk) {
            Ok(0) | Err(_) => break,
            Ok(count) => count,
        };
        let remaining = limit.saturating_sub(kept.len());
        let take = remaining.min(count);
        kept.extend_from_slice(&chunk[..take]);
        truncated |= take < count;
    }
    (kept, truncated)
}

/// Run a command to completion with a wall-clock deadline and bounded capture.
/// Output continues to be drained after the cap so a full pipe cannot block the
/// child. On every non-normal path the child tree is terminated and reaped.
pub fn run_bounded(
    command: &mut Command,
    timeout: Duration,
    output_limit: usize,
) -> Result<BoundedOutput, String> {
    run_bounded_owned(command, timeout, output_limit, false, || false)
}

/// Account/runtime probes must not be cancelled by the Reviews PID registry.
pub(crate) fn run_bounded_independent(
    command: &mut Command,
    timeout: Duration,
    output_limit: usize,
) -> Result<BoundedOutput, String> {
    run_bounded_independent_until(command, timeout, output_limit, || false)
}

/// Keep the probe's owner alive until cancellation has reaped its process.
pub(crate) fn run_bounded_independent_until(
    command: &mut Command,
    timeout: Duration,
    output_limit: usize,
    cancelled: impl Fn() -> bool,
) -> Result<BoundedOutput, String> {
    run_bounded_owned(command, timeout, output_limit, true, cancelled)
}

fn run_bounded_owned(
    command: &mut Command,
    timeout: Duration,
    output_limit: usize,
    independent: bool,
    cancelled: impl Fn() -> bool,
) -> Result<BoundedOutput, String> {
    if cancelled() {
        return Err("Subprocess cancelled".into());
    }
    configure_isolation(command);
    command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = crate::process_tree::spawn_independent(command)
        .map_err(|e| format!("Failed to start subprocess: {e}"))?;
    let pid = child.id();
    // Releases the job `spawn_independent` made, however this returns.
    let _job = crate::process_tree::ProcessJobRelease(pid);
    if pid > 0 {
        if independent {
            crate::process_tree::register_independent_child_pid(pid);
        } else {
            crate::process_tree::register_child_pid(pid);
        }
    }

    let stdout = child.stdout.take();
    let stderr = child.stderr.take();
    let (stdout_tx, stdout_rx) = std::sync::mpsc::sync_channel(1);
    let (stderr_tx, stderr_rx) = std::sync::mpsc::sync_channel(1);
    let stdout_thread = std::thread::spawn(move || {
        let output = stdout
            .map(|pipe| drain_capped(pipe, output_limit))
            .unwrap_or_default();
        let _ = stdout_tx.send(output);
    });
    let stderr_thread = std::thread::spawn(move || {
        let output = stderr
            .map(|pipe| drain_capped(pipe, output_limit))
            .unwrap_or_default();
        let _ = stderr_tx.send(output);
    });

    let started = Instant::now();
    let mut wait = Duration::from_millis(1);
    let result = loop {
        match crate::process_tree::child_exited(&mut child) {
            Ok(true) => break Ok(()),
            Ok(false) if cancelled() => {
                crate::process_tree::kill_independent_process(pid);
                let _ = child.kill();
                break Err("Subprocess cancelled".into());
            }
            Ok(false) if started.elapsed() >= timeout => {
                if pid > 0 {
                    crate::process_tree::kill_process(pid);
                }
                let _ = child.kill();
                break Err(format!("Subprocess timed out after {}s", timeout.as_secs()));
            }
            Ok(false) => {
                std::thread::sleep(wait);
                wait = (wait * 2).min(Duration::from_millis(25));
            }
            Err(e) => {
                if pid > 0 {
                    crate::process_tree::kill_process(pid);
                }
                let _ = child.kill();
                break Err(format!("Failed waiting for subprocess: {e}"));
            }
        }
    };

    // A leader can exit after spawning a descendant that inherited its pipe.
    // Do not let that descendant make the probe join forever. Give normal EOF
    // a short grace period, then terminate the owned process tree. The leader is
    // reaped only after that: until then its ID, and its group's, stay its own.
    let drain_grace = Duration::from_secs(1);
    let mut stdout_result = stdout_rx.recv_timeout(drain_grace).ok();
    let mut stderr_result = stderr_rx.recv_timeout(drain_grace).ok();
    if stdout_result.is_none() || stderr_result.is_none() {
        if pid > 0 {
            crate::process_tree::kill_process(pid);
        }
        let _ = child.kill();
        if stdout_result.is_none() {
            stdout_result = stdout_rx.recv_timeout(Duration::from_secs(2)).ok();
        }
        if stderr_result.is_none() {
            stderr_result = stderr_rx.recv_timeout(Duration::from_secs(2)).ok();
        }
    }
    let ended = child.wait();
    if pid > 0 {
        if independent {
            crate::process_tree::unregister_independent_child_pid(pid);
        } else {
            crate::process_tree::unregister_child_pid(pid);
        }
    }
    if stdout_result.is_some() {
        let _ = stdout_thread.join();
    }
    if stderr_result.is_some() {
        let _ = stderr_thread.join();
    }
    if stdout_result.is_none() || stderr_result.is_none() {
        return Err("Subprocess output pipes did not close after termination".to_string());
    }
    let (stdout, stdout_truncated) = stdout_result.unwrap_or_default();
    let (stderr, stderr_truncated) = stderr_result.unwrap_or_default();
    result?;
    Ok(BoundedOutput {
        status: ended.map_err(|e| format!("Failed waiting for subprocess: {e}"))?,
        stdout,
        stderr,
        stdout_truncated,
        stderr_truncated,
    })
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    #[test]
    fn caps_output_while_draining_to_exit() {
        let mut command = Command::new("/bin/sh");
        command.args(["-c", "printf 123456789"]);
        let output = run_bounded(&mut command, Duration::from_secs(2), 4).unwrap();
        assert!(output.status.success());
        assert_eq!(output.stdout, b"1234");
        assert!(output.stdout_truncated);
    }

    #[test]
    fn only_a_process_not_yet_reaped_is_signalled() {
        crate::process_tree::SIGNALLED_OWNED.take();
        // The command ends at once and leaves a program holding its output.
        let mut command = Command::new("/bin/sh");
        command.args(["-c", "sleep 30 & printf started; exit 3"]);
        let output = run_bounded_independent(&mut command, Duration::from_secs(20), 1024).unwrap();
        assert_eq!(output.status.code(), Some(3));
        assert_eq!(output.stdout, b"started");
        assert_eq!(crate::process_tree::SIGNALLED_OWNED.take(), [true]);
    }

    #[test]
    fn times_out_promptly() {
        let mut command = Command::new("/bin/sh");
        command.args(["-c", "sleep 5"]);
        let started = Instant::now();
        let error = run_bounded(&mut command, Duration::from_millis(100), 1024).unwrap_err();
        assert!(error.contains("timed out"));
        assert!(started.elapsed() < Duration::from_secs(3));
    }
}
