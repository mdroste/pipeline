//! Product adapters retain distinct runtimes behind one durable action envelope.
use crate::orchestration::store::{err, Result};

mod check;
pub(crate) mod contract;
pub(crate) mod delivery;
mod execute;
pub(crate) mod idea_team;
mod prepare;
mod preview;
mod review;
mod search;
mod snapshots;
mod workspace_turn;

pub use execute::execute;
use execute::{bounded_output, MAX_ACTION_OUTPUT};
pub use prepare::{
    available, check_misses_edits, prepare, prepare_with, refuse_repeated_edits, repin_checks,
    saves_changed_file, task_binding, working_folder, CHECK_MISSES_EDITS,
};
pub use preview::output_preview;
pub(super) use preview::{failure_message, oversized_reply, terminal_failure};
pub(crate) use review::journaled_review;
#[cfg(test)]
pub(crate) use review::release_adopted;
pub(super) use review::MAX_REVISION_TEXT;
pub use review::{reconcile_abandoned_reviews, reconcile_adopted_reviews, recover_review};
pub(super) use snapshots::export_file;
pub use snapshots::{
    artifact_path, capture, review_input, save_version, snapshot, SnapshotFailure,
};

#[cfg(test)]
pub(super) use workspace_turn::await_turn;
pub(super) use workspace_turn::settle_turn;

use super::durable::atomic_json;
