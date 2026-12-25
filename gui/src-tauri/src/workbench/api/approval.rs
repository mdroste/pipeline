//! Asks the researcher before an API or local model runs a command, when the
//! conversation is set to **Ask before changes**. The request waits in
//! `host_requests` and uses the card, and the "always allow" record, that
//! Claude Code's commands use. Changes to project files ask where they are
//! written, in `conversation_tools/file_changes.rs`.

use super::{wire, Turn, TurnEvents};
use crate::agent_runtime::events::COMMAND_APPROVAL;
use crate::workbench::host_requests::{self, Answer, Request};
use serde_json::json;

/// Whether the call may run. Only a command asks here.
pub(super) async fn allowed(
    app: &impl TurnEvents,
    turn: &Turn,
    call: &wire::Call,
) -> Result<bool, String> {
    let Some(root) = turn.asks.as_ref().filter(|_| call.name == "shell") else {
        return Ok(true);
    };
    let event = Request {
        epoch: turn.epoch,
        thread: &turn.thread,
        turn: &turn.id,
        prefix: "api-approval",
        method: COMMAND_APPROVAL,
        params: json!({
            "command": call.arguments["command"],
            "sandboxRoot": root,
            "inputKey": crate::workbench::chat_approval::input_key(&call.arguments),
            "reason": call.arguments["description"],
            "unchecked": false,
        }),
    }
    .event()?;
    if crate::workbench::runtime::has_saved_chat_approval(&event).await {
        return Ok(true);
    }
    Ok(host_requests::ask(app, event, 1).await? == Answer::Accepted)
}

/// What the model is told when the answer was no.
pub(super) const DECLINED: &str = "The researcher declined this command, so it did not run. Don't try it again another way. Ask what they would prefer, or go on without it.";

#[cfg(test)]
mod tests {
    use super::super::NormalizedEvent;
    use super::*;
    use crate::workbench::turn_loop::RecordedEvents;
    use serde_json::Value;
    use std::time::Duration;

    fn call(name: &str, arguments: Value) -> wire::Call {
        wire::Call {
            id: "c".into(),
            name: name.into(),
            arguments,
            response_id: None,
        }
    }

    fn waiting(turn: &Turn) -> Option<(Value, Value)> {
        host_requests::pending()
            .into_iter()
            .find_map(|event| match event {
                NormalizedEvent::ServerRequest {
                    epoch,
                    request_id,
                    params,
                    ..
                } if epoch == turn.epoch => Some((request_id, params)),
                _ => None,
            })
    }

    #[tokio::test]
    async fn a_command_waits_for_its_answer_and_nothing_else_asks() {
        let mut turn = super::super::tests::turn("api-approval-thread");
        let events = RecordedEvents::default();
        let shell = call("shell", json!({"command":"make tables"}));
        // Working freely never asks.
        assert!(allowed(&events, &turn, &shell).await.unwrap());
        turn.local.asks = Some("/project".into());
        let read = call("workbench_paper_read", json!({"id":"p"}));
        assert!(allowed(&events, &turn, &read).await.unwrap());
        for (answer, runs) in [("accept", true), ("decline", false)] {
            let mut asked = Box::pin(allowed(&events, &turn, &shell));
            tokio::select! {
                biased;
                _ = &mut asked => panic!("ran before an answer"),
                () = tokio::time::sleep(Duration::from_millis(50)) => {}
            }
            let (id, params) = waiting(&turn).expect("the command waits");
            assert_eq!(params["command"], "make tables");
            let answer = json!({ "decision": answer });
            host_requests::resolve(turn.epoch, COMMAND_APPROVAL, &id, Some(&answer)).unwrap();
            assert_eq!(asked.await.unwrap(), runs);
        }
        // Stopping the turn withdraws the request, and nothing runs.
        let mut asked = Box::pin(allowed(&events, &turn, &shell));
        tokio::select! {
            biased;
            _ = &mut asked => panic!("ran before an answer"),
            () = tokio::time::sleep(Duration::from_millis(50)) => {}
        }
        host_requests::withdraw_turn(&turn.thread, &turn.id);
        assert!(!asked.await.unwrap());
        assert!(waiting(&turn).is_none());
    }
}
