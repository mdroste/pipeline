//! Saved chains and proposals, the conversations a chain can use, and working in the
//! background.
use super::runs::{task_prepare, PrepareTask};
use crate::orchestration::definition::Chain;
use crate::orchestration::store::{err, Result, TaskRun};
use crate::orchestration::{definition, manager};
use serde_json::{json, Value};
use std::sync::atomic::Ordering;

#[tauri::command]
pub async fn task_saved_chains(app: tauri::AppHandle) -> Result<Vec<Value>> {
    manager(app).await?.db(|s| s.chains()).await
}

#[tauri::command]
pub async fn task_save_chain(app: tauri::AppHandle, chain: Chain) -> Result<String> {
    manager(app).await?.db(move |s| s.save_chain(&chain)).await
}

#[tauri::command]
pub fn task_validate_chain(json: String) -> Result<Chain> {
    if json.len() > 256 * 1024 {
        return Err("Chain exceeds 256 KiB".into());
    }
    let chain: Chain = serde_json::from_str(&json).map_err(err)?;
    definition::validate(&chain)?;
    Ok(chain)
}

#[tauri::command]
pub async fn task_background(app: tauri::AppHandle, enabled: Option<bool>) -> Result<bool> {
    let m = manager(app).await?;
    if let Some(value) = enabled {
        if value {
            super::super::background::install(m.app.as_ref().ok_or("The desktop is unavailable")?)?;
        }
        m.db(move |s| s.set_preference("background", &json!(value)))
            .await?;
        m.background.store(value, Ordering::Release);
        if let (false, Some(app)) = (value, &m.app) {
            super::super::background::remove(app);
        }
    }
    Ok(m.background.load(Ordering::Acquire))
}

#[tauri::command]
pub async fn task_sessions() -> Result<Vec<Value>> {
    crate::workbench::store::run_store(|s| crate::workbench::tasks::session_choices(&s))
        .await
        .map_err(|e| e.message)
}

#[tauri::command]
pub async fn task_proposals(session_id: String) -> Result<Vec<Value>> {
    crate::workbench::store::run_store(move |s| crate::workbench::tasks::proposals(&s, &session_id))
        .await
        .map_err(|e| e.message)
}

#[tauri::command]
pub async fn task_prepare_proposal(
    app: tauri::AppHandle,
    session_id: String,
    proposal_id: String,
) -> Result<TaskRun> {
    let session = session_id.clone();
    let id = proposal_id.clone();
    let proposal = crate::workbench::store::run_store(move |s| {
        crate::workbench::tasks::proposal(&s, &session, &id)
    })
    .await
    .map_err(|e| e.message)?;
    let result = task_prepare(
        app,
        PrepareTask {
            chain: serde_json::from_value(proposal["chain"].clone()).map_err(err)?,
            session_id: Some(session_id.clone()),
            inputs: proposal["inputs"].clone(),
            trigger: serde_json::from_value(proposal["trigger"].clone()).map_err(err)?,
            operation_id: proposal_id.clone(),
            after_failure: Default::default(),
        },
    )
    .await?;
    let task = result.id.clone();
    crate::workbench::store::run_store(move |s| {
        crate::workbench::tasks::resolve_proposal(&s, &session_id, &proposal_id, &task)
    })
    .await
    .map_err(|e| e.message)?;
    Ok(result)
}

#[tauri::command]
pub async fn task_export_chain(app: tauri::AppHandle, chain: Chain) -> Result<Option<String>> {
    definition::validate(&chain)?;
    crate::commands::save_via_dialog(
        &app,
        &format!("{}.chain.json", chain.name),
        "Pipeline chain",
        "json",
        serde_json::to_vec_pretty(&chain).map_err(err)?,
    )
    .await
}
