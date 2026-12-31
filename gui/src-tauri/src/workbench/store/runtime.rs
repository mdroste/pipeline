//! Runtime persistence operations: bindings of a conversation to provider
//! threads, submitted turns, and projected provider events. Each public
//! method commits its own transaction; the helpers below run inside a
//! caller's transaction, so a composite record such as `record_local_turn`
//! commits or rolls back as one.

use super::{
    change_sequence, insert_change, load_active_binding, load_binding, load_session,
    map_constraint, new_id, now, required_json_string, upsert_projected_item,
    upsert_projected_turn, validate_id, validate_provider_id, SessionBinding, Store,
    WorkbenchError, WorkbenchResult,
};
use crate::agent_runtime::events::NormalizedEvent;
use rusqlite::{params, Connection, OptionalExtension, TransactionBehavior};
use serde_json::{json, Value};

/// What an API or Claude turn records before its prompt leaves Pipeline.
pub(crate) struct LocalTurnRecord<'a> {
    pub session_id: &'a str,
    pub runtime_namespace: &'a str,
    pub provider_thread_id: &'a str,
    pub harness_fingerprint: &'a str,
    pub instruction_sources: &'a [String],
    pub client_submission_id: &'a str,
    pub provider_turn_id: &'a str,
    pub config_snapshot_id: &'a str,
    pub context_snapshot_id: &'a str,
    /// The researcher's message, projected with the turn.
    pub user_item: &'a NormalizedEvent,
}

impl Store {
    pub(crate) fn bind_session(
        &self,
        session_id: &str,
        runtime_namespace: &str,
        provider_thread_id: &str,
    ) -> WorkbenchResult<SessionBinding> {
        validate_id("session id", session_id)?;
        validate_id("runtime namespace", runtime_namespace)?;
        validate_provider_id("provider thread id", provider_thread_id)?;
        let mut connection = self.pooled_connection()?;
        let transaction = connection
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(|error| WorkbenchError::storage("Failed to start session binding", error))?;
        let binding = bind_in(
            &transaction,
            session_id,
            runtime_namespace,
            provider_thread_id,
            &now(),
        )?;
        transaction
            .commit()
            .map_err(|error| WorkbenchError::storage("Failed to commit session binding", error))?;
        Ok(binding)
    }

    pub(crate) fn record_turn_submission(
        &self,
        binding_id: &str,
        client_submission_id: &str,
        provider_turn_id: &str,
    ) -> WorkbenchResult<()> {
        validate_id("binding id", binding_id)?;
        validate_id("client submission id", client_submission_id)?;
        validate_provider_id("provider turn id", provider_turn_id)?;
        let mut connection = self.pooled_connection()?;
        let transaction = connection
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(|error| {
                WorkbenchError::storage("Failed to start turn reconciliation", error)
            })?;
        record_turn_in(
            &transaction,
            binding_id,
            client_submission_id,
            provider_turn_id,
            &now(),
        )?;
        transaction
            .commit()
            .map_err(|error| WorkbenchError::storage("Failed to commit turn reconciliation", error))
    }

    /// Binds the conversation, records the turn with its harness and
    /// snapshots, and saves the researcher's message, all in one transaction.
    /// Any failure rolls every part back, so the binding a successful send
    /// would retire stays active and no turn is left open.
    pub(crate) fn record_local_turn(
        &self,
        record: &LocalTurnRecord<'_>,
    ) -> WorkbenchResult<SessionBinding> {
        validate_id("session id", record.session_id)?;
        validate_id("runtime namespace", record.runtime_namespace)?;
        validate_provider_id("provider thread id", record.provider_thread_id)?;
        validate_id("client submission id", record.client_submission_id)?;
        validate_provider_id("provider turn id", record.provider_turn_id)?;
        let timestamp = now();
        let mut connection = self.pooled_connection()?;
        let transaction = connection
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(|error| WorkbenchError::storage("Failed to start turn submission", error))?;
        let binding = bind_in(
            &transaction,
            record.session_id,
            record.runtime_namespace,
            record.provider_thread_id,
            &timestamp,
        )?;
        set_harness_in(
            &transaction,
            &binding.id,
            record.harness_fingerprint,
            record.instruction_sources,
        )?;
        record_turn_in(
            &transaction,
            &binding.id,
            record.client_submission_id,
            record.provider_turn_id,
            &timestamp,
        )?;
        attach_snapshots_in(
            &transaction,
            &binding.id,
            record.client_submission_id,
            record.config_snapshot_id,
            record.context_snapshot_id,
        )?;
        if let Some((thread_id, operation_id)) = projection_operation(&binding.id, record.user_item)
        {
            project_in(
                &transaction,
                &binding.id,
                thread_id,
                &operation_id,
                record.user_item,
                &timestamp,
            )?;
        }
        let binding = load_binding(&transaction, &binding.id)?;
        transaction
            .commit()
            .map_err(|error| WorkbenchError::storage("Failed to commit turn submission", error))?;
        Ok(binding)
    }

    /// Reopening a settled conversation with no live provider cannot recover
    /// anything. Include every binding, even a retired one. Start from the
    /// sparse active-turn index instead of walking the session history.
    pub(crate) fn has_unfinished_turn(&self, session_id: &str) -> WorkbenchResult<bool> {
        validate_id("session id", session_id)?;
        self.pooled_connection()?
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM turns t CROSS JOIN session_bindings b
             ON b.id=t.binding_id WHERE t.terminal_at IS NULL AND b.session_id=?1)",
                [session_id],
                |row| row.get(0),
            )
            .map_err(|e| WorkbenchError::storage("Failed to check unfinished turns", e))
    }

    /// Provider turns of this binding with no recorded ending.
    pub(crate) fn open_provider_turns(&self, binding_id: &str) -> WorkbenchResult<Vec<String>> {
        validate_id("binding id", binding_id)?;
        let connection = self.pooled_connection()?;
        let mut statement = connection
            .prepare("SELECT provider_turn_id FROM turns WHERE binding_id = ?1 AND terminal_at IS NULL AND provider_turn_id IS NOT NULL ORDER BY created_at")
            .map_err(|error| WorkbenchError::storage("Failed to prepare open turns", error))?;
        let turns = statement
            .query_map([binding_id], |row| row.get(0))
            .map_err(|error| WorkbenchError::storage("Failed to read open turns", error))?
            .collect::<Result<_, _>>()
            .map_err(|error| WorkbenchError::storage("Failed to decode open turns", error))?;
        Ok(turns)
    }

    /// This conversation's retired bindings that still hold open provider
    /// turns, as (binding id, namespace, provider thread id). Nothing owns a
    /// turn on a retired binding, so such a turn can only be an orphan.
    pub(crate) fn retired_bindings_with_open_turns(
        &self,
        session_id: &str,
    ) -> WorkbenchResult<Vec<(String, String, String)>> {
        validate_id("session id", session_id)?;
        let connection = self.pooled_connection()?;
        let mut statement = connection
            .prepare("SELECT DISTINCT b.id, b.runtime_namespace, b.provider_thread_id FROM session_bindings b JOIN turns t ON t.binding_id = b.id WHERE b.session_id = ?1 AND b.retired_at IS NOT NULL AND t.terminal_at IS NULL AND t.provider_turn_id IS NOT NULL")
            .map_err(|error| WorkbenchError::storage("Failed to prepare retired bindings", error))?;
        let bindings = statement
            .query_map([session_id], |row| {
                Ok((row.get(0)?, row.get(1)?, row.get(2)?))
            })
            .map_err(|error| WorkbenchError::storage("Failed to read retired bindings", error))?
            .collect::<Result<_, _>>()
            .map_err(|error| WorkbenchError::storage("Failed to decode retired bindings", error))?;
        Ok(bindings)
    }

    pub(crate) fn set_binding_harness(
        &self,
        binding_id: &str,
        fingerprint: &str,
        instruction_sources: &[String],
    ) -> WorkbenchResult<()> {
        validate_id("binding id", binding_id)?;
        set_harness_in(
            &*self.pooled_connection()?,
            binding_id,
            fingerprint,
            instruction_sources,
        )
    }

    pub(crate) fn attach_turn_snapshots(
        &self,
        binding_id: &str,
        client_submission_id: &str,
        config_snapshot_id: &str,
        context_snapshot_id: &str,
    ) -> WorkbenchResult<()> {
        attach_snapshots_in(
            &*self.pooled_connection()?,
            binding_id,
            client_submission_id,
            config_snapshot_id,
            context_snapshot_id,
        )
    }

    /// Names the model a ChatGPT turn was sent with, so its answers say so.
    pub(crate) fn record_turn_model(
        &self,
        binding_id: &str,
        provider_turn_id: &str,
        model: &str,
    ) -> WorkbenchResult<()> {
        validate_id("binding id", binding_id)?;
        let mut connection = self.pooled_connection()?;
        let transaction = connection
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(|error| WorkbenchError::storage("Failed to start turn model", error))?;
        super::projection::record_turn_model_in(&transaction, binding_id, provider_turn_id, model)?;
        transaction
            .commit()
            .map_err(|error| WorkbenchError::storage("Failed to commit turn model", error))
    }

    pub(crate) fn project_event(
        &self,
        binding_id: &str,
        event: &NormalizedEvent,
    ) -> WorkbenchResult<Option<i64>> {
        validate_id("binding id", binding_id)?;
        let Some((thread_id, operation_id)) = projection_operation(binding_id, event) else {
            return Ok(None);
        };
        let timestamp = now();
        let mut connection = self.pooled_connection()?;
        let transaction = connection
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(|error| WorkbenchError::storage("Failed to start event projection", error))?;
        let sequence = project_in(
            &transaction,
            binding_id,
            thread_id,
            &operation_id,
            event,
            &timestamp,
        )?;
        transaction
            .commit()
            .map_err(|error| WorkbenchError::storage("Failed to commit event projection", error))?;
        Ok(Some(sequence))
    }
}

/// Binds the session to a provider thread, retiring the binding it replaces.
/// The active binding of the same namespace and thread is returned as it is.
fn bind_in(
    transaction: &Connection,
    session_id: &str,
    runtime_namespace: &str,
    provider_thread_id: &str,
    timestamp: &str,
) -> WorkbenchResult<SessionBinding> {
    let session = load_session(transaction, session_id)?;
    // A new connection reopening the same thread keeps what that thread was
    // started with, so the next send can still resume it.
    let mut same_thread = None;
    if let Some(existing) = load_active_binding(transaction, session_id)? {
        if existing.runtime_namespace == runtime_namespace
            && existing.provider_thread_id == provider_thread_id
        {
            return Ok(existing);
        }
        if existing.provider_thread_id == provider_thread_id {
            same_thread = Some(existing.id.clone());
        }
        transaction
            .execute(
                "UPDATE session_bindings SET retired_at = ?1, retirement_reason = 'superseded' WHERE id = ?2",
                params![timestamp, existing.id],
            )
            .map_err(|error| WorkbenchError::storage("Failed to retire session binding", error))?;
    }
    let incarnation: i64 = transaction
        .query_row(
            "SELECT COALESCE(MAX(incarnation), 0) + 1 FROM session_bindings WHERE session_id = ?1",
            [session_id],
            |row| row.get(0),
        )
        .map_err(|error| {
            WorkbenchError::storage("Failed to allocate binding incarnation", error)
        })?;
    let id = new_id("binding")?;
    transaction
        .execute(
            "INSERT INTO session_bindings (id, session_id, runtime_namespace, provider_thread_id, incarnation, created_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![id, session_id, runtime_namespace, provider_thread_id, incarnation, timestamp],
        )
        .map_err(|error| map_constraint("Failed to bind Workbench session", error))?;
    if let Some(previous) = same_thread {
        transaction
            .execute(
                "UPDATE session_bindings SET (harness_fingerprint, instruction_sources_json) = (SELECT harness_fingerprint, instruction_sources_json FROM session_bindings WHERE id = ?2) WHERE id = ?1",
                params![id, previous],
            )
            .map_err(|error| WorkbenchError::storage("Failed to carry over the thread's harness", error))?;
    }
    insert_change(
        transaction,
        &format!("binding-create-{id}"),
        "session_binding",
        &id,
        "session_bound",
        session.workspace_id.as_deref(),
        Some(session_id),
        &json!({
            "runtimeNamespace": runtime_namespace,
            "providerThreadId": provider_thread_id,
            "incarnation": incarnation
        }),
        timestamp,
    )?;
    load_binding(transaction, &id)
}

fn record_turn_in(
    transaction: &Connection,
    binding_id: &str,
    client_submission_id: &str,
    provider_turn_id: &str,
    timestamp: &str,
) -> WorkbenchResult<()> {
    let turn_id: Option<String> = transaction
        .query_row(
            "SELECT id FROM turns WHERE binding_id = ?1 AND provider_turn_id = ?2 ORDER BY +client_submission_id LIMIT 1",
            params![binding_id, provider_turn_id],
            |row| row.get(0),
        )
        .optional()
        .map_err(|error| WorkbenchError::storage("Failed to inspect projected turn", error))?;
    if let Some(turn_id) = turn_id {
        transaction
            .execute(
                "UPDATE turns SET client_submission_id = ?1, updated_at = ?2 WHERE id = ?3",
                params![client_submission_id, timestamp, turn_id],
            )
            .map_err(|error| map_constraint("Failed to attach turn submission", error))?;
    } else {
        let id = new_id("turn")?;
        transaction
            .execute(
                "INSERT INTO turns (id, binding_id, client_submission_id, provider_turn_id, state, created_at, updated_at) VALUES (?1, ?2, ?3, ?4, 'inProgress', ?5, ?5)",
                params![id, binding_id, client_submission_id, provider_turn_id, timestamp],
            )
            .map_err(|error| map_constraint("Failed to record turn submission", error))?;
    }
    Ok(())
}

fn set_harness_in(
    connection: &Connection,
    binding_id: &str,
    fingerprint: &str,
    instruction_sources: &[String],
) -> WorkbenchResult<()> {
    if fingerprint.len() != 64 || !fingerprint.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return Err(WorkbenchError::invalid("Harness fingerprint is invalid"));
    }
    let instruction_sources = serde_json::to_string(instruction_sources).map_err(|error| {
        WorkbenchError::storage("Failed to encode native instruction sources", error)
    })?;
    let changed = connection
        .execute(
            "UPDATE session_bindings SET harness_fingerprint = ?2, instruction_sources_json = ?3 WHERE id = ?1",
            params![binding_id, fingerprint, instruction_sources],
        )
        .map_err(|error| WorkbenchError::storage("Failed to bind harness snapshot", error))?;
    if changed != 1 {
        return Err(WorkbenchError::invalid(
            "Workbench session binding does not exist",
        ));
    }
    Ok(())
}

fn attach_snapshots_in(
    connection: &Connection,
    binding_id: &str,
    client_submission_id: &str,
    config_snapshot_id: &str,
    context_snapshot_id: &str,
) -> WorkbenchResult<()> {
    for (label, value) in [
        ("binding id", binding_id),
        ("client submission id", client_submission_id),
        ("configuration snapshot id", config_snapshot_id),
        ("context snapshot id", context_snapshot_id),
    ] {
        validate_id(label, value)?;
    }
    let changed = connection
        .execute(
            "UPDATE turns SET config_snapshot_id = ?3, context_snapshot_id = ?4, instruction_snapshot_id = ?3 WHERE binding_id = ?1 AND client_submission_id = ?2",
            params![binding_id, client_submission_id, config_snapshot_id, context_snapshot_id],
        )
        .map_err(|error| WorkbenchError::storage("Failed to attach immutable turn snapshots", error))?;
    if changed != 1 {
        return Err(WorkbenchError::invalid(
            "Submitted turn could not be linked to its snapshots",
        ));
    }
    Ok(())
}

/// The provider thread a projectable event names, and its operation id.
/// Scoped by binding: neither epochs nor provider item ids are unique across
/// threads, and `change_log` keeps every operation id for good. A replay on
/// this binding is still skipped. Items and turns upsert by binding, so rows
/// journaled under older ids can't be written twice.
fn projection_operation<'a>(
    binding_id: &str,
    event: &'a NormalizedEvent,
) -> Option<(&'a str, String)> {
    Some(match event {
        NormalizedEvent::TurnStarted {
            epoch,
            thread_id,
            turn_id,
            ..
        } => (
            thread_id.as_str(),
            format!("codex-{binding_id}-{epoch}-turn-{turn_id}-started"),
        ),
        NormalizedEvent::TurnCompleted {
            epoch,
            thread_id,
            turn_id,
            ..
        } => (
            thread_id.as_str(),
            format!("codex-{binding_id}-{epoch}-turn-{turn_id}-completed"),
        ),
        NormalizedEvent::ItemStarted {
            epoch,
            thread_id,
            item_id,
            ..
        } => (
            thread_id.as_str(),
            format!("codex-{binding_id}-{epoch}-item-{item_id}-started"),
        ),
        NormalizedEvent::ItemCompleted {
            epoch,
            thread_id,
            item_id,
            ..
        } => (
            thread_id.as_str(),
            format!("codex-{binding_id}-{epoch}-item-{item_id}-completed"),
        ),
        _ => return None,
    })
}

/// Projects one event `projection_operation` accepted, and returns its
/// journal sequence. A replay returns the sequence it was first given.
fn project_in(
    transaction: &Connection,
    binding_id: &str,
    thread_id: &str,
    operation_id: &str,
    event: &NormalizedEvent,
    timestamp: &str,
) -> WorkbenchResult<i64> {
    let binding = load_binding(transaction, binding_id)?;
    if binding.provider_thread_id != thread_id {
        return Err(WorkbenchError::invalid(
            "Codex event thread does not match its Workbench binding",
        ));
    }
    if let Some(sequence) = change_sequence(transaction, operation_id)? {
        return Ok(sequence);
    }
    match event {
        NormalizedEvent::TurnStarted { turn_id, turn, .. } => {
            upsert_projected_turn(transaction, binding_id, turn_id, turn, timestamp, false)?;
        }
        NormalizedEvent::TurnCompleted { turn_id, turn, .. } => {
            let late = after_ended_turn(transaction, &binding, turn_id)?;
            let new_items = late.as_deref().unwrap_or(timestamp);
            upsert_projected_turn(transaction, binding_id, turn_id, turn, timestamp, true)?;
            if let Some(items) = turn.get("items").and_then(Value::as_array) {
                for (index, item) in items.iter().enumerate() {
                    let item_id = required_json_string(item, "id", "completed turn item")?;
                    let item_kind = required_json_string(item, "type", "completed turn item")?;
                    // Re-projection under a new incarnation must keep the
                    // transcript order: inherit the prior row's time, and
                    // give genuinely new rows strictly increasing times
                    // (random ids cannot order items within one batch).
                    let item_timestamp = prior_item_created_at(transaction, &binding, item_id)?
                        .unwrap_or_else(|| offset_rfc3339(new_items, index));
                    upsert_projected_item(
                        transaction,
                        binding_id,
                        turn_id,
                        item_id,
                        item_kind,
                        item,
                        true,
                        &item_timestamp,
                    )?;
                }
            }
        }
        NormalizedEvent::ItemStarted {
            turn_id,
            item_id,
            item_kind,
            item,
            ..
        } => upsert_projected_item(
            transaction,
            binding_id,
            turn_id,
            item_id,
            item_kind,
            item,
            false,
            &prior_item_created_at(transaction, &binding, item_id)?
                .unwrap_or_else(|| timestamp.to_owned()),
        )?,
        NormalizedEvent::ItemCompleted {
            turn_id,
            item_id,
            item_kind,
            item,
            ..
        } => upsert_projected_item(
            transaction,
            binding_id,
            turn_id,
            item_id,
            item_kind,
            item,
            true,
            &match prior_item_created_at(transaction, &binding, item_id)? {
                Some(time) => time,
                None => after_ended_turn(transaction, &binding, turn_id)?
                    .unwrap_or_else(|| timestamp.to_owned()),
            },
        )?,
        _ => unreachable!("non-projectable events have no projection operation"),
    }
    let session = load_session(transaction, &binding.session_id)?;
    insert_change(
        transaction,
        operation_id,
        "codex_projection",
        binding_id,
        "provider_event_projected",
        session.workspace_id.as_deref(),
        Some(&binding.session_id),
        &json!({"providerThreadId": thread_id}),
        timestamp,
    )
}

/// The ordering time an earlier incarnation of this thread already assigned to
/// this provider item, if any. Same-incarnation upserts keep created_at anyway,
/// and another thread's item with the same id is a different item.
fn prior_item_created_at(
    connection: &Connection,
    binding: &SessionBinding,
    provider_item_id: &str,
) -> WorkbenchResult<Option<String>> {
    connection
        .query_row(
            "SELECT i.created_at FROM transcript_items i JOIN session_bindings b ON b.id = i.binding_id WHERE b.session_id = ?1 AND b.provider_thread_id = ?2 AND i.provider_item_id = ?3 ORDER BY b.incarnation DESC LIMIT 1",
            params![binding.session_id, binding.provider_thread_id, provider_item_id],
            |row| row.get(0),
        )
        .optional()
        .map_err(|error| WorkbenchError::storage("Failed to read prior transcript item", error))
}

/// The ordering time of an item recovered after its turn ended: right after the
/// turn's last item, so it doesn't follow the messages of later turns. `None`
/// while the turn runs.
fn after_ended_turn(
    connection: &Connection,
    binding: &SessionBinding,
    provider_turn_id: &str,
) -> WorkbenchResult<Option<String>> {
    let last: Option<String> = connection
        .query_row(
            "SELECT MAX(i.created_at) FROM session_bindings b JOIN turns t ON t.binding_id = b.id JOIN transcript_items i ON i.turn_id = t.id WHERE b.session_id = ?1 AND b.provider_thread_id = ?2 AND t.provider_turn_id = ?3 AND t.terminal_at IS NOT NULL",
            params![binding.session_id, binding.provider_thread_id, provider_turn_id],
            |row| row.get(0),
        )
        .map_err(|error| WorkbenchError::storage("Failed to place a recovered item", error))?;
    Ok(last.map(|last| offset_rfc3339(&last, 1)))
}

/// `timestamp` plus `index` nanoseconds in the same RFC 3339 layout `now()`
/// produces, so text ordering in SQLite matches time ordering.
fn offset_rfc3339(timestamp: &str, index: usize) -> String {
    if index == 0 {
        return timestamp.to_string();
    }
    chrono::DateTime::parse_from_rfc3339(timestamp)
        .map(|time| (time + chrono::Duration::nanoseconds(index as i64)).to_rfc3339())
        .unwrap_or_else(|_| timestamp.to_string())
}

#[cfg(test)]
mod tests;
