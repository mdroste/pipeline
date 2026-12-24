//! Explicitly authorized host execution profiles, receipts, and validation.

use super::{open_connection, validate_id};
use crate::workbench::store::{Store, WorkbenchError, WorkbenchResult};
use rusqlite::OptionalExtension as _;
use serde_json::Value;

mod adapters;
pub(crate) mod artifact;
mod authorization;
pub(crate) mod console;
mod file_identity;
mod launch;
mod lifecycle;
mod outputs;
mod process;
mod profiles;
mod recent;
mod results;
mod tool_result;
mod toolchains;
pub(crate) use tool_result::{compact_tool_replay, tool_detail, tool_summary};
mod types;

pub(crate) use authorization::input_manifest;
pub use authorization::{
    authorize_host_execution, authorize_planned_execution, preview_host_execution,
    preview_planned_execution,
};
pub(super) use file_identity::{hash_regular_file, SNAPSHOT_BUDGET};
pub(super) use launch::launch_manifest;
#[cfg(test)]
pub(crate) use lifecycle::prepare_execution;
#[cfg(test)]
pub use lifecycle::run_execution;
pub use lifecycle::{cancel_execution, cancel_executions_for_provider_turn};
pub(crate) use lifecycle::{
    finalize_execution, prepare_owned_execution, start_execution, turn_stopped, wait_execution,
    JobOwnership, PreparedExecution, PreparedOrExisting,
};
pub(super) use lifecycle::{observe_execution, record_execution, stage_outputs};
pub(super) use outputs::validate_execution_outputs;
pub(crate) use process::{cancelled_executions, run_profile_process};
pub(crate) use profiles::enables_shell_escape;
#[cfg(test)]
use profiles::latex_engine;
pub(super) use profiles::safe_relative_path;
pub use profiles::{delete_execution_profile, list_execution_profiles, save_execution_profile};
pub(crate) use profiles::{get_execution_profile, tested_command, NOT_APPROVED};
pub use recent::{recent_executions, RecentExecution};
pub(crate) use results::validate_result;
pub use results::{
    compare_results, list_structured_results, record_structured_result, verify_evidence_results,
};
pub(crate) use toolchains::tex_program;
pub use toolchains::{
    automatic_python, detect_toolchains, DetectedToolchain, EnvironmentFile, ProjectEnvironment,
    PythonEnvironment, ToolchainReport,
};
pub(crate) use types::ExecutionOutput;
pub use types::{
    AuthorizePlannedExecutionRequest, CancelExecutionRequest, CompareResultsRequest,
    DeleteExecutionProfileRequest, ExecutionProfile, HostExecutionPreview, PlannedInput,
    RecordStructuredResultRequest, ResearchExecution, ResearchResultV1, ResultComparison,
    RunExecutionRequest, SaveExecutionProfileRequest, VerificationRecord,
    VerifyEvidenceResultsRequest,
};

#[cfg(test)]
mod adapter_tests;
#[cfg(all(test, unix))]
mod contract_tests;
#[cfg(test)]
mod platform_tests;
#[cfg(test)]
mod unstarted_tests;

fn execution_from_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<ResearchExecution> {
    let command: String = row.get(5)?;
    let input: String = row.get(7)?;
    let output: String = row.get(15)?;
    let validation: String = row.get(16)?;
    Ok(ResearchExecution {
        id: row.get(0)?,
        workspace_id: row.get(1)?,
        session_id: row.get(2)?,
        profile_id: row.get(3)?,
        adapter: row.get(4)?,
        command: serde_json::from_str(&command).unwrap_or_default(),
        cwd: row.get(6)?,
        input_manifest: serde_json::from_str(&input).unwrap_or(Value::Null),
        dependency_hash: row.get(8)?,
        outcome: row.get(9)?,
        started_at: row.get(10)?,
        ended_at: row.get(11)?,
        exit_status: row.get(12)?,
        stdout: row.get(13)?,
        stderr: row.get(14)?,
        output_manifest: serde_json::from_str(&output).unwrap_or(Value::Null),
        validation: serde_json::from_str(&validation).unwrap_or(Value::Null),
        snapshot_consistency: row.get(17)?,
        created_at: row.get(18)?,
    })
}

const EXECUTION_SELECT: &str = "SELECT id, workspace_id, session_id, profile_id, adapter, command_json, cwd, input_manifest_json, dependency_hash, outcome, started_at, ended_at, exit_status, stdout_text, stderr_text, output_manifest_json, validation_json, snapshot_consistency, created_at FROM research_executions";

/// Lists are polled and each run's output can reach 8 MiB, so they carry none.
/// `jobs::execution_output` reads it for the one run someone opens.
const EXECUTION_LIST_SELECT: &str = "SELECT id, workspace_id, session_id, profile_id, adapter, command_json, cwd, input_manifest_json, dependency_hash, outcome, started_at, ended_at, exit_status, NULL, NULL, output_manifest_json, validation_json, snapshot_consistency, created_at FROM research_executions";

pub(crate) fn get_execution(
    store: &Store,
    execution_id: &str,
) -> WorkbenchResult<ResearchExecution> {
    validate_id("execution id", execution_id)?;
    open_connection(store)?
        .query_row(
            &format!("{EXECUTION_SELECT} WHERE id = ?1"),
            [execution_id],
            execution_from_row,
        )
        .optional()
        .map_err(|error| WorkbenchError::storage("Failed to read research execution", error))?
        .ok_or_else(|| WorkbenchError::invalid("Research execution was not found"))
}

/// One run without its output, for callers that check only its scope,
/// outcome or manifests.
pub(crate) fn get_execution_summary(
    store: &Store,
    execution_id: &str,
) -> WorkbenchResult<ResearchExecution> {
    validate_id("execution id", execution_id)?;
    open_connection(store)?
        .query_row(
            &format!("{EXECUTION_LIST_SELECT} WHERE id = ?1"),
            [execution_id],
            execution_from_row,
        )
        .optional()
        .map_err(|error| WorkbenchError::storage("Failed to read research execution", error))?
        .ok_or_else(|| WorkbenchError::invalid("Research execution was not found"))
}

/// One of a project's runs without its output, for following a run while it
/// is active: the same row the list returns, without reading 200 of them.
/// `None` when the project has no such run.
pub fn project_execution_summary(
    store: &Store,
    workspace_id: &str,
    execution_id: &str,
) -> WorkbenchResult<Option<ResearchExecution>> {
    validate_id("workspace id", workspace_id)?;
    validate_id("execution id", execution_id)?;
    open_connection(store)?
        .query_row(
            &format!("{EXECUTION_LIST_SELECT} WHERE id = ?1 AND workspace_id = ?2"),
            [execution_id, workspace_id],
            execution_from_row,
        )
        .optional()
        .map_err(|error| WorkbenchError::storage("Failed to read research execution", error))
}

pub fn list_executions(
    store: &Store,
    workspace_id: &str,
) -> WorkbenchResult<Vec<ResearchExecution>> {
    list_executions_with_baseline(store, workspace_id, None)
}

pub(crate) fn list_executions_with_baseline(
    store: &Store,
    workspace_id: &str,
    baseline: Option<&str>,
) -> WorkbenchResult<Vec<ResearchExecution>> {
    validate_id("workspace id", workspace_id)?;
    list_executions_with_baseline_on(&*open_connection(store)?, workspace_id, baseline)
}

pub(crate) fn list_executions_with_baseline_on(
    connection: &rusqlite::Connection,
    workspace_id: &str,
    baseline: Option<&str>,
) -> WorkbenchResult<Vec<ResearchExecution>> {
    let mut statement = connection
        .prepare(&format!(
            "{EXECUTION_LIST_SELECT} WHERE workspace_id = ?1 ORDER BY (id IS ?2) DESC, created_at DESC,id LIMIT 200"
        ))
        .map_err(|error| WorkbenchError::storage("Failed to prepare execution list", error))?;
    let values = statement
        .query_map(
            rusqlite::params![workspace_id, baseline],
            execution_from_row,
        )
        .map_err(|error| WorkbenchError::storage("Failed to list executions", error))?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|error| WorkbenchError::storage("Failed to decode executions", error))?;
    Ok(values)
}
