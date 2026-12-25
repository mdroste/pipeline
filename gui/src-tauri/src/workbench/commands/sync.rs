//! One sync, or change to its settings, runs at a time. Reading the folder and
//! writing to it leave the database and every conversation free; only the pass
//! between them holds both.
use crate::workbench::store::{run_store, run_store_exclusive};
use crate::workbench::{
    runtime::{run_storage_maintenance, storage_turn_hold},
    store::{WorkbenchError, WorkbenchResult},
    sync::{self, ConfigureRequest, Incoming, Published, ResolveRequest, Status},
};
use serde_json::Value;
use std::time::Duration;
use tokio::sync::Mutex;

/// How long quitting waits for the last pass. A pass cut short loses nothing:
/// its transaction rolls back, and what it had saved is sent next time.
const CLOSING_WAIT: Duration = Duration::from_secs(5);
/// Held by whichever sync step or settings change is running.
static SYNCING: Mutex<()> = Mutex::const_new(());

#[tauri::command]
pub async fn workbench_sync_status() -> WorkbenchResult<Status> {
    run_store(|store| sync::status(&store)).await
}
#[tauri::command]
pub async fn workbench_sync_configure(request: ConfigureRequest) -> WorkbenchResult<Status> {
    let _syncing = SYNCING.lock().await;
    run_storage_maintenance(move |store| sync::configure(&store, request)).await
}
#[tauri::command]
pub async fn workbench_sync_stop() -> WorkbenchResult<Status> {
    let _syncing = SYNCING.lock().await;
    run_store(|store| sync::stop(&store)).await
}
#[tauri::command]
pub async fn workbench_sync_forget_computer(device_id: String) -> WorkbenchResult<Status> {
    let _syncing = SYNCING.lock().await;
    run_store(move |store| sync::forget_computer(&store, &device_id)).await
}
/// Gathers what the other computers sent. A first sync can take minutes, so the
/// database is free while the folder is read and between turns of copying.
async fn receive() -> WorkbenchResult<Incoming> {
    let found = run_store(|store| sync::receive(&store)).await?;
    let mut incoming = tokio::task::spawn_blocking(|| found.read())
        .await
        .map_err(|error| {
            WorkbenchError::worker(format!("Reading Dropbox stopped: {error}"), true)
        })??;
    while incoming.copying() {
        incoming = run_store(move |store| sync::copy_files(&store, incoming)).await?;
    }
    Ok(incoming)
}
/// Combines changes with the sync folder's. `workbench_sync_publish` then
/// writes what this computer has to send.
#[tauri::command]
pub async fn workbench_sync_now(
    layout: Value,
    resolution: Option<ResolveRequest>,
) -> WorkbenchResult<Status> {
    let _syncing = SYNCING.lock().await;
    let timing = crate::workbench::timing::Timing::start();
    // Files are copied to Dropbox even while a response runs, which only the
    // pass has to wait for.
    let _ = run_store(|store| sync::export_files(&store)).await;
    timing.mark("sync_pre_export");
    drop(storage_turn_hold()?);
    let incoming = receive().await?;
    timing.mark("sync_received");
    let result = run_storage_maintenance(move |store| {
        sync::pass(&store, incoming, Some(layout), resolution)
    })
    .await;
    timing.mark("sync_finished");
    result
}
/// Writes the next batch of changes to the sync folder. Call it until nothing
/// remains.
#[tauri::command]
pub async fn workbench_sync_publish() -> WorkbenchResult<Published> {
    let _syncing = SYNCING.lock().await;
    run_store(|store| sync::publish(&store, false)).await
}
/// Sends this computer's last changes before Pipeline quits. Call it once every
/// conversation has stopped: it takes the store but not the turn hold, which a
/// response cut off by quitting may never give back.
pub(crate) async fn sync_before_exit() {
    let work = async {
        let _syncing = SYNCING.lock().await;
        if !run_store(|store| sync::enabled(&store)).await? {
            return Ok(());
        }
        let _ = run_store(|store| sync::export_files(&store)).await;
        let incoming = receive().await?;
        run_store_exclusive(|store| sync::pass(&store, incoming, None, None)).await?;
        while run_store(|store| sync::publish(&store, true))
            .await?
            .remaining
            > 0
        {}
        Ok(())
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

#[cfg(test)]
mod tests;
