//! Workspace record DTOs and exact SQLite row decoding.

use super::history::TranscriptCursor;
use super::{WorkbenchError, WorkbenchResult};
use rusqlite::{Connection, OptionalExtension as _, Row};
use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Workspace {
    pub id: String,
    pub name: String,
    pub root: Option<String>,
    pub root_identity: Option<String>,
    pub settings_revision: i64,
    pub revision: i64,
    pub archived_at: Option<String>,
    pub missing_root_at: Option<String>,
    pub created_at: String,
    pub updated_at: String,
    /// The project this row is a further folder of; absent on a project.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent_id: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct WorkbenchSession {
    pub id: String,
    pub workspace_id: Option<String>,
    pub paper_id: Option<String>,
    pub title: String,
    pub preset_id: Option<String>,
    pub overrides: Value,
    pub draft: String,
    pub revision: i64,
    pub archived_at: Option<String>,
    pub created_at: String,
    pub updated_at: String,
    /// Whether the conversation has a message or an unsent draft. Only a
    /// project's conversation list sets it, so the list can leave out one
    /// that was opened and never used while it stays open.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub started: Option<bool>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Mutation<T> {
    pub record: T,
    pub sequence: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct SessionList {
    pub sessions: Vec<WorkbenchSession>,
    pub sequence: i64,
    /// Where older conversations continue; `None` on the last page.
    pub next_cursor: Option<SessionCursor>,
}

/// The last conversation of a page, in the list's newest-first order.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SessionCursor {
    pub updated_at: String,
    pub id: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceList {
    pub workspaces: Vec<Workspace>,
    pub sequence: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct SessionSnapshot {
    pub workspace: Option<Workspace>,
    /// The further folder of the project the conversation works in. Absent when
    /// that is the main one, which is on `workspace`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub folder: Option<Workspace>,
    pub session: WorkbenchSession,
    /// The access mode the project or the app's defaults give this
    /// conversation while its own overrides name none.
    #[serde(default)]
    pub inherited_mode: Option<String>,
    pub sequence: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ConversationTurn {
    pub id: String,
    pub binding_id: String,
    pub client_submission_id: String,
    pub provider_turn_id: Option<String>,
    pub state: String,
    pub error: Option<Value>,
    pub created_at: String,
    pub updated_at: String,
    pub terminal_at: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct TranscriptItem {
    pub id: String,
    pub turn_id: Option<String>,
    pub provider_item_id: String,
    pub item_kind: String,
    pub payload: Value,
    pub is_final: bool,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ConversationSnapshot {
    pub workspace: Option<Workspace>,
    /// The further folder of the project the conversation works in. Absent when
    /// that is the main one, which is on `workspace`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub folder: Option<Workspace>,
    pub session: WorkbenchSession,
    /// As on [`SessionSnapshot::inherited_mode`].
    #[serde(default)]
    pub inherited_mode: Option<String>,
    pub active_binding: Option<SessionBinding>,
    pub turns: Vec<ConversationTurn>,
    pub items: Vec<TranscriptItem>,
    #[serde(default)]
    pub older_cursor: Option<TranscriptCursor>,
    pub sequence: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SessionBinding {
    pub id: String,
    pub session_id: String,
    pub runtime_namespace: String,
    pub provider_thread_id: String,
    pub incarnation: i64,
    pub created_at: String,
    pub retired_at: Option<String>,
    pub retirement_reason: Option<String>,
    #[serde(default)]
    pub harness_fingerprint: Option<String>,
    #[serde(default)]
    pub instruction_sources: Vec<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreateWorkspaceRequest {
    pub name: String,
    pub root: Option<String>,
    pub operation_id: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RegisterWorkspaceRootRequest {
    pub workspace_id: String,
    pub root: String,
    pub operation_id: String,
    pub expected_revision: i64,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreateSessionRequest {
    pub workspace_id: Option<String>,
    pub title: String,
    pub operation_id: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateSessionRequest {
    pub session_id: String,
    pub expected_revision: i64,
    pub operation_id: String,
    pub title: Option<String>,
    pub draft: Option<String>,
    pub overrides: Option<Value>,
    pub archived: Option<bool>,
    pub preset_id: Option<String>,
    pub paper_id: Option<String>,
    pub clear_paper: Option<bool>,
}

impl UpdateSessionRequest {
    /// A request that changes nothing yet; name what it changes with
    /// `..UpdateSessionRequest::at(..)`.
    pub(crate) fn at(
        session_id: impl Into<String>,
        expected_revision: i64,
        operation_id: impl Into<String>,
    ) -> Self {
        Self {
            session_id: session_id.into(),
            expected_revision,
            operation_id: operation_id.into(),
            title: None,
            draft: None,
            overrides: None,
            archived: None,
            preset_id: None,
            paper_id: None,
            clear_paper: None,
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MoveSessionRequest {
    pub session_id: String,
    pub expected_revision: i64,
    pub operation_id: String,
    /// `None` files the conversation as unfiled.
    pub workspace_id: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DeleteSessionRequest {
    pub session_id: String,
    pub operation_id: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateWorkspaceRequest {
    pub workspace_id: String,
    pub expected_revision: i64,
    pub operation_id: String,
    pub name: Option<String>,
    pub archived: Option<bool>,
}

fn parse_json(value: String, column: usize) -> rusqlite::Result<Value> {
    serde_json::from_str(&value).map_err(|error| {
        rusqlite::Error::FromSqlConversionFailure(
            column,
            rusqlite::types::Type::Text,
            Box::new(error),
        )
    })
}

pub(super) fn read_workspace_row(row: &Row<'_>) -> rusqlite::Result<Workspace> {
    Ok(Workspace {
        id: row.get(0)?,
        name: row.get(1)?,
        root: row.get(2)?,
        root_identity: row.get(3)?,
        settings_revision: row.get(4)?,
        revision: row.get(5)?,
        archived_at: row.get(6)?,
        missing_root_at: row.get(7)?,
        created_at: row.get(8)?,
        updated_at: row.get(9)?,
        parent_id: row.get(10)?,
    })
}

/// What `read_workspace_row` reads. A further folder of a deleted project is
/// deleted with it.
pub(super) const WORKSPACE_COLUMNS: &str = "id, name, root, root_identity, settings_revision, revision, COALESCE(archived_at, (SELECT p.archived_at FROM workspaces p WHERE p.id = workspaces.parent_id)), missing_root_at, created_at, updated_at, parent_id";

pub(super) fn load_workspace(
    connection: &Connection,
    workspace_id: &str,
) -> WorkbenchResult<Workspace> {
    connection
        .query_row(
            &format!("SELECT {WORKSPACE_COLUMNS} FROM workspaces WHERE id = ?1"),
            [workspace_id],
            read_workspace_row,
        )
        .optional()
        .map_err(|error| WorkbenchError::storage("Failed to load workspace", error))?
        .ok_or_else(|| WorkbenchError::invalid("Workbench workspace does not exist"))
}

pub(super) fn read_session_row(row: &Row<'_>) -> rusqlite::Result<WorkbenchSession> {
    read_list_row(row, false)
}

// Mirror the overview's whitespace collapse. Retain one extra character for
// the renderer's ellipsis decision, including UTF-16 surrogate pairs.
fn preview(text: &str) -> String {
    let mut spaced = false;
    let mut output = String::new();
    let mut count = 0;
    for ch in text.chars() {
        if (ch.is_whitespace() && ch != '\u{85}') || ch == '\u{feff}' {
            spaced = !output.is_empty();
            continue;
        }
        if spaced {
            output.push(' ');
            count += 1;
            spaced = false;
        }
        output.push(ch);
        count += ch.len_utf16();
        if count > 220 {
            break;
        }
    }
    output
}

pub(super) fn read_list_row(row: &Row<'_>, summary: bool) -> rusqlite::Result<WorkbenchSession> {
    let overrides: String = row.get(5)?;
    Ok(WorkbenchSession {
        id: row.get(0)?,
        workspace_id: row.get(1)?,
        paper_id: row.get(2)?,
        title: row.get(3)?,
        // Conversations saved on a retired built-in profile use its successor.
        preset_id: row
            .get::<_, Option<String>>(4)?
            .map(super::session_defaults::current_preset_id),
        overrides: parse_json(overrides, 5)?,
        draft: if summary {
            let text = row.get_ref(6)?.as_str().map_err(|e| {
                rusqlite::Error::FromSqlConversionFailure(
                    6,
                    rusqlite::types::Type::Text,
                    Box::new(e),
                )
            })?;
            preview(text)
        } else {
            row.get(6)?
        },
        revision: row.get(7)?,
        archived_at: row.get(8)?,
        created_at: row.get(9)?,
        updated_at: row.get(10)?,
        started: None,
    })
}

fn read_binding_row(row: &Row<'_>) -> rusqlite::Result<SessionBinding> {
    let instruction_sources: String = row.get(9)?;
    Ok(SessionBinding {
        id: row.get(0)?,
        session_id: row.get(1)?,
        runtime_namespace: row.get(2)?,
        provider_thread_id: row.get(3)?,
        incarnation: row.get(4)?,
        created_at: row.get(5)?,
        retired_at: row.get(6)?,
        retirement_reason: row.get(7)?,
        harness_fingerprint: row.get(8)?,
        instruction_sources: serde_json::from_str(&instruction_sources).unwrap_or_default(),
    })
}

pub(super) fn load_binding(
    connection: &Connection,
    binding_id: &str,
) -> WorkbenchResult<SessionBinding> {
    connection
        .query_row(
            "SELECT id, session_id, runtime_namespace, provider_thread_id, incarnation, created_at, retired_at, retirement_reason, harness_fingerprint, instruction_sources_json FROM session_bindings WHERE id = ?1",
            [binding_id],
            read_binding_row,
        )
        .optional()
        .map_err(|error| WorkbenchError::storage("Failed to load session binding", error))?
        .ok_or_else(|| WorkbenchError::invalid("Workbench session binding does not exist"))
}

pub(super) fn load_active_binding(
    connection: &Connection,
    session_id: &str,
) -> WorkbenchResult<Option<SessionBinding>> {
    connection
        .query_row(
            "SELECT id, session_id, runtime_namespace, provider_thread_id, incarnation, created_at, retired_at, retirement_reason, harness_fingerprint, instruction_sources_json FROM session_bindings WHERE session_id = ?1 AND retired_at IS NULL ORDER BY incarnation DESC LIMIT 1",
            [session_id],
            read_binding_row,
        )
        .optional()
        .map_err(|error| WorkbenchError::storage("Failed to load active session binding", error))
}

pub(super) fn load_session(
    connection: &Connection,
    session_id: &str,
) -> WorkbenchResult<WorkbenchSession> {
    connection
        .query_row(
            "SELECT id, workspace_id, paper_id, title, preset_id, overrides_json, draft, revision, archived_at, created_at, updated_at FROM sessions WHERE id = ?1",
            [session_id],
            read_session_row,
        )
        .optional()
        .map_err(|error| WorkbenchError::storage("Failed to load session", error))?
        .ok_or_else(|| WorkbenchError::invalid("Workbench session does not exist"))
}
