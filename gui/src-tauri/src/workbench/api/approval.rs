//! Asks the researcher before an API or local model's tool changes something,
//! when the conversation is set to **Ask before changes**.
//!
//! The request uses the card, and the "always allow" record, that Claude Code's
//! commands use. Each conversation waits on its own request, and stopping the
//! turn withdraws it. Without an answer nothing runs.

use super::*;
use crate::workbench::claude::approval::METHOD;
use crate::workbench::codex::RequestError;
use tokio::sync::oneshot;

struct Pending {
    epoch: u64,
    id: Value,
    event: NormalizedEvent,
    decision: oneshot::Sender<bool>,
}

static PENDING: Mutex<Vec<Pending>> = Mutex::new(Vec::new());

fn waiting() -> std::sync::MutexGuard<'static, Vec<Pending>> {
    PENDING.lock().unwrap_or_else(|e| e.into_inner())
}

pub(crate) fn pending() -> Vec<NormalizedEvent> {
    waiting().iter().map(|one| one.event.clone()).collect()
}

/// Whether a request belongs here rather than to Claude Code, which shares its
/// form. Their epochs never meet.
pub(crate) fn owns(epoch: u64) -> bool {
    waiting().iter().any(|one| one.epoch == epoch)
}

pub(crate) fn resolve(epoch: u64, id: &Value, result: Option<&Value>) -> Result<(), RequestError> {
    let accepted = match result.and_then(|value| value["decision"].as_str()) {
        Some("accept") => true,
        Some("decline") => false,
        _ => return Err(RequestError::invalid("Invalid approval decision")),
    };
    let gone = || RequestError::invalid("This approval is no longer pending");
    let one = {
        let mut waiting = waiting();
        let at = waiting
            .iter()
            .position(|one| one.epoch == epoch && one.id == *id);
        waiting.swap_remove(at.ok_or_else(gone)?)
    };
    one.decision.send(accepted).map_err(|_| gone())
}

/// What a call would do, in one line, or nothing for a call that only reads.
fn change(name: &str, arguments: &Value) -> Option<String> {
    let text = |key: &str| arguments[key].as_str().unwrap_or_default().to_owned();
    match name {
        "shell" => Some(text("command")),
        "web_download" => Some(format!("Download {}", text("url"))),
        "workbench_research_run" => Some(format!(
            "Run in the project: {}",
            super::super::search::prefix(&arguments.to_string(), 2_000)
        )),
        _ => None,
    }
    .filter(|change| !change.trim().is_empty())
}

struct Waiting<'a, E: TurnEvents> {
    app: &'a E,
    turn: &'a Turn,
    id: Value,
}

impl<E: TurnEvents> Drop for Waiting<'_, E> {
    fn drop(&mut self) {
        waiting().retain(|one| one.id != self.id);
        let _ = self.app.publish(&NormalizedEvent::ServerRequestResolved {
            epoch: self.turn.epoch,
            thread_id: self.turn.thread.clone(),
            request_id: self.id.clone(),
        });
    }
}

/// Whether the call may run. Reading never asks.
pub(super) async fn allowed(
    app: &impl TurnEvents,
    turn: &Turn,
    call: &wire::Call,
) -> Result<bool, String> {
    let (Some(root), Some(change)) = (&turn.asks, change(&call.name, &call.arguments)) else {
        return Ok(true);
    };
    let id = json!(format!(
        "api-approval-{}",
        identity().map_err(|e| e.message)?
    ));
    let event = NormalizedEvent::ServerRequest {
        epoch: turn.epoch,
        request_id: id.clone(),
        method: METHOD.into(),
        params: json!({
            "threadId": turn.thread,
            "turnId": turn.id,
            "command": change,
            "sandboxRoot": root,
            "inputKey": crate::workbench::chat_approval::input_key(
                &json!({"tool": call.name, "arguments": call.arguments}),
            ),
            "reason": call.arguments["description"].clone(),
            "unchecked": false,
            "availableDecisions": ["accept", "decline"],
        }),
    };
    if crate::workbench::runtime::has_saved_chat_approval(&event).await {
        return Ok(true);
    }
    let (decision, wait) = oneshot::channel();
    waiting().push(Pending {
        epoch: turn.epoch,
        id: id.clone(),
        event: event.clone(),
        decision,
    });
    let _waiting = Waiting { app, turn, id };
    app.publish_request(event)?;
    Ok(wait.await.unwrap_or(false))
}

/// What the model is told when the answer was no.
pub(super) const DECLINED: &str = "The researcher declined this. Don't try it again another way. Ask what they would prefer, or go on without it.";

#[cfg(test)]
mod tests {
    use super::*;
    use crate::workbench::turn_loop::RecordedEvents;

    fn call(name: &str, arguments: Value) -> wire::Call {
        wire::Call {
            id: "c".into(),
            name: name.into(),
            arguments,
            response_id: None,
        }
    }

    #[tokio::test]
    async fn only_a_change_asks_and_only_its_answer_lets_it_run() {
        let mut turn = super::super::tests::turn("api-approval-thread");
        turn.epoch = next_epoch();
        let events = RecordedEvents::default();
        let shell = call("shell", json!({"command":"make tables"}));
        // Working freely never asks.
        assert!(allowed(&events, &turn, &shell).await.unwrap());
        turn.asks = Some("/project".into());
        let read = call("workbench_paper_read", json!({"id":"p"}));
        assert!(allowed(&events, &turn, &read).await.unwrap());
        for (answer, runs) in [("accept", true), ("decline", false)] {
            let mut asked = Box::pin(allowed(&events, &turn, &shell));
            tokio::select! {
                biased;
                _ = &mut asked => panic!("ran before an answer"),
                () = tokio::time::sleep(std::time::Duration::from_millis(50)) => {}
            }
            assert!(owns(turn.epoch));
            let Some(NormalizedEvent::ServerRequest { request_id, params, .. }) = pending()
                .into_iter()
                .find(|event| matches!(event, NormalizedEvent::ServerRequest { epoch, .. } if *epoch == turn.epoch))
            else {
                panic!("nothing pending");
            };
            assert_eq!(params["command"], "make tables");
            assert!(resolve(
                turn.epoch + 1,
                &request_id,
                Some(&json!({"decision":"accept"}))
            )
            .is_err());
            resolve(
                turn.epoch,
                &request_id,
                Some(&json!({ "decision": answer })),
            )
            .unwrap();
            assert_eq!(asked.await.unwrap(), runs);
        }
        // Stopping the turn withdraws the request.
        let asked = Box::pin(allowed(&events, &turn, &shell));
        tokio::select! {
            biased;
            _ = asked => panic!("ran before an answer"),
            () = tokio::time::sleep(std::time::Duration::from_millis(50)) => {}
        }
        assert!(!owns(turn.epoch));
    }
}
