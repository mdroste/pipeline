//! Messages the researcher sends while an API or local model is replying. The
//! model reads them before its next request; if it was about to finish, it
//! goes on instead. A message is either taken in or refused, never lost.

use std::sync::{Arc, Mutex};

const MOST: usize = 20;

#[derive(Clone, Debug, Default)]
pub(crate) struct Inbox(Arc<Mutex<State>>);

#[derive(Debug, Default)]
struct State {
    closed: bool,
    waiting: Vec<String>,
}

impl Inbox {
    fn state(&self) -> std::sync::MutexGuard<'_, State> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub(crate) fn add(&self, text: &str) -> Result<(), String> {
        let mut state = self.state();
        if state.closed {
            return Err("The response is finishing, so your message stays queued.".into());
        }
        if state.waiting.len() >= MOST {
            return Err("Too many messages are waiting for this response.".into());
        }
        state.waiting.push(text.to_owned());
        Ok(())
    }

    pub(super) fn take(&self) -> Vec<String> {
        std::mem::take(&mut self.state().waiting)
    }

    /// Closes the inbox if nothing is waiting. Both happen at once, so a
    /// message can't arrive in between and go unread.
    pub(super) fn close_if_empty(&self) -> bool {
        let mut state = self.state();
        state.closed |= state.waiting.is_empty();
        state.closed
    }

    /// Refuses what arrives from now on.
    pub(super) fn close(&self) {
        self.state().closed = true;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_message_is_read_or_refused_but_never_lost() {
        let inbox = Inbox::default();
        inbox.add("Also check Table 2").unwrap();
        assert!(!inbox.close_if_empty());
        assert_eq!(inbox.take(), ["Also check Table 2"]);
        assert!(inbox.close_if_empty());
        assert!(inbox.add("Too late").is_err());
        assert!(inbox.take().is_empty());
    }
}
