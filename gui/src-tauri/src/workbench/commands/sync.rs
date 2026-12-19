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
    // Files are copied first, alongside other work: the pass holds the
    // database and every turn, and copies nothing new. A failure here is left
    // to the pass, which checks the same folder and reports, record by record,
    // what couldn't be copied; files not copied yet wait for the next pass.
    let timing = crate::workbench::runtime::timing::Timing::start();
    let _ = run_store(|store| sync::export_files(&store)).await;
    timing.mark("sync_pre_export");
    let result =
        run_storage_maintenance(move |store| sync::cycle(&store, layout, resolution)).await;
    timing.mark("sync_finished");
    result
}
#[tauri::command]
pub async fn workbench_sync_read_version(version_id: String) -> WorkbenchResult<Value> {
    run_store(move |store| sync::read_version(&store, &version_id)).await
}
