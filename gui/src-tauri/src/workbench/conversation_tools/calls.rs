//! The tool calls in progress, so one can learn that its provider gave up on
//! it. A model can end the script that made a call, and Claude Code can stop
//! waiting for one. The call itself still finishes and records its result; only
//! a change that waits for the researcher is withdrawn, because nobody is left
//! to hear the answer.

use std::sync::{Mutex, MutexGuard};
use tokio::sync::watch;

struct Running {
    thread: String,
    call: String,
    given_up: watch::Sender<bool>,
}

static RUNNING: Mutex<Vec<Running>> = Mutex::new(Vec::new());

fn running() -> MutexGuard<'static, Vec<Running>> {
    RUNNING.lock().unwrap_or_else(|e| e.into_inner())
}

/// One call, listed until this is dropped.
pub(super) struct Call {
    thread: String,
    call: String,
    given_up: watch::Receiver<bool>,
}

impl Call {
    pub(super) fn begin(thread: &str, call: &str) -> Self {
        let (sender, given_up) = watch::channel(false);
        running().push(Running {
            thread: thread.into(),
            call: call.into(),
            given_up: sender,
        });
        Self {
            thread: thread.into(),
            call: call.into(),
            given_up,
        }
    }

    /// Returns once the provider no longer waits for this call.
    pub(super) async fn given_up(&self) {
        let mut given_up = self.given_up.clone();
        if given_up.wait_for(|given_up| *given_up).await.is_err() {
            // The list lets go of a call only when the call itself ends.
            std::future::pending::<()>().await;
        }
    }
}

impl Drop for Call {
    fn drop(&mut self) {
        running().retain(|call| call.thread != self.thread || call.call != self.call);
    }
}

/// The provider ended one call without its result.
pub(crate) fn give_up(thread: &str, call: &str) {
    for running in running().iter() {
        if running.thread == thread && running.call == call {
            running.given_up.send_replace(true);
        }
    }
}

/// The provider is gone, with every call it made on this thread.
pub(crate) fn give_up_all(thread: &str) {
    for running in running().iter().filter(|call| call.thread == thread) {
        running.given_up.send_replace(true);
    }
}
