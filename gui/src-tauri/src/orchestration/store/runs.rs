//! Task creation, saved state, readiness and startup recovery.
use super::{err, hash, id, now, Result, Scope, Store, Summary, TaskRun, HEARTBEAT};
use crate::orchestration::{definition::Chain, state::Progress};
use rusqlite::{params, OptionalExtension, TransactionBehavior};
use serde_json::Value;

/// A run's deadline, as `run_active_deadline` indexes it for queued, running
/// and waiting runs. Queries spell it exactly so and name that index: it then
/// answers them without parsing run bodies, which hold full step outputs. A
/// damaged body reads as deadline 0.
pub(super) const RUN_DEADLINE: &str =
    "(CASE WHEN json_valid(body) THEN json_extract(body,'$.deadlineAt') ELSE 0 END)";

fn validated_run(id: &str, body: &str) -> Result<TaskRun> {
    let run: TaskRun = serde_json::from_str(body).map_err(|error| error.to_string())?;
    if run.id != id
        || run.chain.schema_version != crate::orchestration::definition::VERSION
        || !run
            .progress
            .receipts
            .values()
            .all(|r| super::is_operation(&r.operation))
    {
        return Err("Invalid run or receipt identity, or unsupported definition version".into());
    }
    Ok(run)
}

impl Store {
    /// The research automation a task belongs to.
    pub fn mission_of(&self, task: &str) -> Result<Option<String>> {
        self.connection()?
            .query_row(
                "SELECT mission_id FROM mission_children WHERE task_id=?1",
                [task],
                |r| r.get(0),
            )
            .optional()
            .map_err(err)
    }
    /// The discovery run a task belongs to.
    pub fn discovery_of(&self, task: &str) -> Result<Option<String>> {
        self.connection()?
            .query_row(
                "SELECT run_id FROM discovery_children WHERE task_id=?1",
                [task],
                |r| r.get(0),
            )
            .optional()
            .map_err(err)
    }
    pub fn create(
        &self,
        operation: &str,
        chain: Chain,
        scope: Scope,
        inputs: Value,
        due: i64,
        approved: bool,
    ) -> Result<TaskRun> {
        if operation.is_empty()
            || operation.len() > 128
            || !inputs.is_object()
            || inputs.to_string().len() > 256 * 1024
        {
            return Err("Invalid task creation request".into());
        }
        crate::orchestration::definition::validate(&chain)?;
        let fingerprint = hash(&(&chain, &scope, &inputs, approved))?;
        let mut c = self.connection()?;
        let tx = c
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(err)?;
        let existing: Option<(String, String)> = tx
            .query_row(
                "SELECT fingerprint,body FROM runs WHERE operation=?1",
                [operation],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()
            .map_err(err)?;
        if let Some((previous, body)) = existing {
            if previous != fingerprint {
                return Err("Task operation already used with different inputs".into());
            }
            return serde_json::from_str(&body).map_err(err);
        }
        let timestamp = now();
        let run = TaskRun {
            id: id(),
            mission_id: None,
            revision: 0,
            name: chain.name.clone(),
            state: if approved { "queued" } else { "draft" }.into(),
            reason: None,
            deadline_at: due + chain.limits.deadline_hours as i64 * 3600,
            chain,
            scope,
            inputs,
            progress: Progress::default(),
            created_at: timestamp,
            updated_at: timestamp,
            due_at: Some(due),
            schedule_id: None,
            occurrence: None,
        };
        insert_run(&tx, &run, operation, &fingerprint)?;
        tx.commit().map_err(err)?;
        Ok(run)
    }

    pub fn get(&self, id: &str) -> Result<TaskRun> {
        let body: String = self
            .connection()?
            .query_row("SELECT body FROM runs WHERE id=?1", [id], |r| r.get(0))
            .map_err(err)?;
        self.decode_run(id, &body)?.ok_or_else(|| {
            format!("Automation {id} cannot be read; its original record was preserved")
        })
    }

    fn decode_run(&self, id: &str, body: &str) -> Result<Option<TaskRun>> {
        match validated_run(id, body) {
            Ok(run) => Ok(Some(run)),
            Err(message) => {
                self.quarantine("run", id, &message)?;
                Ok(None)
            }
        }
    }

    pub fn save(&self, run: &mut TaskRun, kind: &str, detail: &str) -> Result<()> {
        if !crate::orchestration::state::context_within_budget(&run.progress) {
            return Err(
                "Task context budget reached; reconcile durable action results before continuing"
                    .into(),
            );
        }
        self.write(run, kind, detail)
    }

    /// For a change that adds nothing to the run's context, such as stopping
    /// it or marking it for attention. A run over its context budget can still
    /// take these, so nothing is left unable to stop.
    pub fn write(&self, run: &mut TaskRun, kind: &str, detail: &str) -> Result<()> {
        let mut c = self.connection()?;
        let tx = c
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(err)?;
        let expected = run.revision;
        run.revision += 1;
        run.updated_at = now();
        let changed=tx.execute("UPDATE runs SET revision=?2,state=?3,due_at=?4,updated_at=?5,body=?6,session_id=?8 WHERE id=?1 AND revision=?7",params![run.id,run.revision,run.state,run.due_at,run.updated_at,serde_json::to_string(run).map_err(err)?,expected,run.scope.session_id]).map_err(err)?;
        if changed != 1 {
            run.revision = expected;
            return Err("Task changed; reload before editing".into());
        }
        tx.execute(
            "INSERT INTO events(run_id,at,kind,detail) VALUES (?1,?2,?3,?4)",
            params![run.id, now(), kind, detail],
        )
        .map_err(err)?;
        tx.commit().map_err(err)?;
        Ok(())
    }
    /// Refresh only the poll time of a run that is already recorded as
    /// waiting; no body rewrite, no event row.
    pub fn touch_due(&self, id: &str, due: Option<i64>) -> Result<()> {
        self.connection()?
            .execute("UPDATE runs SET due_at=?2 WHERE id=?1", params![id, due])
            .map_err(err)?;
        Ok(())
    }

    pub fn list(&self, view: &str, session: Option<&str>, offset: u32) -> Result<Vec<Summary>> {
        self.list_scoped(view, session, None, offset, 50)
    }

    /// Filter a project's conversation IDs before taking a page. Global
    /// activity must not push that project's automations out of its overview.
    pub fn project_activity(&self, sessions: &[String], offset: u32) -> Result<Vec<Summary>> {
        self.list_scoped("projectActivity", None, Some(sessions), offset, 50)
    }

    pub(crate) fn list_with_lookahead(
        &self,
        view: &str,
        session: Option<&str>,
        offset: u32,
    ) -> Result<Vec<Summary>> {
        self.list_scoped(view, session, None, offset, 51)
    }

    fn list_scoped(
        &self,
        view: &str,
        session: Option<&str>,
        sessions: Option<&[String]>,
        offset: u32,
        limit: u32,
    ) -> Result<Vec<Summary>> {
        let sessions = sessions
            .map(serde_json::to_string)
            .transpose()
            .map_err(err)?;
        let c = self.connection()?;
        let search = view == "session" && session.is_none() && limit == 51;
        let sql = summaries_query(view, session.is_some(), search);
        let mut position = 0;
        let mut s = c.prepare(&sql).map_err(err)?;
        let result = s
            .query_map(params![session, offset, sessions, limit], |r| {
                position += 1;
                let id: String = r.get(0)?;
                // Decode only the displayed search page. An invalid record
                // still follows the normal detail/quarantine path on demand.
                let project_scope = if search && position <= 50 {
                    r.get_ref(10)?
                        .as_str()
                        .ok()
                        .and_then(|body| validated_run(&id, body).ok())
                        .map(|run| super::records::SummaryScope {
                            workspace_id: run.scope.workspace_id,
                        })
                } else {
                    None
                };
                Ok(Summary {
                    project_scope,
                    id,
                    revision: r.get(1)?,
                    name: r.get(2)?,
                    state: r.get(3)?,
                    reason: r.get(4)?,
                    created_at: r.get(5)?,
                    updated_at: r.get(6)?,
                    due_at: r.get(7)?,
                    session_id: r.get(8)?,
                    schedule_id: r.get(9)?,
                })
            })
            .map_err(err)?
            .collect::<std::result::Result<Vec<_>, _>>()
            .map_err(err)?;
        Ok(result)
    }

    pub fn ready_ids(&self, time: i64) -> Result<Vec<String>> {
        let c = self.connection()?;
        let mut s = c.prepare(&ready_sql()).map_err(err)?;
        let result = s
            .query_map([time], |r| r.get(0))
            .map_err(err)?
            .collect::<std::result::Result<Vec<_>, _>>()
            .map_err(err)?;
        Ok(result)
    }

    pub fn next_due(&self) -> Result<Option<i64>> {
        self.connection()?
            .query_row(&next_due_sql(), [], |r| r.get(0))
            .map_err(err)
    }
}

fn ready_sql() -> String {
    format!("SELECT id FROM (SELECT id,updated_at FROM runs WHERE state IN ('queued','running','waiting') AND due_at<=?1 UNION SELECT id,updated_at FROM runs INDEXED BY run_active_deadline WHERE state IN ('queued','running','waiting') AND {RUN_DEADLINE}<=?1) ORDER BY updated_at,id LIMIT 32")
}

fn next_due_sql() -> String {
    let held = super::schedules::HELD;
    format!("SELECT MIN(t) FROM (SELECT due_at t FROM runs WHERE state IN ('queued','running','waiting') UNION ALL SELECT {RUN_DEADLINE} t FROM runs INDEXED BY run_active_deadline WHERE state IN ('queued','running','waiting') UNION ALL SELECT due_at t FROM missions WHERE state IN ('queued','running','waiting','paused','stopping') UNION ALL SELECT json_extract(body,'$.deadlineAt') t FROM missions WHERE state IN ('queued','running','waiting') UNION ALL SELECT due_at t FROM discovery_runs WHERE state IN ('running','awaitingSelection','paused','stopping') UNION ALL SELECT deadline_at t FROM discovery_runs WHERE state IN ('running','awaitingSelection','paused') AND json_extract(body,'$.selectionSince') IS NULL UNION ALL SELECT next_due_at t FROM schedules s WHERE enabled=1 AND NOT {held})")
}

impl Store {
    /// One unreadable record must not keep the coordinator from starting, so
    /// each interrupted run is handled alone. Nothing here adds to a run, so a
    /// run already over its budget is still marked.
    pub fn recover(&self) -> Result<()> {
        let c = self.connection()?;
        let mut q=c.prepare("SELECT id FROM runs WHERE state NOT IN ('draft','finished','cancelled','failed','unreadable')").map_err(err)?;
        let ids = q
            .query_map([], |r| r.get::<_, String>(0))
            .map_err(err)?
            .collect::<std::result::Result<Vec<_>, _>>()
            .map_err(err)?;
        // The app was not running after this, so a lost action isn't charged for
        // the time it stayed closed.
        let stopped = self
            .preference(HEARTBEAT)
            .ok()
            .flatten()
            .and_then(|v| v.as_i64());
        for id in ids {
            let body: String = c
                .query_row("SELECT body FROM runs WHERE id=?1", [&id], |r| r.get(0))
                .map_err(err)?;
            let Some(mut run) = self.decode_run(&id, &body)? else {
                continue;
            };
            let clocks = match self.restore_group_clocks(&mut run) {
                Ok(changed) => changed,
                Err(error) => {
                    self.quarantine(
                        "run",
                        &id,
                        &format!("Could not restore the group deadline from its attempts: {error}"),
                    )?;
                    continue;
                }
            };
            if clocks {
                if matches!(run.state.as_str(), "queued" | "running" | "waiting") {
                    run.due_at = run.progress.next_wake(run.due_at);
                }
                self.write(
                    &mut run,
                    "groupClocks",
                    "Restored group deadlines from earlier attempts",
                )?;
            }
            if run.state != "cancelling"
                && !run.progress.receipts.values().any(|r| r.state == "running")
            {
                continue;
            }
            if let Err(error) = self.recover_run(run, stopped) {
                eprintln!("Interrupted automation {id} needs attention: {error}");
            }
        }
        Ok(())
    }

    fn recover_run(&self, mut run: TaskRun, stopped: Option<i64>) -> Result<()> {
        let id = &run.id;
        // A run already in attention was announced, and one owned by an automation
        // is announced by that automation when it reads the interruption.
        let announce = run.state != "attention"
            && self.mission_of(id)?.is_none()
            && self.discovery_of(id)?.is_none();
        for receipt in run.progress.receipts.values_mut() {
            if receipt.state == "running" {
                receipt.state = "unknown".into();
                receipt.finished_at = stopped.map(|t| t.max(receipt.started_at));
                receipt.error=Some("Pipeline stopped before the action outcome was recorded. Reconcile before retrying.".into());
            }
        }
        // A stop the researcher asked for stands: the run ends as stopped,
        // keeping its reason, and its Review pins are released as abandoned.
        if run.state == "cancelling" {
            run.state = "cancelled".into();
            run.due_at = None;
            return self.write(&mut run, "cancelled", "Task stopped");
        }
        run.state = "attention".into();
        run.reason = Some("Interrupted task; inspect the recorded work before continuing".into());
        self.write(&mut run, "recovery", "Task interrupted")?;
        if announce {
            self.owe_notice("tasks:notice", &run.notice())?;
        }
        Ok(())
    }
}

impl TaskRun {
    /// A run set for a planned time gets its whole deadline when it starts
    /// later, because it was approved late or Pipeline was closed then, so it
    /// cannot reach its deadline before running a step. Only a run that has
    /// not begun and still has the deadline it was prepared with moves, so
    /// this happens once. Runs started now and scheduled runs already count
    /// from their start. Returns whether the deadline moved.
    pub(crate) fn start_planned_deadline(&mut self, started: i64) -> bool {
        if self.schedule_id.is_some()
            || !self.progress.receipts.is_empty()
            || !self.progress.decisions.is_empty()
        {
            return false;
        }
        let Ok(crate::orchestration::triggers::Trigger::Once { at }) =
            serde_json::from_value(self.inputs["__trigger"].clone())
        else {
            return false;
        };
        let hours = self.chain.limits.deadline_hours as i64 * 3600;
        let deadline = at.max(started).saturating_add(hours);
        if self.deadline_at != at.saturating_add(hours) || deadline <= self.deadline_at {
            return false;
        }
        self.deadline_at = deadline;
        true
    }
}

pub(crate) fn insert_run(
    tx: &rusqlite::Transaction<'_>,
    run: &TaskRun,
    operation: &str,
    fingerprint: &str,
) -> Result<()> {
    tx.execute("INSERT INTO runs(id,operation,fingerprint,revision,state,session_id,schedule_id,due_at,updated_at,body) VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10)",params![run.id,operation,fingerprint,run.revision,run.state,run.scope.session_id,run.schedule_id,run.due_at,run.updated_at,serde_json::to_string(run).map_err(err)?]).map_err(err)?;
    tx.execute(
        "INSERT INTO events(run_id,at,kind,detail) VALUES(?1,?2,'created','Task created')",
        params![run.id, run.created_at],
    )
    .map_err(err)?;
    Ok(())
}

/// The page of task summaries for one view, newest first.
#[cfg(test)]
pub(super) fn summaries_sql(view: &str, session: bool) -> String {
    summaries_query(view, session, false)
}

fn summaries_query(view: &str, session: bool, search: bool) -> String {
    let scope_body = if search { ",r.body" } else { "" };
    // Finished runs accumulate, so their views read newest first and stop
    // at the page: `+state` keeps the planner off the state index, which
    // would validate and sort every finished run before applying LIMIT.
    // Drafts and ready runs are few, so the state index serves them.
    let predicate = match view {
        "session" => "1=1",
        "projectActivity" => "+state IN ('finished','failed','cancelled','attention')",
        "history" => "+state IN ('finished','cancelled','failed')",
        "drafts" => "state='draft'",
        "ready" => "state IN ('queued','running','waiting')",
        _ => "state NOT IN ('finished','cancelled','failed')",
    };
    // A disjunction would keep SQLite off the session index.
    let session_filter = if session {
        "session_id=?1"
    } else {
        "?1 IS NULL"
    };
    // Bodies are parsed only for the page, not for every candidate row.
    format!(
        "SELECT r.id,r.revision,json_extract(r.body,'$.name'),r.state,
        json_extract(r.body,'$.reason'),json_extract(r.body,'$.createdAt'),
        r.updated_at,r.due_at,r.session_id,r.schedule_id{scope_body} FROM (
            SELECT id FROM runs WHERE {predicate} AND state<>'unreadable' AND json_valid(body)
            AND NOT EXISTS (SELECT 1 FROM mission_children mc WHERE mc.task_id=runs.id)
            AND NOT EXISTS (SELECT 1 FROM discovery_children dc WHERE dc.task_id=runs.id)
            AND {session_filter}
            AND (?3 IS NULL OR session_id IN (SELECT value FROM json_each(?3)))
            ORDER BY updated_at DESC,id LIMIT ?4 OFFSET ?2
        ) page JOIN runs r ON r.id=page.id ORDER BY r.updated_at DESC,r.id"
    )
}

#[cfg(test)]
mod deadline_index_tests {
    use super::*;

    fn plan(s: &Store, sql: &str, bound: bool) -> String {
        let c = s.connection().unwrap();
        let mut q = c.prepare(&format!("EXPLAIN QUERY PLAN {sql}")).unwrap();
        let params: &[&dyn rusqlite::ToSql] = if bound { &[&0] } else { &[] };
        let rows = q
            .query_map(params, |r| r.get::<_, String>(3))
            .unwrap()
            .collect::<std::result::Result<Vec<_>, _>>()
            .unwrap();
        rows.join("\n")
    }

    #[test]
    fn only_valid_search_rows_get_a_project_scope() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(dir.path()).unwrap();
        let chain = Chain {
            schema_version: 1,
            name: "Scope".into(),
            description: String::new(),
            limits: Default::default(),
            steps: vec![crate::orchestration::definition::Step {
                id: "wait".into(),
                label: "Wait".into(),
                action: crate::orchestration::definition::Action::Delay { seconds: 30 },
            }],
        };
        let run = store
            .create(
                "search-test",
                chain,
                Scope {
                    workspace_id: Some("project".into()),
                    ..Default::default()
                },
                serde_json::json!({}),
                now() + 60,
                true,
            )
            .unwrap();
        let page = || {
            store
                .list_with_lookahead("session", None, 0)
                .unwrap()
                .remove(0)
        };
        assert_eq!(
            page().project_scope.unwrap().workspace_id,
            run.scope.workspace_id
        );
        assert!(store.list("session", None, 0).unwrap()[0]
            .project_scope
            .is_none());
        store
            .connection()
            .unwrap()
            .execute(
                "UPDATE runs SET body=json_set(body,'$.id','wrong') WHERE id=?1",
                [&run.id],
            )
            .unwrap();
        assert!(page().project_scope.is_none());
        assert!(store.get(&run.id).is_err());
    }

    #[test]
    fn run_deadlines_are_read_from_their_index() {
        let temp = tempfile::tempdir().unwrap();
        let s = Store::open(temp.path()).unwrap();
        let ready = plan(&s, &ready_sql(), true);
        assert!(ready.contains("run_active_deadline"), "{ready}");
        assert!(!ready.contains("SCAN runs"), "{ready}");
        let due = plan(&s, &next_due_sql(), false);
        assert!(due.contains("COVERING INDEX run_active_deadline"), "{due}");
        // The indexed expression gives what the body says.
        let step = crate::orchestration::definition::Step {
            id: "wait".into(),
            label: "Wait".into(),
            action: crate::orchestration::definition::Action::Delay { seconds: 60 },
        };
        let chain = Chain {
            schema_version: 1,
            name: "Deadline".into(),
            description: String::new(),
            limits: Default::default(),
            steps: vec![step],
        };
        let mut run = s
            .create(
                "deadline",
                chain,
                Scope::default(),
                serde_json::json!({}),
                now() + 3600,
                true,
            )
            .unwrap();
        run.deadline_at = now() - 1;
        run.due_at = None;
        s.write(&mut run, "deadline", "Deadline passed").unwrap();
        assert_eq!(s.ready_ids(now()).unwrap(), [run.id.clone()]);
        assert!(s.next_due().unwrap().is_some_and(|t| t <= now()));
    }
}
