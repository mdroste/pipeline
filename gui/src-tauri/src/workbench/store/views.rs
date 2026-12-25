//! Views persistence operations.

use super::session_defaults::inherited_mode;
use super::{
    current_sequence, folders, history, load_active_binding, load_session, load_workspace, now,
    secure_directory, validate_id, ConversationSnapshot, ConversationTurn, SessionBinding,
    SessionSnapshot, Store, WorkbenchError, WorkbenchResult,
};
use rusqlite::{params, Connection, OptionalExtension};
use serde_json::Value;
use std::path::PathBuf;

pub(crate) enum RuntimeFileOwner {
    Private,
    Project {
        workspace_id: String,
        checkpoint_id: Option<String>,
    },
    Discovery,
}

impl Store {
    /// Reads one app-owned preference. Preferences never enter harness
    /// fingerprints or archives' research semantics.
    pub fn preference(&self, key: &str) -> WorkbenchResult<Option<Value>> {
        let connection = self.pooled_connection()?;
        Self::preference_on(&connection, key)
    }

    /// Read within an existing snapshot without checking out another worker connection.
    pub(crate) fn preference_on(
        connection: &Connection,
        key: &str,
    ) -> WorkbenchResult<Option<Value>> {
        validate_id("preference key", key)?;
        let raw: Option<String> = connection
            .query_row(
                "SELECT value_json FROM preferences WHERE key = ?1",
                [key],
                |row| row.get(0),
            )
            .optional()
            .map_err(|error| WorkbenchError::storage("Failed to read preference", error))?;
        Ok(raw.and_then(|value| serde_json::from_str(&value).ok()))
    }

    pub fn set_preference(&self, key: &str, value: &Value) -> WorkbenchResult<()> {
        validate_id("preference key", key)?;
        let encoded = serde_json::to_string(value)
            .map_err(|error| WorkbenchError::invalid(format!("Invalid preference: {error}")))?;
        if encoded.len() > 64 * 1024 {
            return Err(WorkbenchError::invalid("Preference exceeds 64 KiB"));
        }
        self.pooled_connection()?
            .execute(
                "INSERT INTO preferences (key, value_json, updated_at) VALUES (?1, ?2, ?3) ON CONFLICT(key) DO UPDATE SET value_json = excluded.value_json, updated_at = excluded.updated_at",
                params![key, encoded, now()],
            )
            .map_err(|error| WorkbenchError::storage("Failed to save preference", error))?;
        Ok(())
    }

    pub fn session_snapshot(&self, session_id: &str) -> WorkbenchResult<SessionSnapshot> {
        validate_id("session id", session_id)?;
        let connection = self.pooled_connection()?;
        let session = load_session(&connection, session_id)?;
        let workspace = session
            .workspace_id
            .as_deref()
            .map(|workspace_id| load_workspace(&connection, workspace_id))
            .transpose()?;
        let folder = folders::chosen(&connection, workspace.as_ref(), &session)?;
        let inherited_mode = inherited_mode(&connection, session.workspace_id.as_deref())?;
        Ok(SessionSnapshot {
            workspace,
            folder,
            session,
            inherited_mode,
            sequence: current_sequence(&connection)?,
        })
    }

    pub fn conversation_snapshot(&self, session_id: &str) -> WorkbenchResult<ConversationSnapshot> {
        let timing = crate::workbench::timing::Timing::start();
        validate_id("session id", session_id)?;
        let mut checkout = self.pooled_connection()?;
        // Scope, turns, messages and the sequence must describe one instant,
        // including when a provider reconnects during this read.
        let connection = checkout
            .transaction()
            .map_err(|e| WorkbenchError::storage("Failed to read conversation", e))?;
        let session = load_session(&connection, session_id)?;
        let workspace = session
            .workspace_id
            .as_deref()
            .map(|workspace_id| load_workspace(&connection, workspace_id))
            .transpose()?;
        let folder = folders::chosen(&connection, workspace.as_ref(), &session)?;
        let active_binding = load_active_binding(&connection, session_id)?;
        let history = history::history_for(&connection, session_id, active_binding.as_ref())?;
        let turns = Self::latest_turns(&connection, &history)?;
        timing.mark("conversation_turns");
        let page = history::first_page(&connection, &history)?;
        timing.mark("conversation_page");
        let inherited_mode = inherited_mode(&connection, session.workspace_id.as_deref())?;
        Ok(ConversationSnapshot {
            workspace,
            folder,
            session,
            inherited_mode,
            active_binding,
            turns,
            items: page.items,
            older_cursor: page.next_cursor,
            sequence: current_sequence(&connection)?,
        })
    }

    fn latest_turns(
        connection: &Connection,
        history: &super::history::History<'_>,
    ) -> WorkbenchResult<Vec<ConversationTurn>> {
        use super::history::History;
        const MAX_HYDRATED_TURNS: i64 = 500;
        let (key, sql) = match history {
            History::Empty => return Ok(Vec::new()),
            History::One(binding) => (binding.as_str(),
                "SELECT id,binding_id,client_submission_id,provider_turn_id,state,error_json,created_at,updated_at,terminal_at
                 FROM turns WHERE binding_id=?1
                 ORDER BY (terminal_at IS NULL) DESC,created_at DESC,id DESC LIMIT ?2"),
            History::Ranked(session) => (*session,
            "SELECT id,binding_id,client_submission_id,provider_turn_id,state,error_json,created_at,updated_at,terminal_at
             FROM (SELECT t.id,t.binding_id,t.client_submission_id,t.provider_turn_id,t.state,t.error_json,t.created_at,t.updated_at,t.terminal_at,
                          b.incarnation,MAX(b.incarnation) OVER (PARTITION BY b.provider_thread_id,t.provider_turn_id) AS newest
                   FROM turns t JOIN session_bindings b ON b.id=t.binding_id WHERE b.session_id=?1)
             WHERE provider_turn_id IS NULL OR incarnation=newest
             ORDER BY (terminal_at IS NULL) DESC,created_at DESC,id DESC LIMIT ?2"
            ),
            History::Several(session) => (*session,
            "SELECT t.id, t.binding_id, t.client_submission_id, t.provider_turn_id, t.state, t.error_json, t.created_at, t.updated_at, t.terminal_at FROM turns t JOIN session_bindings b ON b.id = t.binding_id WHERE b.session_id = ?1 AND (t.provider_turn_id IS NULL OR NOT EXISTS (SELECT 1 FROM turns newer JOIN session_bindings nb ON nb.id = newer.binding_id WHERE nb.session_id = b.session_id AND nb.provider_thread_id = b.provider_thread_id AND newer.provider_turn_id = t.provider_turn_id AND nb.incarnation > b.incarnation)) ORDER BY (t.terminal_at IS NULL) DESC, t.created_at DESC, t.id DESC LIMIT ?2"
            ),
        };
        let mut turns_statement = connection.prepare(sql).map_err(|error| {
            WorkbenchError::storage("Failed to prepare conversation turns", error)
        })?;
        let mut turns = turns_statement
            .query_map(params![key, MAX_HYDRATED_TURNS], |row| {
                let error: Option<String> = row.get(5)?;
                Ok(ConversationTurn {
                    id: row.get(0)?,
                    binding_id: row.get(1)?,
                    client_submission_id: row.get(2)?,
                    provider_turn_id: row.get(3)?,
                    state: row.get(4)?,
                    error: error.and_then(|value| serde_json::from_str(&value).ok()),
                    created_at: row.get(6)?,
                    updated_at: row.get(7)?,
                    terminal_at: row.get(8)?,
                })
            })
            .map_err(|error| WorkbenchError::storage("Failed to load conversation turns", error))?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|error| {
                WorkbenchError::storage("Failed to decode conversation turns", error)
            })?;
        turns.reverse();
        Ok(turns)
    }

    pub(crate) fn active_binding(
        &self,
        session_id: &str,
    ) -> WorkbenchResult<Option<SessionBinding>> {
        validate_id("session id", session_id)?;
        load_active_binding(&*self.pooled_connection()?, session_id)
    }

    pub(crate) fn runtime_root(&self, session_id: &str) -> WorkbenchResult<PathBuf> {
        self.runtime_file_scope(session_id).map(|(root, _)| root)
    }

    /// Resolve the folder and its owner together so callers cannot mix scopes.
    pub(crate) fn runtime_file_scope(
        &self,
        session_id: &str,
    ) -> WorkbenchResult<(PathBuf, RuntimeFileOwner)> {
        if let Some(root) =
            crate::workbench::store::discovery_roles::runtime_root(self, session_id)?
        {
            return Ok((root, RuntimeFileOwner::Discovery));
        }
        let snapshot = self.session_snapshot(session_id)?;
        let folder = snapshot.working_folder().cloned();
        if let (Some(workspace), Some(checkpoint)) = (
            folder.as_ref(),
            crate::workbench::project::conversation_copy::live_copy(self, &snapshot)?,
        ) {
            let root =
                crate::workbench::project::session_task_root(self, &workspace.id, &checkpoint)?;
            return Ok((
                root,
                RuntimeFileOwner::Project {
                    workspace_id: workspace.id.clone(),
                    checkpoint_id: Some(checkpoint),
                },
            ));
        }
        if let Some(workspace) = folder.filter(|workspace| workspace.root.is_some()) {
            let root = self.registered_root(&workspace)?;
            return Ok((
                root,
                RuntimeFileOwner::Project {
                    workspace_id: workspace.id,
                    checkpoint_id: None,
                },
            ));
        }
        let root = self
            .root
            .join("jobs")
            .join("conversations")
            .join(session_id);
        secure_directory(&root)?;
        Ok((root, RuntimeFileOwner::Private))
    }
}
