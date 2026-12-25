//! Sends the messages waiting in a conversation's queue, each once.
//!
//! A message written in the message box while a response runs is marked here to
//! go out when that response completes, whichever conversation is on screen.
//! One completed response sends one message, whose own completion sends the
//! next. A response that fails, is stopped or loses its connection holds the
//! marked messages until the researcher chooses Send now. Marks live in memory
//! only, so a relaunch sends nothing by itself.
//!
//! The queue row (`workbench::followups`) is claimed before its message leaves,
//! so Send now and a completed response can't both send it, and a message whose
//! delivery is uncertain is never claimed again.
use super::{submit_turn, turns, RuntimeCommandError};
use crate::workbench::followups;
use crate::workbench::live_events;
use crate::workbench::store::run_store;
use crate::workbench::store::{WorkbenchError, WorkbenchResult};
use crate::workbench::tasks;
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::sync::{Mutex, MutexGuard, OnceLock};
use std::time::Duration;

/// How long the first half of a message to both models leaves its conversation
/// free for the second half, which the page sends. A page that has moved on
/// never sends it, and the queue then continues.
const SECOND_HALF_WAIT: Duration = Duration::from_secs(10);

/// How long a message waits for the response before it to be saved. Codex's
/// events reach the store a moment after they reach the app.
const SAVE_ATTEMPTS: u32 = 100;
const SAVE_PAUSE: Duration = Duration::from_millis(50);

#[derive(Default)]
struct Waiting {
    app: Option<tauri::AppHandle>,
    /// Each marked message, and whether a stopped response holds it.
    messages: HashMap<String, bool>,
    /// One message at a time is on its way.
    sending: bool,
}

static WAITING: OnceLock<Mutex<HashMap<String, Waiting>>> = OnceLock::new();

fn waiting() -> MutexGuard<'static, HashMap<String, Waiting>> {
    WAITING
        .get_or_init(Default::default)
        .lock()
        .unwrap_or_else(|error| error.into_inner())
}

/// Marks a queued message to go out when the response running now completes.
/// `settle` follows, because that response may have ended meanwhile.
pub(crate) fn send_when_done(app: Option<tauri::AppHandle>, session: &str, id: &str) {
    let mut waiting = waiting();
    let entry = waiting.entry(session.to_owned()).or_default();
    entry.app = app.or(entry.app.take());
    entry.messages.insert(id.to_owned(), false);
}

/// Whether this message goes out by itself, and whether a stopped response
/// holds it.
pub(crate) fn state(session: &str, id: &str) -> (bool, bool) {
    match waiting()
        .get(session)
        .and_then(|entry| entry.messages.get(id))
    {
        Some(held) => (!held, *held),
        None => (false, false),
    }
}

/// Removes the mark of a message that was sent, removed or put back in the box.
pub(crate) fn forget(session: &str, id: &str) {
    let mut waiting = waiting();
    if let Some(entry) = waiting.get_mut(session) {
        entry.messages.remove(id);
        if entry.messages.is_empty() && !entry.sending {
            waiting.remove(session);
        }
    }
}

fn set_held(session: &str, held: bool) {
    let app = {
        let mut waiting = waiting();
        let Some(entry) = waiting.get_mut(session) else {
            return;
        };
        for value in entry.messages.values_mut() {
            *value = held;
        }
        entry.app.clone()
    };
    announce(app.as_ref(), session);
}

/// Tells the page to read this conversation's queue again.
pub(crate) fn announce(app: Option<&tauri::AppHandle>, session: &str) {
    if let Some(app) = app {
        let _ = live_events::send(
            app,
            &json!({"kind":"queueChanged","epoch":0,"sessionId":session}),
        );
    }
}

/// Acts on how a conversation's latest response ended: a completed one sends
/// the next marked message, and any other ending holds them all. Called each
/// time a conversation is freed, so it returns at once when nothing waits.
pub(crate) fn settle(session: &str) {
    if !waiting()
        .get(session)
        .is_some_and(|entry| entry.messages.values().any(|held| !held))
    {
        return;
    }
    let (running, ending) = {
        let turns = turns();
        (turns.get(session).is_some(), turns.ending(session))
    };
    if running {
        return;
    }
    if !ending.completed {
        set_held(session, true);
        return;
    }
    let session = session.to_owned();
    tokio::spawn(async move {
        if ending.first_half {
            tokio::time::sleep(SECOND_HALF_WAIT).await;
        }
        send_next(session).await;
    });
}

/// Waits until the conversation's newest turn is saved as ended, since a turn
/// on a new thread starts from the saved history.
async fn wait_until_saved(session: &str) {
    for _ in 0..SAVE_ATTEMPTS {
        let lookup = session.to_owned();
        let newest = run_store(move |store| tasks::cursor(&store, &lookup)).await;
        if !newest.is_ok_and(|turn| turn.ends_with(":running")) {
            return;
        }
        tokio::time::sleep(SAVE_PAUSE).await;
    }
}

/// Sends the first marked message still in the queue, if the conversation is
/// free. A refusal leaves it in the queue: marked while another response runs,
/// which sends it when it completes, and held otherwise.
async fn send_next(session: String) {
    wait_until_saved(&session).await;
    if turns().get(&session).is_some() {
        return;
    }
    let (app, marked) = {
        let mut waiting = waiting();
        let Some(entry) = waiting.get_mut(&session).filter(|entry| !entry.sending) else {
            return;
        };
        let marked: HashSet<String> = entry
            .messages
            .iter()
            .filter(|(_, held)| !**held)
            .map(|(id, _)| id.clone())
            .collect();
        entry.sending = true;
        (entry.app.clone(), marked)
    };
    let lookup = session.clone();
    let next = run_store(move |store| followups::next_marked(&store, &lookup, &marked)).await;
    let tried = matches!(next, Ok(Some(_)));
    let sent = match next {
        Ok(Some((id, fingerprint))) => dispatch(app.clone(), &session, &id, &fingerprint)
            .await
            .is_ok(),
        Ok(None) => true,
        Err(_) => false,
    };
    let refused = !sent && turns().get(&session).is_none();
    {
        let mut waiting = waiting();
        if let Some(entry) = waiting.get_mut(&session) {
            // Together, so nothing sends a refused message again in between.
            entry.sending = false;
            if refused {
                entry.messages.values_mut().for_each(|held| *held = true);
            }
            if entry.messages.is_empty() {
                waiting.remove(&session);
            }
        }
    }
    announce(app.as_ref(), &session);
    // The message's own response may have ended before this got here.
    if tried {
        settle(&session);
    }
}

/// The researcher chose Send now, so what a stopped response held follows it.
pub(crate) fn resume(session: &str) {
    set_held(session, false);
    settle(session);
}

/// Sends one queued message as a new turn and returns the queue. `app` is
/// needed to reach a runtime, as in `submit_turn`.
pub(crate) async fn dispatch(
    app: Option<tauri::AppHandle>,
    session: &str,
    id: &str,
    fingerprint: &str,
) -> WorkbenchResult<Value> {
    let (session, id, fingerprint) = (session.to_owned(), id.to_owned(), fingerprint.to_owned());
    let request = {
        let (session, id) = (session.clone(), id.clone());
        run_store(move |store| followups::prepare_dispatch(&store, &session, &id, &fingerprint))
            .await
    };
    let request = match request {
        Ok(request) => request,
        Err(error) => {
            // The row says why it stays, unless a response still runs, which
            // sends it when it completes.
            if turns().get(&session).is_none() {
                let refusal = json!(RuntimeCommandError::from(error.clone()));
                run_store(move |store| followups::note_refusal(&store, &session, &id, &refusal))
                    .await?;
            }
            return Err(error);
        }
    };
    let transport = match Box::pin(submit_turn(app, request, None, Default::default())).await {
        Ok(receipt) => json!({"accepted":receipt}),
        // A message that never left goes back in the queue, and the
        // researcher sees why instead of an uncertain-delivery row.
        Err(error) => unsent(&session, &id, error).await?,
    };
    forget(&session, &id);
    run_store(move |store| followups::reconcile(&store, &session, &id, Some(transport))).await
}

/// Puts a message that certainly never left back in the queue and returns the
/// refusal as the error. Any other failure is uncertain: its record is returned
/// for the row, which is never sent again.
pub(crate) async fn unsent(
    session: &str,
    id: &str,
    error: RuntimeCommandError,
) -> WorkbenchResult<Value> {
    if super::definitely_not_sent(&error) {
        let refusal = json!(error);
        let (session, key) = (session.to_owned(), id.to_owned());
        if run_store(move |store| followups::requeue_unsent(&store, &session, &key, &refusal))
            .await?
        {
            return Err(WorkbenchError {
                code: error.code,
                message: format!(
                    "The message was not sent and is back in the queue. {}",
                    error.message.trim_start_matches("task_busy: ")
                ),
                retryable: true,
                recovery: error.recovery,
                transient: false,
            });
        }
    }
    Ok(json!({"error":error}))
}

#[cfg(test)]
mod tests;
