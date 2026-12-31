//! Process-tree ownership. Review scopes and independent children remain separate.
mod scoped_child;
pub(crate) use scoped_child::{spawn_scoped, ChildRegistration, ScopedChild};
#[cfg(windows)]
pub(crate) static CHILD_JOBS: std::sync::Mutex<Vec<(u32, usize)>> =
    std::sync::Mutex::new(Vec::new());

#[cfg(windows)]
mod windows_spawn;

/// Minimal Win32 Job Object bindings. Keeping them here avoids making the
/// platform-neutral build depend on a large Windows bindings crate.
#[cfg(windows)]
mod windows_job {
    use std::ffi::c_void;

    type Handle = *mut c_void;
    const JOB_OBJECT_EXTENDED_LIMIT_INFORMATION_CLASS: i32 = 9;
    const JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE: u32 = 0x0000_2000;
    const PROCESS_TERMINATE: u32 = 0x0001;
    const PROCESS_SET_QUOTA: u32 = 0x0100;
    const PROCESS_QUERY_LIMITED_INFORMATION: u32 = 0x1000;

    #[repr(C)]
    #[derive(Default)]
    struct BasicLimitInformation {
        per_process_user_time_limit: i64,
        per_job_user_time_limit: i64,
        limit_flags: u32,
        minimum_working_set_size: usize,
        maximum_working_set_size: usize,
        active_process_limit: u32,
        affinity: usize,
        priority_class: u32,
        scheduling_class: u32,
    }

    #[repr(C)]
    #[derive(Default)]
    struct IoCounters {
        read_operation_count: u64,
        write_operation_count: u64,
        other_operation_count: u64,
        read_transfer_count: u64,
        write_transfer_count: u64,
        other_transfer_count: u64,
    }

    #[repr(C)]
    #[derive(Default)]
    struct ExtendedLimitInformation {
        basic_limit_information: BasicLimitInformation,
        io_info: IoCounters,
        process_memory_limit: usize,
        job_memory_limit: usize,
        peak_process_memory_used: usize,
        peak_job_memory_used: usize,
    }

    #[link(name = "kernel32")]
    extern "system" {
        fn CreateJobObjectW(attributes: *const c_void, name: *const u16) -> Handle;
        fn SetInformationJobObject(
            job: Handle,
            info_class: i32,
            info: *const c_void,
            length: u32,
        ) -> i32;
        fn AssignProcessToJobObject(job: Handle, process: Handle) -> i32;
        fn TerminateJobObject(job: Handle, exit_code: u32) -> i32;
        fn TerminateProcess(process: Handle, exit_code: u32) -> i32;
        fn OpenProcess(access: u32, inherit: i32, process_id: u32) -> Handle;
        fn CloseHandle(handle: Handle) -> i32;
    }

    pub fn assign(process_id: u32) -> std::io::Result<usize> {
        unsafe {
            let job = CreateJobObjectW(std::ptr::null(), std::ptr::null());
            if job.is_null() {
                return Err(std::io::Error::last_os_error());
            }
            let mut info = ExtendedLimitInformation::default();
            info.basic_limit_information.limit_flags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
            if SetInformationJobObject(
                job,
                JOB_OBJECT_EXTENDED_LIMIT_INFORMATION_CLASS,
                (&info as *const ExtendedLimitInformation).cast(),
                std::mem::size_of::<ExtendedLimitInformation>() as u32,
            ) == 0
            {
                let error = std::io::Error::last_os_error();
                CloseHandle(job);
                return Err(error);
            }
            let process = OpenProcess(
                PROCESS_TERMINATE | PROCESS_SET_QUOTA | PROCESS_QUERY_LIMITED_INFORMATION,
                0,
                process_id,
            );
            if process.is_null() || AssignProcessToJobObject(job, process) == 0 {
                let error = std::io::Error::last_os_error();
                if !process.is_null() {
                    CloseHandle(process);
                }
                CloseHandle(job);
                return Err(error);
            }
            CloseHandle(process);
            Ok(job as usize)
        }
    }

    pub fn terminate(handle: usize) {
        unsafe {
            let job = handle as Handle;
            TerminateJobObject(job, 1);
            CloseHandle(job);
        }
    }

    pub fn close(handle: usize) {
        unsafe {
            CloseHandle(handle as Handle);
        }
    }

    pub fn open_process(pid: u32) -> Option<usize> {
        let handle = unsafe { OpenProcess(PROCESS_TERMINATE, 0, pid) };
        (!handle.is_null()).then_some(handle as usize)
    }

    pub fn terminate_process(handle: usize) {
        unsafe {
            TerminateProcess(handle as Handle, 1);
            CloseHandle(handle as Handle);
        }
    }
}

#[cfg(windows)]
pub(crate) fn register_process_job(pid: u32) {
    let mut jobs = CHILD_JOBS.lock().unwrap_or_else(|e| e.into_inner());
    if jobs.iter().any(|(registered, _)| *registered == pid) {
        return;
    }
    if let Ok(handle) = windows_job::assign(pid) {
        jobs.push((pid, handle));
    }
}

/// Research launchers may fork and exit immediately. On Windows create them
/// suspended, capture their job, and only then let their first thread run.
pub(crate) fn spawn_independent(
    command: &mut std::process::Command,
) -> std::io::Result<std::process::Child> {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x08000000 | 0x00000004); // NO_WINDOW | SUSPENDED
        let mut child = command.spawn()?;
        let pid = child.id();
        let setup = windows_job::assign(pid).and_then(|handle| {
            CHILD_JOBS
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .push((pid, handle));
            windows_spawn::resume(pid)
        });
        if let Err(error) = setup {
            // Nothing is allowed to run without reliable tree ownership.
            let _ = child.kill();
            let _ = child.wait();
            unregister_process_job(pid);
            return Err(std::io::Error::new(
                error.kind(),
                format!("Could not establish Windows process cleanup: {error}"),
            ));
        }
        Ok(child)
    }
    #[cfg(not(windows))]
    {
        use std::os::unix::process::CommandExt;
        // Stop interrupts what runs. A program started from an app that was
        // itself put in the background would inherit ignoring that.
        // SAFETY: `signal` may be called between fork and exec.
        unsafe {
            command.pre_exec(|| {
                libc::signal(libc::SIGINT, libc::SIG_DFL);
                Ok(())
            });
        }
        command.spawn()
    }
}

#[cfg(not(windows))]
pub(crate) fn register_process_job(_pid: u32) {}

#[cfg(windows)]
pub(crate) fn unregister_process_job(pid: u32) {
    let mut jobs = CHILD_JOBS.lock().unwrap_or_else(|e| e.into_inner());
    let handles: Vec<usize> = jobs
        .iter()
        .filter(|(registered, _)| *registered == pid)
        .map(|(_, handle)| *handle)
        .collect();
    jobs.retain(|(registered, _)| *registered != pid);
    drop(jobs);
    for handle in handles {
        windows_job::close(handle);
    }
}

#[cfg(not(windows))]
pub(crate) fn unregister_process_job(_pid: u32) {}

/// Releases the job `spawn_independent` registered for a child when the
/// owner is done with it, on every return path. A job left registered leaks
/// its handle, and once Windows reuses the PID it shadows the job of the
/// unrelated process that gets that number.
pub(crate) struct ProcessJobRelease(pub(crate) u32);

impl Drop for ProcessJobRelease {
    fn drop(&mut self) {
        if self.0 > 0 {
            unregister_process_job(self.0);
        }
    }
}

/// Register a child process PID so it can be killed on cancel. Also attributes
/// the PID to the current pass (if any) for per-pass cancellation.
pub fn register_child_pid(pid: u32) {
    // Callers already skip pid 0 (spawn without a real id), but guard here
    // too so kill_all_children never signals pid 0 / process group 0.
    if pid == 0 {
        return;
    }
    crate::run_scope::current().register_child(pid, crate::run_scope::current_pass());
}

/// Unregister a child process PID after it exits.
pub fn unregister_child_pid(pid: u32) {
    crate::run_scope::forget_child_everywhere(pid);
}

/// Register a managed-engine installer child for Windows job-object tracking
/// only. Installs run outside any pipeline run and own their kill path
/// (`engines::cancel_install`); they must never enter a run scope, where the
/// end or cancellation of an unrelated run would SIGKILL a half-finished
/// multi-gigabyte install mid-download.
pub(crate) fn register_engine_child_pid(pid: u32) {
    if pid == 0 {
        return;
    }
    register_process_job(pid);
}

/// Counterpart to `register_engine_child_pid` once the installer child exits.
pub(crate) fn unregister_engine_child_pid(pid: u32) {
    unregister_process_job(pid);
}

/// Register an independently owned long-lived child for Windows job-object
/// tracking without adding it to Pipeline's run cancellation registry.
pub(crate) fn register_independent_child_pid(pid: u32) {
    if pid > 0 {
        register_process_job(pid);
    }
}

/// Release independent process-tree tracking after the owner has reaped it.
pub(crate) fn unregister_independent_child_pid(pid: u32) {
    if pid > 0 {
        unregister_process_job(pid);
    }
}

/// Force-stop an independently owned process tree. It is deliberately absent
/// from every run scope, so ordinary Pipeline cancellation cannot reach it.
/// Call it only while the owner has not reaped the child: on Unix a reaped
/// PID, and the process-group ID it led, can belong to another process.
pub(crate) fn kill_independent_process(pid: u32) {
    kill_untracked_process(pid);
}

/// Whether an owned child has exited, observed without reaping it.
///
/// An exited child that is not reaped keeps its PID, and so the ID of the
/// process group it leads, out of reuse. An owner that polls this can stop
/// what the exited leader left running with [`kill_independent_process`] and
/// only then reap it, so the sweep cannot reach an unrelated process.
#[cfg(unix)]
pub(crate) fn exited_unreaped(pid: u32) -> std::io::Result<bool> {
    if pid == 0 || pid > i32::MAX as u32 {
        return Err(std::io::ErrorKind::InvalidInput.into());
    }
    loop {
        // SAFETY: siginfo_t is plain data that waitid only writes into.
        let mut info: libc::siginfo_t = unsafe { std::mem::zeroed() };
        let result = unsafe {
            libc::waitid(
                libc::P_PID,
                pid as libc::id_t,
                &mut info,
                libc::WEXITED | libc::WNOHANG | libc::WNOWAIT,
            )
        };
        if result == 0 {
            // With WNOHANG, a child that is still running leaves it zeroed.
            // SAFETY: waitid filled the record for a child state change.
            return Ok(unsafe { info.si_pid() } != 0);
        }
        let error = std::io::Error::last_os_error();
        if error.kind() != std::io::ErrorKind::Interrupted {
            return Err(error);
        }
    }
}

/// Whether an independently owned child has exited. On Unix the child stays
/// unreaped, as [`exited_unreaped`] describes. On Windows the open child
/// handle keeps the process ID from reuse, and the job object owns the tree.
pub(crate) fn child_exited(child: &mut std::process::Child) -> std::io::Result<bool> {
    #[cfg(unix)]
    {
        exited_unreaped(child.id())
    }
    #[cfg(windows)]
    {
        child.try_wait().map(|status| status.is_some())
    }
}

/// Terminate subprocesses attributed to one pass without marking the pass as
/// user-cancelled. Used when the whole logical provider call reaches its
/// deadline, so retry policy can still decide what happens next.
pub(crate) fn kill_pass_children(pass_key: &str) {
    crate::run_scope::current().kill_pass_children(pass_key);
}

/// Kill every registered child process of the current run.
pub(crate) fn kill_all_children() {
    crate::run_scope::current().kill_children();
}

pub(crate) fn kill_process(pid: u32) {
    let mut tracked = false;
    for scope in crate::run_scope::all() {
        tracked |= scope.terminate_child(pid);
    }
    if !tracked {
        kill_untracked_process(pid);
    }
}

// Whether each process this thread signalled was still its own to signal.
#[cfg(all(test, unix))]
thread_local! {
    pub(crate) static SIGNALLED_OWNED: std::cell::RefCell<Vec<bool>> =
        const { std::cell::RefCell::new(Vec::new()) };
}

fn kill_untracked_process(pid: u32) {
    if pid == 0 || pid > i32::MAX as u32 {
        return;
    }
    #[cfg(all(test, unix))]
    SIGNALLED_OWNED.with(|seen| seen.borrow_mut().push(exited_unreaped(pid).is_ok()));
    #[cfg(unix)]
    {
        // Validate PID fits in a positive i32 to prevent overflow when negating
        if pid > i32::MAX as u32 {
            return;
        }
        let pid_i32 = pid as i32;
        // Cancellation is a force-stop operation. Signal immediately while
        // the PID is still registered as owned by Pipeline; never schedule a
        // later PID-only escalation, because the child may be reaped and that
        // numeric PID/process-group ID reused by an unrelated process.
        unsafe {
            libc::kill(-pid_i32, libc::SIGKILL);
            libc::kill(pid_i32, libc::SIGKILL);
        }
    }
    #[cfg(windows)]
    {
        // Every job registered under this PID: a stale one must not stand in
        // for the job that holds the live tree.
        let jobs = {
            let mut jobs = CHILD_JOBS.lock().unwrap_or_else(|e| e.into_inner());
            let handles: Vec<usize> = jobs
                .iter()
                .filter(|(registered, _)| *registered == pid)
                .map(|(_, handle)| *handle)
                .collect();
            jobs.retain(|(registered, _)| *registered != pid);
            handles
        };
        if !jobs.is_empty() {
            for handle in jobs {
                windows_job::terminate(handle);
            }
            return;
        }
        use std::os::windows::process::CommandExt;
        let _ = std::process::Command::new("taskkill")
            .args(["/F", "/T", "/PID", &pid.to_string()])
            .creation_flags(0x08000000)
            .status();
    }
}

#[cfg(all(test, unix))]
mod tests {
    use std::time::{Duration, Instant};

    #[test]
    fn an_exited_child_is_observed_without_being_reaped() {
        let mut child = std::process::Command::new("/bin/sh")
            .args(["-c", "read line; exit 3"])
            .stdin(std::process::Stdio::piped())
            .spawn()
            .unwrap();
        let pid = child.id();
        assert!(!super::exited_unreaped(pid).unwrap());
        drop(child.stdin.take());
        let deadline = Instant::now() + Duration::from_secs(10);
        while !super::exited_unreaped(pid).unwrap() {
            assert!(Instant::now() < deadline, "the child did not exit");
            std::thread::sleep(Duration::from_millis(10));
        }
        // Still unreaped: the PID exists, observing again does not consume
        // the exit, and the owner's own wait returns the real status.
        assert_eq!(unsafe { libc::kill(pid as i32, 0) }, 0);
        assert!(super::child_exited(&mut child).unwrap());
        assert_eq!(child.wait().unwrap().code(), Some(3));
    }
}
