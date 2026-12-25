//! What an automation and a conversation hand each other: proposed automations,
//! returned results, and project checks.
use super::{
    binding, compatible_cursor, error, same_folder, Store, TaskBinding, WorkbenchError,
    WorkbenchResult,
};
use rusqlite::{params, OptionalExtension};
use serde_json::{json, Value};

/// A model can propose a definition, never approve or start it. The desktop
/// resolves profiles and execution scope when the researcher opens the proposal.
pub fn propose(
    store: &Store,
    session: &str,
    operation: &str,
    arguments: &Value,
) -> WorkbenchResult<Value> {
    let chain: crate::orchestration::definition::Chain =
        serde_json::from_value(arguments["chain"].clone())
            .map_err(|e| WorkbenchError::invalid(e.to_string()))?;
    crate::orchestration::definition::validate(&chain).map_err(WorkbenchError::invalid)?;
    let trigger: crate::orchestration::triggers::Trigger = serde_json::from_value(
        arguments
            .get("trigger")
            .cloned()
            .unwrap_or(json!({"kind":"now"})),
    )
    .map_err(|e| WorkbenchError::invalid(e.to_string()))?;
    trigger.validate().map_err(WorkbenchError::invalid)?;
    let key = format!(
        "task-proposal-{}",
        crate::orchestration::store::hash(&(session, operation))
            .map_err(WorkbenchError::invalid)?
    );
    let result = json!({"id":key,"sessionId":session,"chain":chain,"trigger":trigger,"inputs":arguments.get("inputs").cloned().unwrap_or(json!({})),"state":"proposal"});
    if let Some(previous) = exchange(store, &key)? {
        if previous != result {
            return Err(WorkbenchError::conflict("Task proposal operation reused"));
        }
        return Ok(previous);
    }
    save_exchange(store, &key, session, "proposal", &result)?;
    Ok(result)
}
pub fn proposals(store: &Store, session: &str) -> WorkbenchResult<Vec<Value>> {
    store.session_snapshot(session)?;
    let c = store.connection()?;
    // Preferences are Workspace-owned; only bounded task proposals are exposed.
    let mut q=c.prepare("SELECT value_json FROM task_exchanges WHERE session_id=?1 AND kind='proposal' AND resolved_task_id IS NULL ORDER BY created_at DESC,id LIMIT 20").map_err(error)?;
    let rows = q
        .query_map([session], |r| r.get::<_, String>(0))
        .map_err(error)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(error)?;
    rows.into_iter()
        .map(|v| serde_json::from_str(&v).map_err(error))
        .collect()
}

pub(super) fn exchange(store: &Store, id: &str) -> WorkbenchResult<Option<Value>> {
    let value: Option<String> = store
        .connection()?
        .query_row(
            "SELECT value_json FROM task_exchanges WHERE id=?1",
            [id],
            |r| r.get(0),
        )
        .optional()
        .map_err(error)?;
    value
        .map(|v| serde_json::from_str(&v).map_err(error))
        .transpose()
}
pub fn delivery_outcome(
    store: &Store,
    session: &str,
    operation: &str,
) -> WorkbenchResult<Option<Value>> {
    let value = exchange(store, &format!("task-result-{operation}"))?;
    if value.as_ref().is_some_and(|v| v["sessionId"] != session) {
        return Err(WorkbenchError::invalid(
            "Task delivery belongs to another conversation",
        ));
    }
    Ok(value)
}
/// A delivery found after a crash is missing what `deliver_task` adds, and the
/// delivered result is part of the conversation's context. Only that change is
/// adopted: the context with this result left out must be the one the step was
/// prepared for. If anything else moved while the app was closed, the fields
/// stay out, so the next step asks the researcher to review the new context.
pub fn with_delivery_context(
    store: &Store,
    mut delivered: Value,
    expected: &TaskBinding,
    operation: &str,
) -> WorkbenchResult<Value> {
    let key = format!("task-result-{operation}");
    let before =
        super::super::research::fingerprint_without_result(store, &expected.session_id, &key);
    let (Ok(next), Ok(before)) = (binding(store, &expected.session_id), before) else {
        return Ok(delivered);
    };
    if expected.access.is_some()
        && before == expected.harness_fingerprint
        && next.access == expected.access
        && next.permission_profile == expected.permission_profile
        && next.preset_id == expected.preset_id
        && next.connection_id == expected.connection_id
        && next.workspace_id == expected.workspace_id
        && same_folder(
            store,
            &expected.runtime_root,
            &expected.root_identity,
            &next,
        )?
        && compatible_cursor(&expected.cursor, &next.cursor)
    {
        delivered["harnessFingerprint"] = json!(next.harness_fingerprint);
        delivered["cursor"] = json!(next.cursor);
    }
    Ok(delivered)
}
/// A queued row survives a crash. Only a live job owner can block replay.
pub(crate) fn check_running(
    store: &Store,
    workspace: &str,
    operation: &str,
) -> WorkbenchResult<bool> {
    let id: Option<String> = store.connection()?.query_row("SELECT j.execution_id FROM execution_jobs j JOIN research_executions e ON e.id=j.execution_id WHERE j.operation_id=?1 AND e.workspace_id=?2 AND e.outcome IN ('queued','running')", params![operation,workspace], |r|r.get(0)).optional().map_err(error)?;
    match id {
        Some(id) => super::super::research::jobs::execution_live(store, &id),
        None => Ok(false),
    }
}

/// Adopt only a terminal receipt belonging to this task operation and project.
pub fn check_outcome(
    store: &Store,
    workspace: &str,
    operation: &str,
) -> WorkbenchResult<Option<Value>> {
    let id: Option<String> = store.connection()?.query_row(
        "SELECT j.execution_id FROM execution_jobs j JOIN research_executions e ON e.id=j.execution_id WHERE j.operation_id=?1 AND e.workspace_id=?2 AND e.outcome IN ('completed','failed','interrupted','timed_out')",
        params![operation, workspace], |r| r.get(0),
    ).optional().map_err(error)?;
    id.map(|id| {
        let receipt = super::super::research::get_execution(store, &id)?;
        Ok(json!({"passed":receipt.outcome=="completed","receipt":receipt}))
    })
    .transpose()
}
pub fn proposal(store: &Store, session: &str, id: &str) -> WorkbenchResult<Value> {
    let value = exchange(store, id)?
        .ok_or_else(|| WorkbenchError::invalid("Task proposal is unavailable"))?;
    if value["sessionId"] != session || value["state"] != "proposal" {
        return Err(WorkbenchError::invalid(
            "Task proposal belongs to another conversation",
        ));
    }
    Ok(value)
}
pub fn resolve_proposal(store: &Store, session: &str, id: &str, task: &str) -> WorkbenchResult<()> {
    proposal(store, session, id)?;
    store
        .connection()?
        .execute(
            "UPDATE task_exchanges SET resolved_task_id=?2 WHERE id=?1",
            params![id, task],
        )
        .map_err(error)?;
    Ok(())
}
fn save_exchange(
    store: &Store,
    id: &str,
    session: &str,
    kind: &str,
    value: &Value,
) -> WorkbenchResult<()> {
    let json = serde_json::to_string(value).map_err(error)?;
    if json.len() > 1024 * 1024 {
        return Err(WorkbenchError::invalid("Task exchange exceeds 1 MiB"));
    }
    store.connection()?.execute("INSERT INTO task_exchanges(id,session_id,kind,value_json,created_at) VALUES(?1,?2,?3,?4,?5)",params![id,session,kind,json,chrono::Utc::now().to_rfc3339()]).map_err(error)?;
    Ok(())
}
