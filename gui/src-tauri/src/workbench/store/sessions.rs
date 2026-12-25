//! Sessions persistence operations.

use super::{
    current_sequence, ensure_operation_unused, insert_change, load_session, load_workspace,
    map_constraint, new_id, now, records, require_revision, validate_draft, validate_id,
    validate_overrides, validate_provider_id, validate_title, CreateSessionRequest,
    DeleteSessionRequest, MoveSessionRequest, Mutation, SessionCursor, SessionList, Store,
    UpdateSessionRequest, WorkbenchError, WorkbenchResult, WorkbenchSession, MAX_SESSIONS_PER_LIST,
};
use rusqlite::{params, OptionalExtension, TransactionBehavior};
use serde_json::{json, Value};

/// True for a conversation `s` that has a message or an unsent draft. One that
/// was opened and never used has neither, and conversation lists leave it out.
const STARTED: &str =
    "(TRIM(s.draft, ' '||char(9,10,13)) <> '' OR EXISTS(SELECT 1 FROM session_bindings b
    WHERE b.session_id=s.id AND (EXISTS(SELECT 1 FROM turns t WHERE t.binding_id=b.id)
    OR EXISTS(SELECT 1 FROM transcript_items i WHERE i.binding_id=b.id))))";

#[derive(serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct IndexCursor {
    updated_at: String,
    project_updated_at: String,
    workspace_id: String,
    id: String,
}

impl Store {
    /// Global summary page. Preserve the former stable per-project ordering
    /// for simultaneous updates and omit draft and runtime configuration data.
    #[cfg(test)]
    pub fn conversation_index(
        &self,
        archived: bool,
        unfiled: bool,
        query: &str,
        palette: bool,
        cursor: Option<&IndexCursor>,
    ) -> WorkbenchResult<Value> {
        self.scoped_conversation_index(archived, unfiled, query, palette, cursor, None, None)
    }

    #[allow(clippy::too_many_arguments)] // The desktop index command exposes these filters and page bounds.
    pub fn scoped_conversation_index(
        &self,
        archived: bool,
        unfiled: bool,
        query: &str,
        palette: bool,
        cursor: Option<&IndexCursor>,
        workspace_id: Option<&str>,
        requested_limit: Option<usize>,
    ) -> WorkbenchResult<Value> {
        if let Some(id) = workspace_id {
            validate_id("workspace id", id)?;
        }
        let c = self.pooled_connection()?;
        let mut sql = format!(
            "SELECT s.id,s.workspace_id,s.title,s.archived_at,s.updated_at,w.name,
            COALESCE(w.updated_at,'~') AS project_time, COALESCE(s.workspace_id,'') AS project_key
            FROM sessions s LEFT JOIN workspaces w ON w.id=s.workspace_id
            WHERE w.archived_at IS NULL AND (s.archived_at IS NOT NULL)=?1
            AND (?2=0 OR s.workspace_id IS NULL)
            AND NOT EXISTS(SELECT 1 FROM discovery_roles d WHERE d.session_id=s.id)
            AND {STARTED}",
        );
        sql.push_str(if workspace_id.is_some() {
            " AND s.workspace_id=?3"
        } else {
            " AND ?3 IS NULL"
        });
        if cursor.is_some() {
            sql.push_str(
                " AND (s.updated_at < ?4 OR (s.updated_at=?4 AND
                (project_time < ?5 OR (project_time=?5 AND (project_key,s.id)>(?6,?7)))))",
            );
        }
        sql.push_str(" ORDER BY s.updated_at DESC,project_time DESC,project_key,s.id");
        let max_limit = if palette { 40 } else { 200 };
        let limit = requested_limit.unwrap_or(max_limit).clamp(1, max_limit);
        if query.trim().is_empty() {
            sql.push_str(&format!(" LIMIT {}", limit + 1));
        }
        let mut stmt = c.prepare(&sql).map_err(index_error)?;
        let mut rows = if let Some(after) = cursor {
            stmt.query(params![
                archived,
                unfiled,
                workspace_id,
                after.updated_at,
                after.project_updated_at,
                after.workspace_id,
                after.id
            ])
        } else {
            stmt.query(params![archived, unfiled, workspace_id])
        }
        .map_err(index_error)?;
        let query = query.trim().to_lowercase();
        let mut items = Vec::new();
        let mut last = None;
        while let Some(row) = rows.next().map_err(index_error)? {
            let title: String = row.get(2).map_err(index_error)?;
            let project: Option<String> = row.get(5).map_err(index_error)?;
            if !query.is_empty() {
                let label = if palette {
                    format!(
                        "{title} Conversation{}",
                        project
                            .as_ref()
                            .map_or(String::new(), |p| format!(" · {p}"))
                    )
                } else {
                    format!("{title} {}", project.as_deref().unwrap_or(""))
                }
                .to_lowercase();
                let matches = if palette {
                    query.split_whitespace().all(|term| label.contains(term))
                } else {
                    label.contains(&query)
                };
                if !matches {
                    continue;
                }
            }
            if items.len() == limit {
                return Ok(serde_json::json!({"items":items,"nextCursor":last}));
            }
            let id: String = row.get(0).map_err(index_error)?;
            let workspace_id: Option<String> = row.get(1).map_err(index_error)?;
            let updated_at: String = row.get(4).map_err(index_error)?;
            items.push(serde_json::json!({"session":{"id":id,"workspaceId":workspace_id,"title":title,"updatedAt":updated_at,"archivedAt":row.get::<_,Option<String>>(3).map_err(index_error)?},"projectName":project}));
            last = Some(IndexCursor {
                id,
                updated_at,
                workspace_id: workspace_id.unwrap_or_default(),
                project_updated_at: row.get(6).map_err(index_error)?,
            });
        }
        Ok(serde_json::json!({"items":items,"nextCursor":null}))
    }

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

    /// Lists the most recently updated conversations, newest first.
    #[cfg(test)]
    pub fn list_sessions(
        &self,
        workspace_id: Option<&str>,
        include_archived: bool,
    ) -> WorkbenchResult<SessionList> {
        self.list_sessions_page(workspace_id, include_archived, None)
    }

    /// One page of at most `MAX_SESSIONS_PER_LIST` conversations, so a project
    /// flooded by recurring automations still opens quickly. `cursor` continues
    /// from an earlier page's `next_cursor`, which is set while older
    /// conversations remain.
    #[cfg(test)]
    pub fn list_sessions_page(
        &self,
        workspace_id: Option<&str>,
        include_archived: bool,
        cursor: Option<&SessionCursor>,
    ) -> WorkbenchResult<SessionList> {
        self.session_page(workspace_id, include_archived, cursor, false)
    }

    /// The rail needs only the draft badge and a short, flattened overview
    /// preview. Full snapshots remain authoritative for opening and editing.
    pub(crate) fn session_page(
        &self,
        workspace_id: Option<&str>,
        include_archived: bool,
        cursor: Option<&SessionCursor>,
        summary: bool,
    ) -> WorkbenchResult<SessionList> {
        if let Some(workspace_id) = workspace_id {
            validate_id("workspace id", workspace_id)?;
        }
        let connection = self.pooled_connection()?;
        let scope = if workspace_id.is_some() {
            "workspace_id=?1"
        } else {
            "workspace_id IS NULL"
        };
        let archived = if include_archived {
            ""
        } else {
            " AND archived_at IS NULL"
        };
        let after = if cursor.is_some() {
            " AND updated_at<=?3 AND (updated_at<?3 OR (updated_at=?3 AND id>?4))"
        } else {
            ""
        };
        let overrides = if summary { "'{}'" } else { "overrides_json" };
        let sql = format!(
            "SELECT id, workspace_id, paper_id, title, preset_id, {overrides}, draft, revision, archived_at, created_at, updated_at, {STARTED}
             FROM sessions s WHERE id NOT IN (SELECT session_id FROM discovery_roles)
             AND {scope}{archived}{after} ORDER BY updated_at DESC, id LIMIT ?2"
        );
        let mut statement = connection
            .prepare(&sql)
            .map_err(|error| WorkbenchError::storage("Failed to prepare session list", error))?;
        // One row past the page shows whether older conversations remain.
        let decode = |row: &rusqlite::Row<'_>| {
            let mut session = records::read_list_row(row, summary)?;
            session.started = Some(row.get(11)?);
            Ok(session)
        };
        let limit = MAX_SESSIONS_PER_LIST as i64 + 1;
        let mut sessions = match cursor {
            Some(cursor) => statement.query_map(
                params![workspace_id, limit, cursor.updated_at, cursor.id],
                decode,
            ),
            None => statement.query_map(params![workspace_id, limit], decode),
        }
        .map_err(|error| WorkbenchError::storage("Failed to list sessions", error))?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|error| WorkbenchError::storage("Failed to decode sessions", error))?;
        let more = sessions.len() > MAX_SESSIONS_PER_LIST;
        sessions.truncate(MAX_SESSIONS_PER_LIST);
        let next_cursor = sessions
            .last()
            .filter(|_| more)
            .map(|session| SessionCursor {
                updated_at: session.updated_at.clone(),
                id: session.id.clone(),
            });
        Ok(SessionList {
            sessions,
            sequence: current_sequence(&connection)?,
            next_cursor,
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
                "Task conversations stay with the project that owns their task copy",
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
                "This conversation uses the recipe \"{name}\", which belongs to its current project. Disable the recipe, then move it."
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

fn index_error(e: rusqlite::Error) -> WorkbenchError {
    WorkbenchError::storage("Failed to list conversations", e)
}

#[cfg(test)]
mod tests {
    use super::super::CreateWorkspaceRequest;
    use super::*;

    #[test]
    fn scoped_index_searches_older_metadata_and_preserves_archive_scope() {
        let temporary = tempfile::tempdir().unwrap();
        let store = Store::open_at(&temporary.path().join("store")).unwrap();
        let ws = store
            .create_legacy_workspace(CreateWorkspaceRequest {
                name: "Scope".into(),
                root: None,
                operation_id: "scope-project".into(),
            })
            .unwrap()
            .record
            .id;
        let c = store.connection().unwrap();
        for i in 0..205 {
            c.execute("INSERT INTO sessions(id,workspace_id,title,overrides_json,draft,revision,created_at,updated_at) VALUES(?1,?2,?3,'{}','Draft',1,?4,?4)",params![format!("scope-{i:04}"),ws,if i==0 {"Needle older"} else {"Recent"},format!("{i:04}")]).unwrap();
        }
        c.execute("INSERT INTO sessions(id,title,overrides_json,draft,revision,created_at,updated_at) VALUES('outside','Needle outside','{}','Draft',1,'new','new')",[]).unwrap();
        let found = store
            .scoped_conversation_index(false, false, "needle", false, None, Some(&ws), None)
            .unwrap();
        assert_eq!(found["items"].as_array().unwrap().len(), 1);
        assert_eq!(found["items"][0]["session"]["id"], "scope-0000");
        c.execute(
            "UPDATE sessions SET archived_at='now' WHERE id='scope-0000'",
            [],
        )
        .unwrap();
        assert!(store
            .scoped_conversation_index(false, false, "needle", false, None, Some(&ws), None)
            .unwrap()["items"]
            .as_array()
            .unwrap()
            .is_empty());
        assert_eq!(
            store
                .scoped_conversation_index(true, false, "needle", false, None, Some(&ws), None)
                .unwrap()["items"]
                .as_array()
                .unwrap()
                .len(),
            1
        );
    }

    #[test]
    fn a_conversation_opened_and_never_used_stays_out_of_lists() {
        let temporary = tempfile::tempdir().unwrap();
        let store = Store::open_at(&temporary.path().join("store")).unwrap();
        let ws = store
            .create_legacy_workspace(CreateWorkspaceRequest {
                name: "Lists".into(),
                root: None,
                operation_id: "lists-project".into(),
            })
            .unwrap()
            .record
            .id;
        let create = |title: &str| {
            store
                .create_session(CreateSessionRequest {
                    workspace_id: Some(ws.clone()),
                    title: title.into(),
                    operation_id: format!("create-{title}"),
                })
                .unwrap()
                .record
        };
        let opened = create("opened");
        let drafted = create("drafted");
        let sent = create("sent");
        let blank = create("blank");
        let draft = |session: &WorkbenchSession, text: &str| {
            store
                .update_session(UpdateSessionRequest {
                    session_id: session.id.clone(),
                    expected_revision: session.revision,
                    operation_id: format!("draft-{}", session.title),
                    title: None,
                    draft: Some(text.into()),
                    overrides: None,
                    archived: None,
                    preset_id: None,
                    paper_id: None,
                    clear_paper: None,
                })
                .unwrap()
        };
        draft(&drafted, "An unsent question");
        draft(&blank, "  \n");
        let binding = store
            .bind_session(&sent.id, "test-runtime", "thread-1")
            .unwrap();
        store
            .record_turn_submission(&binding.id, "submission-1", "turn-1")
            .unwrap();

        let index = store
            .scoped_conversation_index(false, false, "", false, None, Some(&ws), None)
            .unwrap();
        let mut indexed: Vec<_> = index["items"]
            .as_array()
            .unwrap()
            .iter()
            .map(|item| item["session"]["title"].as_str().unwrap().to_string())
            .collect();
        indexed.sort();
        assert_eq!(indexed, ["drafted", "sent"]);

        let first = store
            .scoped_conversation_index(false, false, "", false, None, Some(&ws), Some(1))
            .unwrap();
        let cursor: IndexCursor = serde_json::from_value(first["nextCursor"].clone()).unwrap();
        let second = store
            .scoped_conversation_index(false, false, "", false, Some(&cursor), Some(&ws), Some(1))
            .unwrap();
        assert_eq!(first["items"], serde_json::json!([index["items"][0]]));
        assert_eq!(second["items"], serde_json::json!([index["items"][1]]));
        assert!(second["nextCursor"].is_null());

        // The project's list keeps every conversation and marks the unused ones.
        let listed = store.list_sessions(Some(&ws), false).unwrap().sessions;
        let started = |id: &str| {
            listed
                .iter()
                .find(|session| session.id == id)
                .and_then(|session| session.started)
        };
        assert_eq!(listed.len(), 4);
        assert_eq!(started(&opened.id), Some(false));
        assert_eq!(started(&blank.id), Some(false));
        assert_eq!(started(&drafted.id), Some(true));
        assert_eq!(started(&sent.id), Some(true));
        // A single record read carries no mark.
        let snapshot = store.session_snapshot(&opened.id).unwrap();
        assert_eq!(snapshot.session.started, None);
        assert!(serde_json::to_value(&snapshot.session)
            .unwrap()
            .get("started")
            .is_none());
    }

    #[test]
    fn list_sessions_returns_the_newest_rows_past_its_cap() {
        let temporary = tempfile::tempdir().unwrap();
        let store = Store::open_at(&temporary.path().join("workbench-store")).unwrap();
        let mut connection = store.connection().unwrap();
        let transaction = connection.transaction().unwrap();
        let total = MAX_SESSIONS_PER_LIST + 3;
        for index in 0..total {
            let timestamp = format!("2026-01-01T00:00:00.{index:06}+00:00");
            transaction
                .execute(
                    "INSERT INTO sessions (id, workspace_id, title, overrides_json, draft, revision, created_at, updated_at) VALUES (?1, NULL, 'Recurring follow-up', '{}', '', 1, ?2, ?2)",
                    params![format!("session_{index:04}"), timestamp],
                )
                .unwrap();
        }
        transaction.commit().unwrap();

        let page = store.list_sessions(None, false).unwrap();
        let listed = page.sessions;
        assert_eq!(listed.len(), MAX_SESSIONS_PER_LIST);
        assert_eq!(listed[0].id, format!("session_{:04}", total - 1));
        assert_eq!(listed.last().unwrap().id, "session_0003");
        assert_eq!(
            store.list_sessions(None, true).unwrap().sessions.len(),
            MAX_SESSIONS_PER_LIST
        );

        // The rest are one page away, and the last page says so.
        let older = store
            .list_sessions_page(None, false, page.next_cursor.as_ref())
            .unwrap();
        let ids: Vec<_> = older.sessions.iter().map(|s| s.id.as_str()).collect();
        assert_eq!(ids, ["session_0002", "session_0001", "session_0000"]);
        assert_eq!(older.next_cursor, None);
    }

    #[test]
    fn a_full_list_with_nothing_older_has_no_next_page() {
        let temporary = tempfile::tempdir().unwrap();
        let store = Store::open_at(&temporary.path().join("workbench-store")).unwrap();
        let mut connection = store.connection().unwrap();
        let transaction = connection.transaction().unwrap();
        for index in 0..MAX_SESSIONS_PER_LIST {
            transaction
                .execute(
                    "INSERT INTO sessions (id, workspace_id, title, overrides_json, draft, revision, created_at, updated_at) VALUES (?1, NULL, 'Recurring follow-up', '{}', '', 1, 'same', 'same')",
                    params![format!("session_{index:04}")],
                )
                .unwrap();
        }
        transaction.commit().unwrap();
        assert_eq!(store.list_sessions(None, false).unwrap().next_cursor, None);
    }

    #[test]
    fn paging_loses_nothing_when_conversations_share_a_timestamp() {
        let temporary = tempfile::tempdir().unwrap();
        let store = Store::open_at(&temporary.path().join("workbench-store")).unwrap();
        let mut connection = store.connection().unwrap();
        let transaction = connection.transaction().unwrap();
        let total = MAX_SESSIONS_PER_LIST + 2;
        for index in 0..total {
            transaction
                .execute(
                    "INSERT INTO sessions (id, workspace_id, title, overrides_json, draft, revision, created_at, updated_at) VALUES (?1, NULL, 'Recurring follow-up', '{}', '', 1, 'same', 'same')",
                    params![format!("session_{index:04}")],
                )
                .unwrap();
        }
        transaction.commit().unwrap();
        let first = store.list_sessions(None, false).unwrap();
        let second = store
            .list_sessions_page(None, false, first.next_cursor.as_ref())
            .unwrap();
        let mut ids: Vec<_> = first
            .sessions
            .iter()
            .chain(&second.sessions)
            .map(|session| session.id.clone())
            .collect();
        ids.dedup();
        assert_eq!(ids.len(), total);
    }

    #[test]
    fn projected_turn_states_follow_the_newest_incarnation_of_the_thread() {
        use crate::agent_runtime::events::NormalizedEvent;
        let temporary = tempfile::tempdir().unwrap();
        let store = Store::open_at(&temporary.path().join("workbench-store")).unwrap();
        let session = store
            .create_session(CreateSessionRequest {
                workspace_id: None,
                title: "Identification notes".to_string(),
                operation_id: "session-create".to_string(),
            })
            .unwrap()
            .record;
        let project_on = |binding: &str, thread: &str, epoch: u64, turn: &str, status: &str| {
            let thread_id = thread.to_string();
            let turn_id = turn.to_string();
            let payload = json!({ "id": turn, "status": status, "items": [] });
            let event = if status == "inProgress" {
                NormalizedEvent::TurnStarted {
                    epoch,
                    thread_id,
                    turn_id,
                    turn: payload,
                }
            } else {
                NormalizedEvent::TurnCompleted {
                    epoch,
                    thread_id,
                    turn_id,
                    status: status.to_string(),
                    turn: payload,
                }
            };
            store.project_codex_event(binding, &event).unwrap();
        };
        let project = |binding: &str, epoch: u64, turn: &str, status: &str| {
            project_on(binding, "thread-1", epoch, turn, status)
        };
        let first = store
            .bind_session(&session.id, "codex-0-147-0-epoch-1", "thread-1")
            .unwrap();
        project(&first.id, 1, "turn-a", "completed");
        project(&first.id, 1, "turn-b", "inProgress");
        let second = store
            .bind_session(&session.id, "codex-0-147-0-epoch-2", "thread-1")
            .unwrap();
        project(&second.id, 2, "turn-a", "inProgress");
        project(&second.id, 2, "turn-c", "interrupted");

        let states = store.projected_turn_states(&second.id).unwrap();
        assert_eq!(states.len(), 3);
        assert!(!states["turn-a"]);
        assert!(!states["turn-b"]);
        assert!(states["turn-c"]);

        let successor = store
            .bind_session(&session.id, "codex-0-147-0-epoch-3", "thread-2")
            .unwrap();
        assert!(store
            .projected_turn_states(&successor.id)
            .unwrap()
            .is_empty());

        // Another thread repeating a turn id doesn't hide this thread's turn.
        project_on(&successor.id, "thread-2", 3, "turn-c", "completed");
        let returned = store
            .bind_session(&session.id, "codex-0-147-0-epoch-4", "thread-1")
            .unwrap();
        let states = store.projected_turn_states(&returned.id).unwrap();
        assert!(states.contains_key("turn-c"), "{states:?}");
        assert!(states.contains_key("turn-a"), "{states:?}");
    }
}
