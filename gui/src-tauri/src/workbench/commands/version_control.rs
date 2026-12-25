//! Version control Tauri commands. Git runs on blocking threads outside the
//! database workers: a slow repository or remote must not hold one of them.

use super::{hold_turns_or, run_store, TurnHold, TurnScope, WorkbenchError, WorkbenchResult};
use crate::workbench::project::repository;
use crate::workbench::project::version_control::{self, Action, DiffRequest};

async fn folder(workspace_id: String) -> WorkbenchResult<Option<std::path::PathBuf>> {
    run_store(move |store| repository::repository_root(&store, &workspace_id)).await
}

async fn required_folder(workspace_id: String) -> WorkbenchResult<std::path::PathBuf> {
    folder(workspace_id)
        .await?
        .ok_or_else(|| WorkbenchError::invalid("Attach a folder to this project first"))
}

async fn run_git<T, F>(operation: F) -> WorkbenchResult<T>
where
    T: Send + 'static,
    F: FnOnce() -> WorkbenchResult<T> + Send + 'static,
{
    tokio::task::spawn_blocking(operation)
        .await
        .map_err(|error| WorkbenchError::worker(format!("Git worker stopped: {error}"), true))?
}

/// The hold every other change to a project's files takes: an action that
/// changes files must not switch the branch or commit half a file under a
/// response running in this project. Other projects' responses keep running.
fn file_turn(action: &Action, workspace_id: &str) -> WorkbenchResult<Option<TurnHold>> {
    if !action.changes_files() {
        return Ok(None);
    }
    hold_turns_or(
        TurnScope::Project(workspace_id.to_owned()),
        "Stop the responses running in this project before changing files",
    )
    .map(Some)
}

/// These refusals clear on their own, so the record-editing advice a conflict
/// carries would mislead on this page.
fn plain(mut error: WorkbenchError) -> WorkbenchError {
    error.recovery = None;
    error
}

#[tauri::command]
pub async fn workbench_version_control_state(
    workspace_id: String,
) -> WorkbenchResult<version_control::VersionControl> {
    let root = folder(workspace_id).await?;
    run_git(move || version_control::state(root.as_deref())).await
}

#[tauri::command]
pub async fn workbench_version_control_diff(
    workspace_id: String,
    request: DiffRequest,
) -> WorkbenchResult<version_control::FileDiff> {
    let root = required_folder(workspace_id).await?;
    run_git(move || version_control::diff(&root, request)).await
}

#[tauri::command]
pub async fn workbench_version_control_history(
    workspace_id: String,
    skip: usize,
) -> WorkbenchResult<version_control::HistoryPage> {
    let root = required_folder(workspace_id).await?;
    run_git(move || version_control::history(&root, skip)).await
}

#[tauri::command]
pub async fn workbench_version_control_commit(
    workspace_id: String,
    sha: String,
) -> WorkbenchResult<version_control::CommitDetail> {
    let root = required_folder(workspace_id).await?;
    run_git(move || version_control::commit_detail(&root, &sha)).await
}

#[tauri::command]
pub async fn workbench_version_control_action(
    workspace_id: String,
    action: Action,
) -> WorkbenchResult<version_control::ActionResult> {
    let root = required_folder(workspace_id.clone()).await?;
    let notified = workspace_id.clone();
    let (check_ws, check_action) = (workspace_id.clone(), action.clone());
    run_store(move |store| {
        crate::workbench::project::connections::check_transport_action(
            &store,
            &check_ws,
            &check_action,
        )
    })
    .await?;
    version_control::check_idle(&root).map_err(plain)?;
    let turn = file_turn(&action, &workspace_id).map_err(plain)?;
    let project = if action.changes_files() {
        let (root, action) = (root.clone(), action.clone());
        let claimed = run_store(move |store| {
            version_control::claim_project(&store, &workspace_id, &root, &action)
        });
        Some(claimed.await.map_err(plain)?)
    } else {
        None
    };
    let (result, arrived) = run_git(move || {
        // Held by the worker: a dropped await must not free them while Git runs.
        let _held = (turn, project);
        let mut arrived = None;
        let result = version_control::perform(&root, action, &mut arrived);
        Ok((result, arrived))
    })
    .await?;
    // Before the result: a pull can fail after its fetch brought these.
    if let Some(arrived) = &arrived {
        crate::workbench::project::events::commits_arrived(&notified, arrived);
    }
    result
}

#[tauri::command]
pub async fn workbench_version_control_cancel(workspace_id: String) -> WorkbenchResult<()> {
    let root = required_folder(workspace_id).await?;
    version_control::cancel(&root);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::workbench::runtime::turns;
    use crate::workbench::runtime::{admit_turn, bind_turn_project, conversation_available, Busy};
    use serde_json::{json, Value};

    fn action(value: Value) -> Action {
        serde_json::from_value(value).unwrap()
    }

    #[tokio::test]
    async fn a_running_turn_refuses_every_action_that_changes_files() {
        let _turns = crate::test_support::exclusive_turn_state().await;
        let session = "vc-running-session";
        let admission = admit_turn(session).unwrap();
        bind_turn_project(session, Some("vc-busy-project")).unwrap();
        let _ = admission.begin();
        for changing in [
            json!({ "kind": "initialize" }),
            json!({ "kind": "commit", "paths": ["a"], "summary": "s", "description": null }),
            json!({ "kind": "discard", "paths": ["a"] }),
            json!({ "kind": "ignore", "path": "a" }),
            json!({ "kind": "undoCommit" }),
            json!({ "kind": "switchBranch", "name": "a" }),
            json!({ "kind": "createBranch", "name": "a" }),
            json!({ "kind": "pull" }),
            json!({ "kind": "resolve", "path": "a", "choice": "theirs" }),
            json!({ "kind": "abortOperation" }),
        ] {
            let refused = file_turn(&action(changing.clone()), "vc-busy-project")
                .err()
                .unwrap_or_else(|| panic!("{changing} ran under a turn"));
            assert_eq!(refused.code, "storage_conflict");
            assert!(refused
                .message
                .starts_with("Stop the responses running in this project"));
            assert_eq!(plain(refused).recovery, None);
            // A response in another project changes nothing here.
            assert!(file_turn(&action(changing.clone()), "vc-quiet-project")
                .unwrap()
                .is_some());
        }
        for leaving_files_alone in [
            json!({ "kind": "fetch" }),
            json!({ "kind": "push" }),
            json!({ "kind": "setRemote", "url": "x" }),
            json!({ "kind": "setIdentity", "name": "a", "email": "b" }),
        ] {
            assert!(file_turn(&action(leaving_files_alone), "vc-busy-project")
                .unwrap()
                .is_none());
        }
        turns().release(session);
    }

    #[tokio::test]
    async fn a_change_holds_the_turn_for_as_long_as_it_runs() {
        let _turns = crate::test_support::exclusive_turn_state().await;
        let held = file_turn(&action(json!({ "kind": "pull" })), "vc-held-project").unwrap();
        assert!(held.is_some());
        let session = "vc-waiting-session";
        let admission = admit_turn(session).unwrap();
        assert_eq!(
            bind_turn_project(session, Some("vc-held-project")),
            Err(Busy::Hold)
        );
        drop(admission);
        drop(held);
        let admission = admit_turn(session).unwrap();
        assert_eq!(bind_turn_project(session, Some("vc-held-project")), Ok(()));
        drop(admission);
        assert!(conversation_available(session));
    }
}
