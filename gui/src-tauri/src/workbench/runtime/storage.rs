//! Storage maintenance: it holds every conversation, then has the store alone.

use super::turns::{hold_turns, TurnHold, TurnScope};
use crate::workbench::{
    research,
    store::{run_store_exclusive, Store, WorkbenchError, WorkbenchResult},
    timing::Timing,
};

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

#[cfg(test)]
mod tests;
