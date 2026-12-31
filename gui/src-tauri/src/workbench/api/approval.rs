//! Asks the researcher before an API or local model runs a command, when the
//! conversation is set to **Ask before changes**. The request waits in
//! `host_requests` and uses the card, and the "always allow" record, that
//! Claude Code's commands use. Changes to project files ask where they are
//! written, in `conversation_tools/file_changes.rs`.

use super::{wire, Turn, TurnEvents};
use crate::agent_runtime::events::COMMAND_APPROVAL;
use crate::workbench::capabilities::ApprovalMode;
use crate::workbench::host_requests::{self, Answer, Request};
use crate::workbench::runtime_kind::chosen_approval_mode;
use crate::workbench::store::run_store;
use serde_json::json;

/// The folder of a command that needs an answer before it runs. Only a command
/// asks here.
pub(super) async fn asks(turn: &Turn, call: &wire::Call) -> Option<String> {
    if call.name != "shell" {
        return None;
    }
    if turn.asks.is_some() {
        return turn.asks.clone();
    }
    // The researcher can choose to be asked while the turn runs. That counts
    // from the next command, as it does for a change to their files.
    let root = turn.unasked.clone()?;
    let conversation = turn.conversation.clone();
    run_store(move |store| {
        let overrides = store.session_snapshot(&conversation)?.session.overrides;
        Ok(chosen_approval_mode(&overrides)? == ApprovalMode::Ask)
    })
    .await
    .unwrap_or(true)
    .then_some(root)
}

/// Whether the researcher lets the command run in `root`.
pub(super) async fn allowed(
    app: &impl TurnEvents,
    turn: &Turn,
    call: &wire::Call,
    root: &str,
) -> Result<bool, String> {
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
    use crate::workbench::store::{CreateSessionRequest, UpdateSessionRequest};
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
        assert_eq!(asks(&turn, &shell).await, None);
        turn.local.asks = Some("/project".into());
        let read = call("workbench_paper_read", json!({"id":"p"}));
        assert_eq!(asks(&turn, &read).await, None);
        let root = asks(&turn, &shell).await.unwrap();
        for (answer, runs) in [("accept", true), ("decline", false)] {
            let mut asked = Box::pin(allowed(&events, &turn, &shell, &root));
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
        let mut asked = Box::pin(allowed(&events, &turn, &shell, &root));
        tokio::select! {
            biased;
            _ = &mut asked => panic!("ran before an answer"),
            () = tokio::time::sleep(Duration::from_millis(50)) => {}
        }
        host_requests::withdraw_turn(&turn.thread, &turn.id);
        assert!(!asked.await.unwrap());
        assert!(waiting(&turn).is_none());
    }

    #[tokio::test]
    async fn choosing_to_be_asked_counts_from_the_next_command() {
        let store = crate::test_support::disposable_workspace();
        let session = store
            .create_session(CreateSessionRequest {
                workspace_id: None,
                title: "Tables".into(),
                operation_id: "asked-during-a-turn".into(),
            })
            .unwrap()
            .record;
        let mut turn = super::super::tests::turn("api-asked-during-a-turn");
        turn.conversation = session.id.clone();
        turn.unasked = Some("/project".into());
        let shell = call("shell", json!({"command":"make tables"}));
        let mut revision = session.revision;
        for (mode, expected) in [("sandbox", None), ("ask", turn.unasked.clone())] {
            let saved = store
                .update_session(UpdateSessionRequest {
                    overrides: Some(json!({"connection":"openai-api","approvalMode":mode})),
                    ..UpdateSessionRequest::at(
                        session.id.clone(),
                        revision,
                        format!("asked-{mode}"),
                    )
                })
                .unwrap();
            revision = saved.record.revision;
            assert_eq!(asks(&turn, &shell).await, expected, "{mode}");
        }
        // A turn that never asks, as in an automation, still doesn't.
        turn.unasked = None;
        assert_eq!(asks(&turn, &shell).await, None);
    }
}
