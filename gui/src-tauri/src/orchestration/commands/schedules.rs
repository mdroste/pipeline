//! Lists, edits and runs the schedules, and keeps what a schedule was approved to use.
use super::runs::check_inputs;
use crate::orchestration::definition::Chain;
use crate::orchestration::store::{now, Result, Schedule, ScheduleView, Scope, Summary, TaskRun};
use crate::orchestration::triggers::Trigger;
use crate::orchestration::{adapters, manager, project_events, store};
use serde::Deserialize;

#[tauri::command]
pub async fn task_schedules(app: tauri::AppHandle) -> Result<Vec<ScheduleView>> {
    manager(app).await?.db(|s| s.schedule_views()).await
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

pub(in crate::orchestration) fn update_schedule_timing(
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
pub(in crate::orchestration) async fn refreshed_scope(schedule: &Schedule) -> Result<Scope> {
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
pub(in crate::orchestration) async fn edited_scope(
    schedule: &Schedule,
    chain: &Chain,
) -> Result<Scope> {
    let session = schedule.scope.session_id.clone();
    let prepared =
        adapters::prepare_with(chain, session, &schedule.inputs, &schedule.scope).await?;
    adapters::refuse_repeated_edits(chain, &prepared).await?;
    Ok(keep_pins(&schedule.scope, prepared))
}

pub(in crate::orchestration) fn keep_pins(saved: &Scope, prepared: Scope) -> Scope {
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
