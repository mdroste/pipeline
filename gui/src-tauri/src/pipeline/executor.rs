//! Workflow executor entry points.
//!
//! `schedule` owns dependency readiness and stage names for both preview and
//! runtime. `run` owns mutable execution state and decides what happens to each
//! step whose turn has come. `parallel` and `sequential` dispatch through
//! `model_call`, which makes one `step_call`, whose provider calls remain
//! supervised by `pipeline::call`. `merging` combines a wave's reports. Every
//! step reads the same `RunInputs`.
//! Artifact selection, prompts, findings and checkpoint products have separate
//! owners within this feature. None share writable Workspace runtime state.

mod analyzer_step;
mod artifact_context;
pub mod budget;
pub(crate) mod budget_dispatch;
mod checkpoints;
mod contracts;
mod evidence;
mod findings;
mod merging;
mod model_call;
mod outputs;
mod parallel;
mod parallel_prepare;
mod paths;
mod prompts;
mod ranking;
mod review_groups;
mod run;
mod schedule;
mod sequential;
mod step_call;
mod units;
mod validation;

pub(crate) use analyzer_step::fan_out_limit;
pub(crate) use artifact_context::SelectedOutputs;
pub use contracts::{ExecutionRequest, ExecutionSources};
pub(crate) use parallel::UNIT_STOP_GRACE;
pub(crate) use paths::step_slug;
pub use run::{execute_steps, ExecutionResult};
pub use schedule::{
    bookkeeping, dependents_of, execution_plan, input_processing_label, ExecutionPlanStage,
};
pub(crate) use units::ITEM_TEXT_KEY;

#[cfg(test)]
mod tests;
