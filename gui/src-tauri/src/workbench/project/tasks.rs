//! Review copies: research task records, isolated copies, direct saves into them, and the
//! application journal.

mod application;
mod copies;
mod records;
mod recovery;
mod refresh;
mod saves;
mod update;
pub(super) use application::changed;
pub(super) use recovery::{discard_settled_copy, recover_copy};
pub(in crate::workbench) use saves::prepare_backup;
pub(super) use saves::{recover_saves, save_to_copy};
pub(super) use update::{bring_up_to_date, resume_update};

pub(crate) use application::reopen_partly_accepted;
#[cfg(test)]
pub(super) use application::FAIL_SAVE_TIDY_UP;
pub(super) use application::{
    accept_changes, apply, recover, revalidate_application, save_editor_file, undo,
};
#[cfg(all(test, unix))]
pub(super) use copies::git;
pub(super) use copies::{
    capture_changes, checkpoint, conversation_checkpoint, git_fetch, reclaim_replaced_copy, reject,
};
pub use copies::{session_task_root, task_session};
pub(in crate::workbench) use records::is_settled;
pub use records::{Application, AppliedFile, Author, Checkpoint, LeftOut, ResearchTask};
#[cfg(test)]
pub(super) use refresh::STOP_BEFORE_SAVING;
pub(super) use refresh::{contents, refresh_copy};

use super::{
    bounded, decode, id, put, record, ProjectRecord, Store, WorkbenchError, WorkbenchResult,
};

pub(super) fn create_task(
    store: &Store,
    ws: &str,
    objective: String,
    anchor_id: Option<String>,
    expected_outputs: Vec<String>,
    expected_checks: Vec<String>,
) -> WorkbenchResult<ProjectRecord> {
    new_task(
        store,
        ws,
        objective,
        anchor_id,
        expected_outputs,
        expected_checks,
        (false, None),
    )
}
/// The task behind a file saved directly by `author`.
fn create_save_task(
    store: &Store,
    ws: &str,
    objective: String,
    path: &str,
    checks: Vec<String>,
    author: Author,
) -> WorkbenchResult<ProjectRecord> {
    let origin = (author != Author::Assistant).then_some(author);
    new_task(
        store,
        ws,
        objective,
        None,
        vec![path.into()],
        checks,
        (false, origin),
    )
}
/// The task behind an Edit conversation's automatic working copy. See
/// `settle_automatic_task` for when it closes.
pub(super) fn create_conversation_task(
    store: &Store,
    ws: &str,
    objective: String,
) -> WorkbenchResult<ProjectRecord> {
    new_task(store, ws, objective, None, vec![], vec![], (true, None))
}
/// The longest task objective, in bytes.
pub(super) const OBJECTIVE_LIMIT: usize = 16000;
fn new_task(
    store: &Store,
    ws: &str,
    objective: String,
    anchor_id: Option<String>,
    expected_outputs: Vec<String>,
    expected_checks: Vec<String>,
    (automatic, origin): (bool, Option<Author>),
) -> WorkbenchResult<ProjectRecord> {
    bounded(&objective, OBJECTIVE_LIMIT)?;
    if expected_outputs.len() > 100 || expected_checks.len() > 100 {
        return Err(WorkbenchError::invalid(
            "At most 100 outputs/checks per task",
        ));
    }
    for value in expected_outputs.iter().chain(expected_checks.iter()) {
        bounded(value, 1000)?;
    }
    if let Some(anchor) = &anchor_id {
        record(store, ws, anchor, "anchor")?;
    }
    put(
        store,
        ws,
        &id("task")?,
        "task",
        0,
        &ResearchTask {
            objective,
            anchor_id,
            expected_outputs,
            expected_checks,
            status: "open".into(),
            automatic,
            origin,
        },
    )
}
/// Keeps an automatic conversation task in step with its edit: completed once
/// the edit is accepted, rejected once it is rejected or undone, and open again
/// if Undo reopens the edit for review. Tasks the researcher created are left
/// alone. Best effort: the edit itself has already been saved.
pub(super) fn settle_automatic_task(store: &Store, ws: &str, checkpoint: &Checkpoint) {
    let _ = (|| -> WorkbenchResult<()> {
        let r = record(store, ws, &checkpoint.task_id, "task")?;
        let mut task: ResearchTask = decode(&r)?;
        if !task.automatic {
            return Ok(());
        }
        let status = match checkpoint.state.as_str() {
            "accepted" | "partially_accepted" => "completed",
            "rejected" | "undone" => "rejected",
            "isolated" | "review" if ["completed", "rejected"].contains(&task.status.as_str()) => {
                "open"
            }
            _ => return Ok(()),
        };
        if task.status != status {
            task.status = status.into();
            put(store, ws, &r.id, "task", r.revision, &task)?;
        }
        Ok(())
    })();
}
pub(super) fn update_task(
    store: &Store,
    ws: &str,
    task_id: &str,
    expected: i64,
    status: &str,
) -> WorkbenchResult<ProjectRecord> {
    if !["open", "investigating", "deferred", "completed", "rejected"].contains(&status) {
        return Err(WorkbenchError::invalid("Invalid task disposition"));
    }
    let r = record(store, ws, task_id, "task")?;
    let mut task: ResearchTask = decode(&r)?;
    task.status = status.into();
    put(store, ws, task_id, "task", expected, &task)
}
