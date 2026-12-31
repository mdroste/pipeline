//! Prepares and controls one automation run, and says what it is waiting for.
use crate::orchestration::definition::Chain;
use crate::orchestration::store::{err, now, Event, Result, Store, Summary, TaskRun};
use crate::orchestration::triggers::Trigger;
use crate::orchestration::{
    adapters, definition, manager, project_events, state, store, Coordinator,
};
use serde::Deserialize;
use serde_json::{json, Value};

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PrepareTask {
    pub chain: Chain,
    pub session_id: Option<String>,
    pub inputs: Value,
    pub operation_id: String,
    pub trigger: Trigger,
    /// Kept only for a trigger that repeats.
    #[serde(default)]
    pub after_failure: store::AfterFailure,
}

/// Draft inputs that belong to the schedule a draft becomes, not to its steps.
pub(super) const TRIGGER: &str = "__trigger";

const AFTER_FAILURE: &str = "__afterFailure";

/// Refuses steps that read a named input nobody gave a value. Such a run would
/// stop at that step, and its inputs can't be changed afterwards.
pub(in crate::orchestration) fn check_inputs(
    chain: &Chain,
    trigger: &Trigger,
    inputs: &Value,
) -> Result<()> {
    let given = matches!(trigger, Trigger::Event { .. }).then_some("event");
    let missing = definition::required_inputs(chain)?
        .into_iter()
        .filter(|key| Some(key.as_str()) != given)
        .find(|key| inputs.get(key).is_none_or(Value::is_null));
    match missing.as_deref() {
        Some("event") => Err("A step uses “event”, which only an automation that starts When something happens gets. Change that step or the timing.".into()),
        Some(key) => Err(format!("A step uses the named input “{key}”, which has no value.")),
        None => Ok(()),
    }
}

#[tauri::command]
pub async fn task_prepare(app: tauri::AppHandle, request: PrepareTask) -> Result<TaskRun> {
    request.trigger.validate()?;
    check_inputs(&request.chain, &request.trigger, &request.inputs)?;
    let scope = adapters::prepare(&request.chain, request.session_id, &request.inputs).await?;
    if request.trigger.recurring() {
        adapters::refuse_repeated_edits(&request.chain, &scope).await?;
    }
    project_events::check_trigger(&request.trigger, &scope, &request.inputs).await?;
    let m = manager(app).await?;
    let _gate = m.gate.lock().await;
    let due = match request.trigger {
        Trigger::Now | Trigger::Event { .. } => now(),
        Trigger::Once { at } => at,
        _ => request
            .trigger
            .next(now() - 1)?
            .ok_or("Schedule has no upcoming occurrence")?,
    };
    let mut inputs = request.inputs;
    if request.trigger.recurring() && !request.after_failure.is_wait() {
        inputs[AFTER_FAILURE] = json!(request.after_failure);
    }
    inputs[TRIGGER] = serde_json::to_value(request.trigger).map_err(err)?;
    let value = m
        .db(move |s| {
            s.create(
                &request.operation_id,
                request.chain,
                scope,
                inputs,
                due,
                false,
            )
        })
        .await?;
    m.notify();
    Ok(value)
}

#[tauri::command]
pub async fn task_list(
    app: tauri::AppHandle,
    view: Option<String>,
    session_id: Option<String>,
    offset: Option<u32>,
    session_ids: Option<Vec<String>>,
    lookahead: Option<bool>,
) -> Result<Vec<Summary>> {
    let m = manager(app).await?;
    m.db(move |s| {
        if view.as_deref() == Some("projectActivity") {
            return s.project_activity(
                session_ids.as_deref().unwrap_or_default(),
                offset.unwrap_or(0),
            );
        }
        if lookahead == Some(true) {
            return s.list_with_lookahead(
                view.as_deref().unwrap_or("active"),
                session_id.as_deref(),
                offset.unwrap_or(0),
            );
        }
        s.list(
            view.as_deref().unwrap_or("active"),
            session_id.as_deref(),
            offset.unwrap_or(0),
        )
    })
    .await
}

#[tauri::command]
pub async fn task_get(app: tauri::AppHandle, id: String) -> Result<TaskRun> {
    manager(app).await?.db(move |s| s.get(&id)).await
}

#[tauri::command]
pub async fn task_events(
    app: tauri::AppHandle,
    id: String,
    after: Option<i64>,
) -> Result<Vec<Event>> {
    manager(app)
        .await?
        .db(move |s| s.events(&id, after.unwrap_or(0)))
        .await
}

#[tauri::command]
pub async fn task_control(
    app: tauri::AppHandle,
    id: String,
    revision: i64,
    action: String,
    corrected_papers: Option<std::collections::BTreeMap<String, String>>,
) -> Result<TaskRun> {
    let m = manager(app).await?;
    control_request(&m, id, revision, action, corrected_papers).await
}

#[cfg(test)]
pub(in crate::orchestration) async fn control(
    m: &Coordinator,
    id: String,
    revision: i64,
    action: String,
) -> Result<TaskRun> {
    control_request(m, id, revision, action, None).await
}

async fn control_request(
    m: &Coordinator,
    id: String,
    revision: i64,
    action: String,
    corrected_papers: Option<std::collections::BTreeMap<String, String>>,
) -> Result<TaskRun> {
    // Reconcile, Refresh and Retry can wait on the runtime, saved turns and
    // Review profiles. That work runs outside the gate, so ticks and action
    // completions go on meanwhile; the gate is taken only to save, and the
    // save's revision check refuses a run that changed in the meantime.
    let slow = matches!(action.as_str(), "reconcile" | "refreshContext" | "retry");
    let mut gate = if slow {
        None
    } else {
        Some(m.gate.lock().await)
    };
    let child_id = id.clone();
    if m.db(move |s| {
        let mission = s.mission_of(&child_id)?;
        if mission.is_some() {
            Ok(mission)
        } else {
            s.discovery_of(&child_id)
        }
    })
    .await?
    .is_some()
    {
        return Err("Use the controls of the automation that owns this step".into());
    }
    let mut run = m.db(move |s| s.get(&id)).await?;
    if revision != run.revision {
        // Steps can finish while the researcher reads the Stop confirmation.
        // Stop and Pause mean the same for the run as it is now, and one that
        // has already ended or stopped moving is only shown again.
        let applies = match action.as_str() {
            "stop" => !matches!(
                run.state.as_str(),
                "finished" | "cancelled" | "failed" | "cancelling"
            ),
            "pause" => matches!(run.state.as_str(), "queued" | "running" | "waiting"),
            _ => return Err("Task changed; reload before continuing".into()),
        };
        if !applies {
            return Ok(run);
        }
    }
    match action.as_str() {
        "start" if run.state == "draft" => {
            let trigger: Trigger =
                serde_json::from_value(run.inputs[TRIGGER].clone()).map_err(err)?;
            if trigger.recurring() {
                let mut copy = run.clone();
                let after_failure = match copy.inputs.get(AFTER_FAILURE) {
                    Some(choice) => serde_json::from_value(choice.clone()).map_err(err)?,
                    None => store::AfterFailure::default(),
                };
                run = m
                    .db(move |s| {
                        s.activate_schedule(&mut copy, trigger, after_failure)?;
                        Ok(copy)
                    })
                    .await?;
                m.notify();
                return Ok(run);
            } else {
                run.state = "queued".into();
                if matches!(trigger, Trigger::Now) {
                    run.due_at = Some(now());
                    run.deadline_at = now() + run.chain.limits.deadline_hours as i64 * 3600;
                } else {
                    run.start_planned_deadline(now());
                }
            }
        }
        "pause" if matches!(run.state.as_str(), "queued" | "running" | "waiting") => {
            run.state = "paused".into();
            run.reason = Some("Paused; active work may finish".into());
        }
        "stop" if !matches!(run.state.as_str(), "finished" | "cancelled") => {
            m.stop_children(&run.id);
            run.state = if run.progress.receipts.values().any(|r| r.state == "running") {
                "cancelling"
            } else {
                "cancelled"
            }
            .into();
            run.progress.drop_retries();
            run.due_at = None;
            run.reason = Some("Stopped by you".into());
        }
        // A step waiting to try again runs at the next tick instead.
        "tryNow"
            if matches!(run.state.as_str(), "queued" | "running" | "waiting")
                && run.progress.hurry_retries(now()) =>
        {
            run.due_at = Some(now());
        }
        "resume" if run.state == "paused" => {
            run.state = "queued".into();
            // A run set for later keeps its time. Once a run has started, the
            // next tick works out what it is waiting for.
            let held_until = run.due_at.filter(|_| run.progress.receipts.is_empty());
            run.due_at = Some(held_until.map_or(now(), |at| at.max(now())));
            run.reason = None;
        }
        "reconcile" if run.state == "attention" => {
            m.settle_turns(&run).await;
            m.recover_results(&mut run).await?;
            run.requeue_after_reconcile();
        }
        "refreshContext" if run.state == "attention" || run.state == "paused" => {
            refresh_context(&mut run).await?;
        }
        "retry" if run.state == "attention" => {
            return retry(m, run, corrected_papers).await;
        }
        _ => return Err("This action is unavailable in the current task state".into()),
    }
    if gate.is_none() {
        gate = Some(m.gate.lock().await);
    }
    m.save(&mut run, &action, "Task updated").await?;
    drop(gate);
    Ok(run)
}

/// Takes the conversation as it is now, and pins the checks again.
async fn refresh_context(run: &mut TaskRun) -> Result<()> {
    let session = run
        .scope
        .session_id
        .clone()
        .ok_or("Task has no conversation")?;
    let fresh =
        crate::workbench::store::run_store(move |s| crate::workbench::tasks::binding(&s, &session))
            .await
            .map_err(|e| e.message)?;
    if fresh.workspace_id != run.scope.workspace_id {
        return Err(
            "The conversation moved to another project. Prepare a new task for that scope.".into(),
        );
    }
    run.scope.session_cursor = Some(fresh.cursor);
    run.scope.harness_fingerprint = Some(fresh.harness_fingerprint);
    run.scope.connection_id = fresh.connection_id;
    run.scope.runtime_root = Some(fresh.runtime_root);
    run.scope.root_identity = Some(fresh.root_identity);
    run.scope.permission_profile = fresh.permission_profile;
    run.scope.preset_id = fresh.preset_id;
    run.scope.access = fresh.access;
    run.scope.reach = fresh.reach;
    let refused = adapters::repin_checks(&mut run.scope).await?;
    run.reason = Some(if refused.is_empty() {
        "Context refreshed. Reconcile or explicitly retry an interrupted action.".into()
    } else {
        format!(
            "Context refreshed. A check changed and still needs your approval. {}.",
            super::super::APPROVE_CHECK
        )
    });
    Ok(())
}

/// Runs the unfinished actions again. An action whose outcome is unknown is looked
/// up first, and a result found for it is used instead. It takes the gate itself,
/// only to save.
async fn retry(
    m: &Coordinator,
    mut run: TaskRun,
    corrected_papers: Option<std::collections::BTreeMap<String, String>>,
) -> Result<TaskRun> {
    let needs_correction = !unchanged_replies(&run).is_empty();
    if needs_correction {
        let papers =
            corrected_papers.ok_or("Supply the corrected revision before retrying its capture.")?;
        run = m
            .db(move |s| {
                prepare_corrections(&s, &mut run, &papers)?;
                Ok(run)
            })
            .await?;
    }
    if run.progress.receipts.values().any(|r| r.state == "unknown") {
        let cursor = run.scope.session_cursor.clone();
        m.settle_turns(&run).await;
        if m.recover_results(&mut run).await? {
            return Err(
                "The original action is still running. Check saved results before retrying.".into(),
            );
        }
        if !run
            .progress
            .receipts
            .values()
            .any(|r| matches!(r.state.as_str(), "failed" | "unknown"))
            && run.deadline_at > now()
        {
            run.requeue_after_reconcile();
            let _gate = m.gate.lock().await;
            m.save(&mut run, "reconciled", "Adopted saved results before retry")
                .await?;
            return Ok(run);
        }
        // A replay takes a cursor only from this run's newest matching
        // turn. A recovered failure may precede a researcher message.
        run.scope.session_cursor = cursor;
    }
    m.adopt_own_turn(&mut run).await?;
    adapters::repin_checks(&mut run.scope).await?;
    let _gate = m.gate.lock().await;
    let next = m
        .db(move |s| {
            s.retry(&mut run)?;
            if let Err(error) = adapters::reconcile_abandoned_reviews(&s) {
                eprintln!("Abandoned Review retention needs attention: {error}");
            }
            Ok(run)
        })
        .await?;
    m.notify();
    Ok(next)
}

#[tauri::command]
pub async fn task_input(
    app: tauri::AppHandle,
    id: String,
    address: String,
    operation_id: String,
    value: Value,
) -> Result<TaskRun> {
    let m = manager(app).await?;
    let _gate = m.gate.lock().await;
    let run = m
        .db(move |s| s.signal(&id, &address, &operation_id, value))
        .await?;
    m.notify();
    Ok(run)
}

/// The window calls this once it listens for automation notices.
#[tauri::command]
pub async fn task_notices_ready(app: tauri::AppHandle) -> Result<()> {
    super::super::window_listening(app).await
}

/// Opening a finished run is what lets retention remove it later.
#[tauri::command]
pub async fn task_mark_seen(app: tauri::AppHandle, id: String) -> Result<()> {
    manager(app).await?.db(move |s| s.mark_seen(&id)).await
}

/// Revisions that came back unchanged and can only be corrected by hand. A file
/// in the conversation's folder is read again instead, with whatever changed.
fn unchanged_replies(run: &TaskRun) -> Vec<state::Receipt> {
    let mut steps = Vec::new();
    definition::flatten(&run.chain.steps, &mut steps);
    run.progress
        .receipts
        .values()
        .filter(|receipt| {
            matches!(receipt.state.as_str(), "unknown" | "failed")
                && receipt
                    .error
                    .as_deref()
                    .is_some_and(|e| e.starts_with("The revised artifact is unchanged."))
                && !steps.iter().any(|step| {
                    step.id == receipt.step_id && adapters::saves_changed_file(&step.action)
                })
        })
        .cloned()
        .collect()
}

pub(in crate::orchestration) fn prepare_corrections(
    store: &Store,
    run: &mut TaskRun,
    papers: &std::collections::BTreeMap<String, String>,
) -> Result<()> {
    let mut steps = Vec::new();
    definition::flatten(&run.chain.steps, &mut steps);
    let affected = unchanged_replies(run);
    if affected.len() != papers.len() || affected.is_empty() {
        return Err("Supply a corrected paper for each unchanged revision.".into());
    }
    for receipt in affected {
        let text = papers
            .get(&receipt.address)
            .ok_or("Missing corrected revision")?;
        if text.trim().is_empty() || text.len() > 1024 * 1024 {
            return Err("Supply a corrected paper of at most 1 MiB.".into());
        }
        let filename = steps
            .iter()
            .find(|s| s.id == receipt.step_id)
            .and_then(|s| match &s.action {
                definition::Action::Snapshot {
                    filename,
                    require_change: true,
                    ..
                } => Some(filename),
                _ => None,
            })
            .ok_or("Only an unchanged snapshot can accept a corrected paper.")?;
        let replacement = adapters::snapshot(store, &run.scope, json!(text), filename)?;
        if run
            .progress
            .outputs
            .as_object()
            .is_some_and(|o| o.values().any(|v| v["hash"] == replacement["hash"]))
        {
            return Err("The supplied paper is still unchanged.".into());
        }
        run.progress
            .corrected_snapshots
            .insert(receipt.address.clone(), replacement);
    }
    Ok(())
}
