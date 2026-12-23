//! Correcting a rejected answer in the conversation that wrote it.
//!
//! A step checks its answer after the provider call has ended. Starting over
//! makes the model read the document and gather its evidence again, often to
//! fix a single field. A provider that can continue a finished conversation
//! instead leaves it in the step's [`CorrectionSlot`], and the next attempt
//! sends only the reason for the rejection.
//!
//! This changes what the next attempt sends and nothing else. It is still a
//! separate attempt with its own admission, deadline, receipt, usage and
//! response record. The full prompt always travels alongside, so a provider
//! that doesn't support this, or one whose conversation is gone, starts over.
//! Only a finished turn is ever continued, never one with an unknown outcome.

use super::codex_server::KeptThread;
use std::sync::{Arc, Mutex};

/// Holds the finished conversation of one step call between its attempts.
#[derive(Clone, Default)]
pub struct CorrectionSlot(Arc<Mutex<Option<KeptThread>>>);

impl CorrectionSlot {
    fn kept(&self) -> std::sync::MutexGuard<'_, Option<KeptThread>> {
        self.0.lock().unwrap_or_else(|error| error.into_inner())
    }

    pub(super) fn put(&self, thread: KeptThread) {
        *self.kept() = Some(thread);
    }

    pub(super) fn take(&self) -> Option<KeptThread> {
        self.kept().take()
    }

    /// Deletes a conversation no attempt will continue. Dropping the slot does
    /// the same in the background, for a step that is cancelled.
    pub(super) async fn release(&self) {
        let thread = self.take();
        if let Some(thread) = thread {
            thread.delete().await;
        }
    }
}

/// One attempt's part in a correction.
#[derive(Clone)]
pub struct Correction {
    pub(super) slot: CorrectionSlot,
    /// Another attempt may follow, so leave a finished conversation open.
    pub(super) keep: bool,
    /// What to send in place of the prompt if a conversation was left open.
    pub(super) notice: Option<String>,
}

impl Correction {
    /// The first attempt of a step call, which has nothing to correct yet.
    pub(super) fn first(slot: &CorrectionSlot, keep: bool) -> Self {
        Self {
            slot: slot.clone(),
            keep,
            notice: None,
        }
    }

    /// An attempt that follows a rejected one.
    pub(super) fn after(slot: &CorrectionSlot, keep: bool, error: &str, writes: bool) -> Self {
        let files = if writes {
            " Files you saved were set aside with that response, so save again any file the corrected response refers to."
        } else {
            ""
        };
        Self {
            slot: slot.clone(),
            keep,
            notice: Some(format!(
                "Your previous response was rejected: {error}\n\n\
                 Correct that problem and return the complete response again under the same response schema. \
                 Keep the rest of the response as it was unless the correction requires a change. \
                 Use the evidence already in this conversation, and gather more only if the correction needs it.{files}"
            )),
        }
    }

    /// The notice this attempt will send, if a conversation is waiting for it.
    pub(super) fn waiting_notice(&self) -> Option<&str> {
        self.notice
            .as_deref()
            .filter(|_| self.slot.kept().is_some())
    }
}

impl std::fmt::Debug for Correction {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Correction")
            .field("keep", &self.keep)
            .field("continues", &self.waiting_notice().is_some())
            .finish()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_correction_is_sent_only_into_a_waiting_conversation() {
        let slot = CorrectionSlot::default();
        assert_eq!(Correction::first(&slot, true).waiting_notice(), None);
        let after = Correction::after(&slot, false, "missing field 'rank'", false);
        assert_eq!(
            after.waiting_notice(),
            None,
            "nothing was left open, so the full prompt is sent"
        );
        let notice = after.notice.unwrap();
        assert!(notice.contains("missing field 'rank'"));
        assert!(!notice.contains("set aside"));
        assert!(Correction::after(&slot, false, "x", true)
            .notice
            .unwrap()
            .contains("set aside"));
    }
}
