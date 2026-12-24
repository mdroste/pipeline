//! Product adapters retain distinct runtimes behind one durable action envelope.
use crate::orchestration::store::{err, Result};
use serde_json::Value;
use std::path::Path;

pub(crate) mod contract;
pub(crate) mod delivery;
mod execute;
pub(crate) mod idea_team;
mod prepare;
mod preview;
mod review;
mod search;
mod snapshots;

#[cfg(test)]
pub(super) use execute::await_turn;
pub use execute::execute;
pub(super) use execute::settle_turn;
use execute::{bounded_output, MAX_ACTION_OUTPUT};
pub(super) use prepare::flatten;
pub use prepare::{
    available, check_misses_edits, prepare, prepare_with, refuse_repeated_edits, repin_checks,
    saves_changed_file, task_binding, working_folder, CHECK_MISSES_EDITS,
};
pub use preview::output_preview;
pub(super) use preview::{failure_message, oversized_reply, terminal_failure};
#[cfg(test)]
pub(crate) use review::release_adopted;
pub(crate) use review::{journaled_review, normalize_review};
pub use review::{reconcile_abandoned_reviews, reconcile_adopted_reviews, recover_review};
pub(super) use snapshots::export_file;
pub use snapshots::{
    artifact_path, capture, review_input, save_version, snapshot, SnapshotFailure,
};

pub fn atomic_json(path: &Path, value: &Value) -> Result<()> {
    super::durable::publish(path, &serde_json::to_vec(value).map_err(err)?)
}
