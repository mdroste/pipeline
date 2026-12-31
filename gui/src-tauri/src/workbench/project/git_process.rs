//! Path normalization and bounded capture for prepared Git commands.

use super::{err, WorkbenchError, WorkbenchResult};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// Canonical Windows roots are verbatim (`\\?\C:\…`); Git for Windows takes
/// the equivalent drive or UNC form as an argument and working directory.
pub(super) fn git_path(path: &Path) -> PathBuf {
    let text = path.to_string_lossy();
    if cfg!(windows) {
        if let Some(rest) = text.strip_prefix(r"\\?\UNC\") {
            return PathBuf::from(format!(r"\\{rest}"));
        }
        if let Some(rest) = text.strip_prefix(r"\\?\") {
            return PathBuf::from(rest);
        }
    }
    path.to_path_buf()
}

/// Bytes of standard error, and by default of standard output, a captured Git
/// process may print.
const GIT_OUTPUT_LIMIT: u64 = 2 * 1024 * 1024;

/// How long a captured Git process may run, what can stop it early, and how much
/// it may print.
pub(super) struct GitLimits<'a> {
    pub(super) timeout: Duration,
    pub(super) cancel: Option<&'a std::sync::atomic::AtomicBool>,
    pub(super) max_output: u64,
    /// Past `max_output`, stop Git and return the bytes before the limit
    /// instead of failing.
    pub(super) keep_prefix: bool,
}
impl Default for GitLimits<'_> {
    fn default() -> Self {
        Self {
            timeout: Duration::from_secs(30),
            cancel: None,
            max_output: GIT_OUTPUT_LIMIT,
            keep_prefix: false,
        }
    }
}
/// Runs a prepared Git command in `root` with bounded, file-backed capture.
pub(super) fn capture_git(
    command: std::process::Command,
    root: &Path,
    limits: GitLimits<'_>,
) -> WorkbenchResult<Vec<u8>> {
    let (max_output, keep_prefix) = (limits.max_output, limits.keep_prefix);
    let (status, mut bytes, error) = run(command, root, limits)?;
    // `None` is Git stopped at `max_output`, which the caller asked for.
    if status.is_some_and(|status| !status.success()) {
        let mut message = printed(error)?;
        // Some refusals, such as "nothing to commit", only reach stdout.
        if message.trim().is_empty() {
            message = String::from_utf8_lossy(&bytes[..bytes.len().min(8192)]).into_owned();
        }
        return Err(WorkbenchError::invalid(format!(
            "Git task setup failed: {message}"
        )));
    }
    if bytes.len() as u64 > max_output {
        if !keep_prefix {
            return Err(WorkbenchError::invalid("Git metadata exceeds its limit"));
        }
        bytes.truncate(max_output as usize);
    }
    Ok(bytes)
}

/// How a Git process whose exit code is part of its answer ended.
pub(super) struct GitExit {
    /// None when the process ended without a code, such as from a signal.
    pub(super) code: Option<i32>,
    pub(super) stdout: Vec<u8>,
    pub(super) stderr: String,
}

/// `capture_git` for a command such as `git merge-file`, which exits with the
/// number of conflicts it marked: a code other than 0 is not a failure here.
/// Output past `max_output` is an error, whatever `keep_prefix` says.
pub(super) fn capture_git_exit(
    command: std::process::Command,
    root: &Path,
    limits: GitLimits<'_>,
) -> WorkbenchResult<GitExit> {
    let limits = GitLimits {
        keep_prefix: false,
        ..limits
    };
    let (status, stdout, error) = run(command, root, limits)?;
    Ok(GitExit {
        code: status.and_then(|status| status.code()),
        stdout,
        stderr: printed(error)?,
    })
}

/// Up to 8 KiB of what Git printed to `error`. A hook may print any bytes, and
/// the limit can split a character.
fn printed(error: std::fs::File) -> WorkbenchResult<String> {
    let mut raw = Vec::new();
    error.take(8192).read_to_end(&mut raw).map_err(err)?;
    Ok(String::from_utf8_lossy(&raw).into_owned())
}

/// Runs `command` to its end, or until a limit stops it. Returns its status,
/// None when it was stopped at `max_output` as `keep_prefix` allows, then up
/// to one byte past `max_output` of standard output, and standard error.
fn run(
    mut command: std::process::Command,
    root: &Path,
    limits: GitLimits<'_>,
) -> WorkbenchResult<(Option<std::process::ExitStatus>, Vec<u8>, std::fs::File)> {
    use std::process::Stdio;
    command.current_dir(git_path(root)).stdin(Stdio::null());
    // File-backed capture cannot block behind inherited pipes. Independent owner:
    // Workflow cancellation never receives this PID.
    let out = tempfile::tempfile().map_err(err)?;
    let error = tempfile::tempfile().map_err(err)?;
    command
        .stdout(out.try_clone().map_err(err)?)
        .stderr(error.try_clone().map_err(err)?);
    crate::process::configure_isolation(&mut command);
    let mut child = command.spawn().map_err(err)?;
    let pid = child.id();
    crate::process_tree::register_independent_child_pid(pid);
    let started = Instant::now();
    let mut wait = Duration::from_millis(1);
    let result = loop {
        let printed = out.metadata().map_err(err)?.len();
        if error.metadata().map_err(err)?.len() > GIT_OUTPUT_LIMIT
            || (printed > limits.max_output && !limits.keep_prefix)
        {
            break Err(WorkbenchError::invalid(
                "Git output exceeded its bounded capture limit",
            ));
        }
        if printed > limits.max_output {
            break Ok(false);
        }
        match crate::process_tree::child_exited(&mut child) {
            Ok(true) => break Ok(true),
            Ok(false)
                if limits
                    .cancel
                    .is_some_and(|cancel| cancel.load(std::sync::atomic::Ordering::Relaxed)) =>
            {
                break Err(WorkbenchError::invalid("Stopped before Git finished."));
            }
            Ok(false) if started.elapsed() < limits.timeout => {
                std::thread::sleep(wait);
                wait = (wait * 2).min(Duration::from_millis(25));
            }
            Ok(false) => {
                break Err(WorkbenchError::invalid(
                    "Git operation timed out; inspect task state before retrying",
                ))
            }
            Err(e) => break Err(err(e)),
        }
    };
    // Stop descendants even after leader exit, while the leader that is not yet
    // reaped keeps its ID theirs. Kill the leader directly too, so a job that
    // could not be terminated never turns a timeout into an unbounded wait.
    crate::process_tree::kill_independent_process(pid);
    let _ = child.kill();
    let ended = child.wait();
    crate::process_tree::unregister_independent_child_pid(pid);
    let status = if result? {
        Some(ended.map_err(err)?)
    } else {
        None
    };
    use std::io::{Seek, SeekFrom};
    let mut out = out;
    let mut error = error;
    out.seek(SeekFrom::Start(0)).map_err(err)?;
    error.seek(SeekFrom::Start(0)).map_err(err)?;
    let mut bytes = Vec::new();
    out.take(limits.max_output + 1)
        .read_to_end(&mut bytes)
        .map_err(err)?;
    Ok((status, bytes, error))
}

#[cfg(all(test, unix))]
mod tests;
