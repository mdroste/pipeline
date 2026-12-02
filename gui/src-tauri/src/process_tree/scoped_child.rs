//! A registration is a process lifetime, not a reusable numeric PID.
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
