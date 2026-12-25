//! Open-task context selection and explicit paging for the full task history.
//! The record behind a file the researcher saved, which has an `origin`, is no
//! action item.
use super::{
    err, read_record, scope, valid_id, ProjectRecord, Store, WorkbenchError, WorkbenchResult,
};
use rusqlite::params;
use serde::{Deserialize, Serialize};
use serde_json::Value;
const TASK_LIMIT: usize = 500;
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct TaskCursor {
    pub updated_at: String,
    pub id: String,
}
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TaskPage {
    pub records: Vec<ProjectRecord>,
    pub next_cursor: Option<TaskCursor>,
}

#[cfg(test)]
fn task_page(
    store: &Store,
    workspace: &str,
    before: Option<&TaskCursor>,
) -> WorkbenchResult<TaskPage> {
    scope(store, workspace)?;
    page_on(&store.connection()?, workspace, before, false)
}

pub(super) fn page_on(
    conn: &rusqlite::Connection,
    workspace: &str,
    before: Option<&TaskCursor>,
    open_only: bool,
) -> WorkbenchResult<TaskPage> {
    if let Some(c) = before {
        valid_id(&c.id)?;
        if c.updated_at.len() > 128 {
            return Err(WorkbenchError::invalid("Invalid task cursor"));
        }
    }
    let mut query=conn.prepare("SELECT id,workspace_id,kind,revision,body_json,updated_at FROM project_records WHERE workspace_id=?1 AND kind='task' AND json_type(body_json,'$.origin') IS NULL AND (?2=0 OR json_extract(body_json,'$.status') NOT IN ('completed','rejected')) AND (?3 IS NULL OR updated_at<?3 OR (updated_at=?3 AND id>?4)) ORDER BY updated_at DESC,id LIMIT ?5").map_err(err)?;
    let mut records = query
        .query_map(
            params![
                workspace,
                open_only,
                before.map(|c| &c.updated_at),
                before.map(|c| &c.id),
                (TASK_LIMIT + 1) as i64
            ],
            read_record,
        )
        .map_err(err)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(err)?;
    let more = records.len() > TASK_LIMIT;
    records.truncate(TASK_LIMIT);
    let next_cursor = more.then(|| {
        let last = records.last().expect("nonempty page");
        TaskCursor {
            updated_at: last.updated_at.clone(),
            id: last.id.clone(),
        }
    });
    Ok(TaskPage {
        records,
        next_cursor,
    })
}
/// Search the complete task metadata stream before applying the page limit.
pub fn search_task_page(
    store: &Store,
    workspace: &str,
    before: Option<&TaskCursor>,
    query: &str,
    status: &str,
) -> WorkbenchResult<TaskPage> {
    scope(store, workspace)?;
    if !["all", "open", "completed", "rejected"].contains(&status) {
        return Err(WorkbenchError::invalid("Invalid action item filter"));
    }
    if let Some(c) = before {
        valid_id(&c.id)?;
        if c.updated_at.len() > 128 {
            return Err(WorkbenchError::invalid("Invalid task cursor"));
        }
    }
    let conn = store.connection()?;
    let mut statement = conn.prepare("SELECT id,workspace_id,kind,revision,body_json,updated_at FROM project_records WHERE workspace_id=?1 AND kind='task' AND json_type(body_json,'$.origin') IS NULL AND (?2='all' OR (?2='open' AND json_extract(body_json,'$.status') NOT IN ('completed','rejected')) OR json_extract(body_json,'$.status')=?2) AND (?3 IS NULL OR updated_at<?3 OR (updated_at=?3 AND id>?4)) ORDER BY updated_at DESC,id").map_err(err)?;
    let rows = statement
        .query_map(
            params![
                workspace,
                status,
                before.map(|c| &c.updated_at),
                before.map(|c| &c.id)
            ],
            read_record,
        )
        .map_err(err)?;
    let query = query.trim().to_lowercase();
    let mut records = Vec::new();
    let mut more = false;
    for row in rows {
        let record = row.map_err(err)?;
        if !record
            .body
            .get("objective")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_lowercase()
            .contains(&query)
        {
            continue;
        }
        if records.len() == TASK_LIMIT {
            more = true;
            break;
        }
        records.push(record);
    }
    let next_cursor = if more {
        records.last().map(|last| TaskCursor {
            updated_at: last.updated_at.clone(),
            id: last.id.clone(),
        })
    } else {
        None
    };
    Ok(TaskPage {
        records,
        next_cursor,
    })
}

#[cfg(test)]
mod tests {
    use super::super::project_context;
    use super::*;
    use serde_json::json;
    #[test]
    fn open_context_survives_newer_completed_tasks_and_history_is_pageable() {
        let t = tempfile::tempdir().unwrap();
        let s = Store::open_at(&t.path().join("store")).unwrap();
        let ws = s
            .create_legacy_workspace(super::super::super::store::CreateWorkspaceRequest {
                name: "audit".into(),
                root: None,
                operation_id: "create".into(),
            })
            .unwrap()
            .record
            .id;
        let c = s.connection().unwrap();
        for i in 0..501 {
            let body = json!({"objective":if i==0 {"OPEN_SENTINEL"}else{"closed"},"anchorId":null,"expectedOutputs":[],"expectedChecks":[],"status":if i==0 {"open"}else{"completed"}});
            c.execute("INSERT INTO project_records(id,workspace_id,kind,revision,body_json,updated_at) VALUES(?1,?2,'task',1,?3,?4)",params![format!("task-{i:04}"),ws,body.to_string(),format!("{i:04}")]).unwrap();
        }
        assert!(project_context(&s, &ws).unwrap().contains("OPEN_SENTINEL"));
        let first = task_page(&s, &ws, None).unwrap();
        assert_eq!(first.records.len(), 500);
        let second = task_page(&s, &ws, first.next_cursor.as_ref()).unwrap();
        assert_eq!(second.records[0].id, "task-0000");
        assert!(second.next_cursor.is_none());
        let found = search_task_page(&s, &ws, None, "open_sentinel", "open").unwrap();
        assert_eq!(found.records.len(), 1);
        assert_eq!(found.records[0].id, "task-0000");
        assert!(found.next_cursor.is_none());
        assert!(
            search_task_page(&s, &ws, None, "open_sentinel", "completed")
                .unwrap()
                .records
                .is_empty()
        );
        assert!(search_task_page(&s, &ws, None, "", "invalid").is_err());
        c.execute("UPDATE project_records SET body_json=json_set(body_json,'$.status','open','$.objective','x')",[]).unwrap();
        assert!(project_context(&s, &ws)
            .unwrap()
            .contains("older open tasks are omitted"));
    }
}
