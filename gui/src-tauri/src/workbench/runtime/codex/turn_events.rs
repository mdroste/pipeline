//! What ties one of Pipeline's own tool calls to the ChatGPT turn that made it:
//! the answer as App Server passes it on, the hold on the turn while the
//! researcher decides, and giving up a call the model ended.

use crate::agent_runtime::events::NormalizedEvent;
use crate::workbench::{
    codex::AppServerSupervisor, conversation_tools::calls, runtime::tool_calls,
    turn_loop::TurnEvents,
};
use serde_json::{json, Value};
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

/// Runs a tool call that App Server made. Its models read an error with its
/// code and whether trying again could help.
pub(crate) async fn answer_tool_call(params: Value, events: &dyn TurnEvents) -> Value {
    tool_calls::answer(params, None, events)
        .await
        .unwrap_or_else(|error| {
            let error = json!({
                "code": error.code,
                "message": error.message,
                "retryable": error.retryable
            });
            tool_calls::failed(&error.to_string())
        })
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
