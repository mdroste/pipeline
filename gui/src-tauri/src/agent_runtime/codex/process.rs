//! Independently owned Codex process tree and isolated runtime environment.

use std::path::Path;
use std::process::{ExitStatus, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;
use tokio::process::{Child, ChildStderr, ChildStdin, ChildStdout};
use tokio::sync::Mutex;

/// These profiles restrict reads as well as writes. Windows' legacy default
/// cannot enforce that boundary; require MXC and fail closed if unavailable.
/// Each invocation already names its project root. Ancestor discovery would
/// inspect folders outside those grants; local project instructions still load.
pub(crate) fn platform_config() -> &'static str {
    if cfg!(windows) {
        "windows.sandbox = \"mxc\"\nproject_root_markers = []\n"
    } else {
        ""
    }
}

pub(crate) use crate::agent_runtime::process::SECRET_ENVIRONMENT_KEYS;

/// How often `OwnedProcess::wait` looks for the App Server's exit.
const EXIT_POLL: Duration = Duration::from_millis(20);

pub(crate) struct ProcessPipes {
    pub stdin: ChildStdin,
    pub stdout: ChildStdout,
    pub stderr: ChildStderr,
}

pub(crate) struct OwnedProcess {
    pid: u32,
    child: Mutex<Child>,
    running: AtomicBool,
}

impl OwnedProcess {
    pub(crate) fn spawn(
        mut command: std::process::Command,
    ) -> Result<(Self, ProcessPipes), String> {
        crate::process::configure_isolation(&mut command);
        command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let mut child = tokio::process::Command::from(command)
            .kill_on_drop(true)
            .spawn()
            .map_err(|error| format!("Failed to start Codex App Server: {error}"))?;
        let pid = child
            .id()
            .filter(|pid| *pid > 0)
            .ok_or("Codex App Server did not report a process id")?;
        crate::process_tree::register_independent_child_pid(pid);
        let pipes = ProcessPipes {
            stdin: child.stdin.take().ok_or("Codex App Server has no stdin")?,
            stdout: child
                .stdout
                .take()
                .ok_or("Codex App Server has no stdout")?,
            stderr: child
                .stderr
                .take()
                .ok_or("Codex App Server has no stderr")?,
        };
        Ok((
            Self {
                pid,
                child: Mutex::new(child),
                running: AtomicBool::new(true),
            },
            pipes,
        ))
    }

    pub(crate) fn pid(&self) -> u32 {
        self.pid
    }

    /// Waits for the App Server to exit, then stops whatever it left running
    /// in its process group before reaping it. Commands a model started,
    /// including ones sent to the background, must not outlive the server
    /// after a clean exit or a crash any more than after a forced stop.
    pub(crate) async fn wait(&self) -> Result<ExitStatus, String> {
        loop {
            let mut child = self.child.lock().await;
            // `terminate` holds the lock while it signals and reaps, so a
            // cleared flag means nothing here may signal this PID again.
            if !self.running.load(Ordering::Acquire) {
                return Self::reap(&mut child).await;
            }
            match Self::exited(&mut child, self.pid) {
                Ok(false) => {}
                Ok(true) => {
                    // Unreaped, the exited leader still holds its group ID.
                    if self.running.swap(false, Ordering::AcqRel) {
                        crate::process_tree::kill_independent_process(self.pid);
                        crate::process_tree::unregister_independent_child_pid(self.pid);
                    }
                    return Self::reap(&mut child).await;
                }
                Err(_) => {
                    let status = Self::reap(&mut child).await;
                    self.finish_tracking();
                    return status;
                }
            }
            drop(child);
            tokio::time::sleep(EXIT_POLL).await;
        }
    }

    fn exited(child: &mut Child, pid: u32) -> std::io::Result<bool> {
        #[cfg(unix)]
        {
            let _ = child;
            crate::process_tree::exited_unreaped(pid)
        }
        #[cfg(windows)]
        {
            let _ = pid;
            child.try_wait().map(|status| status.is_some())
        }
    }

    async fn reap(child: &mut Child) -> Result<ExitStatus, String> {
        child
            .wait()
            .await
            .map_err(|error| format!("Failed waiting for Codex App Server: {error}"))
    }

    pub(crate) async fn terminate(&self) {
        // Keep the child unreaped, and so its PID and group ID ours, while
        // they are signalled.
        let mut child = self.child.lock().await;
        if !self.running.swap(false, Ordering::AcqRel) {
            return;
        }
        crate::process_tree::kill_independent_process(self.pid);
        let _ = child.kill().await;
        let _ = tokio::time::timeout(Duration::from_secs(2), child.wait()).await;
        crate::process_tree::unregister_independent_child_pid(self.pid);
    }

    fn finish_tracking(&self) {
        if self.running.swap(false, Ordering::AcqRel) {
            crate::process_tree::unregister_independent_child_pid(self.pid);
        }
    }
}

impl Drop for OwnedProcess {
    fn drop(&mut self) {
        if self.running.swap(false, Ordering::AcqRel) {
            crate::process_tree::kill_independent_process(self.pid);
            crate::process_tree::unregister_independent_child_pid(self.pid);
        }
    }
}

pub(crate) fn prepare_isolated_command(
    resolved: &crate::deps::ResolvedCommand,
    codex_home: &Path,
    cwd: &Path,
) -> Result<std::process::Command, String> {
    let mut command =
        resolved.canonical_command(["app-server", "--listen", "stdio://", "--strict-config"])?;
    command
        .current_dir(cwd)
        .env("CODEX_HOME", codex_home)
        .env("PATH", crate::env::full_path());
    for key in SECRET_ENVIRONMENT_KEYS {
        command.env_remove(key);
    }
    Ok(command)
}

pub(crate) async fn capture_stderr(mut stderr: ChildStderr) -> Vec<String> {
    const LIMIT: usize = 4 * 1024 * 1024;
    const TAIL_LINES: usize = 50;
    let mut tail = std::collections::VecDeque::new();
    let mut reader = tokio::io::BufReader::new(&mut stderr);
    let mut total = 0usize;
    while let Ok(Some(record)) =
        crate::pipeline::logging::next_bounded_line(&mut reader, 256 * 1024).await
    {
        total = total.saturating_add(record.text.len());
        if total > LIMIT {
            continue;
        }
        let line = if record.truncated {
            format!("{}… [line truncated]", record.text)
        } else {
            record.text
        };
        if !line.trim().is_empty() {
            if tail.len() == TAIL_LINES {
                tail.pop_front();
            }
            tail.push_back(line);
        }
    }
    tail.into_iter().collect()
}

#[cfg(all(test, unix))]
mod tests {
    use super::OwnedProcess;
    use std::time::Duration;
    use tokio::io::{AsyncBufReadExt as _, BufReader};

    fn process_is_running(pid: u32) -> bool {
        (unsafe { libc::kill(pid as i32, 0) == 0 })
            || std::io::Error::last_os_error().raw_os_error() == Some(libc::EPERM)
    }

    /// Starts a stand-in server that leaves a background command in its
    /// process group, the way a model's `cmd &` would, then ends with `end`.
    async fn server_leaving_a_command(end: &str) -> (OwnedProcess, u32) {
        let mut command = std::process::Command::new("/bin/sh");
        command.args(["-c", &format!("sleep 30 & printf '%s\\n' \"$!\"; {end}")]);
        let (process, pipes) = OwnedProcess::spawn(command).unwrap();
        let mut line = String::new();
        BufReader::new(pipes.stdout)
            .read_line(&mut line)
            .await
            .unwrap();
        (process, line.trim().parse().unwrap())
    }

    async fn assert_stopped(descendant: u32) {
        for _ in 0..80 {
            if !process_is_running(descendant) {
                return;
            }
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
        panic!("the server's background command outlived it");
    }

    #[tokio::test]
    async fn a_clean_exit_stops_commands_the_server_left_running() {
        let (process, descendant) = server_leaving_a_command("exit 0").await;
        let status = process.wait().await.unwrap();
        assert!(status.success());
        assert_stopped(descendant).await;
        // Already reaped and swept: neither call signals the old PID again.
        process.terminate().await;
        assert!(process.wait().await.unwrap().success());
    }

    #[tokio::test]
    async fn a_crash_stops_commands_the_server_left_running() {
        let (process, descendant) = server_leaving_a_command("kill -9 $$").await;
        let status = process.wait().await.unwrap();
        assert!(!status.success());
        assert_stopped(descendant).await;
    }

    #[tokio::test]
    async fn waiting_does_not_stop_a_server_that_is_still_running() {
        let (process, descendant) = server_leaving_a_command("wait").await;
        let waited = tokio::time::timeout(Duration::from_millis(200), process.wait()).await;
        assert!(waited.is_err());
        assert!(process_is_running(process.pid()));
        assert!(process_is_running(descendant));
        process.terminate().await;
        assert_stopped(descendant).await;
    }
}
