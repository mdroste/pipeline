use crate::workbench::{
    runtime::{run_storage_maintenance, run_store, run_store_exclusive},
    store::WorkbenchResult,
    sync::{self, ConfigureRequest, ResolveRequest, Status},
};
use serde_json::Value;
use std::time::Duration;

/// How long quitting waits for the last pass. A pass cut short loses nothing:
/// its transaction rolls back, and what it had saved is sent next time.
const CLOSING_WAIT: Duration = Duration::from_secs(5);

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
/// Sends this computer's last changes before Pipeline quits. Call it once every
/// conversation has stopped: it takes the store but not the turn hold, which a
/// response cut off by quitting may never give back.
pub(crate) async fn sync_before_exit() {
    let work = async {
        if !run_store(|store| sync::enabled(&store)).await? {
            return Ok(());
        }
        let _ = run_store(|store| sync::export_files(&store)).await;
        run_store_exclusive(|store| sync::last_pass(&store))
            .await
            .map(|_| ())
    };
    let result: WorkbenchResult<()> = match tokio::time::timeout(CLOSING_WAIT, work).await {
        Ok(result) => result,
        Err(_) => return eprintln!("Dropbox sync was still running when Pipeline quit."),
    };
    if let Err(error) = result {
        eprintln!("Dropbox sync before quitting failed: {}", error.message);
    }
}
#[tauri::command]
pub async fn workbench_sync_read_version(version_id: String) -> WorkbenchResult<Value> {
    run_store(move |store| sync::read_version(&store, &version_id)).await
}
