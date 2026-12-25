//! Deleting an automation the researcher no longer wants.
//!
//! Only an automation that has ended can go, and everything only it owns goes
//! with it: its actions with their journals and activity, and a discovery's
//! role conversations and folders, which no list shows. What it handed over
//! stays. Delivered files are the project's own copies, Reviews belong to
//! Review history, and the project belongs to the researcher. A conversation
//! it made that the project lists is archived, as retention does.
//!
//! Workspace goes first and the record last, so a failure partway leaves an
//! automation that can be deleted again, never files that no record owns.
use super::Coordinator;
use crate::orchestration::store::{err, is_operation, now, Result, Store, TaskRun, DELETED};
use crate::orchestration::{adapters, discovery, missions};
use crate::workbench::store::run_store;
use crate::workbench::{self};
use rusqlite::{params, OptionalExtension, TransactionBehavior};
use serde::Deserialize;
use serde_json::json;
use tauri::Emitter;

/// The three kinds of automation, as `automation_list` names them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Kind {
    Task,
    Research,
    Discovery,
}

/// An ended automation with the actions that go with it.
struct Ended {
    runs: Vec<TaskRun>,
    /// The role conversations its project lists.
    listed: Vec<String>,
}

const STILL_STOPPING: &str = "A step is still stopping. Try again in a moment.";

impl Store {
    /// The automation, only when it has ended and nothing still depends on it.
    fn ended(&self, kind: Kind, id: &str) -> Result<Ended> {
        const RUNNING: &str = "Stop this automation before deleting it.";
        let mut listed = Vec::new();
        let runs = match kind {
            Kind::Task => {
                let c = self.connection()?;
                let known: Option<(bool, bool)> = c
                    .query_row(
                        "SELECT EXISTS(SELECT 1 FROM mission_children WHERE task_id=r.id) OR EXISTS(SELECT 1 FROM discovery_children WHERE task_id=r.id),EXISTS(SELECT 1 FROM schedules WHERE id=r.id) FROM runs r WHERE r.id=?1",
                        [id],
                        |r| Ok((r.get(0)?, r.get(1)?)),
                    )
                    .optional()
                    .map_err(err)?;
                let (managed, seeds_schedule) = known.ok_or(DELETED)?;
                if managed {
                    return Err("Delete the automation that owns this step instead.".into());
                }
                if seeds_schedule {
                    return Err(
                        "This set up a schedule that still exists. Delete the schedule first, under Schedules."
                            .into(),
                    );
                }
                let run = self.get(id)?;
                if !["finished", "cancelled", "failed"].contains(&run.state.as_str()) {
                    return Err(RUNNING.into());
                }
                vec![run]
            }
            Kind::Research => {
                let mission = missions::storage::get(self, id)?;
                if !mission.terminal() {
                    return Err(RUNNING.into());
                }
                listed.extend(
                    [
                        mission.scope,
                        mission.planner_scope,
                        mission.challenger_scope,
                    ]
                    .into_iter()
                    .filter_map(|scope| scope.session_id),
                );
                self.actions_of(
                    "SELECT task_id FROM mission_children WHERE mission_id=?1",
                    id,
                )?
            }
            Kind::Discovery => {
                if !discovery::storage::get(self, id)?.terminal() {
                    return Err(RUNNING.into());
                }
                self.actions_of("SELECT task_id FROM discovery_children WHERE run_id=?1", id)?
            }
        };
        let working = |run: &TaskRun| {
            ["queued", "running", "waiting", "cancelling"].contains(&run.state.as_str())
                || run
                    .progress
                    .receipts
                    .values()
                    .any(|receipt| receipt.state == "running")
        };
        if runs.iter().any(working) {
            return Err(STILL_STOPPING.into());
        }
        Ok(Ended { runs, listed })
    }

    fn actions_of(&self, children: &str, owner: &str) -> Result<Vec<TaskRun>> {
        let ids = {
            let c = self.connection()?;
            let mut q = c.prepare(children).map_err(err)?;
            let rows = q
                .query_map([owner], |r| r.get::<_, String>(0))
                .map_err(err)?;
            rows.collect::<std::result::Result<Vec<_>, _>>()
                .map_err(err)?
        };
        ids.iter().map(|id| self.get(id)).collect()
    }

    /// Lets go of the Reviews these actions ran, which stay in Review history,
    /// then removes the journals. The journal is the only record of which
    /// Review an action holds, so a Review that can't be released stops here.
    pub(in crate::orchestration) fn release_and_clear(
        &self,
        operations: &[String],
        release: impl Fn(&str, &str) -> Result<()>,
        pinned: impl Fn(&str) -> Result<bool>,
    ) -> Result<()> {
        if operations.iter().any(|o| !is_operation(o)) {
            return Err("Invalid task operation".into());
        }
        for operation in operations {
            if let Some(review) = adapters::journaled_review(self, operation)? {
                release(&review, operation)?;
                if pinned(&review)? {
                    return Err(
                        "A review this automation ran can't be released while another review is running. Try again when it finishes."
                            .into(),
                    );
                }
            }
        }
        self.clear_journals(operations)
    }

    /// Removes the records in one transaction. A scheduled run leaves behind
    /// the time it filled, so the schedule never fills it again, and when it was
    /// at work, so files it wrote still don't start the schedule.
    fn delete_records(&self, kind: Kind, id: &str, runs: &[TaskRun]) -> Result<()> {
        let mut c = self.connection()?;
        let tx = c
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(err)?;
        let owned: &[&str] = match kind {
            Kind::Task => &[],
            Kind::Research => &[
                "DELETE FROM mission_answers WHERE mission_id=?1",
                "DELETE FROM mission_events WHERE mission_id=?1",
                "DELETE FROM mission_children WHERE mission_id=?1",
                "DELETE FROM missions WHERE id=?1",
            ],
            Kind::Discovery => &[
                "DELETE FROM discovery_selections WHERE run_id=?1",
                "DELETE FROM discovery_records WHERE run_id=?1",
                "DELETE FROM discovery_events WHERE run_id=?1",
                "DELETE FROM discovery_children WHERE run_id=?1",
                "DELETE FROM discovery_runs WHERE id=?1",
            ],
        };
        for sql in owned {
            tx.execute(sql, [id]).map_err(err)?;
        }
        for run in runs {
            tx.execute(
                "UPDATE occurrences SET run_id=NULL,disposition=?2 WHERE run_id=?1",
                params![
                    run.id,
                    json!({"ran":[run.created_at, run.updated_at]}).to_string()
                ],
            )
            .map_err(err)?;
            tx.execute("DELETE FROM signals WHERE run_id=?1", [&run.id])
                .map_err(err)?;
            tx.execute("DELETE FROM runs WHERE id=?1", [&run.id])
                .map_err(err)?;
        }
        tx.commit().map_err(err)
    }
}

impl Coordinator {
    pub(in crate::orchestration) async fn delete_automation(
        &self,
        kind: Kind,
        id: String,
    ) -> Result<()> {
        // Nothing can start, finish or save a step of it meanwhile.
        let _gate = self.gate.lock().await;
        let key = id.clone();
        let Ended { runs, listed } = self.db(move |s| s.ended(kind, &key)).await?;
        let active = |run: &TaskRun| {
            let prefix = format!("{}/", run.id);
            self.active
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .keys()
                .any(|address| address.starts_with(&prefix))
        };
        if runs.iter().any(active) {
            return Err(STILL_STOPPING.into());
        }
        let (runs, operations) = self
            .db(move |s| {
                let mut operations = Vec::new();
                for run in &runs {
                    operations.extend(s.run_operations(run)?);
                }
                Ok((runs, operations))
            })
            .await?;
        // Files an older version delivered are still only in the automation
        // library until this copies them to their conversation.
        let pending = adapters::delivery::backfill(Some(&self.store), None).await?;
        if operations
            .iter()
            .any(|operation| pending.pending_operations.contains(operation))
        {
            return Err(format!(
                "Files this automation delivered could not be copied to their conversation, so it was kept. {}",
                pending.warning.unwrap_or_default()
            ));
        }
        self.leave_workspace(kind, &id, &runs, listed).await?;
        self.db(move |s| {
            use crate::commands::orchestration::{is_pinned, release_abandoned_pin};
            s.release_and_clear(&operations, release_abandoned_pin, is_pinned)?;
            s.delete_records(kind, &id, &runs)
        })
        .await?;
        // The automation is gone. Unused files left behind wait for retention.
        let idle = self
            .active
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .is_empty();
        let swept = self
            .db(move |s| s.blobs_unnamed(now(), idle.then_some(pending.pending_digests)))
            .await;
        if let Err(error) = swept {
            eprintln!("Automation file cleanup needs attention: {error}");
        }
        self.notify();
        if let (Some(app), Some(event)) = (
            &self.app,
            match kind {
                Kind::Task => None,
                Kind::Research => Some("missions:changed"),
                Kind::Discovery => Some("discovery:changed"),
            },
        ) {
            let _ = app.emit(event, ());
        }
        Ok(())
    }

    /// Removes or archives the conversations the automation made. One the
    /// researcher went on to use, or has already deleted, is left alone.
    async fn leave_workspace(
        &self,
        kind: Kind,
        id: &str,
        runs: &[TaskRun],
        listed: Vec<String>,
    ) -> Result<()> {
        let id = id.to_string();
        let occurrences: Vec<(String, String)> = runs
            .iter()
            .filter(|run| run.schedule_id.is_some())
            .filter_map(|run| Some((run.id.clone(), run.scope.session_id.clone()?)))
            .collect();
        if kind == Kind::Task && occurrences.is_empty() {
            return Ok(());
        }
        run_store(move |s| match kind {
            Kind::Discovery => workbench::discovery::forget(&s, &id),
            Kind::Research => workbench::missions::archive_roles(&s, &listed),
            Kind::Task => {
                for (run, session) in &occurrences {
                    if s.has_session(session)?
                        && workbench::tasks::owns_occurrence(&s, run, session)?
                    {
                        workbench::tasks::archive_occurrence(&s, session)?;
                    }
                }
                Ok(())
            }
        })
        .await
        .map_err(|e| e.message)
    }
}

/// Deletes one automation from History for good.
#[tauri::command]
pub async fn automation_delete(app: tauri::AppHandle, kind: Kind, id: String) -> Result<()> {
    super::manager(app).await?.delete_automation(kind, id).await
}
