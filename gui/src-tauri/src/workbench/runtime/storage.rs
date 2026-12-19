//! Bounded store workers and exclusive storage maintenance.

use super::timing::Timing;
use super::turns::{hold_turns, TurnHold, TurnScope};
use crate::workbench::{
    research,
    store::{Store, WorkbenchError, WorkbenchResult},
};
use tokio::sync::{RwLock, Semaphore};

pub(crate) const DATABASE_WORKER_LIMIT: usize = 4;
static DATABASE_WORKERS: Semaphore = Semaphore::const_new(DATABASE_WORKER_LIMIT);
pub(crate) static DATABASE_GATE: RwLock<()> = RwLock::const_new(());

#[path = "storage_phases.rs"]
mod phases;
pub(crate) use phases::{run_gated_files_then_store, run_store_phased};

pub(crate) async fn run_store<T, F>(operation: F) -> WorkbenchResult<T>
where
    T: Send + 'static,
    F: FnOnce(Store) -> WorkbenchResult<T> + Send + 'static,
{
    let timing = Timing::start();
    let gate = DATABASE_GATE.read().await;
    timing.mark("store_gate");
    run_store_ungated(timing, move |store| {
        let _gate = gate;
        operation(store)
    })
    .await
}

pub(crate) async fn run_store_owned<T, F>(store: Store, operation: F) -> WorkbenchResult<T>
where
    T: Send + 'static,
    F: FnOnce(Store) -> WorkbenchResult<T> + Send + 'static,
{
    let timing = Timing::start();
    let gate = DATABASE_GATE.read().await;
    timing.mark("store_gate");
    let permit = DATABASE_WORKERS
        .acquire()
        .await
        .map_err(|_| WorkbenchError::worker("Database workers are unavailable", true))?;
    timing.mark("store_permit");
    tokio::task::spawn_blocking(move || {
        timing.mark("store_worker");
        let (_gate, _permit) = (gate, permit);
        let result = operation(store);
        timing.mark("store_done");
        result
    })
    .await
    .map_err(|e| WorkbenchError::worker(format!("Database worker ended: {e}"), true))?
}

async fn run_store_ungated<T, F>(timing: Timing, operation: F) -> WorkbenchResult<T>
where
    T: Send + 'static,
    F: FnOnce(Store) -> WorkbenchResult<T> + Send + 'static,
{
    let permit = DATABASE_WORKERS
        .acquire()
        .await
        .map_err(|_| WorkbenchError::worker("Workbench database workers are unavailable", true))?;
    timing.mark("store_permit");
    tokio::task::spawn_blocking(move || {
        timing.mark("store_worker");
        // A cancelled await must not release admission while its worker runs.
        let _permit = permit;
        let result = operation(Store::open_default()?);
        timing.mark("store_done");
        result
    })
    .await
    .map_err(|error| {
        WorkbenchError::worker(format!("Workbench database worker stopped: {error}"), true)
    })?
}

pub(crate) async fn run_store_exclusive<T, F>(operation: F) -> WorkbenchResult<T>
where
    T: Send + 'static,
    F: FnOnce(Store) -> WorkbenchResult<T> + Send + 'static,
{
    let timing = Timing::start();
    let gate = DATABASE_GATE.write().await;
    timing.mark("exclusive_gate");
    run_store_ungated(timing, move |store| {
        let _gate = gate;
        operation(store)
    })
    .await
}

/// Storage maintenance touches every project, so it waits for no response: it
/// is refused while any conversation has one running, and no turn starts in
/// any conversation until it is done.
pub(crate) fn storage_turn_hold() -> WorkbenchResult<TurnHold> {
    hold_turns(TurnScope::App).ok_or_else(|| {
        WorkbenchError::conflict(
            "Stop or finish the running responses before changing private storage",
        )
    })
}

pub(crate) async fn run_storage_maintenance<T, F>(operation: F) -> WorkbenchResult<T>
where
    T: Send + 'static,
    F: FnOnce(Store) -> WorkbenchResult<T> + Send + 'static,
{
    // The hold also covers setup before a turn has a persisted identity.
    // The exclusive database gate prevents local jobs/captures starting mid-move.
    // The worker owns the hold, so a dropped await cannot free it mid-move.
    let timing = Timing::start();
    let turns = storage_turn_hold()?;
    timing.mark("turn_hold");
    run_store_exclusive(move |store| {
        let _turns = turns;
        timing.mark("maintenance_start");
        if research::jobs::has_active() {
            return Err(WorkbenchError::conflict(
                "Stop or finish local jobs before changing private storage",
            ));
        }
        let result = operation(store);
        timing.mark("maintenance_finish");
        result
    })
    .await
}
