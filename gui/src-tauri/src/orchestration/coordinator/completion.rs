//! Saved transitions and completion adoption; distinct from restart recovery.
//!
//! A run that asks for attention stops its other steps, such as the other
//! branches of **Side by side**, and the run deadline and quitting Pipeline stop
//! every step. A step that ends after the run already asks for attention keeps
//! its own error on its receipt; the run keeps the reason it already gave, and
//! the researcher is not told a second time.
use super::retries::Cause;
use super::store::{now, Result, Store, TaskRun};
use super::{adapters, discovery, missions, state, Coordinator};
use serde_json::Value;

/// The event for a step that asks the researcher something. Only this one is
/// announced: other branches go on starting steps while the question waits.
pub(super) const INPUT_REQUESTED: &str = "inputRequested";
/// Why a run stopped when Pipeline quit while one of its steps was running.
pub(crate) const QUIT_DURING_STEP: &str = "Pipeline quit while this step was running.";

/// Whether the investigation or discovery that manages this action is paused.
fn owner_paused(s: &Store, child: &str) -> Result<bool> {
    Ok(if let Some(id) = s.mission_of(child)? {
        missions::storage::get(s, &id)?.state == "paused"
    } else if let Some(id) = s.discovery_of(child)? {
        discovery::storage::get(s, &id)?.state == "paused"
    } else {
        false
    })
}

impl Coordinator {
    pub(crate) async fn save(&self, run: &mut TaskRun, kind: &str, detail: &str) -> Result<()> {
        self.save_announcing(run, kind, detail, true).await
    }

    /// Saves a transition and, when `announce` allows it, tells the researcher
    /// about a run that finished or needs them.
    async fn save_announcing(
        &self,
        run: &mut TaskRun,
        kind: &str,
        detail: &str,
        announce: bool,
    ) -> Result<()> {
        if matches!(run.state.as_str(), "running" | "waiting" | "queued") {
            run.due_at = run.progress.next_wake(run.due_at);
        }
        let mut copy = run.clone();
        let stored_kind = kind.to_string();
        let detail = detail.to_string();
        let (stored, mission_owned) = self
            .db(move |s| {
                if state::context_within_budget(&copy.progress) {
                    s.save(&mut copy, &stored_kind, &detail)?;
                } else {
                    // Full action results already live in their immutable journals.
                    // Preserve the last saved state and require reconciliation. A
                    // stop stands: no action is left to finish it, so it ends here.
                    copy.progress = s.get(&copy.id)?.progress;
                    let reason = "Task context budget reached; inspect durable action results";
                    if copy.state == "cancelling" {
                        copy.state = "cancelled".into();
                    } else if copy.state != "cancelled" {
                        copy.state = "attention".into();
                        copy.reason = Some(reason.into());
                    }
                    copy.due_at = None;
                    for receipt in copy
                        .progress
                        .receipts
                        .values_mut()
                        .filter(|r| r.state == "running")
                    {
                        receipt.state = "unknown".into();
                        receipt.error = Some(reason.into());
                    }
                    // The saved state may be over the budget too, and this adds to
                    // neither.
                    s.write(&mut copy, &stored_kind, &detail)?;
                }
                if matches!(
                    stored_kind.as_str(),
                    "stepCompleted" | "reconciled" | "reconcile" | "missionReconcile"
                ) {
                    for receipt in copy.progress.receipts.values().filter(|r| {
                        r.state == "completed"
                            && r.output.as_ref().is_some_and(|v| v.get("runId").is_some())
                    }) {
                        if let Err(e) =
                            adapters::journaled_review(&s, &receipt.operation).and_then(|id| {
                                match id {
                                    Some(id) => {
                                        crate::commands::orchestration::release_abandoned_pin(
                                            &id,
                                            &receipt.operation,
                                        )
                                    }
                                    None => Ok(()),
                                }
                            })
                        {
                            eprintln!("Completed Review pin needs reconciliation: {e}");
                        }
                    }
                }
                if copy.state == "cancelled" {
                    if let Err(error) = adapters::reconcile_abandoned_reviews(&s) {
                        eprintln!("Abandoned Review retention needs attention: {error}");
                    }
                }
                let owned = missions::storage::wake_owner(&s, &copy.id)?
                    || discovery::storage::wake_owner(&s, &copy.id)?;
                Ok((copy, owned))
            })
            .await?;
        *run = stored;
        if run.state == "attention" {
            self.stop_children(&run.id);
        }
        self.notify();
        if announce
            && !mission_owned
            && (matches!(kind, "finished" | "attention" | "deadline" | "budget")
                || run.state == "attention"
                || kind == INPUT_REQUESTED)
        {
            // The shell applies notification preferences to this notice,
            // including when the main window is hidden in background mode.
            self.announce("tasks:notice", run.notice());
        }
        Ok(())
    }

    #[cfg(test)]
    pub(super) async fn complete(
        &self,
        task: &str,
        address: &str,
        result: Result<Value>,
    ) -> Result<()> {
        self.complete_attempt(task, address, None, result, None)
            .await
    }

    pub(super) async fn publish_completion(
        &self,
        task: &str,
        address: &str,
        operation: &str,
        result: Result<Value>,
        cause: Option<Cause>,
    ) {
        // Release the execution slot once the owner ends. The durable running
        // receipt prevents repeat dispatch while publication is retried.
        let mut delay = 1;
        loop {
            match self
                .complete_attempt(task, address, Some(operation), result.clone(), cause)
                .await
            {
                Ok(()) => break,
                Err(error) => {
                    if let Some(app) = &self.app {
                        use tauri::Emitter;
                        let _ = app.emit("tasks:error", error);
                    }
                    let (id, op) = (task.to_owned(), operation.to_owned());
                    if matches!(
                        self.db(move |s| s.completion_pending(&id, &op)).await,
                        Ok(false)
                    ) {
                        break;
                    }
                    if self.stopping.load(std::sync::atomic::Ordering::Acquire) {
                        break;
                    }
                    tokio::time::sleep(std::time::Duration::from_secs(delay)).await;
                    delay = (delay * 2).min(30);
                }
            }
        }
    }

    async fn complete_attempt(
        &self,
        task: &str,
        address: &str,
        operation: Option<&str>,
        mut result: Result<Value>,
        cause: Option<Cause>,
    ) -> Result<()> {
        let _gate = self.gate.lock().await;
        let task = task.to_string();
        let mut run = self.db(move |s| s.get(&task)).await?;
        let Some(previous) = run.progress.receipts.get(address) else {
            return Ok(());
        };
        if previous.state != "running" || operation.is_some_and(|op| op != previous.operation) {
            return Ok(());
        }
        // A run that already asks for attention keeps its reason, and the
        // researcher has been told: the coordinator stopped this step because
        // of it, or the step ended meanwhile.
        let announce = run.state != "attention";
        let quitting = self.stopping.load(std::sync::atomic::Ordering::Acquire);
        let mut not_submitted = false;
        // Why this step ended, when lookup then finds its turn interrupted with
        // no reason of its own, as a turn this step stopped records, or when
        // Pipeline is quitting. The receipt still records the turn's ending.
        let mut stopped_turn = None;
        if result
            .as_ref()
            .is_err_and(|e| !e.starts_with("task_busy:") && e != super::state::TIME_LIMIT_REACHED)
        {
            use adapters::contract::{lookup, Outcome};
            let mut steps = Vec::new();
            crate::orchestration::definition::flatten(&run.chain.steps, &mut steps);
            if let Some(step) = steps.iter().find(|s| s.id == previous.step_id) {
                match lookup(&self.store, &run.scope, &step.action, previous).await {
                    Ok(Outcome::Completed(v) | Outcome::Failed(v)) => {
                        crate::orchestration::durable::atomic_json(
                            &self
                                .store
                                .root
                                .join("actions")
                                .join(&previous.operation)
                                .join("result.json"),
                            &v,
                        )?;
                        if v["state"] == "interrupted"
                            && (quitting || v["error"].as_str().is_none())
                        {
                            stopped_turn = result.as_ref().err().cloned();
                        }
                        result = Ok(v);
                    }
                    Ok(Outcome::NotSubmitted) => not_submitted = true,
                    Err(error) => {
                        result = Err(format!(
                            "Could not read the original action receipt: {error}"
                        ))
                    }
                    _ => {}
                }
            }
        }
        // A step that will run again waits for Resume once whoever manages this run
        // was paused, even if that was while the step was at work.
        let again = cause.is_some()
            || result
                .as_ref()
                .is_err_and(|error| error.starts_with("task_busy:"));
        if again && ["queued", "running", "waiting"].contains(&run.state.as_str()) {
            let id = run.id.clone();
            if self.db(move |s| owner_paused(&s, &id)).await? {
                run.state = "paused".into();
            }
        }
        // It did nothing, so it waits and runs again without anyone's help.
        let failed = match &result {
            Ok(value) => {
                adapters::terminal_failure(value).then(|| adapters::failure_message(value))
            }
            Err(message) => (!message.starts_with("task_busy:")).then(|| message.clone()),
        };
        if let (Some(cause), Some(error), true) = (cause, failed, announce && !quitting) {
            let cursor = result.as_ref().ok().and_then(|v| v["cursor"].as_str());
            let output = result.as_ref().ok().map(adapters::output_preview);
            if let Some(reason) = run.wait_to_retry(address, cause, error, output, cursor) {
                return self.save(&mut run, "retrying", &reason).await;
            }
        }
        let receipt = run
            .progress
            .receipts
            .get_mut(address)
            .ok_or("Action receipt disappeared")?;
        if receipt.state != "running" {
            return Ok(());
        }
        receipt.finished_at = Some(now());
        match result {
            Ok(value) if adapters::terminal_failure(&value) => {
                // As for a step that ended with an error, the run says when
                // Pipeline quit; the receipt keeps the step's own reason.
                let reason = match &stopped_turn {
                    Some(_) if quitting => QUIT_DURING_STEP.to_string(),
                    Some(stopped) => stopped.clone(),
                    None => adapters::failure_message(&value),
                };
                receipt.state = "failed".into();
                receipt.output = Some(adapters::output_preview(&value));
                receipt.error = Some(stopped_turn.unwrap_or_else(|| reason.clone()));
                // This run's own turn moved the conversation past the recorded
                // cursor, so a Retry starts from where that turn left it.
                if let Some(cursor) = value.get("cursor").and_then(Value::as_str) {
                    run.scope.session_cursor = Some(cursor.into());
                }
                if announce && !["cancelled", "cancelling"].contains(&run.state.as_str()) {
                    run.state = "attention".into();
                    run.reason = Some(reason.clone());
                }
                self.save_announcing(&mut run, "attention", &reason, announce)
                    .await?;
            }
            Ok(value) => {
                receipt.state = "completed".into();
                receipt.output = Some(adapters::output_preview(&value));
                if let Some(cursor) = value.get("cursor").and_then(Value::as_str) {
                    run.scope.session_cursor = Some(cursor.into());
                }
                if let Some(fingerprint) = value.get("harnessFingerprint").and_then(Value::as_str) {
                    run.scope.harness_fingerprint = Some(fingerprint.into());
                }
                run.progress.outputs[&receipt.step_id] = value.clone();
                if !["paused", "cancelled", "cancelling", "attention"].contains(&run.state.as_str())
                {
                    run.state = "queued".into();
                    run.reason = None;
                    run.due_at = Some(now());
                }
                self.save_announcing(&mut run, "stepCompleted", "Action completed", announce)
                    .await?;
            }
            Err(message) if message.starts_with("task_busy:") => {
                // The dispatch marker may already exist. Keep its operation in
                // the durable retry journal before replacing the receipt, so
                // retention owns every attempt even after an admission race.
                // The event has the shape every retry event is read with.
                let detail = serde_json::json!({
                    "detail": format!(
                        "Waiting for an execution slot: {}",
                        message.trim_start_matches("task_busy:").trim()
                    ),
                    "attempts": [receipt.clone()],
                })
                .to_string();
                run.progress.receipts.remove(address);
                run.progress.actions = run.progress.actions.saturating_sub(1);
                if !["paused", "cancelled", "cancelling", "attention"].contains(&run.state.as_str())
                {
                    run.state = "queued".into();
                    run.due_at = Some(now() + 2);
                    run.reason = Some("Waiting for an execution slot".into());
                }
                self.save_announcing(&mut run, "retry", &detail, announce)
                    .await?;
            }
            Err(message) => {
                receipt.state = if not_submitted { "failed" } else { "unknown" }.into();
                receipt.error = Some(message.clone());
                // The step's stop reads as yours unless the run says Pipeline quit.
                let reason = if quitting {
                    QUIT_DURING_STEP.to_string()
                } else {
                    message
                };
                if announce && run.state != "cancelled" && run.state != "cancelling" {
                    run.state = "attention".into();
                    run.reason = Some(reason.clone());
                }
                self.save_announcing(&mut run, "attention", &reason, announce)
                    .await?;
            }
        }
        if run.state == "cancelling"
            && !run.progress.receipts.values().any(|r| r.state == "running")
        {
            run.state = "cancelled".into();
            self.save(&mut run, "cancelled", "Task stopped").await?;
        }
        Ok(())
    }
}
