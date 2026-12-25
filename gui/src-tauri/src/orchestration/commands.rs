use super::{
    adapters, definition, err, manager, now, project_events, state, store, triggers, Coordinator,
    Event, Result, Schedule, ScheduleView, Scope, Store, Summary, TaskRun,
};
use definition::Chain;
use serde::Deserialize;
use serde_json::{json, Value};
use std::sync::atomic::Ordering;
use triggers::Trigger;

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
const TRIGGER: &str = "__trigger";
const AFTER_FAILURE: &str = "__afterFailure";
/// Refuses steps that read a named input nobody gave a value. Such a run would
/// stop at that step, and its inputs can't be changed afterwards.
pub(super) fn check_inputs(chain: &Chain, trigger: &Trigger, inputs: &Value) -> Result<()> {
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
pub async fn automation_usage(app: tauri::AppHandle, id: String) -> Result<Value> {
    manager(app)
        .await?
        .db(move |s| super::allowance::summary(&s, &id))
        .await
}

#[tauri::command]
pub async fn automation_review_estimate(
    app: tauri::AppHandle,
    profile_id: String,
    task_id: Option<String>,
) -> Result<crate::pipeline::executor::estimate::UsageEstimate> {
    let pinned = if let Some(id) = task_id {
        manager(app)
            .await?
            .db(move |s| {
                s.get(&id)?
                    .scope
                    .profiles
                    .remove(&profile_id)
                    .ok_or_else(|| "Review profile is not in this automation".into())
            })
            .await?
    } else {
        tokio::task::spawn_blocking(move || crate::commands::orchestration::pin(&profile_id))
            .await
            .map_err(err)??
    };
    let doc = crate::pipeline_config::parse_workflow_document_strict(&pinned.workflow_json)?;
    Ok(crate::pipeline::executor::estimate::preview_estimate(
        &doc.config,
        &pinned.settings,
        None,
        None,
    )
    .await)
}

#[tauri::command]
pub async fn automation_list(
    app: tauri::AppHandle,
    view: String,
    offset: Option<u32>,
    filters: Option<store::AutomationFilters>,
) -> Result<Vec<store::AutomationSummary>> {
    manager(app)
        .await?
        .db(move |s| {
            s.filtered_automations(&view, offset.unwrap_or(0), &filters.unwrap_or_default())
        })
        .await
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
pub(super) async fn control(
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
        return Err("Task changed; reload before continuing".into());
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
            let session = run
                .scope
                .session_id
                .clone()
                .ok_or("Task has no conversation")?;
            let fresh = crate::workbench::store::run_store(move |s| {
                crate::workbench::tasks::binding(&s, &session)
            })
            .await
            .map_err(|e| e.message)?;
            if fresh.workspace_id != run.scope.workspace_id {
                return Err(
                    "The conversation moved to another project. Prepare a new task for that scope."
                        .into(),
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
                    super::APPROVE_CHECK
                )
            });
        }
        "retry" if run.state == "attention" => {
            let needs_correction = !unchanged_replies(&run).is_empty();
            if needs_correction {
                let papers = corrected_papers
                    .ok_or("Supply the corrected revision before retrying its capture.")?;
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
                    return Err("The original action is still running. Check saved results before retrying.".into());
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
            return Ok(next);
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
    super::window_listening(app).await
}
/// Opening a finished run is what lets retention remove it later.
#[tauri::command]
pub async fn task_mark_seen(app: tauri::AppHandle, id: String) -> Result<()> {
    manager(app).await?.db(move |s| s.mark_seen(&id)).await
}
#[tauri::command]
pub async fn task_schedules(app: tauri::AppHandle) -> Result<Vec<ScheduleView>> {
    manager(app).await?.db(|s| s.schedule_views()).await
}
/// The output one step left in a schedule's newest finished run, for the
/// Dashboard sections that set up their own Automations.
#[tauri::command]
pub async fn automation_result(
    app: tauri::AppHandle,
    schedule_id: String,
    step_id: String,
) -> Result<Option<Value>> {
    if schedule_id.is_empty() || schedule_id.len() > 128 || step_id.len() > 64 {
        return Err("Unknown automation".into());
    }
    manager(app)
        .await?
        .db(move |s| s.latest_output(&schedule_id, &step_id))
        .await
}
#[tauri::command]
pub async fn task_delete_schedule(app: tauri::AppHandle, id: String, revision: i64) -> Result<()> {
    let m = manager(app).await?;
    let _gate = m.gate.lock().await;
    m.db(move |s| s.delete_schedule(&id, revision)).await?;
    m.notify();
    Ok(())
}
/// Starts a run of a schedule now. Its own times stay as they are.
#[tauri::command]
pub async fn task_run_schedule(
    app: tauri::AppHandle,
    id: String,
    revision: i64,
) -> Result<TaskRun> {
    let m = manager(app).await?;
    let _gate = m.gate.lock().await;
    let run = m
        .db(move |s| s.run_schedule_now(&id, revision, now()))
        .await?;
    m.notify();
    Ok(run)
}
/// A schedule's runs, newest first.
#[tauri::command]
pub async fn task_schedule_runs(
    app: tauri::AppHandle,
    id: String,
    offset: Option<u32>,
) -> Result<Vec<Summary>> {
    manager(app)
        .await?
        .db(move |s| s.schedule_runs(&id, offset.unwrap_or(0)))
        .await
}
/// What an edit changes besides timing. Anything left out stays as it is.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default, deny_unknown_fields)]
pub struct ScheduleEdit {
    /// New steps, limits and name.
    pub chain: Option<Chain>,
    pub after_failure: Option<store::AfterFailure>,
}
#[tauri::command]
pub async fn task_update_schedule(
    app: tauri::AppHandle,
    id: String,
    revision: i64,
    enabled: bool,
    trigger: Option<Trigger>,
    refresh: Option<bool>,
    edit: Option<ScheduleEdit>,
) -> Result<Schedule> {
    let m = manager(app).await?;
    let refresh = refresh.unwrap_or(false);
    let edited = trigger.is_some() || edit.as_ref().is_some_and(|edit| edit.chain.is_some());
    let ScheduleEdit {
        chain,
        after_failure,
    } = edit.unwrap_or_default();
    project_events::check_new_timing(&m, &id, trigger.as_ref()).await?;
    // Preparing a scope pins Review profiles: do it before taking the gate.
    // The save below refuses a schedule that changed meanwhile.
    let scope = if refresh || chain.is_some() {
        let key = id.clone();
        let schedule = m
            .db(move |s| {
                s.schedules()?
                    .into_iter()
                    .find(|v| v.id == key)
                    .ok_or_else(|| "Schedule not found".to_string())
            })
            .await?;
        Some(match &chain {
            Some(chain) => edited_scope(&schedule, chain).await?,
            None => refreshed_scope(&schedule).await?,
        })
    } else {
        None
    };
    let _gate = m.gate.lock().await;
    let result = m
        .db(move |s| {
            let mut schedule = s
                .schedules()?
                .into_iter()
                .find(|v| v.id == id)
                .ok_or("Schedule not found")?;
            update_schedule_timing(&mut schedule, enabled, trigger, now())?;
            if let Some(scope) = scope {
                schedule.scope = scope;
            }
            if let Some(chain) = chain {
                schedule.name = chain.name.clone();
                schedule.chain = chain;
            }
            if let Some(choice) = after_failure {
                schedule.after_failure = choice;
            }
            // A schedule saved before this check can still be paused.
            if edited {
                check_inputs(&schedule.chain, &schedule.trigger, &schedule.inputs)?;
            }
            s.save_schedule(schedule, Some(revision))
        })
        .await?;
    m.notify();
    Ok(result)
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

pub(super) fn prepare_corrections(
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

pub(super) fn update_schedule_timing(
    schedule: &mut Schedule,
    enabled: bool,
    trigger: Option<Trigger>,
    time: i64,
) -> Result<()> {
    let changed = trigger.as_ref().is_some_and(|new| new != &schedule.trigger);
    if let Some(trigger) = trigger {
        schedule.trigger = trigger;
    }
    if changed || (enabled && !schedule.enabled) {
        schedule.next_due_at = schedule.trigger.next(time - 1)?;
        // A waiting event belongs to the timing that took it.
        schedule.pending_event = None;
        schedule.waiting_since = Some(time);
    }
    // A paused event schedule takes nothing, and lets go of what it held.
    if !enabled && matches!(schedule.trigger, Trigger::Event { .. }) {
        schedule.next_due_at = None;
        schedule.pending_event = None;
    }
    schedule.enabled = enabled;
    Ok(())
}

/// Rebinds a schedule to its conversation's current state and pins again what
/// it runs, as preparing it would. A different connection or project still
/// needs a new schedule.
pub(super) async fn refreshed_scope(schedule: &Schedule) -> Result<Scope> {
    let session = schedule.scope.session_id.clone();
    let scope = adapters::prepare(&schedule.chain, session, &schedule.inputs).await?;
    if schedule.scope.connection_id.is_some() && scope.connection_id != schedule.scope.connection_id
    {
        return Err(
            "This conversation now uses a different connection. Prepare a new schedule.".into(),
        );
    }
    if scope.workspace_id != schedule.scope.workspace_id {
        return Err(
            "The conversation moved to another project. Prepare a new schedule for that scope."
                .into(),
        );
    }
    Ok(scope)
}
/// The scope for a schedule's new steps. Only what they add is pinned from the
/// conversation as it is now: its permissions and the workflows and checks the
/// schedule already used stay as they were approved, until the researcher
/// chooses **Use current conversation settings**.
pub(super) async fn edited_scope(schedule: &Schedule, chain: &Chain) -> Result<Scope> {
    let session = schedule.scope.session_id.clone();
    let prepared =
        adapters::prepare_with(chain, session, &schedule.inputs, &schedule.scope).await?;
    adapters::refuse_repeated_edits(chain, &prepared).await?;
    Ok(keep_pins(&schedule.scope, prepared))
}

pub(super) fn keep_pins(saved: &Scope, prepared: Scope) -> Scope {
    fn kept<T: Clone>(
        saved: &std::collections::BTreeMap<String, T>,
        prepared: std::collections::BTreeMap<String, T>,
    ) -> std::collections::BTreeMap<String, T> {
        prepared
            .into_iter()
            .map(|(id, pin)| {
                let pin = saved.get(&id).cloned().unwrap_or(pin);
                (id, pin)
            })
            .collect()
    }
    Scope {
        review_models: kept(&saved.review_models, prepared.review_models),
        profiles: kept(&saved.profiles, prepared.profiles),
        checks: kept(&saved.checks, prepared.checks),
        captured_checks: kept(&saved.captured_checks, prepared.captured_checks),
        ..saved.clone()
    }
}
#[tauri::command]
pub fn task_preview_times(trigger: Trigger, after: i64) -> Result<Vec<i64>> {
    let mut cursor = after;
    let mut times = Vec::new();
    for _ in 0..3 {
        if let Some(t) = trigger.next(cursor)? {
            times.push(t);
            cursor = t;
        } else {
            break;
        }
    }
    Ok(times)
}
#[tauri::command]
pub async fn task_saved_chains(app: tauri::AppHandle) -> Result<Vec<Value>> {
    manager(app).await?.db(|s| s.chains()).await
}
#[tauri::command]
pub async fn task_save_chain(app: tauri::AppHandle, chain: Chain) -> Result<String> {
    manager(app).await?.db(move |s| s.save_chain(&chain)).await
}
#[tauri::command]
pub fn task_validate_chain(json: String) -> Result<Chain> {
    if json.len() > 256 * 1024 {
        return Err("Chain exceeds 256 KiB".into());
    }
    let chain: Chain = serde_json::from_str(&json).map_err(err)?;
    definition::validate(&chain)?;
    Ok(chain)
}
#[tauri::command]
pub async fn task_background(app: tauri::AppHandle, enabled: Option<bool>) -> Result<bool> {
    let m = manager(app).await?;
    if let Some(value) = enabled {
        if value {
            super::background::install(m.app.as_ref().ok_or("The desktop is unavailable")?)?;
        }
        m.db(move |s| s.set_preference("background", &json!(value)))
            .await?;
        m.background.store(value, Ordering::Release);
        if let (false, Some(app)) = (value, &m.app) {
            super::background::remove(app);
        }
    }
    Ok(m.background.load(Ordering::Acquire))
}

#[tauri::command]
pub async fn task_sessions() -> Result<Vec<Value>> {
    crate::workbench::store::run_store(|s| crate::workbench::tasks::session_choices(&s))
        .await
        .map_err(|e| e.message)
}
#[tauri::command]
pub async fn task_proposals(session_id: String) -> Result<Vec<Value>> {
    crate::workbench::store::run_store(move |s| crate::workbench::tasks::proposals(&s, &session_id))
        .await
        .map_err(|e| e.message)
}
#[tauri::command]
pub async fn task_prepare_proposal(
    app: tauri::AppHandle,
    session_id: String,
    proposal_id: String,
) -> Result<TaskRun> {
    let session = session_id.clone();
    let id = proposal_id.clone();
    let proposal = crate::workbench::store::run_store(move |s| {
        crate::workbench::tasks::proposal(&s, &session, &id)
    })
    .await
    .map_err(|e| e.message)?;
    let result = task_prepare(
        app,
        PrepareTask {
            chain: serde_json::from_value(proposal["chain"].clone()).map_err(err)?,
            session_id: Some(session_id.clone()),
            inputs: proposal["inputs"].clone(),
            trigger: serde_json::from_value(proposal["trigger"].clone()).map_err(err)?,
            operation_id: proposal_id.clone(),
            after_failure: Default::default(),
        },
    )
    .await?;
    let task = result.id.clone();
    crate::workbench::store::run_store(move |s| {
        crate::workbench::tasks::resolve_proposal(&s, &session_id, &proposal_id, &task)
    })
    .await
    .map_err(|e| e.message)?;
    Ok(result)
}
#[tauri::command]
pub async fn task_export_chain(app: tauri::AppHandle, chain: Chain) -> Result<Option<String>> {
    definition::validate(&chain)?;
    crate::commands::save_via_dialog(
        &app,
        &format!("{}.chain.json", chain.name),
        "Pipeline chain",
        "json",
        serde_json::to_vec_pretty(&chain).map_err(err)?,
    )
    .await
}

#[tauri::command]
pub async fn task_step_output(
    app: tauri::AppHandle,
    id: String,
    address: String,
    operation: Option<String>,
) -> Result<Value> {
    manager(app)
        .await?
        .db(move |s| s.step_output(&id, &address, operation.as_deref()))
        .await
}
#[tauri::command]
pub async fn task_storage_issues(app: tauri::AppHandle) -> Result<Vec<Value>> {
    manager(app).await?.db(|s| s.storage_issues()).await
}

/// Workspace files remain accessible when the producing Automation store is
/// missing. Backfill only needs a source for receipts predating file adoption.
#[tauri::command]
pub async fn task_delivered_files(
    app: tauri::AppHandle,
    session_id: String,
    offset: u32,
) -> Result<Value> {
    use crate::workbench::store::run_store;
    use crate::workbench::tasks::delivery;
    let warning = if offset == 0 {
        let session = session_id.clone();
        let pending =
            run_store(move |w| delivery::pending(&w, Some(&session), "").map(|v| !v.is_empty()))
                .await
                .map_err(|e| e.message)?;
        if pending {
            let repaired = async {
                if Store::default_root()?
                    .join("tasks.sqlite3")
                    .try_exists()
                    .map_err(err)?
                {
                    let m = manager(app).await?;
                    let _gate = m.gate.lock().await;
                    adapters::delivery::backfill(Some(&m.store), Some(session_id.clone())).await
                } else {
                    adapters::delivery::backfill(None, Some(session_id.clone())).await
                }
            }
            .await;
            repaired.map_or_else(Some, |result| result.warning)
        } else {
            None
        }
    } else {
        None
    };
    let files = run_store(move |w| delivery::list(&w, &session_id, offset))
        .await
        .map_err(|e| e.message)?;
    Ok(json!({"files":files,"warning":warning}))
}

#[tauri::command]
pub async fn task_save_delivered_file(
    app: tauri::AppHandle,
    session_id: String,
    exchange_id: String,
    ordinal: u32,
) -> Result<Option<String>> {
    let file = crate::workbench::store::run_store(move |w| {
        crate::workbench::tasks::delivery::read(&w, &session_id, &exchange_id, ordinal)
    })
    .await
    .map_err(|e| e.message)?;
    let ext = std::path::Path::new(&file.name)
        .extension()
        .and_then(|v| v.to_str())
        .unwrap_or("bin");
    crate::commands::save_via_dialog(&app, &file.name, "Delivered file", ext, file.bytes).await
}

#[tauri::command]
pub async fn task_export_artifact(
    app: tauri::AppHandle,
    id: String,
    address: String,
    operation: Option<String>,
) -> Result<Option<String>> {
    let m = manager(app.clone()).await?;
    let (filename, bytes) = m
        .db(move |s| {
            let output = s.step_output(&id, &address, operation.as_deref())?;
            let mut value = &output;
            if let Some(result) = value.get("result") {
                value = result;
            }
            if let Some(artifact) = value.get("reviewedArtifact") {
                value = artifact;
            }
            let file = adapters::export_file(&s, value)?;
            Ok((file.name, file.bytes))
        })
        .await?;
    let extension = std::path::Path::new(&filename)
        .extension()
        .and_then(|v| v.to_str())
        .unwrap_or("md")
        .to_string();
    crate::commands::save_via_dialog(&app, &filename, "Task artifact", &extension, bytes).await
}
