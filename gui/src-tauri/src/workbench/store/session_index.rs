//! Listing conversations: the index behind the sidebar and the command
//! palette, and one project's conversations a page at a time.
use super::{
    current_sequence, records, validate_id, SessionCursor, SessionList, Store, WorkbenchError,
    WorkbenchResult, MAX_SESSIONS_PER_LIST,
};
use rusqlite::params;
use serde_json::Value;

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

/// Which conversations a page of the index shows.
#[derive(Default)]
pub(crate) struct IndexQuery<'a> {
    pub(crate) archived: bool,
    /// Only conversations in no project.
    pub(crate) unfiled: bool,
    pub(crate) query: &'a str,
    /// Match as the command palette does: every word, in any order.
    pub(crate) palette: bool,
    pub(crate) cursor: Option<&'a IndexCursor>,
    pub(crate) workspace_id: Option<&'a str>,
    pub(crate) limit: Option<usize>,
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
        self.scoped_conversation_index(IndexQuery {
            archived,
            unfiled,
            query,
            palette,
            cursor,
            ..Default::default()
        })
    }

    pub(crate) fn scoped_conversation_index(
        &self,
        index: IndexQuery<'_>,
    ) -> WorkbenchResult<Value> {
        let IndexQuery {
            archived,
            unfiled,
            query,
            palette,
            cursor,
            workspace_id,
            limit,
        } = index;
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
        let limit = limit.unwrap_or(max_limit).clamp(1, max_limit);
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
}

fn index_error(e: rusqlite::Error) -> WorkbenchError {
    WorkbenchError::storage("Failed to list conversations", e)
}
