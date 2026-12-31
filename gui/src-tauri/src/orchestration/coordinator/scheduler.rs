//! Ordered scheduling, admission, durable receipts and worker dispatch.
use super::{retries, Coordinator};
use crate::orchestration::adapters::execute;
use crate::orchestration::definition::Action;
use crate::orchestration::state::{Advance, Progress, Ready, Receipt, TIME_LIMIT_REACHED};
use crate::orchestration::store::{err, now, Result, TaskRun};
use crate::orchestration::{adapters, discovery, missions, state, store};
use serde_json::json;
use std::collections::HashMap;
use std::sync::{atomic::Ordering, Arc};
use tauri::Emitter;
use tokio::sync::watch;

/// A conversation step takes its own conversation's slot: two steps in one
/// conversation take turns, and steps in different conversations run side by
/// side, beside any composer turn elsewhere.
pub(in crate::orchestration) fn conversation_kind(scope: &store::Scope) -> String {
    match &scope.session_id {
        Some(session) => format!("workspace:{session}"),
        None => "workspace".into(),
    }
}

/// Runs one action until it ends, its parent stops it, or its time runs out.
/// The action stops the same way in the last two cases, so only this envelope
/// can say which one happened.
pub(in crate::orchestration) async fn time_limited<F>(
    timeout: std::time::Duration,
    mut parent_stop: watch::Receiver<bool>,
    action: impl FnOnce(watch::Receiver<bool>) -> F,
) -> Result<serde_json::Value>
where
    F: std::future::Future<Output = Result<serde_json::Value>>,
{
    if *parent_stop.borrow() {
        return Err("Task stopped before dispatch".into());
    }
    if timeout.is_zero() {
        return Err(TIME_LIMIT_REACHED.into());
    }
    let (stop, receiver) = watch::channel(*parent_stop.borrow());
    let end = tokio::time::Instant::now() + timeout;
    let worker = action(receiver);
    tokio::pin!(worker);
    let expired = tokio::select! {
        biased;
        result=&mut worker => {
            return if tokio::time::Instant::now()>=end && !result.as_ref().is_err_and(|e|e.starts_with("task_busy:")) { Err(TIME_LIMIT_REACHED.into()) } else { result };
        }
        _ = tokio::time::sleep_until(end) => true,
        _ = parent_stop.changed() => false,
    };
    let _ = stop.send(true);
    // Owners keep their slot until shutdown/commit is acknowledged. A late
    // result remains in its journal but cannot start the next step on its own.
    let result = worker.await;
    if expired && !result.as_ref().is_err_and(|e| e.starts_with("task_busy:")) {
        Err(TIME_LIMIT_REACHED.into())
    } else {
        result
    }
}

/// Whether a parked run still has a time to be looked at again.
enum Due {
    Clear,
    Keep,
}

/// What a tick found before looking at the run's steps.
enum Before {
    Parked,
    /// `deadline_moved` is saved with whatever the tick records next.
    Go {
        deadline_moved: bool,
    },
}

/// The earliest time a waiting step asks to be looked at again.
fn waiting_wake(progress: &Progress) -> Option<i64> {
    progress
        .receipts
        .values()
        .filter(|r| matches!(r.state.as_str(), "timer" | "input" | retries::RETRYING))
        .filter_map(|r| r.wake_at)
        .min()
}

/// Four steps run at once, and one of each kind that needs a slot of its own.
fn busy(active: &HashMap<String, (String, watch::Sender<bool>)>, kind: &str) -> bool {
    active.len() >= 4 || (kind != "other" && active.values().any(|(k, _)| k == kind))
}

impl Coordinator {
    pub(in crate::orchestration) async fn run(self: Arc<Self>) {
        loop {
            if self.stopping.load(Ordering::Acquire) {
                break;
            }
            if let Err(e) = self.tick().await {
                if let Some(app) = &self.app {
                    let _ = app.emit("tasks:error", e);
                }
            }
            let wait = self
                .db(|s| s.next_due())
                .await
                .ok()
                .flatten()
                .map(|t| t.saturating_sub(now()).clamp(1, 60) as u64)
                .unwrap_or(60);
            tokio::select! {_=self.wake.notified()=>{},_=tokio::time::sleep(std::time::Duration::from_secs(wait))=>{}}
        }
    }

    pub(in crate::orchestration) async fn tick(self: &Arc<Self>) -> Result<()> {
        let _gate = self.gate.lock().await;
        // Shutdown has signalled every action to stop; start nothing new.
        if self.stopping.load(Ordering::Acquire) {
            return Ok(());
        }
        let acting = !self
            .active
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .is_empty();
        if acting {
            // How long an action ran, if the app stops before it reports back.
            let time = now();
            let _ = self
                .db(move |s| s.set_preference(store::HEARTBEAT, &json!(time)))
                .await;
        }
        // Each automation fails alone. The first error is still reported, after
        // everything else has had its turn.
        let mut outcome = missions::tick(self).await;
        outcome = outcome.and(discovery::tick(self).await);
        outcome = outcome.and(self.db(|s| s.fire_schedules(now())).await);
        match self.db(|s| s.ready_ids(now())).await {
            Ok(ids) => {
                for id in ids {
                    if let Err(error) = self.tick_run(&id).await {
                        let key = id.clone();
                        let retry = Some(now() + store::RECORD_RETRY_SECS);
                        let _ = self.db(move |s| s.touch_due(&key, retry)).await;
                        outcome = outcome.and(Err(error));
                    }
                }
            }
            Err(error) => outcome = outcome.and(Err(error)),
        }
        self.retain().await;
        outcome
    }

    async fn tick_run(self: &Arc<Self>, id: &str) -> Result<()> {
        let id = id.to_string();
        let mut run = self.db(move |s| s.get(&id)).await?;
        let deadline_moved = match self.before_advance(&mut run).await? {
            Before::Parked => return Ok(()),
            Before::Go { deadline_moved } => deadline_moved,
        };
        let previous_state = run.state.clone();
        let previous_due = run.due_at;
        let previous_groups = run.progress.group_deadlines.clone();
        let previous_decisions = run.progress.decisions.len();
        let mut changed = deadline_moved;
        for receipt in run.progress.receipts.values_mut() {
            if ["timer", "input"].contains(&receipt.state.as_str())
                && receipt.wake_at.is_some_and(|t| t <= now())
            {
                let output = json!({"timedOut":receipt.state=="input","at":now()});
                receipt.state = "completed".into();
                receipt.finished_at = Some(now());
                receipt.output = Some(output.clone());
                run.progress.outputs[&receipt.step_id] = output;
                changed = true;
            }
        }
        let outcome = state::advance(&run.chain, &mut run.progress, &run.inputs);
        changed |= previous_groups != run.progress.group_deadlines;
        match outcome {
            Advance::Finished => {
                run.state = "finished".into();
                run.reason = Some(match run.progress.items_left_out {
                    _ if run.progress.limit_reached => {
                        "Iteration limit reached; inspect remaining issues".into()
                    }
                    0 => "All steps completed".into(),
                    1 => "All steps completed. 1 item over the limit was left out.".into(),
                    left => {
                        format!("All steps completed. {left} items over the limit were left out.")
                    }
                });
                run.due_at = None;
                self.save(&mut run, "finished", "Task finished").await?;
                if let Some(session) = run.progress.occurrence_session.clone() {
                    // A run that changed no file leaves no copy behind.
                    let _ = crate::workbench::store::run_store(move |s| {
                        crate::workbench::project::conversation_copy::give_back_unchanged(
                            &s, &session,
                        );
                        Ok(())
                    })
                    .await;
                }
            }
            Advance::Attention(message) => {
                self.park(&mut run, "attention", &message, Due::Clear)
                    .await?;
            }
            Advance::Waiting => {
                let running = run.progress.receipts.values().any(|r| r.state == "running");
                run.state = if running { "running" } else { "waiting" }.into();
                run.due_at = run.progress.next_wake(waiting_wake(&run.progress));
                if !running {
                    let waits = run.progress.receipts.values();
                    let label = waits
                        .clone()
                        .find(|r| r.state == "input" || r.state == "timer")
                        .map(|r| r.label.clone());
                    // A step waiting to try again has already said why and when.
                    if label.is_some() || !waits.clone().any(|r| r.state == retries::RETRYING) {
                        run.reason =
                            Some(label.unwrap_or_else(|| "Waiting for a child action".into()));
                    }
                }
                if changed
                    || previous_state != run.state
                    || previous_due != run.due_at
                    || previous_decisions != run.progress.decisions.len()
                {
                    self.save(&mut run, "waiting", "Waiting for the next step")
                        .await?;
                }
            }
            Advance::Ready(ready) => {
                // A run with a live sibling stays "running", so the reason
                // alone says the wait is already on record.
                let was_queued = run.reason.as_deref() == Some("Waiting for an execution slot");
                let mut queued_due = None;
                let mut blocked = false;
                let retries = if ready.iter().any(|a| !a.groups.is_empty()) {
                    let id = run.id.clone();
                    self.db(move |s| s.retried_addresses(&id)).await?
                } else {
                    Vec::new()
                };
                for pending in ready {
                    // A shutdown that began during this tick has already sent
                    // its stop signals, which a new action would never get.
                    if self.stopping.load(Ordering::Acquire) {
                        break;
                    }
                    let control = pending.step.action.only_waits();
                    let kind = match pending.step.action {
                        Action::Workspace { .. }
                        | Action::Check { .. }
                        | Action::CapturedCheck { .. }
                        | Action::Deliver { .. } => conversation_kind(&run.scope),
                        Action::Review { .. } => "review".to_string(),
                        _ => "other".to_string(),
                    };
                    let busy = {
                        let active = self.active.lock().unwrap_or_else(|e| e.into_inner());
                        busy(&active, &kind)
                    };
                    if !control && (busy || !adapters::available(&pending.step.action, &run.scope))
                    {
                        queued_due = run.progress.next_wake(Some(now() + 2));
                        run.due_at = queued_due;
                        if run.state != "running" {
                            run.state = "queued".into();
                        }
                        run.reason = Some("Waiting for an execution slot".into());
                        blocked = true;
                        continue;
                    }
                    let waits = run.waiting_steps();
                    let full = pending.groups.iter().find(|(prefix, limit)| {
                        run.progress
                            .receipts
                            .iter()
                            .filter(|(_, r)| {
                                r.state != retries::RETRYING && !waits.contains(r.step_id.as_str())
                            })
                            .map(|(key, _)| key)
                            .chain(retries.iter())
                            .filter(|addr| addr.starts_with(prefix))
                            .count()
                            >= *limit as usize
                    });
                    if let Some((group, limit)) = full.filter(|_| !control) {
                        let reason = format!(
                            "Group {} reached its limit of {limit} actions",
                            group.trim_end_matches('/')
                        );
                        self.park(&mut run, "budget", &reason, Due::Clear).await?;
                        break;
                    }
                    let spent = if !control && run.actions_spent() {
                        Some(format!(
                            "This automation reached its maximum of {} actions. To allow as many again, choose More, then Retry unfinished steps.",
                            run.action_limit()
                        ))
                    } else if serde_json::to_vec(&run.progress).map_err(err)?.len()
                        > 8 * 1024 * 1024
                    {
                        Some("The saved results of this automation reached their 8 MB limit".into())
                    } else {
                        None
                    };
                    if let Some(reason) = spent {
                        self.park(&mut run, "budget", &reason, Due::Keep).await?;
                        break;
                    }
                    // Reserve before the receipt write. On any early exit the
                    // reservation drops, including when persistence fails.
                    let reservation = if control {
                        None
                    } else {
                        let Some(slot) =
                            self.reserve_worker(format!("{}/{}", run.id, pending.address), kind)
                        else {
                            break;
                        };
                        Some(slot)
                    };
                    let Some((operation, cutoff)) =
                        self.open_receipt(&mut run, &pending, queued_due).await?
                    else {
                        break;
                    };
                    changed = false;
                    if run.state == "attention" {
                        break;
                    }
                    if let Some(slot) = reservation {
                        self.start_worker(&run, pending, slot, operation, cutoff);
                    }
                }
                if run.state == "attention" {
                    return Ok(());
                }
                if changed || (blocked && !was_queued) {
                    self.save(&mut run, "queued", "Waiting for an execution slot")
                        .await?;
                } else if blocked {
                    // Already recorded as waiting: keep the durable due time
                    // fresh for restart recovery without rewriting the body
                    // or appending an identical event every poll.
                    let id = run.id.clone();
                    self.db(move |s| s.touch_due(&id, queued_due)).await?;
                }
            }
        }
        Ok(())
    }

    /// What stops a run before its steps are looked at: a check that would miss the
    /// assistant's edits, a conversation that can't be made, or a deadline. It also
    /// makes a scheduled run's conversation and starts the retries that are due.
    async fn before_advance(&self, run: &mut TaskRun) -> Result<Before> {
        // Stopped here rather than at the check, once the assistant has worked.
        // A conversation that can't be read is left for the step to report.
        let session = run.scope.session_id.as_deref();
        if run.progress.receipts.is_empty()
            && adapters::check_misses_edits(&run.chain, session).await == Ok(true)
        {
            self.park(run, "attention", adapters::CHECK_MISSES_EDITS, Due::Clear)
                .await?;
            return Ok(Before::Parked);
        }
        if run.schedule_id.is_some()
            && run.progress.occurrence_session.is_none()
            && run.scope.session_id.is_some()
        {
            let expected = adapters::task_binding(&run.scope)?;
            let operation = run.id.clone();
            let title = run.name.clone();
            match crate::workbench::store::run_store(move |s| {
                if crate::workbench::tasks::owns_occurrence(&s, &operation, &expected.session_id)? {
                    return Ok(expected);
                }
                crate::workbench::tasks::occurrence_session(&s, &expected, &operation, &title)
            })
            .await
            {
                Ok(binding) => {
                    run.scope.root_identity = Some(binding.root_identity);
                    run.scope.session_id = Some(binding.session_id);
                    run.scope.session_cursor = Some(binding.cursor);
                    run.scope.runtime_root = Some(binding.runtime_root);
                    run.scope.harness_fingerprint = Some(binding.harness_fingerprint);
                    run.scope.connection_id = binding.connection_id;
                    run.scope.reach = binding.reach;
                    // An older scheduler used this conditional's address. Preserve
                    // committed branch work, but retire a marker with no child work.
                    if !run
                        .progress
                        .receipts
                        .keys()
                        .chain(run.progress.decisions.keys())
                        .any(|address| address.starts_with("occurrenceSession/"))
                    {
                        run.progress.decisions.remove("occurrenceSession");
                    }
                    run.progress
                        .occurrence_session
                        .clone_from(&run.scope.session_id);
                    self.save(
                        run,
                        "conversation",
                        "Created this occurrence's conversation",
                    )
                    .await?;
                }
                Err(e) => {
                    self.park(run, "attention", &e.message, Due::Keep).await?;
                    return Ok(Before::Parked);
                }
            }
        }
        if let Some(group) = run.progress.expired_group(now()) {
            let reason = format!(
                "Group {group} reached its elapsed deadline. Start a new run to give it more time."
            );
            self.park(run, "deadline", &reason, Due::Clear).await?;
            return Ok(Before::Parked);
        }
        let again = run.progress.due_retries(now());
        if !again.is_empty() {
            run.progress
                .archive_time(&again, run.chain.limits.action_timeout_secs);
            let event = store::retry_event("Trying again after a failed attempt", again)?;
            self.save(run, "retry", &event).await?;
        }
        // Saved with whatever this tick records next.
        let deadline_moved = run.start_planned_deadline(now());
        if run.deadline_at <= now() {
            self.park(run, "deadline", "Task deadline reached", Due::Keep)
                .await?;
            self.stop_children(&run.id);
            return Ok(Before::Parked);
        }
        Ok(Before::Go { deadline_moved })
    }

    /// Leaves the run for the researcher. Where a due time is kept, the caller
    /// has always kept it: do not make the calls alike.
    async fn park(&self, run: &mut TaskRun, event: &str, reason: &str, due: Due) -> Result<()> {
        run.state = "attention".into();
        run.reason = Some(reason.into());
        if matches!(due, Due::Clear) {
            run.due_at = None;
        }
        self.save(run, event, reason).await
    }

    /// Records that a step has begun, before anything outside the run can change.
    /// Returns its operation and the time it must end by, or None when that time
    /// has already passed.
    async fn open_receipt(
        &self,
        run: &mut TaskRun,
        pending: &Ready,
        queued_due: Option<i64>,
    ) -> Result<Option<(String, i64)>> {
        let operation = store::id();
        let timestamp = now();
        let (status, wake) = match pending.step.action {
            Action::Delay { seconds } => ("timer", Some(timestamp + seconds as i64)),
            Action::Until { at } => ("timer", Some(at)),
            Action::Input {
                timeout_seconds, ..
            } => ("input", timeout_seconds.map(|v| timestamp + v as i64)),
            _ => ("running", None),
        };
        let label = match &pending.step.action {
            Action::Input { prompt, .. } => prompt.clone(),
            _ => pending.step.label.clone(),
        };
        if run.progress.remaining_active() == 0 {
            self.park(run, "budget", "Active time budget reached", Due::Clear)
                .await?;
            return Ok(None);
        }
        let cutoff = pending.cutoff(&run.progress, run.deadline_at, timestamp);
        if cutoff <= timestamp {
            run.due_at = Some(timestamp);
            self.save(run, "deadline", "Checking elapsed deadline")
                .await?;
            return Ok(None);
        }
        let receipt = Receipt {
            action_kind: Some(crate::orchestration::definition::Kind::of(
                &pending.step.action,
            )),
            sequence: run.progress.actions + 1,
            address: pending.address.clone(),
            step_id: pending.step.id.clone(),
            label: label.clone(),
            state: status.into(),
            operation: operation.clone(),
            started_at: timestamp,
            finished_at: None,
            wake_at: wake,
            output: None,
            error: None,
            child: None,
        };
        run.progress
            .receipts
            .insert(pending.address.clone(), receipt);
        run.progress.actions += 1;
        run.state = if run.progress.receipts.values().any(|r| r.state == "running") {
            "running"
        } else if queued_due.is_some() {
            "queued"
        } else {
            "waiting"
        }
        .into();
        run.reason = Some(label.clone());
        run.due_at = waiting_wake(&run.progress)
            .into_iter()
            .chain(queued_due)
            .min();
        let event = match status {
            "input" => super::completion::INPUT_REQUESTED,
            _ => "stepStarted",
        };
        self.save(run, event, &label).await?;
        Ok(Some((operation, cutoff)))
    }

    pub(in crate::orchestration) fn reserve_worker(
        self: &Arc<Self>,
        key: String,
        kind: String,
    ) -> Option<Reservation> {
        let mut active = self.active.lock().unwrap_or_else(|e| e.into_inner());
        if self.stopping.load(Ordering::Acquire) || active.contains_key(&key) {
            return None;
        }
        let (stop, receiver) = watch::channel(false);
        active.insert(key.clone(), (kind, stop));
        Some(Reservation {
            owner: self.clone(),
            key,
            receiver,
        })
    }

    /// Runs the reserved step apart from the tick, which holds the gate.
    fn start_worker(
        self: &Arc<Self>,
        run: &TaskRun,
        pending: Ready,
        slot: Reservation,
        operation: String,
        cutoff: i64,
    ) {
        let receiver = slot.receiver.clone();
        let coordinator = self.clone();
        let owned = run.clone();
        let store = self.store.clone();
        let app = self.app.clone();
        tokio::spawn(async move {
            let timeout =
                std::time::Duration::from_secs(cutoff.saturating_sub(now()).max(0) as u64);
            let worker = {
                let dispatch_id = operation.clone();
                let (owned, pending) = (owned.clone(), pending.clone());
                move |stop| async move {
                    tokio::spawn(execute(app, store, owned, pending, dispatch_id, stop))
                        .await
                        .unwrap_or_else(|e| Err(format!("Action worker stopped unexpectedly: {e}")))
                }
            };
            let result = time_limited(timeout, receiver, worker).await;
            // Reads the turn and the account, so it runs before
            // the coordinator's gate is taken.
            let cause =
                retries::cause(&coordinator.store, &owned, &pending, &operation, &result).await;
            // Counted before the slot is released, so shutdown
            // never sees neither while the outcome is unsaved.
            let _publishing = super::Publishing::start();
            drop(slot);
            coordinator
                .publish_completion(&owned.id, &pending.address, &operation, result, cause)
                .await;
            coordinator.notify();
        });
    }
}

pub(in crate::orchestration) struct Reservation {
    owner: Arc<Coordinator>,
    key: String,
    pub(in crate::orchestration) receiver: watch::Receiver<bool>,
}
impl Drop for Reservation {
    fn drop(&mut self) {
        self.owner
            .active
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(&self.key);
    }
}
