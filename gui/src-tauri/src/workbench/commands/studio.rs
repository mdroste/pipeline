//! Commands of the research studio: its records, its editor and its exports.

use super::{hold_turns_or, run_store, TurnScope, WorkbenchError, WorkbenchResult};
use serde_json::Value;
use tauri_plugin_shell::ShellExt;

mod studio_export;

#[tauri::command]
pub async fn workbench_studio_mutate(
    app: tauri::AppHandle,
    request: crate::workbench::project::StudioMutation,
) -> WorkbenchResult<Value> {
    let saved = match &request.action {
        crate::workbench::project::StudioAction::SaveText {
            checkpoint_id: None,
            path,
            ..
        } => Some((request.workspace_id.clone(), path.clone())),
        _ => None,
    };
    let _turn_guard = if matches!(
        request.action,
        crate::workbench::project::StudioAction::SaveText { .. }
            | crate::workbench::project::StudioAction::CreateFolder { .. }
            | crate::workbench::project::StudioAction::MoveEntry { .. }
            | crate::workbench::project::StudioAction::TrashEntry { .. }
            | crate::workbench::project::StudioAction::ImportFile { .. }
            | crate::workbench::project::StudioAction::CreateFile { .. }
    ) {
        Some(hold_turns_or(
            TurnScope::Project(request.workspace_id.clone()),
            "Stop the responses running in this project before changing files",
        )?)
    } else {
        None
    };
    let result =
        run_store(move |store| crate::workbench::project::studio_mutate(&store, request)).await?;
    if let Some((ws, path)) = saved {
        super::project_integrations::schedule_project_check(app, ws, path);
    }
    Ok(result)
}

#[tauri::command]
pub async fn workbench_studio_records(
    workspace_id: String,
    kind: String,
) -> WorkbenchResult<Vec<crate::workbench::project::ProjectRecord>> {
    run_store(move |store| crate::workbench::project::studio_records(&store, &workspace_id, &kind))
        .await
}

#[tauri::command]
pub async fn workbench_studio_history(
    workspace_id: String,
    object_id: String,
) -> WorkbenchResult<Vec<Value>> {
    run_store(move |store| {
        crate::workbench::project::studio_history(&store, &workspace_id, &object_id)
    })
    .await
}

#[tauri::command]
pub async fn workbench_editor_file(
    workspace_id: String,
    checkpoint_id: Option<String>,
    path: String,
) -> WorkbenchResult<crate::workbench::project::EditorFile> {
    run_store(move |store| {
        crate::workbench::project::editor_file(
            &store,
            &workspace_id,
            checkpoint_id.as_deref(),
            &path,
        )
    })
    .await
}

#[tauri::command]
pub async fn workbench_editor_external(
    app: tauri::AppHandle,
    workspace_id: String,
    checkpoint_id: Option<String>,
    path: String,
) -> WorkbenchResult<()> {
    let path = run_store(move |store| {
        crate::workbench::project::editor_external_path(
            &store,
            &workspace_id,
            checkpoint_id.as_deref(),
            &path,
        )
    })
    .await?;
    #[allow(deprecated)]
    app.shell()
        .open(
            crate::external_path::system_path(std::path::Path::new(&path))
                .to_string_lossy()
                .into_owned(),
            None,
        )
        .map_err(|e| WorkbenchError::storage("Failed to open external editor", e))
}

#[tauri::command]
pub async fn workbench_build_sync(
    request: crate::workbench::project::SyncRequest,
) -> WorkbenchResult<Value> {
    run_store(move |store| crate::workbench::project::synchronize(&store, request)).await
}

#[tauri::command]
pub async fn workbench_workflow_finding_preview(run_id: String) -> WorkbenchResult<Value> {
    let report = crate::commands::get_run_report(run_id.clone())
        .await
        .map_err(WorkbenchError::invalid)?;
    let findings = crate::findings::canonical_findings(&report).ok_or_else(|| {
        WorkbenchError::invalid("The selected Workflow run has no canonical findings")
    })?;
    crate::workbench::project::preview_findings(&crate::workbench::project::FindingPackage {
        version: 1,
        run_id,
        source_step_id: findings.source_step_id,
        findings: findings.findings,
    })
}

#[tauri::command]
pub async fn workbench_finding_package_preview(
    package: crate::workbench::project::FindingPackage,
) -> WorkbenchResult<Value> {
    crate::workbench::project::preview_findings(&package)
}

#[tauri::command]
pub async fn workbench_report_preview(
    workspace_id: String,
    revision_id: String,
) -> WorkbenchResult<crate::workbench::project::ReportPreview> {
    run_store(move |store| {
        crate::workbench::project::preview_report(&store, &workspace_id, &revision_id)
    })
    .await
}

#[tauri::command]
pub async fn workbench_response_export(
    workspace_id: String,
    selected: Vec<String>,
    format: String,
) -> WorkbenchResult<Value> {
    run_store(move |store| {
        crate::workbench::project::export_responses(&store, &workspace_id, &selected, &format)
    })
    .await
}

#[tauri::command]
pub async fn workbench_focus_review(
    request: crate::workbench::project::FocusReviewRequest,
) -> WorkbenchResult<crate::workbench::release::ReviewHandoff> {
    run_store(move |store| crate::workbench::project::focus_review(&store, request)).await
}

/// Saves a studio text export where the researcher chooses in a save dialog
/// opened here; the webview supplies only a suggested file name. Returns the
/// saved path, or `None` when the dialog is cancelled. See `studio_export`.
#[tauri::command]
pub async fn workbench_studio_export_file(
    app: tauri::AppHandle,
    suggested_name: String,
    content: String,
) -> WorkbenchResult<Option<String>> {
    let (label, extension) = studio_export::kind(&suggested_name)?;
    if content.len() > studio_export::MAX_EXPORT_BYTES {
        return Err(WorkbenchError::invalid(
            "This export is larger than 8 MiB and cannot be saved.",
        ));
    }
    let Some(destination) =
        crate::commands::choose_save_path(&app, &suggested_name, label, extension)
            .await
            .map_err(WorkbenchError::invalid)?
    else {
        return Ok(None);
    };
    run_store(move |store| {
        let protected = studio_export::protected_roots(store.root_path());
        studio_export::write(&destination, extension, &protected, content.as_bytes())?;
        Ok(Some(destination.to_string_lossy().into_owned()))
    })
    .await
}

#[tauri::command]
pub async fn workbench_earlier_records(
    workspace_id: String,
) -> WorkbenchResult<crate::workbench::project::earlier_records::EarlierRecords> {
    run_store(move |store| {
        crate::workbench::project::earlier_records::earlier_records(&store, &workspace_id)
    })
    .await
}

#[tauri::command]
pub async fn workbench_export_earlier_records(
    workspace_id: String,
    destination: String,
) -> WorkbenchResult<crate::workbench::project::earlier_records::EarlierRecordsExport> {
    run_store(move |store| {
        crate::workbench::project::earlier_records::export(
            &store,
            &workspace_id,
            std::path::Path::new(&destination),
        )
    })
    .await
}
