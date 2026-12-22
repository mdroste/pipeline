//! One pending sandboxed Bash approval for each running Claude turn, so each
//! conversation waits on its own. Dropping the waiting future, including on Stop
//! or timeout, withdraws that turn's request and no other.

use super::*;
use crate::workbench::codex::RequestError;
use tokio::sync::oneshot;

pub(crate) const METHOD: &str = "claude/bash/requestApproval";

const UNCHECKED: &str =
    "Automatic review can't check commands in this conversation, so this one needs your decision.";

struct Pending {
    epoch: u64,
    id: Value,
    event: NormalizedEvent,
    decision: oneshot::Sender<bool>,
}

static PENDING: Mutex<Vec<Pending>> = Mutex::new(Vec::new());

/// Every approval a Claude turn is waiting on, one for each such turn.
pub(crate) fn pending() -> Vec<NormalizedEvent> {
    PENDING
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .iter()
        .map(|pending| pending.event.clone())
        .collect()
}

pub(crate) fn resolve(epoch: u64, id: &Value, result: Option<&Value>) -> Result<(), RequestError> {
    let accepted = match result.and_then(|value| value["decision"].as_str()) {
        Some("accept") => true,
        Some("decline") => false,
        _ => {
            return Err(RequestError::invalid(
                "Invalid Claude command approval decision",
            ))
        }
    };
    let mut slot = PENDING.lock().unwrap_or_else(|e| e.into_inner());
    let Some(index) = slot
        .iter()
        .position(|pending| pending.epoch == epoch && pending.id == *id)
    else {
        return Err(RequestError::invalid(
            "Claude command approval is no longer pending",
        ));
    };
    slot.swap_remove(index)
        .decision
        .send(accepted)
        .map_err(|_| RequestError::invalid("Claude command approval is no longer pending"))
}

struct Waiting<'a, E: TurnEvents> {
    events: &'a E,
    turn: &'a Turn,
    id: Value,
}

impl<E: TurnEvents> Drop for Waiting<'_, E> {
    fn drop(&mut self) {
        let mut slot = PENDING.lock().unwrap_or_else(|e| e.into_inner());
        slot.retain(|pending| pending.id != self.id);
        drop(slot);
        let _ = self
            .events
            .publish(&NormalizedEvent::ServerRequestResolved {
                epoch: self.turn.epoch,
                thread_id: self.turn.thread.clone(),
                request_id: self.id.clone(),
            });
    }
}

pub(super) async fn answer(
    frame: &Value,
    context: Option<(&Turn, &impl TurnEvents)>,
) -> Result<Value, String> {
    let deny = || json!({"behavior":"deny","message":"The sandboxed command was not approved."});
    let Some((turn, events)) = context else {
        return Ok(deny());
    };
    let Some(root) = &turn.approval_root else {
        return Ok(deny());
    };
    let request = &frame["request"];
    let input = &request["input"];
    let Some(command) = input["command"]
        .as_str()
        .filter(|cmd| !cmd.trim().is_empty() && cmd.len() <= 64 * 1024 && !cmd.contains('\0'))
    else {
        return Ok(deny());
    };
    if request["tool_name"] != "Bash"
        || !matches!(
            input.get("dangerouslyDisableSandbox"),
            None | Some(Value::Bool(false))
        )
    {
        return Ok(deny());
    }
    // Automatic review could not check this command, so only a fresh decision
    // counts: it is never remembered, and a remembered one does not answer it.
    let unchecked = request["auto_mode_unchecked"] == true;
    let id = json!(format!(
        "claude-approval-{}",
        protocol::identity().map_err(|e| e.message)?
    ));
    let event = NormalizedEvent::ServerRequest {
        epoch: turn.epoch,
        request_id: id.clone(),
        method: METHOD.into(),
        params: json!({
            "threadId": turn.thread,
            "turnId": turn.id,
            "command": command,
            "sandboxRoot": root,
            "inputKey": super::super::chat_approval::input_key(input),
            "reason": if unchecked {
                json!(UNCHECKED)
            } else {
                input["description"].clone()
            },
            "unchecked": unchecked,
            "availableDecisions": ["accept", "decline"],
        }),
    };
    if super::super::runtime::has_saved_chat_approval(&event).await {
        return Ok(json!({"behavior":"allow","updatedInput":input}));
    }
    let (decision, wait) = oneshot::channel();
    {
        let mut slot = PENDING.lock().unwrap_or_else(|e| e.into_inner());
        if slot.iter().any(|pending| pending.epoch == turn.epoch) {
            return Err("A Claude command approval is already pending".into());
        }
        slot.push(Pending {
            epoch: turn.epoch,
            id: id.clone(),
            event: event.clone(),
            decision,
        });
    }
    let _waiting = Waiting { events, turn, id };
    events.publish_request(event)?;
    if wait.await.unwrap_or(false) {
        Ok(json!({"behavior":"allow","updatedInput":input}))
    } else {
        Ok(deny())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::workbench::turn_loop::RecordedEvents;

    fn turn(thread: &str) -> Turn {
        Turn {
            auth_mode: crate::agent_runtime::claude::AuthMode::Subscription,
            epoch: fresh_epoch(),
            thread: thread.into(),
            id: "turn".into(),
            binding: "unused".into(),
            model: None,
            approval_root: Some(std::env::temp_dir().to_string_lossy().into_owned()),
            unsaved: Default::default(),
        }
    }

    fn pending_for(turn: &Turn) -> Option<NormalizedEvent> {
        pending().into_iter().find(|event| {
            matches!(event, NormalizedEvent::ServerRequest { epoch, .. } if *epoch == turn.epoch)
        })
    }

    #[tokio::test]
    async fn two_conversations_each_wait_on_their_own_approval() {
        let (first, second) = (turn("approval-thread-a"), turn("approval-thread-b"));
        let events = RecordedEvents::default();
        let frame = json!({"request":{"tool_name":"Bash","input":{"command":"pwd"}}});
        let mut first_wait = Box::pin(answer(&frame, Some((&first, &events))));
        let mut second_wait = Box::pin(answer(&frame, Some((&second, &events))));
        for waiting in [&mut first_wait, &mut second_wait] {
            tokio::select! {
                biased;
                _ = waiting => panic!("Bash returned before an approval decision"),
                _ = std::future::ready(()) => {}
            }
        }
        let id = |turn: &Turn| match pending_for(turn) {
            Some(NormalizedEvent::ServerRequest { request_id, .. }) => request_id,
            _ => panic!("each turn has its own pending approval"),
        };
        let (first_id, second_id) = (id(&first), id(&second));
        assert_ne!(first_id, second_id);
        // One conversation's answer cannot settle the other's request.
        assert!(resolve(first.epoch, &second_id, Some(&json!({"decision":"accept"}))).is_err());
        resolve(
            second.epoch,
            &second_id,
            Some(&json!({"decision":"decline"})),
        )
        .unwrap();
        assert_eq!(second_wait.await.unwrap()["behavior"], "deny");
        assert!(pending_for(&second).is_none());
        assert!(
            pending_for(&first).is_some(),
            "the other conversation is still waiting"
        );
        // Stopping one turn withdraws only its own request.
        drop(first_wait);
        assert!(pending_for(&first).is_none());
    }

    #[tokio::test]
    async fn only_the_pending_sandboxed_command_can_be_allowed_once() {
        let turn = turn("thread");
        let events = RecordedEvents::default();
        let mut frame = json!({"request":{"tool_name":"Bash","input":{"command":"pwd","dangerouslyDisableSandbox":true}}});
        assert_eq!(
            answer(&frame, Some((&turn, &events))).await.unwrap()["behavior"],
            "deny"
        );
        frame["request"]["input"]["dangerouslyDisableSandbox"] = json!(false);
        for decision in [Some("accept"), Some("decline"), None] {
            let mut waiting = Box::pin(answer(&frame, Some((&turn, &events))));
            tokio::select! {
                biased;
                _ = &mut waiting => panic!("Bash returned before an approval decision"),
                _ = std::future::ready(()) => {}
            }
            let Some(NormalizedEvent::ServerRequest {
                request_id, params, ..
            }) = pending_for(&turn)
            else {
                panic!("Claude command was not pending");
            };
            assert_eq!(params["command"], "pwd");
            assert!(resolve(
                turn.epoch + 1,
                &request_id,
                Some(&json!({"decision":"accept"}))
            )
            .is_err());
            if let Some(decision) = decision {
                resolve(turn.epoch, &request_id, Some(&json!({"decision":decision}))).unwrap();
                let result = waiting.await.unwrap();
                assert_eq!(
                    result["behavior"],
                    if decision == "accept" {
                        "allow"
                    } else {
                        "deny"
                    }
                );
                if decision == "accept" {
                    assert_eq!(result["updatedInput"], frame["request"]["input"]);
                }
            } else {
                drop(waiting);
            }
            assert!(pending_for(&turn).is_none());
            assert!(resolve(turn.epoch, &request_id, Some(&json!({"decision":"accept"}))).is_err());
        }
    }

    #[tokio::test]
    async fn a_command_automatic_review_cannot_check_asks_for_one_fresh_decision() {
        let turn = turn("unchecked-thread");
        let events = RecordedEvents::default();
        let ask = |unchecked: bool| json!({"request":{"tool_name":"Bash","input":{"command":"make","description":"Build"},"auto_mode_unchecked":unchecked}});
        for (unchecked, reason) in [(true, UNCHECKED), (false, "Build")] {
            let frame = ask(unchecked);
            let mut waiting = Box::pin(answer(&frame, Some((&turn, &events))));
            tokio::select! {
                biased;
                _ = &mut waiting => panic!("Bash returned before an approval decision"),
                _ = std::future::ready(()) => {}
            }
            let Some(NormalizedEvent::ServerRequest {
                request_id, params, ..
            }) = pending_for(&turn)
            else {
                panic!("Claude command was not pending");
            };
            assert_eq!(params["reason"], reason);
            let rememberable =
                crate::workbench::chat_approval::command_key(METHOD, &params).is_some();
            assert_eq!(rememberable, !unchecked);
            resolve(turn.epoch, &request_id, Some(&json!({"decision":"accept"}))).unwrap();
            assert_eq!(waiting.await.unwrap()["behavior"], "allow");
        }
    }
}
