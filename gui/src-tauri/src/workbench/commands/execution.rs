//! Commands that run a project's programs and follow their jobs.

use super::{
    hold_turns_or, run_store, run_store_exclusive, TurnScope, WorkbenchError, WorkbenchResult,
};
use serde_json::Value;

use crate::workbench::research::console as script_console;

#[tauri::command]
pub async fn workbench_preview_host_execution(
    profile_id: String,
    written_first: Option<Vec<String>>,
) -> WorkbenchResult<crate::workbench::research::HostExecutionPreview> {
    run_store(move |store| {
        crate::workbench::research::preview_planned_execution(
            &store,
            &profile_id,
            &written_first.unwrap_or_default(),
        )
    })
    .await
}

#[tauri::command]
pub async fn workbench_authorize_host_execution(
    profile_id: String,
    fingerprint: String,
) -> WorkbenchResult<crate::workbench::research::HostExecutionPreview> {
    run_store(move |store| {
        crate::workbench::research::authorize_host_execution(&store, &profile_id, &fingerprint)
    })
    .await
}

#[tauri::command]
pub async fn workbench_authorize_planned_execution(
    request: crate::workbench::research::AuthorizePlannedExecutionRequest,
) -> WorkbenchResult<crate::workbench::research::HostExecutionPreview> {
    run_store(move |store| crate::workbench::research::authorize_planned_execution(&store, request))
        .await
}

// Finding tools can wait on the login-shell probe, so this stays off the main thread.
#[tauri::command]
pub async fn workbench_project_capabilities() -> Result<Value, String> {
    tokio::task::spawn_blocking(crate::workbench::project::capabilities)
        .await
        .map_err(|error| format!("Tool check failed: {error}"))
}

#[tauri::command]
pub async fn workbench_list_jobs(
    workspace_id: String,
) -> WorkbenchResult<Vec<crate::workbench::research::jobs::JobStatus>> {
    run_store(move |store| crate::workbench::research::jobs::list_jobs(&store, &workspace_id)).await
}

#[tauri::command]
pub async fn workbench_script_command(
    request: script_console::Command,
) -> WorkbenchResult<script_console::Response> {
    let pending = run_store_exclusive(move |store| {
        let _hold = hold_turns_or(
            TurnScope::Project(request.workspace_id.clone()),
            "Wait for the project's responses to finish before running code.",
        )?;
        script_console::submit(&store, request)
    })
    .await?;
    tokio::task::spawn_blocking(move || script_console::finish(pending))
        .await
        .map_err(|e| WorkbenchError::worker(e.to_string(), true))?
}

#[tauri::command]
pub async fn workbench_script_status(
    workspace_id: String,
) -> WorkbenchResult<Option<script_console::Status>> {
    tokio::task::spawn_blocking(move || script_console::progress(&workspace_id))
        .await
        .map_err(|e| WorkbenchError::worker(e.to_string(), true))
}

/// Looks only in standard install folders and on PATH, and starts nothing.
#[tauri::command]
pub async fn workbench_automatic_python() -> WorkbenchResult<Option<String>> {
    tokio::task::spawn_blocking(crate::workbench::research::automatic_python)
        .await
        .map_err(|e| WorkbenchError::worker(e.to_string(), true))
}

#[tauri::command]
pub async fn workbench_script_stop(
    workspace_id: String,
    session_id: String,
) -> WorkbenchResult<()> {
    tokio::task::spawn_blocking(move || script_console::stop(&workspace_id, &session_id))
        .await
        .map_err(|e| WorkbenchError::worker(e.to_string(), true))?
}

#[tauri::command]
pub async fn workbench_execution_preview(
    workspace_id: String,
    execution_id: String,
    artifact_id: String,
) -> WorkbenchResult<String> {
    run_store(move |store| {
        crate::workbench::project::execution_preview(
            &store,
            &workspace_id,
            &execution_id,
            &artifact_id,
        )
    })
    .await
}

#[tauri::command]
pub async fn workbench_export_figure(
    app: tauri::AppHandle,
    name: String,
    data: String,
) -> Result<Option<String>, String> {
    use base64::Engine as _;
    let extension = name.rsplit('.').next().unwrap_or("").to_ascii_lowercase();
    if !matches!(
        extension.as_str(),
        "png" | "jpeg" | "jpg" | "webp" | "pdf" | "gif"
    ) || data.len() > 45 * 1024 * 1024
    {
        return Err("Choose a supported figure up to 32 MiB.".into());
    }
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(data)
        .map_err(|e| e.to_string())?;
    crate::commands::save_via_dialog(&app, &name, "Figure", &extension, bytes).await
}

#[tauri::command]
pub async fn workbench_execution_output(
    workspace_id: String,
    execution_id: String,
) -> WorkbenchResult<crate::workbench::research::jobs::ExecutionOutput> {
    run_store(move |store| {
        crate::workbench::research::jobs::execution_output(&store, &workspace_id, &execution_id)
    })
    .await
}

#[tauri::command]
pub async fn workbench_job_log(
    workspace_id: String,
    execution_id: String,
    stream: String,
    offset: usize,
) -> WorkbenchResult<crate::workbench::research::jobs::JobLogPage> {
    run_store(move |store| {
        crate::workbench::research::jobs::log_page(
            &store,
            &workspace_id,
            &execution_id,
            &stream,
            offset,
        )
    })
    .await
}

#[tauri::command]
pub async fn workbench_reconcile_job(
    workspace_id: String,
    execution_id: String,
) -> WorkbenchResult<crate::workbench::research::ResearchExecution> {
    run_store(move |store| {
        crate::workbench::research::jobs::reconcile_job(&store, &workspace_id, &execution_id)
    })
    .await
}

#[tauri::command]
pub async fn workbench_dismiss_job(
    workspace_id: String,
    execution_id: String,
) -> WorkbenchResult<crate::workbench::research::ResearchExecution> {
    run_store(move |store| {
        crate::workbench::research::jobs::dismiss_job(&store, &workspace_id, &execution_id)
    })
    .await
}
