//! What the automations made and used: step results, delivered files and usage.
use crate::orchestration::store::{err, Result, Store};
use crate::orchestration::{adapters, manager, running_count, store};
use serde_json::{json, Value};

#[tauri::command]
pub async fn automation_usage(app: tauri::AppHandle, id: String) -> Result<Value> {
    manager(app)
        .await?
        .db(move |s| super::super::allowance::summary(&s, &id))
        .await
}

#[tauri::command]
pub async fn automation_review_estimate(
    app: tauri::AppHandle,
    profile_id: String,
    task_id: Option<String>,
) -> Result<crate::pipeline::executor::estimate::UsageEstimate> {
    let pinned = if let Some(id) = task_id {
        manager(app)
            .await?
            .db(move |s| {
                s.get(&id)?
                    .scope
                    .profiles
                    .remove(&profile_id)
                    .ok_or_else(|| "Review profile is not in this automation".into())
            })
            .await?
    } else {
        tokio::task::spawn_blocking(move || crate::commands::orchestration::pin(&profile_id))
            .await
            .map_err(err)??
    };
    let doc = crate::pipeline_config::parse_workflow_document_strict(&pinned.workflow_json)?;
    Ok(crate::pipeline::executor::estimate::preview_estimate(
        &doc.config,
        &pinned.settings,
        None,
        None,
    )
    .await)
}

#[tauri::command]
pub async fn automation_list(
    app: tauri::AppHandle,
    view: String,
    offset: Option<u32>,
    filters: Option<store::AutomationFilters>,
) -> Result<Vec<store::AutomationSummary>> {
    manager(app)
        .await?
        .db(move |s| {
            s.filtered_automations(&view, offset.unwrap_or(0), &filters.unwrap_or_default())
        })
        .await
}

/// The output one step left in a schedule's newest finished run, for the
/// Dashboard sections that set up their own Automations.
#[tauri::command]
pub async fn automation_result(
    app: tauri::AppHandle,
    schedule_id: String,
    step_id: String,
) -> Result<Option<Value>> {
    if schedule_id.is_empty() || schedule_id.len() > 128 || step_id.len() > 64 {
        return Err("Unknown automation".into());
    }
    manager(app)
        .await?
        .db(move |s| s.latest_output(&schedule_id, &step_id))
        .await
}

#[tauri::command]
pub async fn task_step_output(
    app: tauri::AppHandle,
    id: String,
    address: String,
    operation: Option<String>,
) -> Result<Value> {
    manager(app)
        .await?
        .db(move |s| s.step_output(&id, &address, operation.as_deref()))
        .await
}

#[tauri::command]
pub async fn task_storage_issues(app: tauri::AppHandle) -> Result<Vec<Value>> {
    manager(app).await?.db(|s| s.storage_issues()).await
}

/// Workspace files remain accessible when the producing Automation store is
/// missing. Backfill only needs a source for receipts predating file adoption.
#[tauri::command]
pub async fn task_delivered_files(
    app: tauri::AppHandle,
    session_id: String,
    offset: u32,
) -> Result<Value> {
    use crate::workbench::store::run_store;
    use crate::workbench::tasks::delivery;
    let warning = if offset == 0 {
        let session = session_id.clone();
        let pending =
            run_store(move |w| delivery::pending(&w, Some(&session), "").map(|v| !v.is_empty()))
                .await
                .map_err(|e| e.message)?;
        if pending {
            let repaired = async {
                if Store::default_root()?
                    .join("tasks.sqlite3")
                    .try_exists()
                    .map_err(err)?
                {
                    let m = manager(app).await?;
                    let _gate = m.gate.lock().await;
                    adapters::delivery::backfill(Some(&m.store), Some(session_id.clone())).await
                } else {
                    adapters::delivery::backfill(None, Some(session_id.clone())).await
                }
            }
            .await;
            repaired.map_or_else(Some, |result| result.warning)
        } else {
            None
        }
    } else {
        None
    };
    let files = run_store(move |w| delivery::list(&w, &session_id, offset))
        .await
        .map_err(|e| e.message)?;
    Ok(json!({"files":files,"warning":warning}))
}

#[tauri::command]
pub async fn task_save_delivered_file(
    app: tauri::AppHandle,
    session_id: String,
    exchange_id: String,
    ordinal: u32,
) -> Result<Option<String>> {
    let file = crate::workbench::store::run_store(move |w| {
        crate::workbench::tasks::delivery::read(&w, &session_id, &exchange_id, ordinal)
    })
    .await
    .map_err(|e| e.message)?;
    let ext = std::path::Path::new(&file.name)
        .extension()
        .and_then(|v| v.to_str())
        .unwrap_or("bin");
    crate::commands::save_via_dialog(&app, &file.name, "Delivered file", ext, file.bytes).await
}

#[tauri::command]
pub async fn task_export_artifact(
    app: tauri::AppHandle,
    id: String,
    address: String,
    operation: Option<String>,
) -> Result<Option<String>> {
    let m = manager(app.clone()).await?;
    let (filename, bytes) = m
        .db(move |s| {
            let output = s.step_output(&id, &address, operation.as_deref())?;
            let mut value = &output;
            if let Some(result) = value.get("result") {
                value = result;
            }
            if let Some(artifact) = value.get("reviewedArtifact") {
                value = artifact;
            }
            let file = adapters::export_file(&s, value)?;
            Ok((file.name, file.bytes))
        })
        .await?;
    let extension = std::path::Path::new(&filename)
        .extension()
        .and_then(|v| v.to_str())
        .unwrap_or("md")
        .to_string();
    crate::commands::save_via_dialog(&app, &filename, "Task artifact", &extension, bytes).await
}

#[tauri::command]
pub fn update_running_automations() -> usize {
    running_count()
}
