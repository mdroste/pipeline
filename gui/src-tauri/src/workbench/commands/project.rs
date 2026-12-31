//! Project Tauri commands.

use super::{hold_turns_or, run_store, TurnScope, WorkbenchError, WorkbenchResult};
use crate::workbench::store::run_store_phased;
use crate::workbench::store::WorkbenchSession;
use serde_json::Value;

#[tauri::command]
pub async fn workbench_project_index(
    after_id: Option<String>,
) -> WorkbenchResult<Vec<crate::workbench::project::ProjectIndexItem>> {
    run_store(move |store| {
        crate::workbench::project::project_index_page(&store, after_id.as_deref())
    })
    .await
}

#[tauri::command]
pub async fn workbench_agent_locks(
    workspace_id: String,
) -> WorkbenchResult<std::collections::BTreeSet<String>> {
    run_store(move |store| crate::workbench::project::agent_locks::list(&store, &workspace_id))
        .await
}

#[tauri::command]
pub async fn workbench_set_agent_lock(
    workspace_id: String,
    path: Option<String>,
    output: Option<crate::workbench::project::agent_locks::LockPaths>,
    selection: Option<crate::workbench::project::agent_locks::LockPaths>,
    locked: bool,
) -> WorkbenchResult<std::collections::BTreeSet<String>> {
    let _hold = if locked {
        Some(hold_turns_or(
            TurnScope::Project(workspace_id.clone()),
            "Finish or stop this project's current assistant response before adding an assistant lock.",
        )?)
    } else {
        None
    };
    run_store(move |store| match (path, output, selection) {
        (Some(path), None, None) => {
            crate::workbench::project::agent_locks::set(&store, &workspace_id, &path, locked)
        }
        (None, Some(output), None) => crate::workbench::project::agent_locks::set_output(
            &store,
            &workspace_id,
            &output,
            locked,
        ),
        (None, None, Some(selection)) => crate::workbench::project::agent_locks::set_selection(
            &store,
            &workspace_id,
            &selection,
            locked,
        ),
        _ => Err(WorkbenchError::invalid(
            "Choose a file, a document output, or a selection from Files.",
        )),
    })
    .await
}

#[tauri::command]
pub async fn workbench_output_index(
    workspace_id: String,
) -> WorkbenchResult<crate::workbench::project::output_discovery::OutputIndex> {
    run_store(move |store| {
        crate::workbench::project::output_discovery::index(&store, &workspace_id)
    })
    .await
}

#[tauri::command]
pub async fn workbench_add_discovered_output(
    request: crate::workbench::project::output_discovery::ReviewedOutput,
) -> WorkbenchResult<()> {
    run_store(move |store| crate::workbench::project::output_discovery::add(&store, request)).await
}

#[tauri::command]
pub async fn workbench_project_home(
    workspace_id: String,
) -> WorkbenchResult<crate::workbench::project::ProjectHome> {
    run_store_phased(
        move |store| crate::workbench::project::prepare_home(store, &workspace_id),
        |snapshot| snapshot.finish(),
        |_, home| Ok(home),
    )
    .await
}

/// Git runs outside the database workers: a slow repository or remote must not
/// hold one of them.
async fn run_git<T, F>(operation: F) -> WorkbenchResult<T>
where
    T: Send + 'static,
    F: FnOnce() -> WorkbenchResult<T> + Send + 'static,
{
    tokio::task::spawn_blocking(operation)
        .await
        .map_err(|error| WorkbenchError::worker(format!("Git worker stopped: {error}"), true))?
}
#[tauri::command]
pub async fn workbench_repository_status(
    workspace_id: String,
) -> WorkbenchResult<Option<crate::workbench::project::repository::RepositoryStatus>> {
    use crate::workbench::project::repository;
    let root = run_store(move |store| repository::repository_root(&store, &workspace_id)).await?;
    match root {
        Some(root) => run_git(move || Ok(repository::inspect(&root))).await,
        None => Ok(None),
    }
}
#[tauri::command]
pub async fn workbench_repository_fetch(
    workspace_id: String,
) -> WorkbenchResult<crate::workbench::project::repository::RepositoryStatus> {
    use crate::workbench::project::repository;
    let project = workspace_id.clone();
    let root = run_store(move |store| repository::repository_root(&store, &workspace_id))
        .await?
        .ok_or_else(|| WorkbenchError::invalid("Attach a folder to this project first"))?;
    let (status, arrived) = run_git(move || {
        let mut arrived = None;
        let status = repository::fetch_reporting(&root, &mut arrived);
        Ok((status, arrived))
    })
    .await?;
    if let Some(arrived) = &arrived {
        crate::workbench::project::events::commits_arrived(&project, arrived);
    }
    status
}
#[tauri::command]
pub async fn workbench_project_tasks(
    workspace_id: String,
    before: Option<crate::workbench::project::TaskCursor>,
    query: Option<String>,
    status: Option<String>,
) -> WorkbenchResult<crate::workbench::project::TaskPage> {
    run_store(move |store| {
        crate::workbench::project::search_task_page(
            &store,
            &workspace_id,
            before.as_ref(),
            query.as_deref().unwrap_or(""),
            status.as_deref().unwrap_or("all"),
        )
    })
    .await
}
/// The background check for changes: the same scan and commit as
/// `workbench_project_mutate` with `checkForChanges`, returning only the
/// inventory's new revision instead of the whole inventory.
#[tauri::command]
pub async fn workbench_project_check_for_changes(
    workspace_id: String,
    operation_id: String,
) -> WorkbenchResult<i64> {
    let request = crate::workbench::project::ProjectMutation {
        workspace_id,
        operation_id,
        action: crate::workbench::project::ProjectAction::CheckForChanges,
    };
    run_store_phased(
        move |store| crate::workbench::project::InventoryScan::for_request(store, request),
        |scan| scan.scan(),
        |store, scan| scan.commit_revision(store),
    )
    .await
}
#[tauri::command]
pub async fn workbench_project_mutate(
    request: crate::workbench::project::ProjectMutation,
) -> WorkbenchResult<Value> {
    if matches!(
        request.action,
        crate::workbench::project::ProjectAction::Refresh
            | crate::workbench::project::ProjectAction::CheckForChanges
    ) {
        return run_store_phased(
            move |store| crate::workbench::project::InventoryScan::for_request(store, request),
            |scan| scan.scan(),
            |store, scan| {
                serde_json::to_value(scan.commit(store)?)
                    .map_err(|error| WorkbenchError::storage("Failed to encode inventory", error))
            },
        )
        .await;
    }
    // Hold the project's turns back across checkpoint and acceptance I/O.
    // Checking active state alone would race a turn starting immediately afterward.
    // Conversations in other projects keep running.
    let _turn_guard = if matches!(
        request.action,
        crate::workbench::project::ProjectAction::Checkpoint { .. }
            | crate::workbench::project::ProjectAction::CaptureChanges { .. }
            | crate::workbench::project::ProjectAction::Apply { .. }
            | crate::workbench::project::ProjectAction::AcceptChanges { .. }
            | crate::workbench::project::ProjectAction::BringUpToDate { .. }
            | crate::workbench::project::ProjectAction::RevalidateApplication { .. }
            | crate::workbench::project::ProjectAction::Undo { .. }
            | crate::workbench::project::ProjectAction::Recover { .. }
            | crate::workbench::project::ProjectAction::Reject { .. }
            | crate::workbench::project::ProjectAction::RecoverCopy { .. }
            | crate::workbench::project::ProjectAction::DiscardCopy { .. }
    ) {
        Some(hold_turns_or(
            TurnScope::Project(request.workspace_id.clone()),
            "Wait for the responses running in this project to finish or stop them before changing a task's files",
        )?)
    } else {
        None
    };
    run_store(move |store| crate::workbench::project::mutate(&store, request)).await
}

#[tauri::command]
pub async fn workbench_task_session(
    workspace_id: String,
    checkpoint_id: String,
) -> WorkbenchResult<WorkbenchSession> {
    run_store(move |store| {
        crate::workbench::project::task_session(&store, &workspace_id, &checkpoint_id)
    })
    .await
}
