//! The latest runs across projects, for the Dashboard's Code runs section:
//! what ran, how it ended and when. Never output, manifests or validation;
//! the project's own run list stays the place for those. A project's further
//! folders keep their runs under their own ids, so each read covers them too.

use super::super::{open_connection, validate_id};
use crate::workbench::store::{Store, WorkbenchError, WorkbenchResult};
use serde::Serialize;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RecentExecution {
    pub id: String,
    /// The project, whichever of its folders ran the code.
    pub workspace_id: String,
    /// The further folder it ran in, or nothing for the main one.
    pub folder_id: Option<String>,
    pub folder_name: Option<String>,
    pub adapter: String,
    pub command: Vec<String>,
    pub outcome: String,
    pub started_at: Option<String>,
    pub ended_at: Option<String>,
    pub exit_status: Option<i32>,
    pub created_at: String,
}

const MAX_PROJECTS: usize = 100;
const MAX_PER_PROJECT: usize = 20;

pub fn recent_executions(
    store: &Store,
    workspace_ids: &[String],
    limit: usize,
) -> WorkbenchResult<Vec<RecentExecution>> {
    if workspace_ids.len() > MAX_PROJECTS {
        return Err(WorkbenchError::invalid("Too many projects for one read"));
    }
    for id in workspace_ids {
        validate_id("workspace id", id)?;
    }
    let limit = limit.clamp(1, MAX_PER_PROJECT) as i64;
    let connection = open_connection(store)?;
    // One indexed read per folder (research_executions_workspace_created).
    let mut statement = connection
        .prepare(
            "SELECT e.id, w.parent_id, w.name, e.adapter, e.command_json, e.outcome, e.started_at, e.ended_at, e.exit_status, e.created_at, w.id
             FROM workspaces w JOIN research_executions e ON e.workspace_id = w.id
             WHERE w.id = ?1 OR w.parent_id = ?1
             ORDER BY e.created_at DESC, e.id LIMIT ?2",
        )
        .map_err(|error| WorkbenchError::storage("Failed to prepare recent runs", error))?;
    let mut runs = Vec::new();
    for id in workspace_ids {
        let rows = statement
            .query_map(rusqlite::params![id, limit], |row| {
                let command: String = row.get(4)?;
                let further = row.get::<_, Option<String>>(1)?.is_some();
                Ok(RecentExecution {
                    id: row.get(0)?,
                    workspace_id: id.clone(),
                    folder_id: further.then(|| row.get(10)).transpose()?,
                    folder_name: further.then(|| row.get(2)).transpose()?,
                    adapter: row.get(3)?,
                    command: serde_json::from_str(&command).unwrap_or_default(),
                    outcome: row.get(5)?,
                    started_at: row.get(6)?,
                    ended_at: row.get(7)?,
                    exit_status: row.get(8)?,
                    created_at: row.get(9)?,
                })
            })
            .map_err(|error| WorkbenchError::storage("Failed to read recent runs", error))?;
        for row in rows {
            runs.push(
                row.map_err(|error| WorkbenchError::storage("Failed to decode a run", error))?,
            );
        }
    }
    runs.sort_by(|a, b| b.created_at.cmp(&a.created_at).then(a.id.cmp(&b.id)));
    Ok(runs)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::workbench::store::CreateWorkspaceRequest;

    #[test]
    fn recent_runs_are_bounded_per_project_newest_first_and_carry_no_output() {
        let temp = tempfile::tempdir().unwrap();
        let store = Store::open_at(temp.path()).unwrap();
        let mut ids = Vec::new();
        for name in ["first", "second"] {
            let ws = store
                .create_legacy_workspace(CreateWorkspaceRequest {
                    name: name.into(),
                    root: None,
                    operation_id: name.into(),
                })
                .unwrap()
                .record
                .id;
            store.connection().unwrap().execute(
                "WITH RECURSIVE n(i) AS (VALUES(1) UNION ALL SELECT i+1 FROM n WHERE i<30)
                 INSERT INTO research_executions(id,workspace_id,adapter,command_json,cwd,input_manifest_json,dependency_hash,outcome,stdout_text,output_manifest_json,validation_json,snapshot_consistency,created_at)
                 SELECT ?1||i,?1,'stata','[\"do\",\"clean.do\"]','root','[]','hash',CASE WHEN i=30 THEN 'failed' ELSE 'completed' END,'SECRET_OUTPUT','[]','{}','complete',printf('2026-12-%02d',i%28+1) FROM n",
                [&ws],
            ).unwrap();
            ids.push(ws);
        }
        let runs = recent_executions(&store, &ids, 3).unwrap();
        assert_eq!(runs.len(), 6);
        assert!(runs.windows(2).all(|w| w[0].created_at >= w[1].created_at));
        assert_eq!(runs[0].command, vec!["do", "clean.do"]);
        let json = serde_json::to_string(&runs).unwrap();
        assert!(!json.contains("SECRET_OUTPUT") && !json.contains("manifest"));
        assert!(runs.iter().all(|run| run.folder_id.is_none()));
        // The second project becomes a folder of the first one.
        store
            .connection()
            .unwrap()
            .execute(
                "UPDATE workspaces SET parent_id=?1 WHERE id=?2",
                [&ids[0], &ids[1]],
            )
            .unwrap();
        let runs = recent_executions(&store, &ids[..1], 3).unwrap();
        assert_eq!(runs.len(), 3);
        assert!(runs.iter().all(|run| run.workspace_id == ids[0]));
        let further = runs.iter().find(|run| run.folder_id.is_some()).unwrap();
        assert_eq!(further.folder_id.as_ref(), Some(&ids[1]));
        assert_eq!(further.folder_name.as_deref(), Some("second"));
        assert!(recent_executions(&store, &vec!["x".to_string(); 101], 3).is_err());
    }
}
