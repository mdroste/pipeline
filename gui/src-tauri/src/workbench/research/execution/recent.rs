//! The latest runs across projects, for the Dashboard's Code runs section:
//! what ran, how it ended and when. Never output, manifests or validation;
//! the project's own run list stays the place for those.

use super::super::{open_connection, validate_id};
use crate::workbench::store::{Store, WorkbenchError, WorkbenchResult};
use serde::Serialize;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RecentExecution {
    pub id: String,
    pub workspace_id: String,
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
    // One indexed read per project (research_executions_workspace_created).
    let mut statement = connection
        .prepare(
            "SELECT id, workspace_id, adapter, command_json, outcome, started_at, ended_at, exit_status, created_at
             FROM research_executions WHERE workspace_id = ?1
             ORDER BY created_at DESC, id LIMIT ?2",
        )
        .map_err(|error| WorkbenchError::storage("Failed to prepare recent runs", error))?;
    let mut runs = Vec::new();
    for id in workspace_ids {
        let rows = statement
            .query_map(rusqlite::params![id, limit], |row| {
                let command: String = row.get(3)?;
                Ok(RecentExecution {
                    id: row.get(0)?,
                    workspace_id: row.get(1)?,
                    adapter: row.get(2)?,
                    command: serde_json::from_str(&command).unwrap_or_default(),
                    outcome: row.get(4)?,
                    started_at: row.get(5)?,
                    ended_at: row.get(6)?,
                    exit_status: row.get(7)?,
                    created_at: row.get(8)?,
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
        assert!(recent_executions(&store, &vec!["x".to_string(); 101], 3).is_err());
    }
}
