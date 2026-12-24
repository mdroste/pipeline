//! Event schedules: what happened in a project, held until it settles.
//!
//! A notice an event schedule waits for joins the schedule's waiting event.
//! The first one sets the schedule due when its settle window ends, and
//! `fire_schedules` then starts one run with the waiting event as its `event`
//! input, as it starts any due schedule. So the events inside one window start
//! one run, runs never overlap, and events during a run wait for it to end. A
//! paused schedule takes nothing. Notices exist only while Pipeline is open, so
//! nothing that happened while it was closed is replayed.
//!
//! What a schedule's own runs did never starts it again: a build or run from
//! one of its runs' conversations, or files last modified while any of its
//! runs was in progress. A folder check can first see a run's last writes after
//! the next run has started, so every run that could have made a notice's
//! changes counts, not only the latest.
use super::schedules::{schedule_row, ScheduleRow};
use super::{err, Result, Schedule, Scope, Store};
use crate::orchestration::triggers::{EventKind, PendingEvent, ProjectNotice, Trigger};
use rusqlite::params;

/// An event schedule watches the project its conversation is in.
pub(super) fn in_project(trigger: &Trigger, scope: &Scope) -> Result<()> {
    if matches!(trigger, Trigger::Event { .. }) && scope.workspace_id.is_none() {
        return Err(
            "Choose a conversation in a project to start when something happens there".into(),
        );
    }
    Ok(())
}

impl Store {
    /// The projects whose files an enabled schedule, or a maintenance
    /// investigation that has not ended, waits for.
    pub fn watched_projects(&self) -> Result<Vec<String>> {
        let c = self.connection()?;
        let mut q = c
            .prepare("SELECT workspace_id project FROM missions WHERE state IN ('queued','running','waiting','paused','attention') AND json_valid(body) AND json_extract(body,'$.definition.mode')='maintenance' UNION SELECT json_extract(body,'$.scope.workspaceId') FROM schedules WHERE enabled=1 AND json_valid(body) AND json_extract(body,'$.trigger.kind')='event' AND json_extract(body,'$.trigger.on.event')='files' AND json_extract(body,'$.scope.workspaceId') IS NOT NULL AND id NOT IN (SELECT id FROM damaged_records WHERE kind='schedule') ORDER BY project LIMIT 1000")
            .map_err(err)?;
        let projects = q.query_map([], |r| r.get(0)).map_err(err)?;
        projects.collect::<std::result::Result<_, _>>().map_err(err)
    }

    /// Adds `notice` to each enabled event schedule in its project that waits
    /// for it. Returns how many took it.
    pub fn take_project_event(&self, notice: &ProjectNotice, time: i64) -> Result<usize> {
        let rows = {
            let c = self.connection()?;
            let mut q = c
                .prepare(
                    "SELECT id,revision,next_due_at,enabled,body FROM schedules WHERE enabled=1 AND json_valid(body) AND json_extract(body,'$.trigger.kind')='event' AND json_extract(body,'$.scope.workspaceId')=?1 AND id NOT IN (SELECT id FROM damaged_records WHERE kind='schedule') ORDER BY id LIMIT 1000",
                )
                .map_err(err)?;
            let rows = q
                .query_map([&notice.workspace_id], schedule_row)
                .map_err(err)?
                .collect::<std::result::Result<Vec<_>, _>>()
                .map_err(err)?;
            rows
        };
        let mut taken = 0;
        for row in rows {
            let Some(schedule) = self.decode_schedule(&row)? else {
                continue;
            };
            if let Some(matched) = self.wanted(&schedule, notice)? {
                taken += usize::from(self.hold(&row, schedule, &matched, time)?);
            }
        }
        Ok(taken)
    }

    /// `notice` without the files saved before `since`, in seconds, or while one
    /// of an automation's `own` runs was at work.
    pub(in crate::orchestration) fn new_files(
        &self,
        notice: &ProjectNotice,
        since: i64,
        own: &[(u64, u64)],
    ) -> ProjectNotice {
        // A persisted inventory can span a shutdown, or be older than the
        // automation. On that first scan only, retain what was provably written
        // since. A missing path carries no deletion time, so it becomes part of
        // the baseline.
        let mut files = notice.clone();
        let since = self
            .opened_ms
            .max((since.max(0) as u64).saturating_mul(1000));
        if files.scan_from_ms.is_some_and(|start| start < since) {
            files
                .paths
                .retain(|path| files.modified_ms.get(path).is_some_and(|at| *at >= since));
        }
        for (from, to) in own {
            files = files.outside(*from, *to);
        }
        files
    }

    /// When a mission's actions that ended at or after `since_ms`, or are still
    /// open, were at work.
    pub(in crate::orchestration) fn mission_windows(
        &self,
        mission: &str,
        since_ms: u64,
    ) -> Result<Vec<(u64, u64)>> {
        let c = self.connection()?;
        let q = c
            .prepare(&format!("SELECT json_extract(body,'$.createdAt'),CASE WHEN {OPEN} THEN NULL ELSE updated_at END FROM runs JOIN mission_children ON task_id=id WHERE mission_id=?1 AND ({OPEN} OR updated_at>=?2) ORDER BY updated_at DESC LIMIT {OWN_RUNS}"))
            .map_err(err)?;
        windows(q, mission, since_ms)
    }

    /// The part of `notice` that `schedule` waits for, without what its own
    /// runs did.
    fn wanted(&self, schedule: &Schedule, notice: &ProjectNotice) -> Result<Option<ProjectNotice>> {
        let Trigger::Event { on, .. } = &schedule.trigger else {
            return Ok(None);
        };
        if on.kind() != notice.kind {
            return Ok(None);
        }
        let c = self.connection()?;
        if let Some(session) = &notice.session_id {
            // Each run of a schedule works in a conversation made for it.
            let own: bool = c
                .query_row(
                    "SELECT EXISTS(SELECT 1 FROM runs WHERE schedule_id=?1 AND json_valid(body) AND json_extract(body,'$.progress.occurrenceSession')=?2)",
                    params![schedule.id, session],
                    |r| r.get(0),
                )
                .map_err(err)?;
            if own {
                return Ok(None);
            }
        }
        if notice.kind == EventKind::Files {
            let own = own_runs(&c, &schedule.id, notice.earliest_ms())?;
            let since = schedule.waiting_since.unwrap_or(0);
            return Ok(on.matched(&self.new_files(notice, since, &own)));
        }
        Ok(on.matched(notice))
    }

    /// Saves `matched` as part of the schedule's waiting event. The first
    /// event sets when the waiting ends.
    fn hold(
        &self,
        row: &ScheduleRow,
        mut schedule: Schedule,
        matched: &ProjectNotice,
        time: i64,
    ) -> Result<bool> {
        let Trigger::Event { settle_seconds, .. } = schedule.trigger else {
            return Ok(false);
        };
        match &mut schedule.pending_event {
            Some(pending) => pending.absorb(matched),
            None => schedule.pending_event = Some(PendingEvent::new(matched)),
        }
        if schedule.next_due_at.is_none() {
            schedule.next_due_at = Some(time.saturating_add(settle_seconds as i64));
        }
        // Every writer holds the coordinator's gate, so the row is as it was
        // read; the conditions only keep a stray writer's change from being lost.
        let changed = self
            .connection()?
            .execute(
                "UPDATE schedules SET next_due_at=?2,body=?3 WHERE id=?1 AND revision=?4 AND enabled=1 AND body=?5",
                params![
                    schedule.id,
                    schedule.next_due_at,
                    serde_json::to_string(&schedule).map_err(err)?,
                    row.revision,
                    row.body
                ],
            )
            .map_err(err)?;
        Ok(changed == 1)
    }
}

/// Runs that could have made a notice's changes. Runs of one schedule never
/// overlap and only those still open or ended since the notice's observation
/// interval began qualify, so the list stays short.
const OWN_RUNS: usize = 32;

/// When the schedule's runs that ended at or after `since_ms`, or are still
/// open, were at work, in milliseconds since 1970: each from its start until it
/// ended or stopped for you, or open-ended while it runs. A run the researcher
/// deleted left its times on its occurrence. Newest first.
fn own_runs(c: &rusqlite::Connection, schedule: &str, since_ms: u64) -> Result<Vec<(u64, u64)>> {
    let q = c
        .prepare(&format!(
            "SELECT json_extract(body,'$.createdAt'),CASE WHEN {OPEN} THEN NULL ELSE updated_at END,updated_at last,id FROM runs WHERE schedule_id=?1 AND ({OPEN} OR updated_at>=?2)
            UNION ALL SELECT json_extract(ran,'$[0]'),json_extract(ran,'$[1]'),json_extract(ran,'$[1]'),'' FROM (SELECT CASE WHEN json_valid(disposition) THEN json_extract(disposition,'$.ran') END ran FROM occurrences WHERE schedule_id=?1 AND run_id IS NULL) WHERE json_extract(ran,'$[1]')>=?2
            ORDER BY last DESC,id DESC LIMIT {OWN_RUNS}"
        ))
        .map_err(err)?;
    windows(q, schedule, since_ms)
}

/// Reads when each run was at work from a query for its start and its end.
fn windows(mut q: rusqlite::Statement<'_>, owner: &str, since_ms: u64) -> Result<Vec<(u64, u64)>> {
    let ms = |seconds: i64| u64::try_from(seconds).unwrap_or(0).saturating_mul(1000);
    // A run saved at second `s` ended by `s * 1000 + 999` ms.
    let since = i64::try_from(since_ms / 1000).unwrap_or(i64::MAX);
    let rows = q
        .query_map(params![owner, since], |r| {
            let start: Option<i64> = r.get(0)?;
            let end: Option<i64> = r.get(1)?;
            // Times are saved in whole seconds; the last one covers all of it.
            let end = end.map_or(u64::MAX, |end| ms(end).saturating_add(999));
            Ok(start.map(|start| (ms(start), end)))
        })
        .map_err(err)?;
    let mut windows = Vec::new();
    for row in rows {
        windows.extend(row.map_err(err)?);
    }
    Ok(windows)
}

/// Whether a run is still at work. One that was paused, or that needs you, is
/// while a step it had started has not ended.
const OPEN: &str = "(state IN ('queued','running','waiting','cancelling','stopping') OR (state IN ('paused','attention') AND EXISTS(SELECT 1 FROM json_each(CASE WHEN json_valid(body) THEN body ELSE '{}' END,'$.progress.receipts') j WHERE json_extract(j.value,'$.state')='running')))";
