//! What happens in a project, for **Project maintenance**.
//!
//! Maintenance follows its whole project. A finished build or run, changed files
//! and new commits reach it as the notices event schedules match, and one that
//! waits for a change goes back to its planner. What the investigation itself did
//! never wakes it: a build or run from one of its conversations, or a file
//! written while one of its actions was at work.
use super::model::{Disposition, Mission, Mode, Phase};
use super::storage;
use crate::orchestration::store::{err, now, Result, Store};
use crate::orchestration::triggers::{
    EventKind, EventMatch, ProjectNotice, DEFAULT_SETTLE_SECONDS,
};
use serde_json::json;

/// Changed files one record names.
const LISTED: usize = 20;
/// Records a mission keeps; the newest matter most.
pub(super) const KEPT: usize = 32;

impl Mission {
    /// Whether a change in the project can end this mission's wait for one.
    pub fn tracks_changes(&self) -> bool {
        self.definition.mode == Mode::Maintenance || !self.definition.policy.monitor_ids.is_empty()
    }
}

/// Records `notice` for each maintenance investigation in its project. Returns
/// those that took it.
pub(crate) fn take_project_event(s: &Store, notice: &ProjectNotice) -> Result<Vec<Mission>> {
    let ids = {
        let c = s.connection()?;
        let mut q = c
            .prepare("SELECT id FROM missions WHERE workspace_id=?1 AND state IN ('queued','running','waiting','paused','attention') AND json_valid(body) AND json_extract(body,'$.definition.mode')='maintenance' ORDER BY id LIMIT 50")
            .map_err(err)?;
        let ids = q
            .query_map([&notice.workspace_id], |r| r.get::<_, String>(0))
            .map_err(err)?
            .collect::<std::result::Result<Vec<_>, _>>()
            .map_err(err)?;
        ids
    };
    let mut taken = Vec::new();
    for id in ids {
        let mut m = storage::get(s, &id)?;
        let Some(event) = others(s, &m, notice)? else {
            continue;
        };
        m.changes.push(json!({
            "event": event.kind,
            "summary": event.summary,
            "paths": event.paths.iter().take(LISTED).collect::<Vec<_>>(),
            "at": event.at,
        }));
        let extra = m.changes.len().saturating_sub(KEPT);
        m.changes.drain(..extra);
        m.watch_epoch = m.watch_epoch.saturating_add(1);
        let waits = m.state == "waiting"
            && m.rounds
                .last()
                .is_some_and(|r| r.plan.disposition == Disposition::WaitForChange);
        if waits {
            m.state = "queued".into();
            m.phase = Phase::Plan;
            m.reason = format!("{}; reassessing the agenda", event.summary);
            // A burst, such as a build and the files it wrote, gets one plan.
            m.due_at = Some(now() + DEFAULT_SETTLE_SECONDS as i64);
        }
        storage::save(s, &mut m, "projectChange", &event.summary)?;
        taken.push(m);
    }
    Ok(taken)
}

/// The part of `notice` this mission did not cause, with a summary.
fn others(s: &Store, m: &Mission, notice: &ProjectNotice) -> Result<Option<ProjectNotice>> {
    let scopes = [&m.scope, &m.planner_scope, &m.challenger_scope];
    if notice.session_id.is_some() && scopes.iter().any(|s| s.session_id == notice.session_id) {
        return Ok(None);
    }
    if notice.kind != EventKind::Files {
        return Ok(Some(notice.clone()));
    }
    let own = s.mission_windows(&m.id, notice.earliest_ms())?;
    let every = EventMatch::Files {
        pattern: "**".into(),
    };
    Ok(every.matched(&s.new_files(notice, m.created_at, &own)))
}
