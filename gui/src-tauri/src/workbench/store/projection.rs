//! Bounded native event projection into durable turns and transcript items.

use super::{
    map_constraint, new_id, validate_provider_id, WorkbenchError, WorkbenchResult,
    MAX_PROJECTED_PAYLOAD_BYTES,
};
use rusqlite::{params, Connection, OptionalExtension as _};
use serde_json::Value;

pub(super) fn required_json_string<'a>(
    value: &'a Value,
    key: &str,
    context: &str,
) -> WorkbenchResult<&'a str> {
    value
        .get(key)
        .and_then(Value::as_str)
        .ok_or_else(|| WorkbenchError::invalid(format!("{context} omitted string field {key}")))
}

fn encode_projected_payload(value: &Value, context: &str) -> WorkbenchResult<String> {
    let encoded =
        serde_json::to_string(value).map_err(|error| WorkbenchError::storage(context, error))?;
    if encoded.len() > MAX_PROJECTED_PAYLOAD_BYTES {
        return Err(WorkbenchError::invalid(format!(
            "{context} exceeded {MAX_PROJECTED_PAYLOAD_BYTES} bytes"
        )));
    }
    Ok(encoded)
}

fn ensure_projected_turn(
    connection: &Connection,
    binding_id: &str,
    provider_turn_id: &str,
    timestamp: &str,
) -> WorkbenchResult<String> {
    // Preserve the old submission-key order on duplicate provider IDs.
    // Unary + prevents choosing the submission index just to avoid sorting.
    if let Some(id) = connection
        .query_row(
            "SELECT id FROM turns WHERE binding_id = ?1 AND provider_turn_id = ?2 ORDER BY +client_submission_id LIMIT 1",
            params![binding_id, provider_turn_id],
            |row| row.get(0),
        )
        .optional()
        .map_err(|error| WorkbenchError::storage("Failed to inspect projected turn", error))?
    {
        return Ok(id);
    }
    let id = new_id("turn")?;
    let provisional_submission_id = format!("provider:{provider_turn_id}");
    // Reconnecting gives the thread a new binding. The same native turn
    // still belongs to its original submission and immutable snapshots.
    // An unrelated thread can reuse a turn id, even in the same session.
    connection
        .execute(
            "INSERT INTO turns (id, binding_id, client_submission_id, provider_turn_id,
                                instruction_snapshot_id, config_snapshot_id, context_snapshot_id,
                                model, state, created_at, updated_at)
             SELECT ?1, ?2, COALESCE(prior.client_submission_id, ?3), ?4,
                    prior.instruction_snapshot_id, prior.config_snapshot_id, prior.context_snapshot_id,
                    prior.model, 'inProgress', ?5, ?5
             FROM session_bindings current
             LEFT JOIN turns prior ON prior.id = (
                SELECT t.id FROM session_bindings b JOIN turns t ON t.binding_id = b.id
                WHERE b.session_id = current.session_id
                  AND b.provider_thread_id = current.provider_thread_id
                  AND b.incarnation < current.incarnation AND t.provider_turn_id = ?4
                ORDER BY b.incarnation DESC, +t.client_submission_id LIMIT 1)
             WHERE current.id = ?2",
            params![id, binding_id, provisional_submission_id, provider_turn_id, timestamp],
        )
        .map_err(|error| map_constraint("Failed to create projected turn", error))?;
    Ok(id)
}

pub(super) fn upsert_projected_turn(
    connection: &Connection,
    binding_id: &str,
    provider_turn_id: &str,
    turn: &Value,
    timestamp: &str,
    terminal: bool,
) -> WorkbenchResult<()> {
    validate_provider_id("provider turn id", provider_turn_id)?;
    // The native frame bounds the transaction (64 MiB). Only the thread
    // id goes in the journal. Bound the persisted metadata independently
    // of the items, each of which has its own transcript-page limit.
    let id = ensure_projected_turn(connection, binding_id, provider_turn_id, timestamp)?;
    let state = required_json_string(turn, "status", "projected turn")?;
    validate_provider_id("projected turn status", state)?;
    let usage = turn
        .get("usage")
        .filter(|value| !value.is_null())
        .map(|value| encode_projected_payload(value, "Projected turn usage"))
        .transpose()?;
    let error = turn
        .get("error")
        .filter(|value| !value.is_null())
        .map(|value| encode_projected_payload(value, "Projected turn error"))
        .transpose()?;
    // A replayed start can arrive after the turn's ending; the ending stands.
    connection
        .execute(
            "UPDATE turns SET state = ?1, usage_json = ?2, error_json = ?3, updated_at = ?4, terminal_at = CASE WHEN ?5 THEN ?4 ELSE terminal_at END WHERE id = ?6 AND (?5 OR terminal_at IS NULL)",
            params![state, usage, error, timestamp, terminal, id],
        )
        .map_err(|error| WorkbenchError::storage("Failed to update projected turn", error))?;
    Ok(())
}

#[allow(clippy::too_many_arguments)]
pub(super) fn upsert_projected_item(
    connection: &Connection,
    binding_id: &str,
    provider_turn_id: &str,
    provider_item_id: &str,
    item_kind: &str,
    item: &Value,
    is_final: bool,
    timestamp: &str,
) -> WorkbenchResult<()> {
    validate_provider_id("provider item id", provider_item_id)?;
    let turn_id = ensure_projected_turn(connection, binding_id, provider_turn_id, timestamp)?;
    let stamped = with_turn_model(connection, &turn_id, item_kind, item)?;
    // A body too large for even an otherwise empty page must not roll
    // back a completed turn. Keep its position and id, without fabricating
    // an answer that would enter model history or search.
    let encoded = serde_json::to_string(stamped.as_ref().unwrap_or(item))
        .map_err(|e| WorkbenchError::storage("Projected transcript item", e))?;
    let (item_kind, payload) = if encoded.len() > MAX_PROJECTED_PAYLOAD_BYTES {
        (
            "pipelineOmission",
            r#"{"text":"A conversation item was too large to save (8 MiB limit)."}"#,
        )
    } else {
        (item_kind, encoded.as_str())
    };
    let id = new_id("item")?;
    // A late started copy must not replace a finished item's payload.
    connection
        .execute(
            "INSERT INTO transcript_items (id, binding_id, turn_id, provider_item_id, item_kind, payload_json, is_final, created_at, updated_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?8) ON CONFLICT(binding_id, provider_item_id) DO UPDATE SET turn_id = excluded.turn_id, item_kind = excluded.item_kind, payload_json = excluded.payload_json, is_final = MAX(transcript_items.is_final, excluded.is_final), updated_at = excluded.updated_at WHERE transcript_items.is_final = 0 OR (excluded.is_final = 1 AND excluded.item_kind != 'pipelineOmission')",
            params![id, binding_id, turn_id, provider_item_id, item_kind, payload, is_final, timestamp],
        )
        .map_err(|error| WorkbenchError::storage("Failed to project transcript item", error))?;
    Ok(())
}

/// An answer from a turn that recorded its model carries that model, the way
/// Claude and API answers do. App Server items never name their model.
fn with_turn_model(
    connection: &Connection,
    turn_id: &str,
    item_kind: &str,
    item: &Value,
) -> WorkbenchResult<Option<Value>> {
    if item_kind != "agentMessage" || item.get("model").is_some() || !item.is_object() {
        return Ok(None);
    }
    let model: Option<String> = connection
        .query_row(
            "SELECT model FROM turns WHERE id = ?1",
            params![turn_id],
            |row| row.get(0),
        )
        .optional()
        .map_err(|error| WorkbenchError::storage("Failed to read the turn's model", error))?
        .flatten();
    Ok(model.map(|model| {
        let mut stamped = item.clone();
        stamped["model"] = Value::String(model);
        stamped
    }))
}

/// Records the model a ChatGPT turn was sent with, and gives it to the
/// turn's answers projected before the turn was recorded.
pub(super) fn record_turn_model_in(
    connection: &Connection,
    binding_id: &str,
    provider_turn_id: &str,
    model: &str,
) -> WorkbenchResult<()> {
    validate_provider_id("provider turn id", provider_turn_id)?;
    let model = model.trim();
    if model.is_empty() || model.len() > 200 || model.chars().any(char::is_control) {
        return Err(WorkbenchError::invalid("Turn model name is invalid"));
    }
    connection
        .execute(
            "UPDATE turns SET model = ?3 WHERE binding_id = ?1 AND provider_turn_id = ?2",
            params![binding_id, provider_turn_id, model],
        )
        .map_err(|error| WorkbenchError::storage("Failed to record the turn's model", error))?;
    connection
        .execute(
            "UPDATE transcript_items SET payload_json = json_set(payload_json, '$.model', ?3)
             WHERE item_kind = 'agentMessage' AND json_extract(payload_json, '$.model') IS NULL
               AND length(CAST(json_set(payload_json, '$.model', ?3) AS BLOB)) <= ?4
               AND turn_id IN (SELECT id FROM turns WHERE binding_id = ?1 AND provider_turn_id = ?2)",
            params![binding_id, provider_turn_id, model, MAX_PROJECTED_PAYLOAD_BYTES as i64],
        )
        .map_err(|error| WorkbenchError::storage("Failed to name the turn's answers", error))?;
    Ok(())
}

#[cfg(test)]
mod tests;
