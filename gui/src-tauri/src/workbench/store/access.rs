//! The one way into the default store: a few bounded workers, behind a gate
//! that a move, a restore or an import takes for itself.

use super::{Store, WorkbenchError, WorkbenchResult};
use crate::workbench::timing::Timing;
use std::any::Any;
use std::future::Future;
use tokio::sync::{RwLock, Semaphore};

pub(crate) const DATABASE_WORKER_LIMIT: usize = 4;
static DATABASE_WORKERS: Semaphore = Semaphore::const_new(DATABASE_WORKER_LIMIT);
pub(crate) static DATABASE_GATE: RwLock<()> = RwLock::const_new(());

mod phases;
pub(crate) use phases::{run_gated_files_then_store, run_store_phased};

/// Runs `operation` on a worker while no move, restore or import holds the store.
pub(crate) fn run_store<T, F>(operation: F) -> impl Future<Output = WorkbenchResult<T>> + Send
where
    T: Send + 'static,
    F: FnOnce(Store) -> WorkbenchResult<T> + Send + 'static,
{
    typed(Gate::Shared, job(operation))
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

type Answer = Box<dyn Any + Send>;
type Job = Box<dyn FnOnce(Store) -> WorkbenchResult<Answer> + Send>;

enum Gate {
    Shared,
    Exclusive,
}

/// Boxes a caller's closure, so everything behind the door is compiled once and not
/// again for each of its few hundred callers.
fn job<T, F>(operation: F) -> Job
where
    T: Send + 'static,
    F: FnOnce(Store) -> WorkbenchResult<T> + Send + 'static,
{
    Box::new(move |store| operation(store).map(|value| Box::new(value) as Answer))
}

/// Generic over the answer only: one copy per answer type, not per caller.
async fn typed<T: Send + 'static>(gate: Gate, job: Job) -> WorkbenchResult<T> {
    let answer = run_job(gate, job).await?;
    Ok(*answer
        .downcast::<T>()
        .expect("a store job answers with its own type"))
}

async fn run_job(gate: Gate, job: Job) -> WorkbenchResult<Answer> {
    let timing = Timing::start();
    let (shared, exclusive) = match gate {
        Gate::Shared => {
            let guard = DATABASE_GATE.read().await;
            timing.mark("store_gate");
            (Some(guard), None)
        }
        Gate::Exclusive => {
            let guard = DATABASE_GATE.write().await;
            timing.mark("exclusive_gate");
            (None, Some(guard))
        }
    };
    let permit = DATABASE_WORKERS
        .acquire()
        .await
        .map_err(|_| WorkbenchError::worker("Workbench database workers are unavailable", true))?;
    timing.mark("store_permit");
    tokio::task::spawn_blocking(move || {
        timing.mark("store_worker");
        // A cancelled await must not release admission while its worker runs.
        let _permit = permit;
        let store = Store::open_default()?;
        let result = {
            let _gate = (shared, exclusive);
            job(store)
        };
        timing.mark("store_done");
        result
    })
    .await
    .map_err(|error| {
        WorkbenchError::worker(format!("Workbench database worker stopped: {error}"), true)
    })?
}

/// Runs `operation` alone, for work that replaces or imports the whole store.
pub(crate) fn run_store_exclusive<T, F>(
    operation: F,
) -> impl Future<Output = WorkbenchResult<T>> + Send
where
    T: Send + 'static,
    F: FnOnce(Store) -> WorkbenchResult<T> + Send + 'static,
{
    typed(Gate::Exclusive, job(operation))
}

#[cfg(test)]
mod tests;
