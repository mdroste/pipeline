//! Sessions persistence operations.

use super::{
    ensure_operation_unused, insert_change, load_session, load_workspace, map_constraint, new_id,
    now, require_revision, validate_draft, validate_id, validate_overrides, validate_provider_id,
    validate_title, CreateSessionRequest, DeleteSessionRequest, MoveSessionRequest, Mutation,
    Store, UpdateSessionRequest, WorkbenchError, WorkbenchResult, WorkbenchSession,
};
use rusqlite::{params, OptionalExtension, TransactionBehavior};
use serde_json::{json, Value};

impl Store {
    pub fn create_session(
        &self,
        request: CreateSessionRequest,
    ) -> WorkbenchResult<Mutation<WorkbenchSession>> {
        self.create_session_with_overrides(request, None)
    }

    /// Create a session whose settings are in place from its first revision.
    pub fn create_session_with_overrides(
        &self,
        request: CreateSessionRequest,
        overrides: Option<&Value>,
    ) -> WorkbenchResult<Mutation<WorkbenchSession>> {
        if let Some(workspace_id) = &request.workspace_id {
            validate_id("workspace id", workspace_id)?;
        }
        validate_id("operation id", &request.operation_id)?;
        let title = validate_title(&request.title)?;
        let overrides = overrides
            .map(validate_overrides)
            .transpose()?
            .unwrap_or_else(|| "{}".to_string());
        let id = new_id("session")?;
        let timestamp = now();
        let mut connection = self.pooled_connection()?;
        let transaction = connection
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(|error| WorkbenchError::storage("Failed to start session creation", error))?;
        ensure_operation_unused(&transaction, &request.operation_id)?;
        if let Some(workspace_id) = &request.workspace_id {
            let workspace = load_workspace(&transaction, workspace_id)?;
            if workspace.archived_at.is_some() {
                return Err(WorkbenchError::invalid(
                    "Cannot create a session for an archived workspace",
                ));
            }
        }
        transaction
            .execute(
                "INSERT INTO sessions (id, workspace_id, title, overrides_json, draft, revision, created_at, updated_at) VALUES (?1, ?2, ?3, ?4, '', 1, ?5, ?5)",
                params![id, request.workspace_id, title, overrides, timestamp],
            )
            .map_err(|error| WorkbenchError::storage("Failed to create session", error))?;
        let session = load_session(&transaction, &id)?;
        let sequence = insert_change(
            &transaction,
            &request.operation_id,
            "session",
            &id,
            "session_created",
            request.workspace_id.as_deref(),
            Some(&id),
            &json!({ "revision": 1 }),
            &timestamp,
        )?;
        transaction
            .commit()
            .map_err(|error| WorkbenchError::storage("Failed to commit session creation", error))?;
        Ok(Mutation {
            record: session,
            sequence,
        })
    }

    pub fn update_session(
        &self,
        request: UpdateSessionRequest,
    ) -> WorkbenchResult<Mutation<WorkbenchSession>> {
        validate_id("session id", &request.session_id)?;
        validate_id("operation id", &request.operation_id)?;
        let title = request.title.as_deref().map(validate_title).transpose()?;
        if let Some(draft) = &request.draft {
            validate_draft(draft)?;
        }
        let overrides = request
            .overrides
            .as_ref()
            .map(validate_overrides)
            .transpose()?;
        if let Some(preset_id) = request.preset_id.as_deref() {
            validate_id("preset id", preset_id)?;
        }
        if let Some(paper_id) = request.paper_id.as_deref() {
            validate_id("paper id", paper_id)?;
        }
        let timestamp = now();
        let mut connection = self.pooled_connection()?;
        let transaction = connection
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(|error| WorkbenchError::storage("Failed to start session update", error))?;
        ensure_operation_unused(&transaction, &request.operation_id)?;
        let current = load_session(&transaction, &request.session_id)?;
        if current.revision != request.expected_revision {
            return Err(WorkbenchError::conflict(format!(
                "Session revision changed (expected {}, found {})",
                request.expected_revision, current.revision
            )));
        }
        let next_revision = current.revision + 1;
        // Ordinary host draft replacements and acknowledgement clear the
        // previous address atomically. The composer supplies both together.
        let mut saved_overrides = current.overrides;
        if request.draft.is_some() && overrides.is_none() {
            if let Some(saved) = saved_overrides.as_object_mut() {
                saved.remove("draftRecipient");
            }
        }
        let archived_at = match request.archived {
            Some(true) => current.archived_at.or_else(|| Some(timestamp.clone())),
            Some(false) => None,
            None => current.archived_at,
        };
        let paper_id = if request.clear_paper == Some(true) {
            None
        } else {
            request.paper_id.or(current.paper_id)
        };
        transaction
            .execute(
                "UPDATE sessions SET title = ?1, overrides_json = ?2, draft = ?3, revision = ?4, archived_at = ?5, updated_at = ?6, preset_id = ?7, paper_id = ?8 WHERE id = ?9",
                params![
                    title.unwrap_or(current.title),
                    overrides.unwrap_or_else(|| saved_overrides.to_string()),
                    request.draft.unwrap_or(current.draft),
                    next_revision,
                    archived_at,
                    timestamp,
                    request.preset_id.or(current.preset_id),
                    paper_id,
                    request.session_id
                ],
            )
            .map_err(|error| WorkbenchError::storage("Failed to update session", error))?;
        let session = load_session(&transaction, &request.session_id)?;
        let sequence = insert_change(
            &transaction,
            &request.operation_id,
            "session",
            &request.session_id,
            "session_updated",
            session.workspace_id.as_deref(),
            Some(&request.session_id),
            &json!({ "revision": next_revision, "archived": session.archived_at.is_some() }),
            &timestamp,
        )?;
        transaction
            .commit()
            .map_err(|error| WorkbenchError::storage("Failed to commit session update", error))?;
        Ok(Mutation {
            record: session,
            sequence,
        })
    }

    /// Files a conversation under another Workspace, or unfiles it.
    ///
    /// The effective harness fingerprints the Workspace, so the next turn
    /// starts a successor native thread through the ordinary handoff path.
    /// Records that belong to the current Workspace (recipe runs, tool
    /// receipts, executions, curated context) pin the conversation there.
    pub fn move_session(
        &self,
        request: MoveSessionRequest,
    ) -> WorkbenchResult<Mutation<WorkbenchSession>> {
        validate_id("session id", &request.session_id)?;
        validate_id("operation id", &request.operation_id)?;
        if let Some(workspace_id) = &request.workspace_id {
            validate_id("workspace id", workspace_id)?;
        }
        let timestamp = now();
        let mut connection = self.pooled_connection()?;
        let transaction = connection
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(|error| WorkbenchError::storage("Failed to start session move", error))?;
        ensure_operation_unused(&transaction, &request.operation_id)?;
        let current = load_session(&transaction, &request.session_id)?;
        require_revision(current.revision, request.expected_revision, "Session")?;
        if current.workspace_id == request.workspace_id {
            return Err(WorkbenchError::invalid(
                "The conversation is already filed there",
            ));
        }
        if current.overrides.get("projectCheckpointId").is_some() {
            return Err(WorkbenchError::invalid(
                "This conversation works in an edit’s copy, so it stays with that project.",
            ));
        }
        if let Some(workspace_id) = &request.workspace_id {
            let workspace = load_workspace(&transaction, workspace_id)?;
            if workspace.archived_at.is_some() {
                return Err(WorkbenchError::invalid(
                    "Cannot move a conversation into an archived workspace",
                ));
            }
        }
        let target = request.workspace_id.as_deref();
        if let Some(name) = current
            .preset_id
            .as_deref()
            .map(|id| scoped_elsewhere(&transaction, "presets", id, target))
            .transpose()?
            .flatten()
        {
            return Err(WorkbenchError::invalid(format!(
                "This conversation uses the agent profile \"{name}\", which belongs to its current project. Choose a built-in or shared agent profile for it, then move it."
            )));
        }
        if let Some(name) = current
            .overrides
            .get("recipeId")
            .and_then(Value::as_str)
            .map(|id| scoped_elsewhere(&transaction, "recipe_definitions", id, target))
            .transpose()?
            .flatten()
        {
            return Err(WorkbenchError::invalid(format!(
                "This conversation uses the guided task \"{name}\", which belongs to its current project. Turn off the guided task, then move it."
            )));
        }
        let bound_records: i64 = transaction
            .query_row(
                "SELECT (SELECT COUNT(*) FROM recipe_runs WHERE session_id = ?1) + (SELECT COUNT(*) FROM tool_receipts WHERE session_id = ?1) + (SELECT COUNT(*) FROM research_executions WHERE session_id = ?1) + (SELECT COUNT(*) FROM session_context_items WHERE session_id = ?1)",
                [&request.session_id],
                |row| row.get(0),
            )
            .map_err(|error| WorkbenchError::storage("Failed to inspect conversation records", error))?;
        if bound_records > 0 {
            return Err(WorkbenchError::invalid(
                "This conversation has research records in its current Workspace and cannot be moved",
            ));
        }
        let next_revision = current.revision + 1;
        transaction
            .execute(
                "UPDATE sessions SET workspace_id = ?1, paper_id = NULL, revision = ?2, updated_at = ?3 WHERE id = ?4",
                params![request.workspace_id, next_revision, timestamp, request.session_id],
            )
            .map_err(|error| map_constraint("Failed to move session", error))?;
        let session = load_session(&transaction, &request.session_id)?;
        let sequence = insert_change(
            &transaction,
            &request.operation_id,
            "session",
            &request.session_id,
            "session_moved",
            session.workspace_id.as_deref(),
            Some(&request.session_id),
            &json!({
                "revision": next_revision,
                "fromWorkspaceId": current.workspace_id,
                "toWorkspaceId": session.workspace_id,
                "paperCleared": current.paper_id.is_some()
            }),
            &timestamp,
        )?;
        transaction
            .commit()
            .map_err(|error| WorkbenchError::storage("Failed to commit session move", error))?;
        Ok(Mutation {
            record: session,
            sequence,
        })
    }

    /// Permanently removes a conversation with its native bindings, turns,
    /// transcript, snapshots, receipts, and recipe runs. Executions and Review
    /// handoffs keep their records with the conversation reference cleared.
    pub fn delete_session(&self, request: DeleteSessionRequest) -> WorkbenchResult<i64> {
        self.remove_session(request, &[])
    }

    /// `delete_session` for a discovery role, whose grant holds its conversation
    /// in place until the discovery itself is deleted.
    pub(crate) fn delete_role_session(&self, session: &str) -> WorkbenchResult<i64> {
        self.remove_session(
            DeleteSessionRequest {
                session_id: session.into(),
                operation_id: format!("discovery-role-delete-{session}"),
            },
            &[
                // Another computer that has this conversation from an earlier
                // version keeps it: it is no deletion to review there.
                "UPDATE sync_applied SET value_json = 'null', value_hash = NULL WHERE (kind = 'sessions' AND entity_id = ?1) OR (kind = 'turns' AND entity_id IN (SELECT t.id FROM turns t JOIN session_bindings b ON b.id = t.binding_id WHERE b.session_id = ?1)) OR (kind = 'transcript_items' AND entity_id IN (SELECT i.id FROM transcript_items i JOIN session_bindings b ON b.id = i.binding_id WHERE b.session_id = ?1))",
                "DELETE FROM discovery_roles WHERE session_id = ?1",
            ],
        )
    }

    pub(crate) fn has_session(&self, session: &str) -> WorkbenchResult<bool> {
        self.pooled_connection()?
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM sessions WHERE id = ?1)",
                [session],
                |row| row.get(0),
            )
            .map_err(|error| WorkbenchError::storage("Failed to find conversation", error))
    }

    fn remove_session(
        &self,
        request: DeleteSessionRequest,
        grants: &[&str],
    ) -> WorkbenchResult<i64> {
        validate_id("session id", &request.session_id)?;
        validate_id("operation id", &request.operation_id)?;
        let timestamp = now();
        let mut connection = self.pooled_connection()?;
        let transaction = connection
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(|error| WorkbenchError::storage("Failed to start session deletion", error))?;
        ensure_operation_unused(&transaction, &request.operation_id)?;
        let current = load_session(&transaction, &request.session_id)?;
        let running: i64 = transaction
            .query_row(
                "SELECT COUNT(*) FROM research_executions WHERE session_id = ?1 AND outcome IN ('queued', 'running')",
                [&request.session_id],
                |row| row.get(0),
            )
            .map_err(|error| WorkbenchError::storage("Failed to inspect conversation jobs", error))?;
        if running > 0 {
            return Err(WorkbenchError::conflict(
                "Stop this conversation's local jobs before deleting it",
            ));
        }
        for sql in grants.iter().copied().chain([
            "DELETE FROM transcript_items WHERE binding_id IN (SELECT id FROM session_bindings WHERE session_id = ?1)",
            "DELETE FROM turns WHERE binding_id IN (SELECT id FROM session_bindings WHERE session_id = ?1)",
            "DELETE FROM session_bindings WHERE session_id = ?1",
            "DELETE FROM config_snapshots WHERE session_id = ?1",
            "DELETE FROM context_snapshots WHERE session_id = ?1",
            "DELETE FROM sessions WHERE id = ?1",
        ]) {
            transaction
                .execute(sql, [&request.session_id])
                .map_err(|error| map_constraint("Failed to delete session", error))?;
        }
        let sequence = insert_change(
            &transaction,
            &request.operation_id,
            "session",
            &request.session_id,
            "session_deleted",
            current.workspace_id.as_deref(),
            Some(&request.session_id),
            &json!({ "title": current.title }),
            &timestamp,
        )?;
        let marker = self.queue_session_cleanup(&request.session_id)?;
        transaction
            .commit()
            .map_err(|error| WorkbenchError::storage("Failed to commit session deletion", error))?;
        self.cleanup_session_files(&request.session_id, &marker)
            .map_err(|mut error| {
                error.code = "session_cleanup_pending".into();
                error.recovery =
                    Some("Restart Pipeline to retry removal of the remaining local files.".into());
                error
            })?;
        Ok(sequence)
    }

    /// Native turns already projected for a binding's thread, keyed by
    /// provider turn id, with whether their newest projection is terminal.
    /// Every incarnation of the conversation on that thread counts, matching
    /// the transcript view's newest-incarnation rule, so reconciliation can
    /// skip native history the store already holds.
    pub(crate) fn projected_turn_states(
        &self,
        binding_id: &str,
    ) -> WorkbenchResult<std::collections::HashMap<String, bool>> {
        validate_id("binding id", binding_id)?;
        let connection = self.pooled_connection()?;
        let mut statement = connection
            .prepare(
                "SELECT t.provider_turn_id, t.terminal_at IS NOT NULL FROM session_bindings current JOIN session_bindings b ON b.session_id = current.session_id AND b.provider_thread_id = current.provider_thread_id JOIN turns t ON t.binding_id = b.id WHERE current.id = ?1 AND t.provider_turn_id IS NOT NULL AND NOT EXISTS (SELECT 1 FROM turns newer JOIN session_bindings nb ON nb.id = newer.binding_id WHERE nb.session_id = b.session_id AND nb.provider_thread_id = b.provider_thread_id AND newer.provider_turn_id = t.provider_turn_id AND nb.incarnation > b.incarnation)",
            )
            .map_err(|error| WorkbenchError::storage("Failed to prepare projected turns", error))?;
        let states = statement
            .query_map([binding_id], |row| Ok((row.get(0)?, row.get(1)?)))
            .map_err(|error| WorkbenchError::storage("Failed to read projected turns", error))?
            .collect::<Result<_, _>>()
            .map_err(|error| WorkbenchError::storage("Failed to decode projected turns", error))?;
        Ok(states)
    }

    /// The conversation currently bound to a live native thread, if any.
    pub(crate) fn session_for_thread(
        &self,
        runtime_namespace: &str,
        provider_thread_id: &str,
    ) -> WorkbenchResult<Option<String>> {
        validate_id("runtime namespace", runtime_namespace)?;
        validate_provider_id("provider thread id", provider_thread_id)?;
        self.pooled_connection()?
            .query_row(
                "SELECT session_id FROM session_bindings WHERE runtime_namespace = ?1 AND provider_thread_id = ?2 AND retired_at IS NULL ORDER BY incarnation DESC LIMIT 1",
                params![runtime_namespace, provider_thread_id],
                |row| row.get(0),
            )
            .optional()
            .map_err(|error| WorkbenchError::storage("Failed to resolve thread binding", error))
    }
}

/// The name of a preset or recipe owned by a project other than `target`. Only its
/// own project can resolve one, so a conversation moved away from it would stop
/// working. Built-in and shared ones resolve anywhere.
fn scoped_elsewhere(
    transaction: &rusqlite::Transaction<'_>,
    table: &str,
    id: &str,
    target: Option<&str>,
) -> WorkbenchResult<Option<String>> {
    let owner: Option<(Option<String>, String)> = transaction
        .query_row(
            &format!("SELECT workspace_id, name FROM {table} WHERE id = ?1"),
            [id],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()
        .map_err(|error| {
            WorkbenchError::storage("Failed to inspect conversation settings", error)
        })?;
    Ok(owner.and_then(|(workspace, name)| {
        (workspace.is_some() && workspace.as_deref() != target).then_some(name)
    }))
}

#[cfg(test)]
mod tests;
