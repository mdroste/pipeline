//! How a conversation's turn ended, and what it said, for an automation step.
use super::{canonical_state, error, Store, WorkbenchResult};
use rusqlite::{params, OptionalExtension};
use serde_json::{json, Value};

type SubmittedTurn = (String, String, String, Option<String>, Option<String>);
/// The most of one reply an automation step carries. The longest research
/// manuscript fits, with its fields, reviewer responses and JSON escaping.
const REPLY_LIMIT: usize = 512 * 1024;
/// Progress messages kept beside a separate final answer.
const PROGRESS_LIMIT: usize = 64 * 1024;
const REPLY_MESSAGES: usize = 100;
#[derive(Debug)]
pub(super) struct TurnReply {
    pub(super) text: String,
    pub(super) final_text: Option<String>,
    /// Older messages were left out of `text`.
    pub(super) truncated: bool,
    /// The answer itself is over the limit, so no step may use it as complete.
    pub(super) too_long: bool,
    /// The assistant had to stop at a limit, and says what remains.
    pub(super) cut_off: bool,
}
pub(super) fn submitted_turn(
    store: &Store,
    session: &str,
    operation: &str,
) -> WorkbenchResult<Option<SubmittedTurn>> {
    let c = store.pooled_connection()?;
    submitted_turn_on(&c, session, operation)
}
fn submitted_turn_on(
    c: &rusqlite::Connection,
    session: &str,
    operation: &str,
) -> WorkbenchResult<Option<SubmittedTurn>> {
    c.query_row("SELECT t.id,t.state,b.provider_thread_id,t.provider_turn_id,t.error_json FROM turns t JOIN session_bindings b ON b.id=t.binding_id WHERE b.session_id=?1 AND t.client_submission_id=?2 ORDER BY b.incarnation DESC LIMIT 1",params![session,operation],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?,r.get(4)?))).optional().map_err(error)
}
pub(super) fn ended(state: &str) -> bool {
    matches!(
        canonical_state(state),
        "completed" | "failed" | "interrupted" | "cancelled"
    )
}
/// True only while the submitted turn is open and its runtime still owns it.
/// A store row left open by a crash is not a running turn.
pub fn turn_running(store: &Store, session: &str, operation: &str) -> WorkbenchResult<bool> {
    Ok(
        submitted_turn(store, session, operation)?.is_some_and(|(_, state, thread, turn, _)| {
            !ended(&state)
                && turn
                    .is_some_and(|turn| super::super::runtime::turn_has_live_owner(&thread, &turn))
        }),
    )
}
/// The longest reason a step carries for a turn that did not finish.
const TURN_ERROR_LIMIT: usize = 1000;
/// Why a turn did not finish, as the researcher should read it. Codex records an
/// object that may name the reason; API and Claude turns record plain text.
fn turn_error(stored: &str) -> Option<String> {
    let value: Value = serde_json::from_str(stored).ok()?;
    let plain = match value["codexErrorInfo"].as_str() {
        Some("usageLimitExceeded") => {
            Some("The ChatGPT usage limit was reached. Retry after it resets.")
        }
        // Ours says whether to sign in again or that the account can't be used.
        Some("unauthorized") if !crate::agent_runtime::codex::turn_error::explained(&value) => {
            Some("ChatGPT sign-in needs attention. Reconnect in Settings, then retry.")
        }
        _ => None,
    };
    let message = plain
        .or_else(|| value.as_str())
        .or_else(|| value["message"].as_str())?
        .trim();
    (!message.is_empty()).then(|| crate::text::prefix(message, TURN_ERROR_LIMIT).to_string())
}
/// The name Codex gives a failure: a word, or an object with details under it.
fn turn_error_code(stored: &str) -> Option<String> {
    let value: Value = serde_json::from_str(stored).ok()?;
    let code = &value["codexErrorInfo"];
    code.as_str()
        .or_else(|| code.as_object()?.keys().next().map(String::as_str))
        .map(|code| crate::text::prefix(code, 100).to_owned())
}
/// Whether a turn ended with nothing but text: no tool, command, file change
/// or anything this doesn't recognize. Sending its message again can then
/// repeat nothing. False when the turn isn't in this conversation.
pub fn turn_only_spoke(store: &Store, session: &str, turn: &str) -> WorkbenchResult<bool> {
    store.connection()?.query_row(
        "SELECT EXISTS(SELECT 1 FROM turns t JOIN session_bindings b ON b.id=t.binding_id WHERE b.session_id=?1 AND t.provider_turn_id=?2)
         AND NOT EXISTS(SELECT 1 FROM transcript_items i JOIN turns t ON t.id=i.turn_id JOIN session_bindings b ON b.id=t.binding_id
             WHERE b.session_id=?1 AND t.provider_turn_id=?2
             AND lower(i.item_kind) NOT IN ('usermessage','user_message','agentmessage','agent_message','reasoning','apiusage','error'))",
        params![session, turn],
        |row| row.get(0),
    ).map_err(error)
}
/// The newest turn in the conversation when it belongs to one of these task
/// operations: its cursor, and whether it has ended. A step checks the turn
/// before it, so nothing else has moved the conversation in between.
pub fn own_newest_turn(
    store: &Store,
    session: &str,
    operations: &[String],
) -> WorkbenchResult<Option<(String, bool)>> {
    let newest: Option<(String, String, Option<String>)> = store.connection()?.query_row("SELECT t.id,t.state,t.client_submission_id FROM turns t JOIN session_bindings b ON b.id=t.binding_id WHERE b.session_id=?1 ORDER BY t.created_at DESC,t.id DESC LIMIT 1",[session],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?))).optional().map_err(error)?;
    Ok(newest.and_then(|(id, state, submission)| {
        let submission = submission?;
        let operation = submission.strip_prefix("task-")?;
        operations
            .iter()
            .any(|known| known == operation)
            .then(|| (format!("{id}:{}", canonical_state(&state)), ended(&state)))
    }))
}
pub fn outcome(store: &Store, session: &str, operation: &str) -> WorkbenchResult<Option<Value>> {
    read_outcome(store, session, operation, false)
}

/// Pollers only need the reply after the turn has ended.
pub fn terminal_outcome(
    store: &Store,
    session: &str,
    operation: &str,
) -> WorkbenchResult<Option<Value>> {
    read_outcome(store, session, operation, true)
}

fn read_outcome(
    store: &Store,
    session: &str,
    operation: &str,
    terminal_only: bool,
) -> WorkbenchResult<Option<Value>> {
    let mut c = store.pooled_connection()?;
    let tx = c.transaction().map_err(error)?;
    let Some((id, state, thread, turn, failure)) = submitted_turn_on(&tx, session, operation)?
    else {
        return Ok(None);
    };
    if terminal_only && !ended(&state) {
        return Ok(None);
    }
    let (items, older) = reply_items(&tx, &id)?;
    tx.commit().map_err(error)?;
    drop(c);
    let reply = turn_text(items)?;
    let answer = reply.final_text.as_deref().unwrap_or(&reply.text);
    let state = canonical_state(&state);
    let mut value = json!({"state":state,"threadId":thread,"turnId":turn,"text":reply.text,"finalText":reply.final_text,"answer":answer,"cursor":format!("{id}:{}", state),"truncated":older || reply.truncated});
    if reply.too_long {
        value["replyTooLong"] = json!(true);
    }
    if reply.cut_off && state == "completed" {
        value["cutOff"] = json!(true);
    }
    if let Some(code) = failure.as_deref().and_then(turn_error_code) {
        value["errorCode"] = json!(code);
    }
    if let Some(failure) = failure.as_deref().and_then(turn_error) {
        value["error"] = json!(failure);
    }
    Ok(Some(value))
}
/// A turn's newest messages, oldest first, and whether older ones were left out.
/// Items of one turn can share a timestamp, so the final answer is read on its
/// own rather than trusted to be among the newest.
fn reply_items(c: &rusqlite::Connection, turn: &str) -> WorkbenchResult<(Vec<String>, bool)> {
    const MESSAGES: &str = "SELECT id,payload_json FROM transcript_items WHERE turn_id=?1 AND is_final=1 AND lower(item_kind) LIKE '%agentmessage%'";
    let read = |sql: String, limit: usize| -> WorkbenchResult<Vec<(String, String)>> {
        let mut stmt = c.prepare(&sql).map_err(error)?;
        let rows = stmt
            .query_map(params![turn, limit as i64], |r| Ok((r.get(0)?, r.get(1)?)))
            .map_err(error)?
            .collect::<Result<Vec<_>, _>>()
            .map_err(error);
        rows
    };
    let mut items = read(
        format!("{MESSAGES} ORDER BY created_at DESC,id DESC LIMIT ?2"),
        REPLY_MESSAGES + 1,
    )?;
    let older = items.len() > REPLY_MESSAGES;
    items.truncate(REPLY_MESSAGES);
    items.reverse();
    let finals = read(
        format!("{MESSAGES} AND CASE WHEN json_valid(payload_json) THEN json_extract(payload_json,'$.phase') END='final_answer' ORDER BY created_at DESC,id DESC LIMIT ?2"),
        2,
    )?;
    for item in finals {
        if !items.iter().any(|(id, _)| *id == item.0) {
            items.push(item);
        }
    }
    Ok((items.into_iter().map(|(_, body)| body).collect(), older))
}
/// Keeps the newest messages. A long final answer travels on its own, so it is
/// not repeated in `text`, and an answer over the limit is reported, never cut.
pub(super) fn turn_text(items: Vec<String>) -> WorkbenchResult<TurnReply> {
    let mut messages = Vec::new();
    let mut cut_off = false;
    for item in items {
        let v: Value = serde_json::from_str(&item).map_err(error)?;
        if let Some(s) = v.get("text").and_then(Value::as_str) {
            let phase = v.get("phase").and_then(Value::as_str);
            let last = phase == Some("final_answer");
            cut_off |= phase == Some("incomplete");
            messages.push((s.to_string(), last));
        }
    }
    let mut finals = messages.iter().filter(|m| m.1);
    let final_text = match (finals.next(), finals.next()) {
        (Some((only, _)), None) => Some(only.clone()),
        _ => None,
    };
    let separate = final_text.is_some();
    let limit = if separate {
        PROGRESS_LIMIT
    } else {
        REPLY_LIMIT
    };
    let mut kept = Vec::new();
    let mut bytes = 0;
    let mut truncated = false;
    for (text, last) in messages.iter().rev() {
        if bytes + text.len() + 1 > limit {
            if separate && *last {
                continue;
            }
            truncated = true;
            break;
        }
        bytes += text.len() + 1;
        kept.push(text.as_str());
    }
    kept.reverse();
    let mut text = kept.join("\n");
    let too_long = match &final_text {
        Some(answer) => answer.len() > REPLY_LIMIT,
        None => kept.is_empty() && !messages.is_empty(),
    };
    if too_long && text.is_empty() {
        let newest = messages.last().map_or("", |m| m.0.as_str());
        text = crate::text::prefix(newest, PROGRESS_LIMIT).to_string();
    }
    Ok(TurnReply {
        text,
        final_text: final_text.filter(|_| !too_long),
        truncated,
        too_long,
        cut_off,
    })
}

#[cfg(test)]
pub fn deliver(
    store: &Store,
    session: &str,
    operation: &str,
    value: Value,
) -> WorkbenchResult<Value> {
    super::delivery::deliver(store, session, operation, value, Vec::new())
}
