//! Durable portfolio research, dispatched exclusively through the existing task adapters.
//!
//! Workspace owns the role conversations (`workbench::discovery`), and this module
//! never reads the Workspace store. Roles use the discovery permission profiles
//! with network off and approval policy `never`, so a request beyond their scope
//! is declined rather than shown to the researcher. Referees see the research
//! record and a frozen manuscript version, never the author's chat or proposal
//! scores. Role grants are revoked when the run ends.
pub(crate) mod activity;
mod artifacts;
mod assessment;
pub mod budget;
mod bundle;
use artifacts::{check_artifacts, consume, materialize, Rejection};
pub mod commands;
mod engine;
mod export;
pub mod model;
mod prompts;
#[cfg(any(test, all(feature = "e2e", debug_assertions)))]
pub(crate) mod qualification;
pub(crate) mod storage;
#[cfg(test)]
mod tests;
mod validate;

use super::{
    adapters,
    definition::{Action, Binding, Chain, Limits, Step},
    store::{self, now, Result, TaskRun},
    Coordinator,
};
use crate::workbench::{discovery as workspace, missions as research, runtime::run_store};
use model::*;
use serde_json::{json, Value};
use std::{collections::BTreeMap, sync::Arc};
use tauri::Emitter;

/// How long an interrupted turn gets to stop, and how often it is checked.
const SETTLE_SECS: i64 = 300;
const SETTLE_POLL_SECS: i64 = 5;
const SETTLING: &str = "Waiting for the interrupted step to stop";

fn notice_transition(previous: &str, state: &str) -> bool {
    previous != state
        && matches!(
            state,
            "awaitingSelection"
                | "waiting"
                | "attention"
                | "blocked"
                | "exhausted"
                | "failed"
                | "completed"
                | "partial"
        )
}
fn notify(c: &Coordinator, r: &Run, previous: &str) {
    c.notify();
    if let Some(app) = &c.app {
        let _ = app.emit("discovery:changed", json!({"id":r.id,"state":r.state}));
    }
    if notice_transition(previous, &r.state) {
        c.announce(
            "discovery:notice",
            json!({"id":r.id,"state":r.state,"revision":r.revision}),
        );
    }
}
async fn save(
    c: &Coordinator,
    p: &mut Portfolio,
    kind: &str,
    adopted: Option<String>,
) -> Result<()> {
    let mut copy = p.clone();
    let kind = kind.to_string();
    let (stored, previous) = c
        .db(move |s| {
            let previous = storage::get(&s, &copy.run.id)?.state;
            storage::save(&s, &mut copy, &kind, adopted.as_deref())?;
            Ok((copy, previous))
        })
        .await?;
    *p = stored;
    notify(c, &p.run, &previous);
    Ok(())
}
/// Only the next poll time changed: no revision, event or rewritten records.
async fn touch(c: &Coordinator, p: &Portfolio) -> Result<()> {
    let id = p.run.id.clone();
    let due = p.run.due_at;
    c.db(move |s| storage::touch_due(&s, &id, due)).await
}
pub(crate) async fn tick(c: &Arc<Coordinator>) -> Result<()> {
    let ids = c.db(|s| storage::due(&s)).await?;
    let mut outcome = Ok(());
    for id in ids {
        if let Err(error) = tick_run(c, &id).await {
            // A run that can't record even its failure waits on its own.
            let retry = Some(now() + store::RECORD_RETRY_SECS);
            let _ = c.db(move |s| storage::touch_due(&s, &id, retry)).await;
            outcome = outcome.and(Err(error));
        }
    }
    outcome
}
async fn tick_run(c: &Arc<Coordinator>, id: &str) -> Result<()> {
    let run_id = id.to_string();
    // Polling a live child is bookkeeping, not a rejected research action.
    // Keep failures here outside advance's semantic-failure recovery: tick
    // reschedules them without cancelling the child or revoking its grants.
    // It reads only the run row; the portfolio is loaded only to advance.
    let run = c.db(move |s| storage::get(&s, &run_id)).await?;
    if !run.terminal() && !(run.deadline_passed() && run.state != "stopping") {
        if let Some(child) = run.active_child.clone() {
            let child = c.db(move |s| s.get(&child)).await?;
            if !["finished", "attention", "failed", "cancelled"].contains(&child.state.as_str()) {
                let (id, due) = (run.id.clone(), Some(now() + 60));
                return c.db(move |s| storage::touch_due(&s, &id, due)).await;
            }
        }
    }
    let id = id.to_string();
    let mut p = c.db(move |s| storage::load(&s, &id)).await?;
    if let Err(e) = advance(c, &mut p).await {
        // A rejected capture or database transaction must not become the
        // basis for recovery. Retain the last committed portfolio.
        let id = p.run.id.clone();
        p = c.db(move |s| storage::load(&s, &id)).await?;
        let child = match p.run.active_child.clone() {
            Some(id) => Some(c.db(move |s| s.get(&id)).await?),
            None => None,
        };
        // Only an action that is still running is terminal. A turn still
        // settling is waited for, and anything else, including a turn the
        // app lost in a restart, is recoverable through Retry. Nothing is
        // resubmitted without that choice.
        let running = match &child {
            Some(child) => child_turn_running(child).await,
            None => false,
        };
        let state = match (failure_state(child.as_ref(), running), &child) {
            ("settling", Some(child)) if child.updated_at + SETTLE_SECS <= now() => "attention",
            (state, _) => state,
        };
        if state == "settling" {
            p.run.due_at = Some(now() + SETTLE_POLL_SECS);
            if p.run.reason == SETTLING {
                return touch(c, &p).await;
            }
            p.run.reason = SETTLING.into();
            return save(c, &mut p, state, None).await;
        }
        // A run that couldn't be ended at its deadline is tried again later, and
        // says so once.
        let again = p
            .run
            .deadline_passed()
            .then(|| now() + store::RECORD_RETRY_SECS);
        if state == "attention" && p.run.state == state && p.run.reason == e {
            p.run.due_at = again;
            return touch(c, &p).await;
        }
        p.run.reason = e;
        if state == "blocked" {
            if let Some(id) = p.run.active_child.clone() {
                super::missions::stop_child(c, &id).await?;
                p.run.state = "stopping".into();
                p.run.stop_outcome = Some("blocked".into());
                p.run.due_at = Some(now() + 2);
            } else {
                p.run.state = "blocked".into();
                p.run.due_at = None;
            }
        } else {
            p.run.state = "attention".into();
            p.run.due_at = again;
        }
        save(c, &mut p, state, None).await?;
    }
    if p.run.terminal() {
        let id = p.run.id.clone();
        run_store(move |s| workspace::revoke(&s, &id))
            .await
            .map_err(|e| e.message)?;
    }
    Ok(())
}
/// A failure while the child's action is genuinely still running is terminal.
/// A turn that outlived its action, as an interrupted turn does while it stops
/// after a time limit, is left to settle. Otherwise the run needs attention and
/// may be retried once the researcher has reviewed the conversation. An unknown
/// receipt is not enough to end a run, because a restart leaves one behind for
/// a turn that died with the app.
fn failure_state(child: Option<&TaskRun>, turn_running: bool) -> &'static str {
    let dispatched = child.is_some_and(|child| {
        child
            .progress
            .receipts
            .values()
            .any(|r| r.state == "running")
    });
    if dispatched {
        "blocked"
    } else if turn_running {
        "settling"
    } else {
        "attention"
    }
}

/// Whether a turn behind an unknown receipt still has a live owner.
async fn child_turn_running(child: &TaskRun) -> bool {
    let Some(session) = child.scope.session_id.clone() else {
        return false;
    };
    let operations: Vec<_> = child
        .progress
        .receipts
        .values()
        .filter(|r| r.state == "unknown")
        .map(|r| format!("task-{}", r.operation))
        .collect();
    run_store(move |s| {
        for operation in &operations {
            if crate::workbench::tasks::turn_running(&s, &session, operation)? {
                return Ok(true);
            }
        }
        Ok(false)
    })
    .await
    .unwrap_or(false)
}

/// Reclaims the folder of a finished child's single-use role. The source
/// conversation and every paper's role, read-only ones included, keep serving
/// later steps. A folder left behind here is still removed when the run ends.
async fn release_action_role(p: &Portfolio, child: &TaskRun) {
    let Some(session) = child.scope.session_id.clone() else {
        return;
    };
    let shared = p.run.source_scope.session_id.as_ref() == Some(&session)
        || p.papers.iter().any(|paper| {
            paper
                .scope
                .as_ref()
                .and_then(|scope| scope.session_id.as_ref())
                == Some(&session)
        });
    if !shared {
        let _ = run_store(move |s| workspace::release_role(&s, &session)).await;
    }
}

fn account(p: &mut Portfolio, child: &TaskRun) {
    // A turn lost in a restart only ends when the app reopens. No action can
    // outlast its timeout, so the time the app was closed is not charged.
    let timeout = u64::from(child.chain.limits.action_timeout_secs);
    p.run.active_seconds = p.run.active_seconds.saturating_add(
        child
            .progress
            .receipts
            .values()
            .map(|r| {
                (r.finished_at
                    .unwrap_or(now())
                    .saturating_sub(r.started_at)
                    .max(0) as u64)
                    .min(timeout)
            })
            .sum::<u64>(),
    );
    if let Some(index) = p.run.phase.paper() {
        if let Some(paper) = p.papers.get_mut(index) {
            if paper.scope.as_ref().and_then(|s| s.session_id.as_ref())
                == child.scope.session_id.as_ref()
            {
                paper.scope = Some(child.scope.clone());
            }
        }
    }
    p.run.active_child = None;
    p.run.active_scope = None;
}
const REJECTED: &str = "Research response could not be adopted: ";
/// Only a completed, journaled model response may receive a bounded repair turn.
/// After that the run waits for the researcher, who can retry it. A reply that
/// can't be used ends a turn, never the work recorded so far.
fn reject_response(p: &mut Portfolio, child: &TaskRun, e: String) {
    account(p, child);
    if p.run.repairs < 2
        && !matches!(
            p.run.phase,
            Phase::Brainstorm
                | Phase::Acquire { .. }
                | Phase::ExternalReview { .. }
                | Phase::Deliver
        )
    {
        p.run.repairs += 1;
        p.run.reason = format!("Repair the response contract: {e}");
        p.run.due_at = Some(now());
    } else {
        p.run.state = "attention".into();
        p.run.reason = format!("{REJECTED}{e}");
        p.run.due_at = None;
    }
}

async fn advance(c: &Arc<Coordinator>, p: &mut Portfolio) -> Result<()> {
    if p.run.terminal() {
        return Ok(());
    }
    if p.run.state == "awaitingSelection" && p.run.selection_since.is_none() {
        // Saved before the clock stopped during selection.
        p.run.selection_since = Some(p.run.updated_at);
        return save(c, p, "selectionClock", None).await;
    }
    if p.run.deadline_passed() && p.run.state != "stopping" {
        p.run.reason = if p.run.state == "attention" {
            format!(
                "The time limit passed while this run needed you; all recorded work is retained. It had stopped because: {}",
                p.run.reason
            )
        } else {
            "Elapsed research deadline reached; all recorded work is retained".into()
        };
        if let Some(id) = p.run.active_child.clone() {
            super::missions::stop_child(c, &id).await?;
            p.run.state = "stopping".into();
            p.run.stop_outcome = Some("exhausted".into());
            p.run.due_at = Some(now() + 2);
        } else {
            p.run.state = "exhausted".into();
            p.run.due_at = None;
        }
        return save(c, p, "deadline", None).await;
    }
    if let Some(id) = p.run.active_child.clone() {
        let child = c.db(move |s| s.get(&id)).await?;
        if ["finished", "attention", "failed", "cancelled"].contains(&child.state.as_str()) {
            if p.run.state == "stopping" {
                account(p, &child);
                p.run.state = p.run.stop_outcome.clone().unwrap_or("cancelled".into());
                p.run.due_at = None;
                return save(c, p, "stopped", Some(child.id)).await;
            }
            let mut child = child;
            let mut oversized = None;
            if child.state != "finished" {
                // A lost acknowledgement can contain completed work. Reconcile, never resubmit.
                let mut recovered = c.recover_child(&child).await?;
                // Saving a recovered child wakes this run, which bumps its
                // revision. Nothing in `p` has changed yet, so re-read the row.
                let id = p.run.id.clone();
                p.run = c.db(move |s| storage::get(&s, &id)).await?;
                if recovered
                    .progress
                    .receipts
                    .values()
                    .all(|r| r.state == "completed")
                    && !recovered.progress.receipts.is_empty()
                {
                    recovered.state = "queued".into();
                    recovered.due_at = Some(now());
                    c.save(
                        &mut recovered,
                        "reconciled",
                        "Adopted the recorded result without replaying it",
                    )
                    .await?;
                    return Ok(());
                }
                // A turn that finished with a reply too long to use is a
                // response like any other, so it gets the same repair.
                oversized = recovered.progress.receipts.values().find_map(|r| {
                    r.output
                        .as_ref()
                        .filter(|v| adapters::oversized_reply(v))
                        .and(r.error.clone())
                });
                if oversized.is_none() {
                    // The recovered receipt says why; the child's own reason
                    // can predate that, as it does after a restart.
                    let cause = recovered
                        .progress
                        .receipts
                        .values()
                        .find(|r| r.state == "failed")
                        .and_then(|r| r.error.as_deref())
                        .or(child.reason.as_deref())
                        .unwrap_or("A research action did not finish");
                    let cause = cause.trim_end_matches('.');
                    return Err(format!("{cause}. This step was not sent again."));
                }
                child = recovered;
            }
            let paused = p.run.state == "paused";
            if let Some(e) = oversized {
                reject_response(p, &child, e);
            } else {
                let output = child
                    .progress
                    .outputs
                    .get("action")
                    .ok_or("Completed research action omitted its output")?
                    .clone();
                let mut next = p.clone();
                match consume(c, &mut next, &child, &output).await {
                    Ok(()) => {
                        account(&mut next, &child);
                        *p = next;
                    }
                    Err(Rejection::Response(e)) => reject_response(p, &child, e),
                    // The reply may be fine, so it costs no repair. The child
                    // stays active, and Retry reads the same reply again.
                    Err(Rejection::Host(e)) => {
                        return Err(format!(
                            "Pipeline could not save this step's files: {e}. The reply is kept; choose Retry to save it again."
                        ))
                    }
                }
            }
            if paused && !p.run.terminal() && p.run.state != "attention" {
                p.run.state = "paused".into();
                p.run.due_at = None;
            }
            save(c, p, "adopted", Some(child.id.clone())).await?;
            release_action_role(p, &child).await;
        } else {
            p.run.due_at = Some(now() + 60);
            return touch(c, p).await;
        }
    }
    if p.run.state == "awaitingSelection" && p.run.due_at.is_some() {
        // Nothing happens here until the researcher chooses.
        p.run.due_at = None;
        return touch(c, p).await;
    }
    if p.run.state != "running" {
        return Ok(());
    }
    if p.run.actions_reserved.saturating_add(p.run.action_cost()) > p.run.definition.max_actions
        || p.run.active_seconds + 30 > p.run.definition.active_seconds
    {
        p.run.state = "exhausted".into();
        p.run.reason =
            "Research budget reached; recorded papers, reviews and other work remain available"
                .into();
        p.run.due_at = None;
        return save(c, p, "budget", None).await;
    }
    if p.run.catalog_revision != crate::auto_review::catalog_revision() {
        return Err("The research specialist catalog changed; start a new automation using the retained work".into());
    }
    let phase = p.run.phase.clone();
    let writer = matches!(phase, Phase::Research { .. } | Phase::Draft { .. })
        && p.run.definition.allow_computation;
    let persistent = matches!(phase, Phase::Research { .. } | Phase::Draft { .. });
    let source = p.run.source_scope.clone();
    let expected = p.run.source_authority.clone();
    // Research context moves during a long run, so later steps use the
    // refreshed scope rather than the one saved when the run began.
    p.run.source_scope = run_store(move |s| research::refresh_source_scope(&s, &source, &expected))
        .await
        .map_err(|e| e.message)?;
    let scope = if let Some(index) = phase.paper().filter(|_| persistent) {
        if let (Some(scope), Some(fp)) = (&p.papers[index].scope, &p.papers[index].authority) {
            let scope = scope.clone();
            let fp = fp.clone();
            run_store(move |s| research::refresh_scope(&s, &scope, &fp))
                .await
                .map_err(|e| e.message)?
        } else {
            let source = p.run.source_scope.clone();
            let id = p.run.id.clone();
            let deadline = p.run.deadline_at;
            let role = format!("paper-{}", p.papers[index].candidate_id);
            let (scope, fp) =
                run_store(move |s| workspace::role(&s, &source, &id, &role, writer, deadline))
                    .await
                    .map_err(|e| e.message)?;
            materialize(c, &scope, &p.run.input_artifacts).await?;
            p.papers[index]
                .evidence
                .extend(p.run.input_artifacts.clone());
            p.papers[index].scope = Some(scope.clone());
            p.papers[index].authority = Some(fp);
            scope
        }
    } else if matches!(
        phase,
        Phase::Acquire { .. } | Phase::ExternalReview { .. } | Phase::Deliver
    ) {
        p.run.source_scope.clone()
    } else {
        let source = p.run.source_scope.clone();
        let id = p.run.id.clone();
        let deadline = p.run.deadline_at;
        let role = format!("action-{}", p.run.actions_reserved);
        run_store(move |s| workspace::role(&s, &source, &id, &role, false, deadline))
            .await
            .map_err(|e| e.message)?
            .0
    };
    if phase.paper().is_none()
        && !matches!(
            phase,
            Phase::Acquire { .. } | Phase::ExternalReview { .. } | Phase::Deliver
        )
    {
        materialize(c, &scope, &p.run.input_artifacts).await?;
    }
    if phase.reviewer() {
        if let Some(index) = phase.paper() {
            // Fits the per-action limit by construction; the prompt names
            // whatever was left out.
            materialize(c, &scope, &bundle::for_paper(p, index).files).await?;
        }
    }
    let action = match phase {
        Phase::Acquire { index } => Action::LiteratureLookup {
            query: p
                .run
                .orientation
                .as_ref()
                .ok_or("Orientation missing")?
                .literature_queries[index]
                .clone(),
        },
        Phase::ExternalReview { paper } => Action::Review {
            profile_id: p
                .run
                .definition
                .review_profile_id
                .clone()
                .ok_or("Review profile missing")?,
            input: Binding::Literal {
                value: p.papers[paper]
                    .versions
                    .last()
                    .and_then(|v| v.artifacts.get("paper.md"))
                    .ok_or("Paper snapshot missing")?
                    .clone(),
            },
            interpretation: "document".into(),
            variables: BTreeMap::new(),
        },
        Phase::Deliver => Action::Deliver {
            input: Binding::Literal {
                value: export::delivery(p),
            },
        },
        _ => Action::Workspace {
            prompt: prompts::prompt(p)?,
            model: if phase.reviewer() {
                p.run.definition.reviewer_model.clone()
            } else {
                p.run.definition.author_model.clone()
            },
            effort: None,
        },
    };
    let timeout = u64::from(p.run.definition.action_timeout_seconds).min(
        p.run
            .definition
            .active_seconds
            .saturating_sub(p.run.active_seconds),
    ) as u32;
    let name = format!("Research discovery · {}", export::phase_name(&p.run.phase));
    let chain = Chain {
        schema_version: 1,
        name: name.clone(),
        description: CONTRACT.into(),
        steps: vec![Step {
            id: "action".into(),
            label: name,
            action,
        }],
        limits: Limits {
            max_api_cost_cents: p.run.definition.max_api_cost_cents,
            max_actions: 1,
            deadline_hours: p.run.definition.deadline_hours,
            action_timeout_secs: timeout,
        },
    };
    let mut copy = p.clone();
    *p = c
        .db(move |s| {
            storage::admit(&s, &mut copy, chain, scope)?;
            Ok(copy)
        })
        .await?;
    notify(c, &p.run, &p.run.state);
    Ok(())
}

#[cfg(test)]
#[test]
fn discovery_notices_only_cover_actionable_transitions() {
    for state in [
        "awaitingSelection",
        "waiting",
        "blocked",
        "exhausted",
        "failed",
        "completed",
        "partial",
    ] {
        assert!(notice_transition("running", state));
        assert!(!notice_transition(state, state));
    }
    for state in ["running", "paused", "cancelled", "stopping"] {
        assert!(!notice_transition("running", state));
    }
}
