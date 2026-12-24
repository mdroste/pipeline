//! What ties one of Pipeline's own tool calls to the ChatGPT turn that made it:
//! while the researcher decides, App Server holds the turn, and a call the
//! model ended is given up.

use crate::agent_runtime::events::NormalizedEvent;
use crate::workbench::{
    codex::AppServerSupervisor, conversation_tools::calls, turn_loop::TurnEvents,
};
use std::sync::Arc;
use tokio::sync::oneshot;

/// Publishes to `events` and tells the turn's own App Server when it waits.
pub(crate) struct CodexTurn<E> {
    pub(crate) events: E,
    pub(crate) supervisor: Arc<AppServerSupervisor>,
}

impl<E: TurnEvents> TurnEvents for CodexTurn<E> {
    fn publish(&self, event: &NormalizedEvent) -> Result<(), String> {
        self.events.publish(event)
    }

    fn publish_request(&self, event: NormalizedEvent) -> Result<(), String> {
        self.events.publish_request(event)
    }

    fn hold_for_person(&self, thread: &str) -> Option<oneshot::Sender<()>> {
        Some(self.supervisor.hold_for_person(thread))
    }
}

/// App Server completes a call's item when it has the result, or when the
/// model ended the script that made the call. Only then can one still wait.
pub(crate) fn observe_ended_call(event: &NormalizedEvent) {
    if let NormalizedEvent::ItemCompleted {
        thread_id,
        item_id,
        item_kind,
        ..
    } = event
    {
        if item_kind == "dynamicToolCall" {
            calls::give_up(thread_id, item_id);
        }
    }
}
