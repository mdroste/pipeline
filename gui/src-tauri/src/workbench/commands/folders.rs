//! A project's folders and the one each conversation works in.
//!
//! Taking a folder out, like changing where it is, waits for the work running
//! in it. Edits waiting for review are settled first: they belong to the folder
//! and could not be accepted once it is gone.

use super::run_store;
use crate::workbench::project::{conversation_copy, folders};
use crate::workbench::runtime::{hold_turns_or, TurnScope};
use crate::workbench::store::{
    AddFolderRequest, FolderRequest, ProjectFolder, SessionSnapshot, WorkbenchError,
    WorkbenchResult,
};

#[tauri::command]
pub async fn workbench_project_folders(
    workspace_id: String,
) -> WorkbenchResult<Vec<folders::FolderState>> {
    run_store(move |store| folders::states(&store, &workspace_id)).await
}

#[tauri::command]
pub async fn workbench_add_project_folder(
    request: AddFolderRequest,
) -> WorkbenchResult<ProjectFolder> {
    run_store(move |store| store.add_project_folder(request)).await
}

#[tauri::command]
pub async fn workbench_rename_project_folder(
    request: FolderRequest,
    name: String,
) -> WorkbenchResult<ProjectFolder> {
    run_store(move |store| store.rename_project_folder(request, &name)).await
}

#[tauri::command]
pub async fn workbench_remove_project_folder(
    request: FolderRequest,
) -> WorkbenchResult<ProjectFolder> {
    run_store(move |store| {
        let _hold =
            super::workspaces::hold_idle_project(&request.folder_id, "removing this folder")?;
        folders::ensure_settled(&store, &request.folder_id)?;
        store.remove_project_folder(request)
    })
    .await
}

/// The folder an assistant edit was made in, so a link to the edit opens it.
#[tauri::command]
pub async fn workbench_edit_folder(
    workspace_id: String,
    checkpoint_id: String,
) -> WorkbenchResult<Option<String>> {
    run_store(move |store| folders::of_edit(&store, &workspace_id, &checkpoint_id)).await
}

/// Chooses the folder a conversation works in; `None` is the project's main one.
#[tauri::command]
pub async fn workbench_set_conversation_folder(
    session_id: String,
    folder_id: Option<String>,
) -> WorkbenchResult<SessionSnapshot> {
    run_store(move |store| {
        let _hold = hold_turns_or(
            TurnScope::Conversation(session_id.clone()),
            "Wait for this conversation's response to finish before changing its folder.",
        )
        .map_err(|mut error: WorkbenchError| {
            error.recovery = None;
            error
        })?;
        conversation_copy::work_in(&store, &session_id, folder_id.as_deref())
    })
    .await
}
