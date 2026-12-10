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

use super::research::{resolve_harness_as, EffectiveHarness};
use super::runtime::{SecondKind, SecondTurn};
use super::store::{Store, WorkbenchError, WorkbenchResult};
use super::transcript_text::transcript_text;
use rusqlite::{params, OptionalExtension as _};
use serde_json::{json, Value};

#[cfg(test)]
mod tests;

/// The settings key that holds the second model: `{runtime, model?, effort?}`.
pub(crate) const SETTING: &str = "secondModel";

/// Present only in the settings a second model's turn sees.
const TURN_MARK: &str = "secondTurn";

/// The question and the answer quoted to the second model are each bounded,
/// so one long message cannot crowd out the instructions.
const MAX_QUOTED_BYTES: usize = 48 * 1024;

/// The name a model is called in history and instructions.
pub(crate) fn speaker(runtime: &str) -> &'static str {
    match runtime {
        "claude" | "claude-code-api" | "anthropic-api" => "Claude",
        "openai-api" => "OpenAI",
        "google-api" => "Gemini",
        "local" => "Local model",
        _ => "ChatGPT",
    }
}

fn invalid(message: &str) -> WorkbenchError {
    WorkbenchError::invalid(message)
}

/// The conversation's saved settings as its second model's turn sees them.
fn turn_overrides(saved: Value) -> WorkbenchResult<Value> {
    let first = saved["runtime"].as_str().unwrap_or("codex").to_owned();
    let chosen = saved[SETTING].clone();
    let runtime = chosen["runtime"]
        .as_str()
        .ok_or_else(|| invalid("Choose a second model for this conversation first."))?;
    crate::connections::ConnectionId::from_runtime(runtime).map_err(WorkbenchError::invalid)?;
    if runtime == first {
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

/// The harness a second model's turn would be given now, from the
/// conversation's current settings. The turn's tools are checked against this,
/// not the conversation's own access: the turn stays read-only where the
/// conversation allows edits, and still stops when the conversation's access
/// narrows.
pub(crate) fn turn_harness(store: &Store, session_id: &str) -> WorkbenchResult<EffectiveHarness> {
    let saved = store.session_snapshot(session_id)?.session.overrides;
    let Ok(overrides) = turn_overrides(saved) else {
        // The second model was removed, or is now the conversation's own
        // connection, so this turn has no settings left to run with.
        return Err(invalid("The second model changed; send a new message"));
    };
    resolve_harness_as(store, session_id, &overrides)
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
    let first = speaker(saved["runtime"].as_str().unwrap_or("codex"));
    turn.overrides = turn_overrides(saved)?;
    let own = speaker(turn.overrides["runtime"].as_str().unwrap_or_default());
    turn.instructions = match turn.kind {
        SecondKind::Opinion => {
            let (question, answer) = subject(store, session_id, turn.subject_item_id.as_deref())?;
            opinion_instructions(first, own, question.as_deref(), &answer, passage.as_deref())
        }
        SecondKind::Independent => {
            turn.history_before = Some(text.to_owned());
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
        let mut end = MAX_QUOTED_BYTES;
        while !text.is_char_boundary(end) {
            end -= 1;
        }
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
) -> WorkbenchResult<(Option<String>, String)> {
    let failed = |error| WorkbenchError::storage("Failed to read the answer to review", error);
    let connection = store.connection()?;
    const ITEMS: &str = "FROM transcript_items i JOIN session_bindings b ON b.id=i.binding_id WHERE b.session_id=?1 AND i.is_final=1 AND lower(i.item_kind) LIKE '%message%'";
    let answer: Option<(String, String, String)> = match item_id {
        Some(item) => connection
            .query_row(
                &format!("SELECT i.id,i.created_at,i.payload_json {ITEMS} AND lower(i.item_kind) NOT LIKE '%user%' AND i.id=?2"),
                params![session_id, item],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
            )
            .optional(),
        None => connection
            .query_row(
                &format!("SELECT i.id,i.created_at,i.payload_json {ITEMS} AND lower(i.item_kind) NOT LIKE '%user%' ORDER BY i.created_at DESC,i.id DESC LIMIT 1"),
                [session_id],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
            )
            .optional(),
    }
    .map_err(failed)?;
    let (id, created_at, payload) =
        answer.ok_or_else(|| invalid("There is no answer to give a second opinion on."))?;
    let text = |payload: String| {
        transcript_text(&serde_json::from_str(&payload).unwrap_or(Value::Null)).map(bounded)
    };
    let answer =
        text(payload).ok_or_else(|| invalid("That answer has no text to give an opinion on."))?;
    let question: Option<String> = connection
        .query_row(
            &format!("SELECT i.payload_json {ITEMS} AND lower(i.item_kind) LIKE '%user%' AND (i.created_at,i.id) < (?2,?3) ORDER BY i.created_at DESC,i.id DESC LIMIT 1"),
            params![session_id, created_at, id],
            |row| row.get(0),
        )
        .optional()
        .map_err(failed)?;
    Ok((question.and_then(text), answer))
}
