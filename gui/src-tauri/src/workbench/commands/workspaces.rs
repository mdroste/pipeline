//! Workspace records and root registration.
//!
//! Changing a project's folder, or deleting the project, waits for the work
//! running in it: a response's file tools find the folder again on every call,
//! and a local job keeps writing where it started. Renaming and restoring wait
//! for nothing.

use super::run_store;
use crate::workbench::runtime::{hold_turns_or, TurnHold, TurnScope};
use crate::workbench::store::{
    ClearWorkspaceRootRequest, CreateWorkspaceRequest, Mutation, RegisterWorkspaceRootRequest,
    UpdateWorkspaceRequest, WorkbenchResult, Workspace, WorkspaceList,
};

/// Keeps new responses out of the project for the whole change, and refuses
/// while a response, a local job or a running Files interpreter command is
/// working there. `change` ends both sentences, as in "deleting this project".
/// The refusal is a plain conflict the app can show as it stands.
pub(super) fn hold_idle_project(workspace_id: &str, change: &str) -> WorkbenchResult<TurnHold> {
    let plain = |mut error: crate::workbench::store::WorkbenchError| {
        error.recovery = None;
        error
    };
    let hold = hold_turns_or(
        TurnScope::Project(workspace_id.to_owned()),
        &format!("Stop the responses running in this project before {change}."),
    )
    .map_err(plain)?;
    crate::workbench::research::jobs::ensure_project_idle(workspace_id, change)?;
    Ok(hold)
}

#[tauri::command]
pub async fn workbench_create_workspace(
    request: CreateWorkspaceRequest,
) -> WorkbenchResult<Mutation<Workspace>> {
    run_store(move |store| store.create_workspace(request)).await
}

#[tauri::command]
pub async fn workbench_register_workspace_root(
    request: RegisterWorkspaceRootRequest,
) -> WorkbenchResult<Mutation<Workspace>> {
    run_store(move |store| register_root(&store, request)).await
}

fn register_root(
    store: &crate::workbench::store::Store,
    request: RegisterWorkspaceRootRequest,
) -> WorkbenchResult<Mutation<Workspace>> {
    let _hold = hold_idle_project(&request.workspace_id, "changing this project's folder")?;
    store.register_workspace_root(request)
}

#[tauri::command]
pub async fn workbench_clear_workspace_root(
    request: ClearWorkspaceRootRequest,
) -> WorkbenchResult<Mutation<Workspace>> {
    run_store(move |store| store.clear_workspace_root(request)).await
}

#[tauri::command]
pub async fn workbench_workspace_for_folder(folder: String) -> WorkbenchResult<Option<Workspace>> {
    run_store(move |store| store.workspace_for_folder(&folder)).await
}

#[tauri::command]
pub async fn workbench_get_workspace(workspace_id: String) -> WorkbenchResult<Workspace> {
    run_store(move |store| store.workspace(&workspace_id)).await
}

#[tauri::command]
pub async fn workbench_list_workspaces(
    include_archived: bool,
    after_id: Option<String>,
) -> WorkbenchResult<WorkspaceList> {
    run_store(move |store| store.list_workspaces_page(include_archived, after_id.as_deref())).await
}

#[tauri::command]
pub async fn workbench_update_workspace(
    request: UpdateWorkspaceRequest,
) -> WorkbenchResult<Mutation<Workspace>> {
    run_store(move |store| update(&store, request)).await
}

fn update(
    store: &crate::workbench::store::Store,
    request: UpdateWorkspaceRequest,
) -> WorkbenchResult<Mutation<Workspace>> {
    let _holds = match request.archived {
        // A job can run in any of the project's folders.
        Some(true) => store
            .project_folders(&request.workspace_id)?
            .iter()
            .map(|folder| hold_idle_project(&folder.id, "deleting this project"))
            .collect::<WorkbenchResult<Vec<_>>>()?,
        _ => Vec::new(),
    };
    store.update_workspace(request)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::workbench::runtime::{admit_turn, bind_turn_project, turns};
    use crate::workbench::store::{CreateWorkspaceRequest, Store};

    struct Project {
        _temp: tempfile::TempDir,
        store: Store,
        root: std::path::PathBuf,
        workspace: Workspace,
    }

    fn project(name: &str) -> Project {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("first");
        std::fs::create_dir(&root).unwrap();
        std::fs::create_dir(temp.path().join("second")).unwrap();
        let store = Store::open_at(&temp.path().join("store")).unwrap();
        let workspace = store
            .create_workspace(CreateWorkspaceRequest {
                name: name.into(),
                root: Some(root.to_string_lossy().into_owned()),
                operation_id: format!("{name}-create"),
            })
            .unwrap()
            .record;
        Project {
            _temp: temp,
            store,
            root,
            workspace,
        }
    }

    fn move_to_second(p: &Project, operation: &str) -> WorkbenchResult<Mutation<Workspace>> {
        let current = p.store.workspace(&p.workspace.id).unwrap();
        register_root(
            &p.store,
            RegisterWorkspaceRootRequest {
                workspace_id: p.workspace.id.clone(),
                root: p._temp.path().join("second").to_string_lossy().into_owned(),
                operation_id: operation.into(),
                expected_revision: current.revision,
            },
        )
    }

    fn change(
        p: &Project,
        name: Option<&str>,
        archived: Option<bool>,
        operation: &str,
    ) -> WorkbenchResult<Mutation<Workspace>> {
        let current = p.store.workspace(&p.workspace.id).unwrap();
        update(
            &p.store,
            UpdateWorkspaceRequest {
                workspace_id: p.workspace.id.clone(),
                expected_revision: current.revision,
                operation_id: operation.into(),
                name: name.map(str::to_owned),
                archived,
            },
        )
    }

    #[tokio::test]
    async fn a_running_response_keeps_the_folder_and_the_project_in_place() {
        let _turns = crate::orchestration::tests::exclusive_turn_state().await;
        let p = project("busy-folder");
        let session = "folder-change-running-session";
        let admission = admit_turn(session).unwrap();
        bind_turn_project(session, Some(&p.workspace.id)).unwrap();
        let _ = admission.begin();

        let refused = move_to_second(&p, "move-while-running").unwrap_err();
        assert_eq!(refused.code, "storage_conflict");
        assert_eq!(
            refused.message,
            "Stop the responses running in this project before changing this project's folder."
        );
        assert_eq!(refused.recovery, None);
        let refused = change(&p, None, Some(true), "delete-while-running").unwrap_err();
        assert_eq!(
            refused.message,
            "Stop the responses running in this project before deleting this project."
        );
        let kept = p.store.workspace(&p.workspace.id).unwrap();
        assert_eq!(
            std::path::Path::new(kept.root.as_deref().unwrap()),
            p.root.canonicalize().unwrap()
        );
        assert!(kept.archived_at.is_none());
        // Renaming waits for nothing.
        change(&p, Some("Renamed"), None, "rename-while-running").unwrap();

        turns().release(session);
        move_to_second(&p, "move-after").unwrap();
        change(&p, None, Some(true), "delete-after").unwrap();
        // Restoring waits for nothing either.
        let session = "folder-change-restore-session";
        let admission = admit_turn(session).unwrap();
        bind_turn_project(session, Some(&p.workspace.id)).unwrap();
        let _ = admission.begin();
        change(&p, None, Some(false), "restore-while-running").unwrap();
        turns().release(session);
    }

    #[tokio::test]
    async fn a_local_job_keeps_the_folder_and_the_project_in_place() {
        let _turns = crate::orchestration::tests::exclusive_turn_state().await;
        let p = project("job-folder");
        let held = crate::workbench::research::jobs::hold_folder_for_test(&p.workspace.id, &p.root);
        let refused = move_to_second(&p, "move-during-job").unwrap_err();
        assert_eq!(
            refused.message,
            "The local job \"Test job\" in this project has not finished. Wait for it to finish or stop it before changing this project's folder."
        );
        assert_eq!(refused.recovery, None);
        let refused = change(&p, None, Some(true), "delete-during-job").unwrap_err();
        assert!(
            refused.message.ends_with("before deleting this project."),
            "{refused:?}"
        );
        // The refused change released its hold.
        assert!(
            crate::workbench::runtime::hold_turns(TurnScope::Project(p.workspace.id.clone()))
                .is_some()
        );
        drop(held);
        move_to_second(&p, "move-after-job").unwrap();
        change(&p, None, Some(true), "delete-after-job").unwrap();
    }
}
