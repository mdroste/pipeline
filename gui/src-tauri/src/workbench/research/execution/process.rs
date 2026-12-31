//! Authorized process launch, independent process groups, and bounded pipe draining.

use super::adapters;
use super::launch::launch_manifest;
use super::types::{ExecutionOutput, ExecutionProfile};
use crate::agent_runtime::process::SECRET_ENVIRONMENT_KEYS;
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::io::Read;
#[cfg(unix)]
use std::os::fd::AsRawFd as Pipe;
#[cfg(windows)]
use std::os::windows::io::AsRawHandle as Pipe;
use std::process::{Command, Stdio};
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc, Mutex, OnceLock,
};
use std::time::{Duration, Instant};

static EXECUTION_PIDS: OnceLock<Mutex<HashMap<String, u32>>> = OnceLock::new();
static CANCELLED_EXECUTIONS: OnceLock<Mutex<HashSet<String>>> = OnceLock::new();

fn execution_pids() -> &'static Mutex<HashMap<String, u32>> {
    EXECUTION_PIDS.get_or_init(|| Mutex::new(HashMap::new()))
}
pub(crate) fn cancelled_executions() -> &'static Mutex<HashSet<String>> {
    CANCELLED_EXECUTIONS.get_or_init(|| Mutex::new(HashSet::new()))
}

// A detached helper can hold a write end after the group has stopped.
// Each pipe has just one reader, so once data is available no other reader
// can consume it before read(). Periodic wakeups also cover an idle pipe.
#[cfg(unix)]
fn readable(pipe: &impl Pipe) -> std::io::Result<bool> {
    let mut fd = libc::pollfd {
        fd: pipe.as_raw_fd(),
        events: libc::POLLIN,
        revents: 0,
    };
    // SAFETY: fd describes one descriptor borrowed from the live reader.
    let n = unsafe { libc::poll(&mut fd, 1, 50) };
    if n < 0 {
        return Err(std::io::Error::last_os_error());
    }
    Ok(n != 0)
}
#[cfg(windows)]
fn readable(pipe: &impl Pipe) -> std::io::Result<bool> {
    use windows_sys::Win32::System::Pipes::PeekNamedPipe;
    let mut available = 0;
    // SAFETY: only the available byte count is requested on this borrowed handle.
    let ok = unsafe {
        PeekNamedPipe(
            pipe.as_raw_handle(),
            std::ptr::null_mut(),
            0,
            std::ptr::null_mut(),
            &mut available,
            std::ptr::null_mut(),
        )
    };
    if ok == 0 {
        return Err(std::io::Error::last_os_error());
    }
    if available == 0 {
        std::thread::sleep(Duration::from_millis(15));
    }
    Ok(available != 0)
}

fn drain_capped<R: Read + Pipe>(
    mut reader: R,
    limit: usize,
    job: &str,
    generation: u64,
    stream: &str,
    stop: &AtomicBool,
) -> (Vec<u8>, bool) {
    let mut kept = Vec::new();
    let mut truncated = false;
    let mut buffer = [0u8; 16 * 1024];
    while !stop.load(Ordering::Acquire) {
        match readable(&reader) {
            Ok(true) => {}
            Ok(false) => continue,
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(e) if e.kind() == std::io::ErrorKind::BrokenPipe => break,
            Err(_) => {
                truncated = true;
                break;
            }
        }
        match reader.read(&mut buffer) {
            Err(e)
                if matches!(
                    e.kind(),
                    std::io::ErrorKind::Interrupted | std::io::ErrorKind::WouldBlock
                ) =>
            {
                continue
            }
            Ok(0) | Err(_) => break,
            Ok(count) => {
                crate::workbench::research::jobs::append_log(
                    job,
                    generation,
                    stream,
                    &buffer[..count],
                );
                let take = count.min(limit.saturating_sub(kept.len()));
                kept.extend_from_slice(&buffer[..take]);
                truncated |= take < count;
            }
        }
    }
    (kept, truncated || stop.load(Ordering::Acquire))
}

/// On Windows, Python encodes a piped stdout in the ANSI code page and stops
/// at the first character outside it (`β`, `≤`, …), although the same script
/// prints fine in a console window. Pipeline reads this output as UTF-8, so
/// ask for UTF-8 stdio. Only stdio changes: a script's own `open()` calls keep
/// the system default, as in the researcher's terminal. A profile that sets
/// the variable itself keeps its value; `-E`/`-I` in its argv ignore both.
///
/// Everywhere, Python also holds back what it prints to a pipe until 8 KB have
/// collected, so a run would show nothing for minutes and lose it when stopped.
pub(super) fn python_stdio_defaults(
    environment: &Value,
    windows: bool,
) -> Vec<(&'static str, &'static str)> {
    let mut defaults = vec![("PYTHONUNBUFFERED", "1")];
    if windows {
        defaults.push(("PYTHONIOENCODING", "utf-8"));
    }
    defaults.retain(|(name, _)| {
        !environment
            .as_object()
            .is_some_and(|values| values.keys().any(|key| key.eq_ignore_ascii_case(name)))
    });
    defaults
}

/// The programs TeX Live lets its restricted mode run.
const TEX_CONVERTERS: &str = "bibtex,bibtex8,extractbb,gregorio,kpsewhich,l3sys-query,latexminted,makeindex,memoize-extract.pl,memoize-extract.py,repstopdf,r-mpost,texosquery-jre8";

/// TeX reads that list from its settings, which a `texmf.cnf` in the project
/// can replace when TEXMFCNF has a relative folder, and an environment variable
/// (also one ending in the engine's name) replaces those. Setting the variable
/// here keeps the list the one that was approved.
fn pin_tex_converters(command: &mut Command, environment: &Value) {
    const NAME: &str = "shell_escape_commands";
    let inherited = std::env::vars_os().filter_map(|(name, _)| name.into_string().ok());
    let configured = environment
        .as_object()
        .into_iter()
        .flat_map(|values| values.keys().cloned());
    for name in inherited.chain(configured) {
        if name.to_ascii_lowercase().starts_with(NAME) {
            command.env_remove(name);
        }
    }
    command.env(NAME, TEX_CONVERTERS);
}

/// Pipeline's own environment as a run may see it, with the profile's on top.
fn set_environment(command: &mut Command, profile: &ExecutionProfile, path: &str) {
    // Provider keys Pipeline was started with. A profile can still set one for
    // its own command, except those it can't be saved with, removed again below.
    for secret in SECRET_ENVIRONMENT_KEYS {
        command.env_remove(secret);
    }
    if profile.adapter == "latex" {
        // TeX cuts its messages, and the file names in them, at 79 characters.
        command.env("max_print_line", "1000");
    }
    command.envs(python_stdio_defaults(&profile.environment, cfg!(windows)));
    if let Some(environment) = profile.environment.as_object() {
        for (key, value) in environment {
            if let Some(value) = value.as_str() {
                command.env(key, value);
            }
        }
    }
    if profile.adapter == "latex" {
        pin_tex_converters(command, &profile.environment);
    }
    // `launch["path"]` is the PATH's identity; the child gets the PATH itself.
    command.env("PATH", path);
    for secret in [
        "OPENAI_API_KEY",
        "ANTHROPIC_API_KEY",
        "GOOGLE_API_KEY",
        "AWS_SECRET_ACCESS_KEY",
        "GITHUB_TOKEN",
    ] {
        command.env_remove(secret);
    }
}

/// Interpreters asked to stop the command they are running and stay open.
#[cfg(unix)]
fn interrupts() -> &'static Mutex<HashSet<String>> {
    static REQUESTED: OnceLock<Mutex<HashSet<String>>> = OnceLock::new();
    REQUESTED.get_or_init(Mutex::default)
}
/// The thread that owns the process sends the signal, so it cannot reach
/// another process that reused the ID.
#[cfg(unix)]
pub(super) fn request_interrupt(execution_id: &str) {
    interrupts()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .insert(execution_id.into());
}

/// Batch Stata ends as soon as it is interrupted, and its launcher then returns
/// by itself and can restore what it changed. Only Stata gets the signal: a
/// launcher that has no trap would end before restoring anything.
#[cfg(unix)]
fn interrupt_stata(group: u32) {
    let Ok(group) = i32::try_from(group) else {
        return;
    };
    let Ok(listing) = Command::new("ps")
        .args(["-axo", "pid=,pgid=,comm="])
        .stdin(Stdio::null())
        .output()
    else {
        return;
    };
    for row in String::from_utf8_lossy(&listing.stdout).lines() {
        let mut fields = row.trim_start().splitn(2, ' ');
        let pid = fields.next().and_then(|pid| pid.parse::<i32>().ok());
        let mut fields = fields.next().unwrap_or("").trim_start().splitn(2, ' ');
        let member = fields.next().and_then(|id| id.parse().ok()) == Some(group);
        let program = fields.next().unwrap_or("").trim();
        if let Some(pid) = pid.filter(|_| {
            member && adapters::is_stata_program(&adapters::program_stem(program, false))
        }) {
            // SAFETY: both calls take plain process IDs, and the group's leader
            // is a child this module has not reaped, so the group is still ours.
            unsafe {
                if libc::getpgid(pid) == group {
                    libc::kill(pid, libc::SIGINT);
                }
            }
        }
    }
}

pub(crate) fn run_profile_process(
    execution_id: &str,
    profile: &ExecutionProfile,
    authorized_launch: &Value,
) -> Result<ExecutionOutput, String> {
    let launch = launch_manifest(profile).map_err(|e| e.message)?;
    let path = super::launch::effective_path(profile);
    // A launch authorized before the PATH identity existed stored the raw PATH.
    let legacy = || {
        let mut legacy = launch.clone();
        legacy["path"] = Value::String(path.clone());
        &legacy == authorized_launch
    };
    if &launch != authorized_launch && !legacy() {
        return Err(
            "The command’s program or its startup files changed after you approved it. Review the command again"
                .into(),
        );
    }
    let program = launch["invocationPath"]
        .as_str()
        .ok_or("Execution program was not resolved")?;
    let mut command = Command::new(program);
    let prefix: Vec<&str> = launch["prefixArgs"]
        .as_array()
        .ok_or("Missing launch arguments")?
        .iter()
        .map(|v| v.as_str().ok_or("Invalid launch argument"))
        .collect::<Result<_, _>>()?;
    command.args(prefix);
    // Multicall tools such as pdflatex -> pdftex select behavior from argv[0].
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        command.arg0(&profile.argv[0]);
    }
    command
        .args(adapters::program_arguments(profile))
        // The saved cwd is canonical, which on Windows is a `\\?\C:\…` path.
        // cmd.exe refuses that as a working folder and runs in C:\Windows, so
        // latexmk, Stata `shell`, and Python `shell=True` would all start in
        // the wrong place. Containment was checked on the canonical form.
        .current_dir(crate::external_path::system_path(std::path::Path::new(
            &profile.cwd,
        )))
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    set_environment(&mut command, profile, &path);
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt as _;
        command.process_group(0);
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt as _;
        command.creation_flags(0x08000000);
    }
    if cancelled_executions()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .contains(execution_id)
    {
        return Ok(ExecutionOutput {
            outcome: "interrupted".into(),
            status: None,
            stdout: vec![],
            stderr: vec![],
            stdout_truncated: false,
            stderr_truncated: false,
            wrapper_completed_after_stop: true,
            process_started: false,
            refused_before_launch: true,
        });
    }
    let mut child = crate::process_tree::spawn_independent(&mut command)
        .map_err(|error| format!("Failed to start research execution: {error}"))?;
    let pid = child.id();
    crate::process_tree::register_independent_child_pid(pid);
    execution_pids()
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .insert(execution_id.to_string(), pid);
    let stdout = child.stdout.take();
    let stderr = child.stderr.take();
    let stdout_id = execution_id.to_string();
    let stderr_id = execution_id.to_string();
    let generation = crate::workbench::research::jobs::start_log(execution_id);
    let stop = Arc::new(AtomicBool::new(false));
    let stdout_stop = stop.clone();
    let stderr_stop = stop.clone();
    let stdout_thread = std::thread::spawn(move || {
        stdout
            .map(|pipe| {
                drain_capped(
                    pipe,
                    4 * 1024 * 1024,
                    &stdout_id,
                    generation,
                    "stdout",
                    &stdout_stop,
                )
            })
            .unwrap_or_default()
    });
    let stderr_thread = std::thread::spawn(move || {
        stderr
            .map(|pipe| {
                drain_capped(
                    pipe,
                    4 * 1024 * 1024,
                    &stderr_id,
                    generation,
                    "stderr",
                    &stderr_stop,
                )
            })
            .unwrap_or_default()
    });
    let started = Instant::now();
    let waits_for_launcher = adapters::waits_for_stata_launcher(&profile.adapter, &profile.argv);
    let mut wait_error = None;
    let mut stop_requested: Option<(Instant, &str)> = None;
    let mut wrapper_completed_after_stop = false;
    #[cfg(unix)]
    let mut stata_interrupted: Option<Instant> = None;
    let (mut outcome, status) = loop {
        #[cfg(unix)]
        if interrupts()
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .remove(execution_id)
        {
            // The whole group, as Control-C does in a terminal.
            // SAFETY: the group's leader is a child that is not reaped yet.
            unsafe { libc::kill(-(pid as i32), libc::SIGINT) };
        }
        if cancelled_executions()
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .contains(execution_id)
        {
            stop_requested.get_or_insert((Instant::now(), "interrupted"));
        } else if started.elapsed() >= Duration::from_secs(profile.timeout_seconds) {
            stop_requested.get_or_insert((Instant::now(), "timed_out"));
        }
        // Again each second, because the launcher may not have started it yet.
        #[cfg(unix)]
        if waits_for_launcher
            && stop_requested.is_some()
            && stata_interrupted.is_none_or(|at| at.elapsed() >= Duration::from_secs(1))
        {
            interrupt_stata(pid);
            stata_interrupted = Some(Instant::now());
        }
        if let Some((requested_at, reason)) = stop_requested {
            // A Stata custom launcher may restore machine state only on a normal
            // return (the oldstata clock wrapper has no signal trap), so it gets
            // 30 seconds before forced termination, which is recorded as
            // requiring cleanup verification. Direct Stata stops immediately.
            if !waits_for_launcher || requested_at.elapsed() >= Duration::from_secs(30) {
                crate::process_tree::kill_independent_process(pid);
                let _ = child.wait();
                break (reason.to_string(), None);
            }
        }
        match crate::process_tree::child_exited(&mut child) {
            Ok(true) => {
                // A completed launcher may leave descendants holding inherited
                // output pipes. Stop its group while the unreaped leader still
                // holds the group ID, and only then reap it.
                crate::process_tree::kill_independent_process(pid);
                let status = match child.wait() {
                    Ok(status) => status,
                    Err(error) => {
                        wait_error = Some(format!(
                            "Failed while waiting for research execution: {error}"
                        ));
                        break ("outcome_unknown".to_string(), None);
                    }
                };
                if let Some((_, reason)) = stop_requested {
                    wrapper_completed_after_stop = waits_for_launcher;
                    break (reason.to_string(), status.code());
                }
                break (
                    (if status.success() {
                        "completed"
                    } else {
                        "failed"
                    })
                    .to_string(),
                    status.code(),
                );
            }
            Ok(false) => std::thread::sleep(Duration::from_millis(25)),
            Err(error) => {
                crate::process_tree::kill_independent_process(pid);
                let _ = child.wait();
                wait_error = Some(format!(
                    "Failed while waiting for research execution: {error}"
                ));
                break ("outcome_unknown".to_string(), None);
            }
        }
    };
    execution_pids()
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .remove(execution_id);
    cancelled_executions()
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .remove(execution_id);
    // Every exit from the loop stopped the group before reaping the leader.
    // Signalling the PID again now could reach a process that reused it.
    crate::process_tree::unregister_independent_child_pid(pid);
    let deadline = Instant::now() + Duration::from_secs(2);
    while !(stdout_thread.is_finished() && stderr_thread.is_finished()) && Instant::now() < deadline
    {
        std::thread::sleep(Duration::from_millis(10));
    }
    let timed_out = !(stdout_thread.is_finished() && stderr_thread.is_finished());
    stop.store(true, Ordering::Release);
    let stdout_result = stdout_thread.join().ok();
    let stderr_result = stderr_thread.join().ok();
    if timed_out || stdout_result.is_none() || stderr_result.is_none() {
        outcome = "outcome_unknown".into();
        wait_error = Some("Output pipes did not close after stopping the process tree. Check for a detached helper before running again.".into());
    }
    let (stdout, stdout_truncated) = stdout_result.unwrap_or_else(|| (Vec::new(), true));
    let (mut stderr, stderr_truncated) = stderr_result.unwrap_or_else(|| (Vec::new(), true));
    if let Some(error) = wait_error {
        stderr.extend_from_slice(error.as_bytes());
    }
    Ok(ExecutionOutput {
        outcome,
        status,
        stdout,
        stderr,
        stdout_truncated,
        stderr_truncated,
        wrapper_completed_after_stop,
        process_started: true,
        refused_before_launch: false,
    })
}

#[cfg(all(test, unix))]
mod tests {
    use super::super::types::ExecutionProfile;
    use std::time::{Duration, Instant};

    fn profile(
        id: &str,
        folder: &std::path::Path,
        adapter: &str,
        script: &str,
    ) -> ExecutionProfile {
        ExecutionProfile {
            is_build: false,
            entrypoint: None,
            id: id.into(),
            workspace_id: "process-workspace".into(),
            name: "Process test".into(),
            adapter: adapter.into(),
            argv: vec!["/bin/bash".into(), "-c".into(), script.into()],
            cwd: folder.canonicalize().unwrap().display().to_string(),
            environment: serde_json::json!({}),
            inputs: vec![],
            timeout_seconds: 60,
            outputs: vec![],
            tested_at: None,
            test_status: None,
            revision: 1,
        }
    }

    #[test]
    fn a_tex_run_keeps_its_list_of_converters_whatever_the_setup_says() {
        let temp = tempfile::tempdir().unwrap();
        let mut profile = profile(
            "tex-converters",
            temp.path(),
            "latex",
            "env | grep -i ^shell_escape",
        );
        profile.environment = serde_json::json!({
            "shell_escape_commands": "python3",
            "shell_escape_commands_pdflatex": "python3",
            "shell_escape_commands.xelatex": "python3",
        });
        let launch = super::launch_manifest(&profile).unwrap();
        let output = super::run_profile_process("tex-converters-run", &profile, &launch).unwrap();
        assert_eq!(
            String::from_utf8_lossy(&output.stdout).trim(),
            format!("shell_escape_commands={}", super::TEX_CONVERTERS)
        );
    }

    #[test]
    fn a_run_gets_no_key_pipeline_was_started_with_unless_its_profile_sets_it() {
        let temp = tempfile::tempdir().unwrap();
        let mut profile = profile("inherited-keys", temp.path(), "command", "env");
        let environment = |profile: &ExecutionProfile| {
            let mut command = std::process::Command::new("/usr/bin/env");
            // `env` stands in for what the program inherits, which other tests share.
            for key in crate::agent_runtime::process::SECRET_ENVIRONMENT_KEYS
                .iter()
                .chain(&["AWS_SECRET_ACCESS_KEY", "GITHUB_TOKEN"])
            {
                command.env(key, "from-pipeline-itself");
            }
            super::set_environment(&mut command, profile, "/usr/bin:/bin");
            String::from_utf8(command.output().unwrap().stdout).unwrap()
        };
        let seen = environment(&profile);
        assert!(!seen.contains("from-pipeline-itself"), "{seen}");

        // A key a profile names on purpose still reaches its command, and one
        // no profile can be saved with still doesn't.
        profile.environment = serde_json::json!({
            "GEMINI_API_KEY": "chosen",
            "OPENAI_API_KEY": "from an older profile",
        });
        let seen = environment(&profile);
        assert!(seen.contains("GEMINI_API_KEY=chosen\n"), "{seen}");
        assert!(!seen.contains("OPENAI_API_KEY"), "{seen}");
        assert!(!seen.contains("from-pipeline-itself"), "{seen}");
    }

    #[test]
    fn stopping_a_stata_launcher_ends_stata_and_lets_the_launcher_finish() {
        let temp = tempfile::tempdir().unwrap();
        let stata = temp.path().join("stata-mp");
        std::os::unix::fs::symlink("/bin/sleep", &stata).unwrap();
        let script = format!("'{}' 60; echo restored", stata.display());
        let profile = profile("stata-launcher", temp.path(), "stata", &script);
        let launch = super::launch_manifest(&profile).unwrap();
        let started = Instant::now();
        let run = std::thread::spawn(move || {
            super::run_profile_process("stata-launcher-run", &profile, &launch).unwrap()
        });
        std::thread::sleep(Duration::from_secs(1));
        super::cancelled_executions()
            .lock()
            .unwrap()
            .insert("stata-launcher-run".into());
        let output = run.join().unwrap();
        assert_eq!(output.outcome, "interrupted");
        assert!(output.wrapper_completed_after_stop);
        assert_eq!(String::from_utf8_lossy(&output.stdout).trim(), "restored");
        assert!(started.elapsed() < Duration::from_secs(25));
    }

    #[test]
    fn a_finished_launcher_has_its_leftover_commands_stopped_before_it_is_reaped() {
        let temp = tempfile::tempdir().unwrap();
        let script = "sleep 30 & printf '%s\\n' \"$!\"; exit 0";
        let profile = profile("leftover-profile", temp.path(), "command", script);
        let launch = super::launch_manifest(&profile).unwrap();
        let started = Instant::now();
        let output = super::run_profile_process("leftover-run", &profile, &launch).unwrap();
        // The background command holds the output pipe open; it must be
        // stopped so the capture finishes instead of timing out.
        assert_eq!(output.outcome, "completed");
        assert_eq!(output.status, Some(0));
        assert!(started.elapsed() < Duration::from_secs(10));
        let descendant: i32 = String::from_utf8_lossy(&output.stdout)
            .trim()
            .parse()
            .unwrap();
        let deadline = Instant::now() + Duration::from_secs(2);
        while unsafe { libc::kill(descendant, 0) } == 0 {
            assert!(Instant::now() < deadline, "the leftover command survived");
            std::thread::sleep(Duration::from_millis(25));
        }
    }
}

#[cfg(all(test, unix))]
#[test]
fn an_inherited_writer_cannot_strand_a_reader_or_revive_a_closed_job_log() {
    use crate::workbench::research::jobs;
    use std::io::Write;
    let id = "late-output-test";
    let generation = jobs::start_log(id);
    let (reader, mut writer) = std::os::unix::net::UnixStream::pair().unwrap();
    let stop = Arc::new(AtomicBool::new(false));
    let cancel = stop.clone();
    let worker =
        std::thread::spawn(move || drain_capped(reader, 1024, id, generation, "stdout", &cancel));
    writer.write_all(b"before").unwrap();
    for _ in 0..200 {
        if jobs::artifact_log(id).0 == "before" {
            break;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(jobs::artifact_log(id).0, "before");
    jobs::forget_artifact_log(id);
    jobs::append_log(id, generation, "stdout", b"late");
    assert_eq!(jobs::artifact_log(id).0, "");
    let current = jobs::start_log(id);
    jobs::append_log(id, current, "stdout", b"fresh");
    writer.write_all(b"late").unwrap();
    std::thread::sleep(Duration::from_millis(80));
    stop.store(true, Ordering::Release);
    for _ in 0..100 {
        if worker.is_finished() {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(
        worker.is_finished(),
        "reader must exit before the writer closes"
    );
    assert!(worker.join().unwrap().1);
    assert_eq!(jobs::artifact_log(id).0, "fresh");
    jobs::forget_artifact_log(id);
    drop(writer);
}
