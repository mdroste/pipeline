use crate::workbench::{
    runtime::{run_storage_maintenance, run_store},
    store::WorkbenchResult,
    sync::{self, ConfigureRequest, ResolveRequest, Status},
};
use serde_json::Value;

#[tauri::command]
pub async fn workbench_sync_status() -> WorkbenchResult<Status> {
    run_store(|store| sync::status(&store)).await
}
#[tauri::command]
pub async fn workbench_sync_configure(request: ConfigureRequest) -> WorkbenchResult<Status> {
    run_storage_maintenance(move |store| sync::configure(&store, request)).await
}
#[tauri::command]
pub async fn workbench_sync_now(
    layout: Value,
    resolution: Option<ResolveRequest>,
) -> WorkbenchResult<Status> {
    run_storage_maintenance(move |store| sync::cycle(&store, layout, resolution)).await
}
#[tauri::command]
pub async fn workbench_sync_read_version(version_id: String) -> WorkbenchResult<Value> {
    run_store(move |store| sync::read_version(&store, &version_id)).await
}
