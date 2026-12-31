//! Paged native turn history for status checks and store reconciliation.
//!
//! `thread/read` with `includeTurns` returns a whole conversation in one
//! frame, so its size grows with the conversation until it passes the
//! transport frame limit. These reads page turn statuses without items, then
//! fetch item detail one turn at a time, only for turns the store does not
//! already hold as terminal.

use super::{owed, NormalizedEvent, RequestError, DEFAULT_REQUEST_TIMEOUT};
use crate::agent_runtime::codex::transport::FRAME_TOO_LARGE;
use crate::workbench::codex::AppServerClient;
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::sync::{Mutex, OnceLock};

/// The newest turns, without items. The permit-holding turn is the newest
/// turn of its thread; the margin covers a turn that has just ended.
const RECENT_STATUS_TURNS: usize = 4;
/// Status pages carry no items, so even a large page is a small frame.
const STATUS_PAGE_TURNS: usize = 100;
/// Bounds one status walk to 5,000 turns.
const MAX_STATUS_PAGES: usize = 50;

/// Open store turns, by thread and turn id, that a complete status walk did
/// not find in the native history. Later walks stop waiting to see them, so
/// such a turn forces at most one full walk per process.
fn absent_turns() -> &'static Mutex<HashSet<(String, String)>> {
    static ABSENT: OnceLock<Mutex<HashSet<(String, String)>>> = OnceLock::new();
    ABSENT.get_or_init(Default::default)
}

/// Turns, by thread and turn id, whose full read-back exceeded the transport
/// frame limit. They are read without items from then on, so one oversized
/// turn neither fails every reconciliation nor is fetched in full again.
fn oversized_turns() -> &'static Mutex<HashSet<(String, String)>> {
    static OVERSIZED: OnceLock<Mutex<HashSet<(String, String)>>> = OnceLock::new();
    OVERSIZED.get_or_init(Default::default)
}

/// A turn seen by a status walk: the cursor that requested its page (`None`
/// for the newest page) and its offset on that page.
#[derive(Debug, Clone, PartialEq)]
struct Located {
    id: String,
    cursor: Option<String>,
    offset: usize,
}

/// How a status walk ended.
#[derive(Debug, PartialEq)]
enum Walk {
    /// The visitor asked to stop.
    Stopped,
    /// The oldest turn was visited.
    Exhausted,
    /// `MAX_STATUS_PAGES` were read first.
    Capped,
}

/// The newest turns of a thread with their status and no items.
pub(super) async fn recent(
    client: &AppServerClient,
    thread_id: &str,
) -> Result<Value, RequestError> {
    list(client, thread_id, None, RECENT_STATUS_TURNS, "notLoaded").await
}

/// Projects native turns that are missing or still open in the store, or that
/// ended with items missing, and returns the ids of those still running.
pub(super) async fn reconcile(
    client: &AppServerClient,
    epoch: u64,
    binding_id: &str,
    thread_id: &str,
) -> Result<Vec<String>, RequestError> {
    let lookup = (binding_id.to_string(), thread_id.to_string());
    let (projected, incomplete) = crate::workbench::store::run_store(move |store| {
        let (binding_id, thread_id) = lookup;
        let mut projected = store.projected_turn_states(&binding_id)?;
        let incomplete = owed::next(&store, &thread_id)?;
        // Read back like a turn whose ending is not known yet.
        projected.extend(incomplete.iter().map(|id| (id.clone(), false)));
        Ok((projected, incomplete))
    })
    .await
    .map_err(|error| RequestError::unavailable(error.message))?;
    let located = unreconciled(client, thread_id, &projected).await?;
    let mut running = Vec::new();
    // Commit oldest first. Only one full response can be resident here,
    // regardless of the number of turns or images since the last connection.
    replay(client, thread_id, &located, |turn| {
        if !is_terminal(turn_status(&turn)) {
            if let Some(id) = turn_id(&turn) {
                running.push(id.to_string());
            }
        }
        let repaired = turn_id(&turn)
            .filter(|id| {
                is_terminal(turn_status(&turn)) && incomplete.iter().any(|owed| owed == id)
            })
            .map(str::to_string);
        let binding_id = binding_id.to_string();
        let thread_id = thread_id.to_string();
        async move {
            crate::workbench::store::run_store(move |store| {
                let turns = std::slice::from_ref(&turn);
                project_turns(&store, &binding_id, &thread_id, epoch, turns)?;
                // Its ending is already projected, which hides its items.
                if let Some(turn_id) = repaired {
                    project_items(&store, &binding_id, &thread_id, epoch, &turn_id, &turn)?;
                    owed::settle(&store, &thread_id, &turn_id)?;
                }
                Ok(())
            })
            .await
            .map_err(|error| RequestError::unavailable(error.message))
        }
    })
    .await?;
    Ok(running)
}

async fn replay<F, Fut>(
    client: &AppServerClient,
    thread_id: &str,
    located: &[Located],
    mut project: F,
) -> Result<(), RequestError>
where
    F: FnMut(Value) -> Fut,
    Fut: std::future::Future<Output = Result<(), RequestError>>,
{
    for target in located.iter().rev() {
        // A new turn can move the page between the status and detail reads.
        // Retry the walk before a newer terminal row can hide this gap.
        let turn = fetch_full(client, thread_id, std::slice::from_ref(target))
            .await?
            .pop()
            .ok_or_else(|| RequestError::unavailable("Codex history changed during recovery"))?;
        project(turn).await?;
    }
    Ok(())
}

/// Re-reads one ended turn and projects the finished items the store missed
/// while it ran, after a projection lag or a failed projection write.
pub(super) async fn repair(
    client: &AppServerClient,
    epoch: u64,
    binding_id: &str,
    thread_id: &str,
    turn_id: &str,
) -> Result<(), RequestError> {
    let mut found = None;
    walk_statuses(client, thread_id, RECENT_STATUS_TURNS, |turn| {
        if turn.id != turn_id {
            return true;
        }
        found = Some(turn);
        false
    })
    .await?;
    let located = found
        .ok_or_else(|| RequestError::unavailable("Codex history did not contain the ended turn"))?;
    let turn = fetch_full(client, thread_id, &[located])
        .await?
        .pop()
        .filter(|turn| is_terminal(turn_status(turn)))
        .ok_or_else(|| {
            RequestError::unavailable("The ended turn is not yet available in Codex history")
        })?;
    let binding_id = binding_id.to_string();
    let thread_id = thread_id.to_string();
    let turn_id = turn_id.to_string();
    crate::workbench::store::run_store(move |store| {
        project_items(&store, &binding_id, &thread_id, epoch, &turn_id, &turn)?;
        owed::settle(&store, &thread_id, &turn_id)
    })
    .await
    .map_err(|error| RequestError::unavailable(error.message))
}

/// The native turn of an event that the projection writes.
pub(super) fn event_turn_id(event: &NormalizedEvent) -> Option<&str> {
    match event {
        NormalizedEvent::TurnStarted { turn_id, .. }
        | NormalizedEvent::TurnCompleted { turn_id, .. }
        | NormalizedEvent::ItemStarted { turn_id, .. }
        | NormalizedEvent::ItemCompleted { turn_id, .. } => Some(turn_id),
        _ => None,
    }
}

/// Turns that `projected` lacks or holds as open, newest first.
///
/// The walk stops at a turn the store holds as terminal once every open store
/// turn has been seen. Open store turns that the whole history lacks are
/// remembered, so they cannot force another full walk.
async fn unreconciled(
    client: &AppServerClient,
    thread_id: &str,
    projected: &HashMap<String, bool>,
) -> Result<Vec<Located>, RequestError> {
    let mut open: HashSet<&str> = {
        let absent = absent_turns()
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        projected
            .iter()
            .filter(|(id, terminal)| {
                !**terminal && !absent.contains(&(thread_id.to_string(), id.to_string()))
            })
            .map(|(id, _)| id.as_str())
            .collect()
    };
    let mut pending = Vec::new();
    let mut reached_reconciled = false;
    let walk = walk_statuses(client, thread_id, STATUS_PAGE_TURNS, |turn| {
        open.remove(turn.id.as_str());
        if projected.get(&turn.id) == Some(&true) {
            reached_reconciled = true;
        } else {
            pending.push(turn);
        }
        !(reached_reconciled && open.is_empty())
    })
    .await?;
    if walk == Walk::Capped {
        client.warn(format!(
            "Workbench reconciled only the newest {} turns of a long conversation",
            STATUS_PAGE_TURNS * MAX_STATUS_PAGES
        ));
    }
    if walk != Walk::Stopped && !open.is_empty() {
        absent_turns()
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .extend(
                open.into_iter()
                    .map(|id| (thread_id.to_string(), id.to_string())),
            );
    }
    Ok(pending)
}

/// Lists turn statuses newest first, without items, and passes each turn to
/// `visit` until it returns false.
async fn walk_statuses(
    client: &AppServerClient,
    thread_id: &str,
    page_size: usize,
    mut visit: impl FnMut(Located) -> bool,
) -> Result<Walk, RequestError> {
    let mut cursor: Option<String> = None;
    for _ in 0..MAX_STATUS_PAGES {
        let page = list(client, thread_id, cursor.as_deref(), page_size, "notLoaded").await?;
        let next = next_cursor(&page);
        for (offset, turn) in page_turns(page)?.iter().enumerate() {
            let Some(id) = turn_id(turn) else {
                continue;
            };
            let located = Located {
                id: id.to_string(),
                cursor: cursor.clone(),
                offset,
            };
            if !visit(located) {
                return Ok(Walk::Stopped);
            }
        }
        match next {
            Some(next) => cursor = Some(next),
            None => return Ok(Walk::Exhausted),
        }
    }
    Ok(Walk::Capped)
}

/// Fetches located turns, given in walk order, with full items, one turn per
/// request. A turn that is no longer at its walked position is left out. A
/// turn too large to read back with its items is returned without them, so
/// its status still reaches the store.
async fn fetch_full(
    client: &AppServerClient,
    thread_id: &str,
    located: &[Located],
) -> Result<Vec<Value>, RequestError> {
    let mut turns = Vec::with_capacity(located.len());
    // After a fetch: its status page, the next offset and the cursor there.
    let mut resume: Option<(Option<String>, usize, String)> = None;
    for target in located {
        let (mut cursor, skip) = match resume.take() {
            Some((page, offset, next)) if page == target.cursor && offset <= target.offset => {
                (Some(next), target.offset - offset)
            }
            _ => (target.cursor.clone(), target.offset),
        };
        if skip > 0 {
            let skipped = list(client, thread_id, cursor.as_deref(), skip, "notLoaded").await?;
            match next_cursor(&skipped) {
                Some(next) => cursor = Some(next),
                None => continue,
            }
        }
        let key = (thread_id.to_string(), target.id.clone());
        let known_oversized = oversized_turns()
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .contains(&key);
        let view = if known_oversized { "notLoaded" } else { "full" };
        let page = match list(client, thread_id, cursor.as_deref(), 1, view).await {
            Err(error) if error.code == FRAME_TOO_LARGE => {
                client.warn(
                    "Workbench could not read back the items of a turn larger than the transport limit; only its status was updated",
                );
                oversized_turns()
                    .lock()
                    .unwrap_or_else(|error| error.into_inner())
                    .insert(key);
                list(client, thread_id, cursor.as_deref(), 1, "notLoaded").await?
            }
            page => page?,
        };
        let next = next_cursor(&page);
        match page_turns(page)?.into_iter().next() {
            Some(turn) if turn_id(&turn) == Some(target.id.as_str()) => {
                turns.push(turn);
                resume = next.map(|next| (target.cursor.clone(), target.offset + 1, next));
            }
            _ => client.warn(
                "Workbench skipped a turn that moved during reconciliation; a later reconciliation retries it",
            ),
        }
    }
    Ok(turns)
}

async fn list(
    client: &AppServerClient,
    thread_id: &str,
    cursor: Option<&str>,
    limit: usize,
    items_view: &str,
) -> Result<Value, RequestError> {
    client
        .request(
            "thread/turns/list",
            json!({
                "threadId": thread_id,
                "limit": limit,
                "sortDirection": "desc",
                "itemsView": items_view,
                "cursor": cursor
            }),
            DEFAULT_REQUEST_TIMEOUT,
        )
        .await
}

fn next_cursor(page: &Value) -> Option<String> {
    page.get("nextCursor")
        .and_then(Value::as_str)
        .map(str::to_string)
}

fn page_turns(mut page: Value) -> Result<Vec<Value>, RequestError> {
    match page.get_mut("data").map(Value::take) {
        Some(Value::Array(mut turns)) => {
            turns
                .iter_mut()
                .for_each(crate::agent_runtime::codex::turn_error::name);
            Ok(turns)
        }
        _ => Err(RequestError::unavailable(
            "thread/turns/list response omitted its data array",
        )),
    }
}

fn turn_id(turn: &Value) -> Option<&str> {
    turn.get("id").and_then(Value::as_str)
}

fn turn_status(turn: &Value) -> &str {
    turn.get("status")
        .and_then(Value::as_str)
        .unwrap_or("inProgress")
}

fn is_terminal(status: &str) -> bool {
    matches!(status, "completed" | "failed" | "interrupted")
}

/// Replays native turns, oldest first, as authoritative events. A running
/// turn is projected as started, followed by each of its finished items,
/// which restores items whose live events were lost.
pub(super) fn project_turns(
    store: &crate::workbench::store::Store,
    binding_id: &str,
    thread_id: &str,
    epoch: u64,
    turns: &[Value],
) -> crate::workbench::store::WorkbenchResult<()> {
    for turn in turns {
        let Some(turn_id) = turn_id(turn) else {
            continue;
        };
        let status = turn_status(turn);
        if is_terminal(status) {
            let event = NormalizedEvent::TurnCompleted {
                epoch,
                thread_id: thread_id.to_string(),
                turn_id: turn_id.to_string(),
                status: status.to_string(),
                turn: turn.clone(),
            };
            store.project_event(binding_id, &event)?;
            continue;
        }
        // The store ignores a started turn's items, so they are left out of
        // its payload and projected one by one.
        let event = NormalizedEvent::TurnStarted {
            epoch,
            thread_id: thread_id.to_string(),
            turn_id: turn_id.to_string(),
            turn: without_items(turn),
        };
        store.project_event(binding_id, &event)?;
        project_items(store, binding_id, thread_id, epoch, turn_id, turn)?;
    }
    Ok(())
}

/// Projects a turn's finished items one by one. An item already projected for
/// this binding in this epoch has the same operation id, so the store skips it.
/// A running item is left to its own completion event, whose operation id a
/// partial copy here would take.
fn project_items(
    store: &crate::workbench::store::Store,
    binding_id: &str,
    thread_id: &str,
    epoch: u64,
    turn_id: &str,
    turn: &Value,
) -> crate::workbench::store::WorkbenchResult<()> {
    let items = turn.get("items").and_then(Value::as_array);
    for item in items.into_iter().flatten() {
        if item.get("status").and_then(Value::as_str) == Some("inProgress") {
            continue;
        }
        let (Some(item_id), Some(item_kind)) = (
            item.get("id").and_then(Value::as_str),
            item.get("type").and_then(Value::as_str),
        ) else {
            continue;
        };
        let event = NormalizedEvent::ItemCompleted {
            epoch,
            thread_id: thread_id.to_string(),
            turn_id: turn_id.to_string(),
            item_id: item_id.to_string(),
            item_kind: item_kind.to_string(),
            item: item.clone(),
        };
        store.project_event(binding_id, &event)?;
    }
    Ok(())
}

fn without_items(turn: &Value) -> Value {
    let Some(fields) = turn.as_object() else {
        return turn.clone();
    };
    let mut summary: serde_json::Map<String, Value> = fields
        .iter()
        .filter(|(key, _)| key.as_str() != "items")
        .map(|(key, value)| (key.clone(), value.clone()))
        .collect();
    summary.insert("items".to_string(), Value::Array(Vec::new()));
    Value::Object(summary)
}

#[cfg(test)]
mod tests;
