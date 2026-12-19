//! A registration is a process lifetime, not a reusable numeric PID. Review
//! provider CLIs start through `spawn_scoped`, which on Windows assigns the
//! kill-on-close job before the process runs its first instruction.
use std::sync::{Arc, Mutex};

pub(crate) struct ScopedChild {
    pub(crate) pid: u32,
    // Taking this state consumes termination ownership exactly once.
    live: Mutex<Option<OwnedProcess>>,
    #[cfg(test)]
    pub(crate) terminations: std::sync::atomic::AtomicUsize,
}
struct OwnedProcess {
    #[cfg(windows)]
    job: Option<usize>,
    #[cfg(windows)]
    process: Option<usize>,
}
impl ScopedChild {
    pub(crate) fn new(pid: u32) -> Arc<Self> {
        #[cfg(windows)]
        let job = (pid != 0)
            .then(|| super::windows_job::assign(pid).ok())
            .flatten();
        Arc::new(Self {
            pid,
            live: Mutex::new(if pid == 0 {
                None
            } else {
                Some(OwnedProcess {
                    #[cfg(windows)]
                    job,
                    #[cfg(windows)]
                    process: if job.is_none() && pid != 0 {
                        super::windows_job::open_process(pid)
                    } else {
                        None
                    },
                })
            }),
            #[cfg(test)]
            terminations: std::sync::atomic::AtomicUsize::new(0),
        })
    }
    pub(crate) fn terminate(&self) {
        let Some(owned) = self.live.lock().unwrap_or_else(|e| e.into_inner()).take() else {
            return;
        };
        #[cfg(test)]
        self.terminations
            .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        #[cfg(windows)]
        {
            if let Some(job) = owned.job {
                super::windows_job::terminate(job);
            } else if let Some(process) = owned.process {
                // Even if job assignment failed, retain the original process
                // handle. Never fall back to a PID that could now be reused.
                super::windows_job::terminate_process(process);
            }
        }
        #[cfg(not(windows))]
        {
            let _ = owned;
            super::kill_untracked_process(self.pid);
        }
    }
    /// Whether this process joined its kill-on-close job.
    #[cfg(windows)]
    fn has_job(&self) -> bool {
        self.live
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .as_ref()
            .is_some_and(|owned| owned.job.is_some())
    }
    pub(crate) fn finish(&self) {
        let owned = self.live.lock().unwrap_or_else(|e| e.into_inner()).take();
        #[cfg(windows)]
        if let Some(owned) = owned {
            if let Some(handle) = owned.job.or(owned.process) {
                super::windows_job::close(handle);
            }
        }
        #[cfg(not(windows))]
        let _ = owned;
    }
}
impl Drop for ScopedChild {
    fn drop(&mut self) {
        self.terminate();
    }
}

/// Kept in the provider future so aborting/dropping it releases its registration
/// even when normal wait/pipe cleanup never runs.
pub(crate) struct ChildRegistration {
    scope: Arc<crate::run_scope::RunScope>,
    child: Arc<ScopedChild>,
}
impl ChildRegistration {
    pub(crate) fn new(pid: u32) -> Self {
        let scope = crate::run_scope::current();
        let child = scope.register_child(pid, crate::pipeline::logging::current_pass());
        Self { scope, child }
    }
    pub(crate) fn pid(&self) -> u32 {
        self.child.pid
    }
    pub(crate) fn terminate(&self) {
        self.scope.release_child(&self.child, true);
    }
    pub(crate) fn finish(&self) {
        self.scope.release_child(&self.child, false);
    }
    /// Let a process created suspended run, now that it is registered. A
    /// process stopped by a cancellation during registration stays stopped;
    /// one that could not join its job never runs.
    #[cfg(windows)]
    fn resume_owned(&self) -> std::io::Result<()> {
        if !self.scope.has_child(self.child.pid) {
            return Ok(());
        }
        if !self.child.has_job() {
            return Err(std::io::Error::other(
                "the process could not join its cleanup job",
            ));
        }
        super::windows_spawn::resume(self.child.pid)
    }
}

/// Start a provider CLI owned by the current run scope. On Windows the
/// process is created suspended, joins its kill-on-close job when it is
/// registered, and only then runs, so a child it starts at once (an npm
/// `.cmd` shim starting Node) cannot escape cancellation. Without a job the
/// process is stopped rather than resumed. Elsewhere this is a plain spawn
/// followed by registration of the new process group.
pub(crate) fn spawn_scoped(
    command: &mut tokio::process::Command,
) -> std::io::Result<(tokio::process::Child, ChildRegistration)> {
    #[cfg(windows)]
    command.creation_flags(0x08000000 | 0x00000004); // NO_WINDOW | SUSPENDED
    let child = command.spawn()?;
    let registration = ChildRegistration::new(child.id().unwrap_or(0));
    #[cfg(windows)]
    if let Err(error) = registration.resume_owned() {
        registration.terminate();
        return Err(std::io::Error::new(
            error.kind(),
            format!("Could not establish Windows process cleanup: {error}"),
        ));
    }
    Ok((child, registration))
}
impl Drop for ChildRegistration {
    fn drop(&mut self) {
        self.terminate();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::Ordering;

    #[tokio::test]
    async fn aborting_a_provider_future_releases_its_registration_once() {
        let run = crate::run_scope::ActiveScope::begin("aborted-provider-ownership");
        let scope = run.scope().clone();
        let pid = u32::MAX - 19;
        let (sent, received) = tokio::sync::oneshot::channel();
        let task = tokio::spawn(crate::run_scope::scoped(scope.clone(), async move {
            let guard = ChildRegistration::new(pid);
            sent.send(guard.child.clone())
                .unwrap_or_else(|_| panic!("receiver closed"));
            std::future::pending::<()>().await;
            drop(guard);
        }));
        let child = received.await.unwrap();
        assert!(scope.has_child(pid));
        task.abort();
        assert!(task.await.unwrap_err().is_cancelled());
        assert!(!scope.has_child(pid));
        scope.kill_children();
        assert_eq!(child.terminations.load(Ordering::SeqCst), 1);
    }

    /// Created suspended, a provider CLI cannot run (or start a child of its
    /// own) before it joins its job. A process that exits at once would
    /// otherwise often finish before the job could be assigned.
    #[cfg(windows)]
    #[tokio::test]
    async fn a_scoped_provider_process_joins_its_job_before_it_runs() {
        let run = crate::run_scope::ActiveScope::begin("suspended-provider-spawn");
        crate::run_scope::scoped(run.scope().clone(), async {
            let mut command = tokio::process::Command::new("cmd.exe");
            command.args(["/d", "/c", "exit 0"]).kill_on_drop(true);
            let (mut child, registration) = spawn_scoped(&mut command).unwrap();
            assert!(registration.child.has_job());
            assert!(child.wait().await.unwrap().success());
            registration.finish();
        })
        .await;
    }

    #[test]
    fn cancelling_consumes_both_indexes_and_an_old_guard_cannot_touch_a_reused_pid() {
        let run = crate::run_scope::ActiveScope::begin("consumed-pass-ownership");
        crate::run_scope::enter_blocking(run.scope().clone(), || {
            let pid = u32::MAX - 20;
            let first = run.scope().register_child(pid, Some("pass".into()));
            let guard = ChildRegistration {
                scope: run.scope().clone(),
                child: first.clone(),
            };
            run.scope().kill_pass_children("pass");
            assert!(!run.scope().has_child(pid));
            run.scope().kill_pass_children("pass");
            run.scope().kill_children();
            assert_eq!(first.terminations.load(Ordering::SeqCst), 1);
            let next = run.scope().register_child(pid, Some("next".into()));
            drop(guard);
            assert!(run.scope().has_child(pid));
            assert_eq!(next.terminations.load(Ordering::SeqCst), 0);
            run.scope().kill_children();
            run.scope().kill_pass_children("next");
            assert_eq!(next.terminations.load(Ordering::SeqCst), 1);
        });
    }
}
