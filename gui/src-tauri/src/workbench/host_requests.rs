//! Requests Pipeline itself raises while a turn runs, and waits for the
//! researcher to answer: a Claude Code command, or a change one of Pipeline's
//! own tools would make to a project's files. App Server's requests belong to
//! their connection and are kept in `runtime/codex/requests.rs`; both kinds
//! show the same card and are answered through the same command.
//!
//! A request lives only as long as the call that waits for it, so stopping the
//! turn, losing its connection and quitting all withdraw it. Nothing here is
//! stored: after a restart no request is pending, and nothing was done for it.
//! No lock and no store worker is held while a request waits.

use super::error::RequestError;
use super::turn_loop::{AskingResearcher, TurnEvents};
use crate::agent_runtime::events::{NormalizedEvent, COMMAND_APPROVAL, FILE_CHANGE_APPROVAL};
use serde_json::{json, Value};
use std::sync::{Mutex, MutexGuard};
use tokio::sync::oneshot;

struct Pending {
    epoch: u64,
    id: Value,
    method: &'static str,
    thread: String,
    turn: String,
    event: NormalizedEvent,
    decision: oneshot::Sender<bool>,
}

static PENDING: Mutex<Vec<Pending>> = Mutex::new(Vec::new());

fn waiting() -> MutexGuard<'static, Vec<Pending>> {
    PENDING.lock().unwrap_or_else(|e| e.into_inner())
}

/// How a request ended. Only `Accepted` permits what it described.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Answer {
    Accepted,
    Declined,
    /// Nobody answered before the turn stopped.
    Withdrawn,
    /// The turn already waits on as many as it may, so nobody was asked.
    Full,
}

/// What asks, and for which running turn.
pub(crate) struct Request<'a> {
    pub epoch: u64,
    pub thread: &'a str,
    pub turn: &'a str,
    /// Names the request in its id, so ids never meet App Server's.
    pub prefix: &'static str,
    pub method: &'static str,
    /// What the card shows. The turn's identity is added here.
    pub params: Value,
}

impl Request<'_> {
    pub(crate) fn event(self) -> Result<NormalizedEvent, String> {
        let mut bytes = [0; 16];
        getrandom::fill(&mut bytes).map_err(|e| e.to_string())?;
        let id: String = bytes.iter().map(|b| format!("{b:02x}")).collect();
        let mut params = self.params;
        params["threadId"] = json!(self.thread);
        params["turnId"] = json!(self.turn);
        params["availableDecisions"] = json!(["accept", "decline"]);
        Ok(NormalizedEvent::ServerRequest {
            epoch: self.epoch,
            request_id: json!(format!("{}-{id}", self.prefix)),
            method: self.method.into(),
            params,
        })
    }
}

/// Whether a request with this method is Pipeline's own.
pub(crate) fn owns(method: &str) -> bool {
    known(method).is_some()
}

fn known(method: &str) -> Option<&'static str> {
    [COMMAND_APPROVAL, FILE_CHANGE_APPROVAL]
        .into_iter()
        .find(|known| *known == method)
}

/// Every request a turn is waiting on.
pub(crate) fn pending() -> Vec<NormalizedEvent> {
    waiting()
        .iter()
        .map(|pending| pending.event.clone())
        .collect()
}

pub(crate) fn pending_request(epoch: u64, id: &Value) -> Option<NormalizedEvent> {
    waiting()
        .iter()
        .find(|pending| pending.epoch == epoch && pending.id == *id)
        .map(|pending| pending.event.clone())
}

/// Answers one request, once. A second answer finds nothing pending.
pub(crate) fn resolve(
    epoch: u64,
    method: &str,
    id: &Value,
    result: Option<&Value>,
) -> Result<(), RequestError> {
    let accepted = match result.and_then(|value| value["decision"].as_str()) {
        Some("accept") => true,
        Some("decline") => false,
        _ => return Err(RequestError::invalid("Invalid approval decision")),
    };
    let gone = || RequestError::invalid("This request is no longer pending");
    let mut waiting = waiting();
    let index = waiting
        .iter()
        .position(|p| p.epoch == epoch && p.method == method && p.id == *id)
        .ok_or_else(gone)?;
    waiting
        .swap_remove(index)
        .decision
        .send(accepted)
        .map_err(|_| gone())
}

/// Withdraws what one turn is waiting on, so an answer given after Stop
/// changes nothing.
pub(crate) fn withdraw_turn(thread: &str, turn: &str) {
    waiting().retain(|p| p.thread != thread || p.turn != turn);
}

/// Withdraws every request. Quitting does this first.
pub(crate) fn withdraw_all() {
    waiting().clear();
}

/// Takes the card away however the wait ends, including when it is dropped.
struct Waiting<'a> {
    events: &'a dyn TurnEvents,
    epoch: u64,
    thread: String,
    id: Value,
}

impl Drop for Waiting<'_> {
    fn drop(&mut self) {
        waiting().retain(|pending| pending.id != self.id);
        let _ = self
            .events
            .publish(&NormalizedEvent::ServerRequestResolved {
                epoch: self.epoch,
                thread_id: self.thread.clone(),
                request_id: self.id.clone(),
            });
    }
}

/// Shows the request and waits for its answer, however long that takes: the
/// turn's clock stands still meanwhile. One turn waits on at most `most`
/// requests of a kind. Dropping the future withdraws that request and no other.
pub(crate) async fn ask(
    events: &dyn TurnEvents,
    event: NormalizedEvent,
    most: usize,
) -> Result<Answer, String> {
    let NormalizedEvent::ServerRequest {
        epoch,
        request_id,
        method,
        params,
    } = &event
    else {
        return Err("Only a request can wait for an answer".into());
    };
    let method = known(method).ok_or("Pipeline does not raise this request")?;
    let text = |key: &str| params[key].as_str().unwrap_or_default().to_owned();
    let (thread, turn) = (text("threadId"), text("turnId"));
    let (decision, answer) = oneshot::channel();
    {
        let mut waiting = waiting();
        let same = |p: &&Pending| p.method == method && p.thread == thread && p.turn == turn;
        if waiting.iter().filter(same).count() >= most {
            return Ok(Answer::Full);
        }
        waiting.push(Pending {
            epoch: *epoch,
            id: request_id.clone(),
            method,
            thread: thread.clone(),
            turn,
            event: event.clone(),
            decision,
        });
    }
    let _hold = events.hold_for_person(&thread);
    let _asking = AskingResearcher::begin();
    let _waiting = Waiting {
        events,
        epoch: *epoch,
        thread,
        id: request_id.clone(),
    };
    events.publish_request(event.clone())?;
    Ok(match answer.await {
        Ok(true) => Answer::Accepted,
        Ok(false) => Answer::Declined,
        Err(_) => Answer::Withdrawn,
    })
}
