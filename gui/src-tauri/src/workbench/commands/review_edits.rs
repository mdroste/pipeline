//! Plans a Review's accepted edits as changes to a project's LaTeX. The Review
//! is read through its own command, and only copies of its results come here.

use super::{run_store, WorkbenchError, WorkbenchResult};
use crate::workbench::project::map;
use crate::workbench::project::review_edits::{
    accepted_changes, paragraph_source, passage, review_edit_plan, EditPlan, ParagraphSource,
};

/// What the edits in `accepted` would change. Nothing is written: the app
/// stages the result as an assistant edit for the researcher to accept.
#[tauri::command]
pub async fn workbench_review_edit_plan(
    workspace_id: String,
    run_id: String,
    accepted: Vec<crate::models::EditChoice>,
    root: Option<String>,
) -> WorkbenchResult<EditPlan> {
    let review = crate::commands::reviewed_edits(run_id)
        .await
        .map_err(WorkbenchError::invalid)?;
    let prepared = run_store(move |store| map::prepare(&store, &workspace_id)).await?;
    // The folder is read outside the store's workers.
    tokio::task::spawn_blocking(move || {
        let changes = accepted_changes(&review.edits, review.document.as_deref(), &accepted);
        review_edit_plan(
            &prepared,
            &changes,
            &review.input_path,
            root.as_deref(),
            review.latex,
        )
    })
    .await
    .map_err(|error| WorkbenchError::storage("Could not read the project's LaTeX", error))?
}

/// The LaTeX that the paragraph of one edit has in the project's paper, for the
/// author to write their own wording from. It looks where a plan would.
#[tauri::command]
pub async fn workbench_review_edit_source(
    workspace_id: String,
    run_id: String,
    edit: String,
    root: Option<String>,
) -> WorkbenchResult<ParagraphSource> {
    let review = crate::commands::reviewed_edits(run_id)
        .await
        .map_err(WorkbenchError::invalid)?;
    let prepared = run_store(move |store| map::prepare(&store, &workspace_id)).await?;
    // The folder is read outside the store's workers.
    tokio::task::spawn_blocking(move || {
        let passage = passage(&review.edits, review.document.as_deref(), &edit)
            .ok_or_else(|| WorkbenchError::invalid("This review has no such edit"))?;
        paragraph_source(
            &prepared,
            &passage,
            &review.input_path,
            root.as_deref(),
            review.latex,
        )
    })
    .await
    .map_err(|error| WorkbenchError::storage("Could not read the project's LaTeX", error))?
}
