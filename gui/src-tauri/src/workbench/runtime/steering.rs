//! Adds a message to the response a conversation is already running, instead of
//! waiting for it to finish.
//!
//! The message joins that turn and its model, settings and permissions; no new
//! turn starts. Once accepted it belongs to the conversation: the assistant
//! reads it at its next step or, if the response is stopped first, with the
//! next message. A refusal here is always a definite non-send, so the caller
//! can keep the message. Anything else is uncertain and is never sent again.
use super::submission::TURN_NOT_SENT;
use super::{turns, RuntimeCommandError, RuntimeKind, TurnOrigin};
use crate::workbench::store::WorkbenchError;

fn not_sent(message: impl Into<String>) -> RuntimeCommandError {
    let mut error = RuntimeCommandError::from(WorkbenchError::invalid(message.into()));
    error.code = TURN_NOT_SENT.into();
    error.retryable = true;
    error
}

/// The running turn a message may join, or why none can take it.
fn target(session_id: &str) -> Result<(String, String), RuntimeCommandError> {
    let turns = turns();
    let state = turns
        .get(session_id)
        .ok_or_else(|| not_sent("The response has already finished."))?;
    if state
        .owner
        .as_ref()
        .is_some_and(|owner| owner.origin == TurnOrigin::Automation)
    {
        return Err(not_sent(
            "An automation is running this response. Send the message when it finishes.",
        ));
    }
    if state.second {
        return Err(not_sent(
            "The second model is writing this response. Send the message when it finishes.",
        ));
    }
    state
        .thread_id
        .clone()
        .zip(state.turn_id.clone())
        .ok_or_else(|| not_sent("The response is still starting. Try again in a moment."))
}

/// Returns the turn the message joined.
pub(crate) async fn steer_turn(
    app: &tauri::AppHandle,
    session_id: &str,
    text: &str,
    message_id: &str,
) -> Result<String, RuntimeCommandError> {
    let (thread, turn) = target(session_id)?;
    match RuntimeKind::of_thread(&thread) {
        RuntimeKind::Api => {
            let added =
                crate::workbench::api::add_message(&thread, &turn, text).map_err(not_sent)?;
            added
                .record(app)
                .await
                .map_err(|message| WorkbenchError::worker(message, false))?;
            return Ok(turn);
        }
        RuntimeKind::Claude => {
            let added = crate::workbench::claude::add_message(&thread, &turn, text)
                .await
                .map_err(not_sent)?;
            added
                .record(app)
                .await
                .map_err(|message| WorkbenchError::worker(message, false))?;
            return Ok(turn);
        }
        RuntimeKind::Codex => {}
    }
    let supervisor = super::codex::thread_supervisor(&thread)
        .await
        .ok_or_else(|| not_sent("The response has already finished."))?;
    match supervisor
        .steer_turn(&thread, &turn, text, message_id)
        .await
    {
        Ok(()) => Ok(turn),
        // App Server answered, so it did not take the message.
        Err(error) if error.rpc_code.is_some() => {
            Err(not_sent(if error.message.contains("no active turn") {
                "The response has already finished.".to_string()
            } else {
                error.message
            }))
        }
        Err(error) => Err(error.into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::workbench::runtime::{
        admit_turn, begin_turn_setup, definitely_not_sent, finish_turn_setup, with_turn,
    };

    fn refusal(session: &str) -> String {
        let error = target(session).unwrap_err();
        assert!(definitely_not_sent(&error), "{}", error.message);
        error.message
    }

    #[test]
    fn only_the_conversations_own_running_response_takes_a_message() {
        let session = "steering-target";
        assert!(refusal(session).contains("already finished"));
        let permit = admit_turn(session).unwrap();
        begin_turn_setup(session.into(), TurnOrigin::Composer, permit);
        assert!(refusal(session).contains("still starting"));
        with_turn(session, |state| {
            state.thread_id = Some("thread".into());
            state.turn_id = Some("turn".into());
        });
        assert_eq!(target(session).unwrap(), ("thread".into(), "turn".into()));
        with_turn(session, |state| state.second = true);
        assert!(refusal(session).contains("second model"));
        with_turn(session, |state| {
            state.second = false;
            state.owner.as_mut().unwrap().origin = TurnOrigin::Automation;
        });
        assert!(refusal(session).contains("automation"));
        with_turn(session, |state| state.turn_id = None);
        finish_turn_setup(session, true);
        assert!(refusal(session).contains("already finished"));
    }
}
