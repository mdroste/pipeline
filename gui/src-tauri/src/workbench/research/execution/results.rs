//! Structured-result storage, declared compatibility, and verification receipts.

use super::types::ResearchResultV1;
use crate::workbench::research::{open_connection, validate_id};
use crate::workbench::store::{Store, WorkbenchError, WorkbenchResult};

pub fn list_structured_results(
    store: &Store,
    workspace_id: &str,
) -> WorkbenchResult<Vec<ResearchResultV1>> {
    validate_id("workspace id", workspace_id)?;
    let connection = open_connection(store)?;
    let mut statement = connection.prepare("SELECT sr.body_json FROM structured_results sr JOIN research_executions e ON e.id=sr.execution_id WHERE e.workspace_id=?1 ORDER BY sr.created_at DESC LIMIT 1000").map_err(|error| WorkbenchError::storage("Failed to prepare structured result list", error))?;
    let bodies = statement
        .query_map([workspace_id], |row| row.get::<_, String>(0))
        .map_err(|error| WorkbenchError::storage("Failed to list structured results", error))?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|error| {
            WorkbenchError::storage("Failed to decode structured result rows", error)
        })?;
    bodies
        .into_iter()
        .map(|body| {
            serde_json::from_str(&body).map_err(|error| {
                WorkbenchError::storage("Stored structured result is invalid", error)
            })
        })
        .collect()
}
