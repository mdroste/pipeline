//! What leaves or outlasts a conversation, not releases of the app: backups,
//! project packages, retention, recipes, evaluation budgets, and Review handoffs.
//!
//! This module is intentionally downstream of the core conversation runtime.  It never
//! reads Review storage or configuration and imported archives never execute tools.
//! Recipe definitions, runs, evaluations, and handoffs have separate owners below.

use super::store::{WorkbenchError, WorkbenchResult};
#[cfg(test)]
pub use archive::export_archive;
use rusqlite::types::Type;
use serde::de::DeserializeOwned;

fn now() -> String {
    crate::workbench::ids::now_millis()
}

fn new_id(prefix: &str) -> WorkbenchResult<String> {
    crate::workbench::ids::random(prefix)
        .map_err(|error| WorkbenchError::storage("Failed to generate release object id", error))
}

fn validate_id(label: &str, value: &str) -> WorkbenchResult<()> {
    if !crate::workbench::ids::is_object_id(value) {
        return Err(WorkbenchError::invalid(format!("{label} is invalid")));
    }
    Ok(())
}

fn decode_recipe_json<T: DeserializeOwned>(column: usize, value: &str) -> rusqlite::Result<T> {
    serde_json::from_str(value).map_err(|error| {
        rusqlite::Error::FromSqlConversionFailure(column, Type::Text, Box::new(error))
    })
}

mod evaluations;
mod recipe_runs;
mod recipes;
mod review_handoff;

pub use evaluations::{performance_budgets, PerformanceBudget};
use recipe_runs::recipe_run_from_row;
pub use recipe_runs::{
    check_recipe_inputs, complete_recipe, list_recipe_runs, start_recipe, CompleteRecipeRequest,
    InputCheck, RecipeRun, StartRecipeRequest,
};
pub(crate) use recipes::find_recipe;
pub use recipes::{
    clone_recipe, list_recipes, update_recipe, CloneRecipeRequest, ResearchRecipe,
    UpdateRecipeRequest,
};
pub(crate) use review_handoff::{paper_handoffs, validate_handoff_inputs};
pub use review_handoff::{
    prepare_review_handoff, project_review_links, review_project, PrepareReviewHandoffRequest,
    ProjectReviewLink, ReviewHandoff,
};

mod archive;
mod exchange;
mod retention;
mod workflow_draft;
pub(in crate::workbench) use archive::stage_archive;
pub(crate) use archive::transcript_role;
pub use archive::{
    import_archive, inspect_archive, missing_backup_files, refresh_retained_blobs,
    ArchiveInspection, ArchiveReport, ExportArchiveRequest, ImportArchiveRequest,
    MissingBackupFile,
};
pub(in crate::workbench) use archive::{place_name, FoldedPaths};
pub use exchange::{
    export_exchange, import_reviewed, inspect_exchange, instance_id, list_conflicts,
    preview_exchange, preview_import, resolve_conflict, ExchangeConflict, ExchangeInspection,
    ExchangePreview, ExchangeReport, ExchangeSelection, ExchangeTarget, ExportExchangeRequest,
    ImportExchangeRequest, ImportPreview, ImportReport,
};
#[cfg(test)]
pub use retention::list_trash;
pub use retention::{
    empty_trash, prune_storage, restore_trash, storage_report, PrunePlan, PruneRequest,
    StorageReport, TrashEntry,
};
pub use workflow_draft::{draft_workflow, DraftWorkflow, DraftWorkflowRequest};
#[cfg(test)]
#[path = "release/tests.rs"]
mod tests;
