//! What the interface can change in a project's files, and the one way in.
use super::{
    check_for_changes, documents, err, lock_waiting, operations, refresh, save_home, scope, tasks,
    valid_id, DocumentSelection, ProjectHomeSettings, Store, WorkbenchResult,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(
    tag = "action",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum ProjectAction {
    SaveHome {
        expected_revision: i64,
        settings: ProjectHomeSettings,
    },
    Refresh,
    /// A refresh that trusts size and modified time, for checks nobody asked for.
    CheckForChanges,
    Annotate {
        selection: DocumentSelection,
        body: String,
    },
    CreateTask {
        objective: String,
        anchor_id: Option<String>,
        expected_outputs: Vec<String>,
        expected_checks: Vec<String>,
    },
    UpdateTask {
        task_id: String,
        expected_revision: i64,
        status: String,
    },
    Checkpoint {
        task_id: String,
        paths: Vec<String>,
        backend: String,
    },
    CaptureChanges {
        checkpoint_id: String,
    },
    Apply {
        checkpoint_id: String,
        paths: Vec<String>,
        expected_revision: i64,
    },
    AcceptChanges {
        checkpoint_id: String,
        path: String,
        content: String,
        expected_revision: i64,
    },
    /// Merge files that changed in the folder since the edit started into its
    /// proposal. Answers with an `EditUpdate`, not a bare record.
    BringUpToDate {
        checkpoint_id: String,
        expected_revision: i64,
    },
    RevalidateApplication {
        application_id: String,
        expected_revision: i64,
        expected_root: String,
        expected_identity: String,
    },
    Undo {
        application_id: String,
    },
    Recover {
        application_id: String,
    },
    Reject {
        checkpoint_id: String,
    },
    RecoverCopy {
        checkpoint_id: String,
        expected_revision: i64,
    },
    DiscardCopy {
        checkpoint_id: String,
        expected_revision: i64,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectMutation {
    pub workspace_id: String,
    pub operation_id: String,
    #[serde(flatten)]
    pub action: ProjectAction,
}

pub fn mutate(store: &Store, request: ProjectMutation) -> WorkbenchResult<Value> {
    scope(store, &request.workspace_id)?;
    valid_id(&request.operation_id)?;
    let _lock = lock_waiting(store, &request.workspace_id)?;
    // A refresh only re-reads the folder, runs on every window focus, and is never
    // replayed, so it keeps no row that would hold a copy of the whole inventory.
    let journaled = !matches!(
        request.action,
        ProjectAction::Refresh | ProjectAction::CheckForChanges
    );
    let receipt = if journaled {
        match operations::begin(store, &request.operation_id, &serde_json::to_vec(&request).map_err(err)?,
            "Operation ID was reused with different arguments",
            "Refresh the project; inspect interrupted applications before retrying with a new operation ID")? {
            operations::Begin::Replay(value) => return Ok(value),
            operations::Begin::Started(receipt) => Some(receipt),
        }
    } else {
        None
    };
    let ws = &request.workspace_id;
    match &request.action {
        ProjectAction::CaptureChanges { checkpoint_id }
        | ProjectAction::Apply { checkpoint_id, .. }
        | ProjectAction::AcceptChanges { checkpoint_id, .. }
        | ProjectAction::Reject { checkpoint_id } => {
            tasks::resume_update(store, ws, checkpoint_id)?;
        }
        _ => (),
    }
    let record = match request.action {
        ProjectAction::SaveHome {
            expected_revision,
            settings,
        } => save_home(store, ws, expected_revision, settings),
        ProjectAction::Refresh => refresh(store, ws),
        ProjectAction::CheckForChanges => check_for_changes(store, ws),
        ProjectAction::Annotate { selection, body } => {
            documents::annotate(store, ws, selection, body)
        }
        ProjectAction::CreateTask {
            objective,
            anchor_id,
            expected_outputs,
            expected_checks,
        } => tasks::create_task(
            store,
            ws,
            objective,
            anchor_id,
            expected_outputs,
            expected_checks,
        ),
        ProjectAction::UpdateTask {
            task_id,
            expected_revision,
            status,
        } => tasks::update_task(store, ws, &task_id, expected_revision, &status),
        ProjectAction::Checkpoint {
            task_id,
            paths,
            backend,
        } => tasks::checkpoint(store, ws, &task_id, paths, &backend),
        ProjectAction::CaptureChanges { checkpoint_id } => {
            tasks::capture_changes(store, ws, &checkpoint_id)
        }
        ProjectAction::Apply {
            checkpoint_id,
            paths,
            expected_revision,
        } => tasks::apply(store, ws, &checkpoint_id, paths, expected_revision),
        ProjectAction::AcceptChanges {
            checkpoint_id,
            path,
            content,
            expected_revision,
        } => tasks::accept_changes(
            store,
            ws,
            &checkpoint_id,
            &path,
            &content,
            expected_revision,
        ),
        ProjectAction::BringUpToDate {
            checkpoint_id,
            expected_revision,
        } => {
            let value = serde_json::to_value(tasks::bring_up_to_date(
                store,
                ws,
                &checkpoint_id,
                expected_revision,
            )?)
            .map_err(err)?;
            if let Some(receipt) = receipt {
                receipt.complete(store, &value)?;
            }
            return Ok(value);
        }
        ProjectAction::RevalidateApplication {
            application_id,
            expected_revision,
            expected_root,
            expected_identity,
        } => tasks::revalidate_application(
            store,
            ws,
            &application_id,
            expected_revision,
            &expected_root,
            &expected_identity,
        ),
        ProjectAction::Undo { application_id } => tasks::undo(store, ws, &application_id),
        ProjectAction::Recover { application_id } => tasks::recover(store, ws, &application_id),
        ProjectAction::Reject { checkpoint_id } => tasks::reject(store, ws, &checkpoint_id),
        ProjectAction::RecoverCopy {
            checkpoint_id,
            expected_revision,
        } => tasks::recover_copy(store, ws, &checkpoint_id, expected_revision),
        ProjectAction::DiscardCopy {
            checkpoint_id,
            expected_revision,
        } => tasks::discard_settled_copy(store, ws, &checkpoint_id, expected_revision),
    }?;
    let value = serde_json::to_value(record).map_err(err)?;
    if let Some(receipt) = receipt {
        receipt.complete(store, &value)?;
    }
    Ok(value)
}
