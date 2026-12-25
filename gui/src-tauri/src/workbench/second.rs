//! The conversation's second model: one read-only turn by another connection.
//!
//! The turn runs through the ordinary submission path in the same
//! conversation, so it holds the turn permit, streams, stops and recovers like
//! any other. It differs in three ways: it uses the connection saved under
//! `secondModel` instead of the conversation's own, it can read the project
//! but never change it, and it receives instructions that are not saved as the
//! message. The conversation's saved settings are not changed.
//!
//! The turn binds the conversation to the second connection, as a provider
//! switch does. The first model's next turn therefore starts from the app's
//! own history, which includes what the second model said.

use super::research::{resolve_access, EffectiveHarness, ToolAccess};
use super::runtime::{kind::chosen_connection, RuntimeKind};
use super::store::{Store, TranscriptCursor, WorkbenchError, WorkbenchResult};
use super::transcript_text::transcript_text;
use crate::connections::ConnectionId;
use rusqlite::{params, OptionalExtension as _};
use serde::Deserialize;
use serde_json::{json, Value};

#[cfg(test)]
mod tests;

/// What the second model is asked for. The renderer reads the same kind from
/// the submission ID, which starts with `second-<kind>-`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SecondKind {
    /// An opinion on an answer already in the conversation.
    Opinion,
    /// An answer to a message the first model is answering separately.
    Independent,
    /// A message the researcher addressed to the second model.
    Reply,
}

impl SecondKind {
    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Opinion => "opinion",
            Self::Independent => "independent",
            Self::Reply => "reply",
        }
    }
}

/// One read-only turn by the conversation's second model. The renderer sends
/// the kind and the subject; `workbench::second::prepare` fills in the rest.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SecondTurn {
    pub(crate) kind: SecondKind,
    /// The recipient shown when the action was taken. Never used as authority.
    #[serde(default)]
    pub(crate) expected: Value,
    /// The answer an opinion is about. The latest answer when absent.
    #[serde(default)]
    pub(crate) subject_item_id: Option<String>,
    /// Text the researcher selected in that answer, for an opinion on it
    /// alone. As shown on screen, so it may differ from the saved Markdown.
    #[serde(default)]
    pub(crate) passage: Option<String>,
    /// The conversation's settings as this turn sees them: the second model's
    /// connection, model and thinking, with read-only access.
    #[serde(skip)]
    pub(crate) overrides: Value,
    /// Sent with the history for this turn only; never saved as the message.
    #[serde(skip)]
    pub(crate) instructions: String,
    /// First half of a message addressed to both models.
    #[serde(default)]
    pub(crate) first_submission_id: Option<String>,
    /// Exclusive history boundary derived by the host for that submission.
    #[serde(skip)]
    pub(crate) history_before: Option<crate::workbench::store::TranscriptCursor>,
}

/// The settings key that holds the second model: `{runtime, model?, effort?}`.
pub(crate) const SETTING: &str = "secondModel";

/// Present only in the settings a second model's turn sees.
const TURN_MARK: &str = "secondTurn";

/// The question and the answer quoted to the second model are each bounded,
/// so one long message cannot crowd out the instructions.
const MAX_QUOTED_BYTES: usize = 48 * 1024;

/// The name a model is called in history and instructions.
pub(crate) fn speaker(connection: ConnectionId) -> &'static str {
    match connection {
        ConnectionId::ClaudeCode | ConnectionId::ClaudeCodeApi | ConnectionId::AnthropicApi => {
            "Claude"
        }
        ConnectionId::OpenAiApi => "OpenAI",
        ConnectionId::GeminiApi => "Gemini",
        ConnectionId::Local => "Local model",
        ConnectionId::Chatgpt => "ChatGPT",
    }
}

fn invalid(message: &str) -> WorkbenchError {
    WorkbenchError::invalid(message)
}

/// The conversation's saved settings as its second model's turn sees them.
fn turn_overrides(saved: Value) -> WorkbenchResult<Value> {
    let first = chosen_connection(&saved)?;
    let chosen = saved[SETTING].clone();
    let runtime = chosen["runtime"]
        .as_str()
        .ok_or_else(|| invalid("Choose a second model for this conversation first."))?;
    let second = ConnectionId::from_runtime(runtime).map_err(WorkbenchError::invalid)?;
    if second == first {
        return Err(invalid(
            "The second model must use a different connection from the conversation's model.",
        ));
    }
    let mut overrides = match saved {
        Value::Object(map) => map,
        _ => Default::default(),
    };
    overrides.insert("runtime".into(), json!(runtime));
    for key in ["model", "effort"] {
        match chosen[key].as_str().filter(|value| !value.is_empty()) {
            Some(value) => overrides.insert(key.into(), json!(value)),
            None => overrides.remove(key),
        };
    }
    // Read-only, and never waiting on an approval nobody was asked for.
    overrides.insert("mode".into(), json!("inspect"));
    overrides.insert("approvalMode".into(), json!("sandbox"));
    // Sets this turn's harness apart from any the conversation's own settings
    // can produce. Its native thread holds this turn's instructions, and a
    // later change of the conversation's model must never resume it.
    overrides.insert(TURN_MARK.into(), json!(true));
    Ok(Value::Object(overrides))
}

/// Whether `harness` was resolved for a second model's turn.
pub(crate) fn marked(harness: &EffectiveHarness) -> bool {
    harness.value_sources.get(TURN_MARK).is_some()
}

/// What a turn's tools may do now, from the conversation's current settings.
/// `second` is a second model's turn, whose tools are checked against what such
/// a turn would be given, not the conversation's own access: it stays read-only
/// where the conversation allows edits, and still stops when the conversation's
/// access narrows.
pub(crate) fn access_now(
    store: &Store,
    session_id: &str,
    second: bool,
) -> WorkbenchResult<ToolAccess> {
    if !second {
        return resolve_access(store, session_id, None);
    }
    let saved = store.session_snapshot(session_id)?.session.overrides;
    let Ok(overrides) = turn_overrides(saved) else {
        // The second model was removed, or is now the conversation's own
        // connection, so this turn has no settings left to run with.
        return Err(invalid("The second model changed; send a new message"));
    };
    resolve_access(store, session_id, Some(&overrides))
}

/// Fills in what the second model's turn runs with. Nothing is written.
pub(crate) fn prepare(
    store: &Store,
    session_id: &str,
    submission_id: &str,
    text: &str,
    turn: &mut SecondTurn,
) -> WorkbenchResult<()> {
    // The renderer reads the kind back from this ID, on every device.
    if !submission_id.starts_with(&format!("second-{}-", turn.kind.name())) {
        return Err(invalid("This message is not addressed to the second model"));
    }
    let passage = turn
        .passage
        .as_deref()
        .map(str::trim)
        .filter(|passage| !passage.is_empty())
        .map(|passage| bounded(passage.to_owned()));
    if passage.is_some() && turn.kind != SecondKind::Opinion {
        return Err(invalid(
            "Only a second opinion can be about a selected passage.",
        ));
    }
    let saved = store.session_snapshot(session_id)?.session.overrides;
    let first = speaker(chosen_connection(&saved)?);
    let chosen = saved[SETTING].clone();
    turn.overrides = turn_overrides(saved)?;
    // A queued send can outlive a change in another window or a failed save.
    // Compare the actual routing fields, not the session revision (draft
    // autosaves advance it without changing the destination).
    if ["runtime", "model", "effort"].iter().any(|key| {
        chosen[*key].as_str().unwrap_or_default()
            != turn.expected[*key].as_str().unwrap_or_default()
    }) {
        return Err(invalid(
            "The second model changed. Choose it again before sending.",
        ));
    }
    let own = speaker(chosen_connection(&turn.overrides)?);
    turn.instructions = match turn.kind {
        SecondKind::Opinion => {
            let (question, answer, first) = subject(store, session_id, turn.subject_item_id.as_deref())?;
            opinion_instructions(first, own, question.as_deref(), &answer, passage.as_deref())
        }
        SecondKind::Independent => {
            turn.history_before = Some(first_boundary(store,session_id,turn.first_submission_id.as_deref(),text)?);
            format!("You are {own}, the second model in this conversation. {first} is answering the researcher's message separately and you have not seen that answer. Give your own answer to the current message, from the history and the project files. {ACCESS}")
        }
        SecondKind::Reply => format!("You are {own}, the second model in this conversation. The first model is {first}; each assistant message in the history names its speaker. The researcher has addressed the current message to you. Answer it directly. Where you disagree with {first}, say so and give the evidence. {ACCESS}"),
    };
    Ok(())
}

const ACCESS: &str = "You can read the project but not change it. Do not ask for edit access; describe any change you would make instead.";

fn opinion_instructions(
    first: &str,
    own: &str,
    question: Option<&str>,
    answer: &str,
    passage: Option<&str>,
) -> String {
    let question = question
        .map(|question| format!("The researcher's message:\n<message>\n{question}\n</message>\n\n"))
        .unwrap_or_default();
    // A selected passage is checked on its own; the rest of the answer is
    // context for it.
    let (subject, scope, selected) = match passage {
        Some(passage) => (
            "a passage of an answer",
            "Verify the selected passage, using the rest of the answer only as context; do not rewrite it.",
            format!("\n\nThe passage the researcher selected, as shown on screen:\n<passage>\n{passage}\n</passage>"),
        ),
        None => ("an answer", "Verify the answer; do not rewrite it.", String::new()),
    };
    let verdict = if passage.is_some() {
        "passage"
    } else {
        "answer"
    };
    format!(
        "You are {own}, giving a second opinion on {subject} from {first} in the conversation above. The researcher asked for it and will read it beside that answer.\n\
         - {scope} Open the project files it relies on before judging it.\n\
         - Begin with one line that says whether the {verdict} holds, holds with corrections, does not hold, or could not be verified.\n\
         - Then give numbered points. Each says what you checked, where (file and line, equation, table cell, or source passage), and what is confirmed or wrong.\n\
         - End with one line on what you did not check.\n\
         - No praise and no summary of the answer. Do not defer to {first}: agree only with what you verified.\n\
         {ACCESS}\n\n\
         {question}The answer under review, from {first}:\n<answer>\n{answer}\n</answer>{selected}"
    )
}

fn bounded(mut text: String) -> String {
    if text.len() > MAX_QUOTED_BYTES {
        let end = text.floor_char_boundary(MAX_QUOTED_BYTES);
        text.truncate(end);
        text.push_str("\n[Shortened by Pipeline. The full message is in the history.]");
    }
    text
}

/// The answer an opinion is about and the researcher's message before it.
fn subject(
    store: &Store,
    session_id: &str,
    item_id: Option<&str>,
) -> WorkbenchResult<(Option<String>, String, &'static str)> {
    let failed = |error| WorkbenchError::storage("Failed to read the answer to review", error);
    let connection = store.connection()?;
    const ITEMS: &str = "FROM transcript_items i JOIN session_bindings b ON b.id=i.binding_id WHERE b.session_id=?1 AND i.is_final=1 AND lower(i.item_kind) LIKE '%message%'";
    let answer: Option<(String, String, String, String)> = match item_id {
        Some(item) => connection
            .query_row(
                &format!("SELECT i.id,i.created_at,i.payload_json,b.runtime_namespace {ITEMS} AND lower(i.item_kind) NOT LIKE '%user%' AND i.id=?2"),
                params![session_id, item],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
            )
            .optional(),
        None => connection
            .query_row(
                &format!("SELECT i.id,i.created_at,i.payload_json,b.runtime_namespace {ITEMS} AND lower(i.item_kind) NOT LIKE '%user%' ORDER BY i.created_at DESC,i.id DESC LIMIT 1"),
                [session_id],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
            )
            .optional(),
    }
    .map_err(failed)?;
    let (id, created_at, payload, namespace) =
        answer.ok_or_else(|| invalid("There is no answer to give a second opinion on."))?;
    let text = |payload: String| {
        transcript_text(&serde_json::from_str(&payload).unwrap_or(Value::Null)).map(bounded)
    };
    let payload: Value = serde_json::from_str(&payload).unwrap_or(Value::Null);
    let author = match payload["runtime"].as_str().map(ConnectionId::from_runtime) {
        Some(Ok(connection)) => speaker(connection),
        _ => match RuntimeKind::of_namespace(&namespace) {
            Some(RuntimeKind::Claude) => "Claude",
            Some(RuntimeKind::Codex) => "ChatGPT",
            Some(RuntimeKind::Api) | None => "the assistant",
        },
    };
    let answer = transcript_text(&payload)
        .map(bounded)
        .ok_or_else(|| invalid("That answer has no text to give an opinion on."))?;
    let question: Option<String> = connection
        .query_row(
            &format!("SELECT i.payload_json {ITEMS} AND lower(i.item_kind) LIKE '%user%' AND (i.created_at,i.id) < (?2,?3) ORDER BY i.created_at DESC,i.id DESC LIMIT 1"),
            params![session_id, created_at, id],
            |row| row.get(0),
        )
        .optional()
        .map_err(failed)?;
    Ok((question.and_then(text), answer, author))
}

/// Find the first item of the exact completed turn, in the same order the
/// history reader uses. Even an answer tied with the question is excluded.
fn first_boundary(
    store: &Store,
    session: &str,
    submission: Option<&str>,
    text: &str,
) -> WorkbenchResult<TranscriptCursor> {
    let missing =
        || invalid("Could not verify the first message. The independent answer was not sent.");
    let submission = submission
        .filter(|id| !id.is_empty() && !id.starts_with("second-"))
        .ok_or_else(missing)?;
    let failed = |error| WorkbenchError::storage("Failed to read the first message", error);
    let connection = store.connection()?;
    let mut statement=connection.prepare(
        "SELECT i.payload_json, first.created_at, first.id
         FROM turns t JOIN session_bindings b ON b.id=t.binding_id
         JOIN transcript_items i ON i.turn_id=t.id AND i.binding_id=t.binding_id
         JOIN transcript_items first ON first.id=(
           SELECT f.id FROM transcript_items f WHERE f.binding_id=t.binding_id AND f.turn_id=t.id
           ORDER BY f.created_at,f.id LIMIT 1)
         WHERE b.session_id=?1 AND t.client_submission_id=?2 AND t.state='completed'
         AND i.is_final=1 AND lower(i.item_kind) LIKE '%user%' AND lower(i.item_kind) LIKE '%message%'
         LIMIT 2").map_err(failed)?;
    let mut rows = statement
        .query(params![session, submission])
        .map_err(failed)?;
    let row = rows.next().map_err(failed)?.ok_or_else(missing)?;
    let payload: String = row.get(0).map_err(failed)?;
    let cursor = TranscriptCursor {
        created_at: row.get(1).map_err(failed)?,
        id: row.get(2).map_err(failed)?,
    };
    let saved = transcript_text(&serde_json::from_str(&payload).unwrap_or(Value::Null));
    if rows.next().map_err(failed)?.is_some()
        || saved.as_deref().map(str::trim) != Some(text.trim())
    {
        return Err(missing());
    }
    Ok(cursor)
}
