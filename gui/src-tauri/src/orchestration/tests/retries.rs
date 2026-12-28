//! Steps that try again on their own, and schedules that move past a failed run.
use super::coordinator::coordinator_fixture;
use super::schedules::interval_schedule;
use super::*;
use crate::orchestration::commands::{control, keep_pins};
use crate::orchestration::coordinator::retries::{self, Cause, RETRYING};
use crate::orchestration::store::{AfterFailure, Schedule};
use crate::orchestration::triggers::{EventKind, EventMatch, Outcome, ProjectNotice, Trigger};

/// A run whose arXiv search is in progress, and its operation.
fn searching(m: &Coordinator, name: &str) -> (TaskRun, String) {
    let search = step(
        "search",
        Action::PaperSearch {
            query: "monopsony".into(),
            days: 7,
        },
    );
    let mut run = m
        .store
        .create(
            name,
            chain(vec![search]),
            Scope::default(),
            json!({}),
            now(),
            true,
        )
        .unwrap();
    let operation = dispatch(&mut run);
    m.store.save(&mut run, "stepStarted", "Started").unwrap();
    (run, operation)
}

fn dispatch(run: &mut TaskRun) -> String {
    let Advance::Ready(ready) = state::advance(&run.chain, &mut run.progress, &run.inputs) else {
        panic!("the step should be ready")
    };
    done(&mut run.progress, &ready[0], json!({}));
    run.progress.outputs = json!({});
    run.progress.actions += 1;
    run.state = "running".into();
    let receipt = run.progress.receipts.get_mut("search").unwrap();
    receipt.state = "running".into();
    receipt.output = None;
    receipt.operation = store::id();
    receipt.operation.clone()
}

async fn fail(m: &Coordinator, run: &TaskRun, operation: &str) -> TaskRun {
    m.publish_completion(
        &run.id,
        "search",
        operation,
        Err("arXiv did not respond".into()),
        Some(Cause::Unavailable),
    )
    .await;
    m.store.get(&run.id).unwrap()
}

/// Fills every slot, so a tick can queue a step but never dispatch it.
fn occupy(m: &Coordinator) {
    for slot in 0..4 {
        let (stop, _) = watch::channel(false);
        let busy = (format!("busy-{slot}"), ("other".to_string(), stop));
        m.active.lock().unwrap().insert(busy.0, busy.1);
    }
}

#[tokio::test]
async fn a_failed_search_waits_and_runs_again_without_anyone() {
    let (_temp, m) = coordinator_fixture();
    let (run, operation) = searching(&m, "search");
    let waiting = fail(&m, &run, &operation).await;
    assert_eq!(waiting.state, "waiting");
    let said = waiting.reason.as_deref().unwrap();
    assert!(
        said.starts_with("arXiv did not respond. Trying again "),
        "{said}"
    );
    let receipt = &waiting.progress.receipts["search"];
    assert_eq!(receipt.state, RETRYING);
    assert_eq!(waiting.due_at, receipt.wake_at);
    assert!((50..=70).contains(&(receipt.wake_at.unwrap() - now())));
    assert_eq!(
        waiting.progress.actions, 0,
        "an attempt that did nothing is free"
    );

    // Nothing happens before its time, and the run keeps saying why it waits.
    m.store.touch_due(&run.id, Some(now() - 1)).unwrap();
    m.tick().await.unwrap();
    let early = m.store.get(&run.id).unwrap();
    assert_eq!(early.progress.receipts["search"].state, RETRYING);
    assert_eq!(early.reason, waiting.reason);

    occupy(&m);
    control(&m, run.id.clone(), early.revision, "tryNow".into())
        .await
        .unwrap();
    m.tick().await.unwrap();
    let again = m.store.get(&run.id).unwrap();
    assert!(again.progress.receipts.is_empty());
    assert_eq!(again.state, "queued");
    // The first attempt stays readable and never counts as a retried action.
    let events = m.store.events(&run.id, 0).unwrap();
    let journal = events.iter().find(|e| e.kind == "retry").unwrap();
    assert_eq!(journal.attempts[0].operation, operation);
    assert!(m.store.retried_addresses(&run.id).unwrap().is_empty());
}

#[tokio::test]
async fn after_its_automatic_attempts_a_step_needs_the_researcher() {
    let (_temp, m) = coordinator_fixture();
    let (mut run, mut operation) = searching(&m, "search");
    for _ in 0..3 {
        run = fail(&m, &run, &operation).await;
        assert_eq!(run.state, "waiting");
        run.progress.due_retries(i64::MAX);
        operation = dispatch(&mut run);
        m.store.save(&mut run, "stepStarted", "Started").unwrap();
    }
    run = fail(&m, &run, &operation).await;
    assert_eq!(run.state, "attention");
    assert_eq!(run.reason.as_deref(), Some("arXiv did not respond"));
    assert_eq!(run.progress.receipts["search"].state, "failed");
    // Retry gives the step its automatic attempts back.
    let retried = control(&m, run.id.clone(), run.revision, "retry".into())
        .await
        .unwrap();
    assert!(retried.progress.retries.is_empty());
}

#[tokio::test]
async fn stopping_ends_the_wait_and_a_deadline_leaves_no_room_for_one() {
    let (_temp, m) = coordinator_fixture();
    let (run, operation) = searching(&m, "stopped");
    let waiting = fail(&m, &run, &operation).await;
    let stopped = control(&m, run.id.clone(), waiting.revision, "stop".into())
        .await
        .unwrap();
    assert_eq!(stopped.state, "cancelled");
    assert_eq!(stopped.progress.receipts["search"].state, "failed");

    let (mut run, operation) = searching(&m, "late");
    run.deadline_at = now() + 30;
    m.store.save(&mut run, "fixture", "Late").unwrap();
    assert_eq!(fail(&m, &run, &operation).await.state, "attention");
}

#[tokio::test]
async fn a_usage_limit_waits_for_its_reset() {
    let (_temp, m) = coordinator_fixture();
    let (run, _) = searching(&m, "limited");
    let reset = now() + 7200;
    let known = Cause::UsageLimit {
        resets_at: Some(reset),
    };
    assert_eq!(
        retries::next(&run, "search", known, now()),
        Some(reset + 60)
    );
    // A reset already past, or none at all, is asked about again in an hour.
    for resets_at in [None, Some(now() - 5)] {
        let at = retries::next(&run, "search", Cause::UsageLimit { resets_at }, 1000).unwrap();
        assert!(at == 4600 || at > now(), "{at}");
    }
    let said = retries::reason(known, "ignored", reset);
    assert!(
        said.starts_with("Usage limit reached. Trying again "),
        "{said}"
    );
}

fn continuing(m: &Coordinator, id: &str, after_failure: AfterFailure) -> Schedule {
    let mut schedule = interval_schedule(id, now() - 1);
    schedule.after_failure = after_failure;
    m.store.save_schedule(schedule, None).unwrap()
}

fn needs_attention(m: &Coordinator, schedule: &str) -> TaskRun {
    let id = m.store.schedule_runs(schedule, 0).unwrap()[0].id.clone();
    let mut run = m.store.get(&id).unwrap();
    run.state = "attention".into();
    run.reason = Some("The dataset is missing".into());
    m.store.save(&mut run, "attention", "Missing").unwrap();
    run
}

#[tokio::test]
async fn a_schedule_moves_past_a_failed_run_only_when_told_to() {
    let (_temp, m) = coordinator_fixture();
    for (id, choice) in [
        ("wait", AfterFailure::Wait),
        ("continue", AfterFailure::Continue),
    ] {
        continuing(&m, id, choice);
    }
    m.store.fire_schedules(now()).unwrap();
    let held = needs_attention(&m, "wait");
    let passed = needs_attention(&m, "continue");
    let later = now() + 600;
    m.store.fire_schedules(later).unwrap();

    assert_eq!(m.store.get(&held.id).unwrap().state, "attention");
    assert_eq!(m.store.schedule_runs("wait", 0).unwrap().len(), 1);
    let ended = m.store.get(&passed.id).unwrap();
    assert_eq!(ended.state, "failed");
    assert_eq!(ended.reason.as_deref(), Some("The dataset is missing"));
    assert_eq!(ended.updated_at, passed.updated_at, "when it failed stands");
    assert_eq!(m.store.schedule_runs("continue", 0).unwrap().len(), 2);

    let views = m.store.schedule_views().unwrap();
    let view = |id: &str| views.iter().find(|v| v.schedule.id == id).unwrap();
    assert_eq!(
        view("wait").blocking_run.as_ref().unwrap().state,
        "attention"
    );
    assert_eq!(
        view("continue").blocking_run.as_ref().unwrap().state,
        "queued"
    );
    assert_eq!(view("wait").last_run.as_ref().unwrap().id, held.id);
}

#[tokio::test]
async fn a_failed_run_whose_step_is_still_stopping_holds_the_next_one() {
    let (_temp, m) = coordinator_fixture();
    continuing(&m, "continue", AfterFailure::Continue);
    m.store.fire_schedules(now()).unwrap();
    let mut run = needs_attention(&m, "continue");
    let Advance::Ready(ready) = state::advance(&run.chain, &mut run.progress, &run.inputs) else {
        panic!()
    };
    done(&mut run.progress, &ready[0], json!({}));
    let receipt = run.progress.receipts.values_mut().next().unwrap();
    receipt.state = "running".into();
    m.store.save(&mut run, "fixture", "Stopping").unwrap();
    m.store.fire_schedules(now() + 600).unwrap();
    assert_eq!(m.store.schedule_runs("continue", 0).unwrap().len(), 1);
}

#[tokio::test]
async fn running_a_schedule_now_leaves_its_times_alone() {
    let (_temp, m) = coordinator_fixture();
    let mut schedule = interval_schedule("weekly", now() + 86_400);
    schedule.enabled = false;
    let schedule = m.store.save_schedule(schedule, None).unwrap();
    let run = m
        .store
        .run_schedule_now("weekly", schedule.revision, now())
        .unwrap();
    assert_eq!(run.schedule_id.as_deref(), Some("weekly"));
    assert_eq!(run.state, "queued");
    let kept = m.store.schedules().unwrap().remove(0);
    assert_eq!(kept.next_due_at, schedule.next_due_at);
    assert!(!kept.enabled);
    let again = m
        .store
        .run_schedule_now("weekly", schedule.revision, now() + 1);
    assert!(again.unwrap_err().contains("hasn't finished"));
    assert!(m.store.run_schedule_now("weekly", 99, now()).is_err());
}

#[tokio::test]
async fn an_event_schedule_run_by_hand_still_gives_its_steps_an_event() {
    let (_temp, m) = coordinator_fixture();
    let mut schedule = interval_schedule("builds", 0);
    schedule.next_due_at = None;
    schedule.scope.workspace_id = Some("ws".into());
    schedule.trigger = Trigger::Event {
        on: EventMatch::Build {
            outcome: Outcome::Any,
        },
        settle_seconds: 60,
    };
    let schedule = m.store.save_schedule(schedule, None).unwrap();
    let mut run = m
        .store
        .run_schedule_now("builds", schedule.revision, now())
        .unwrap();
    assert_eq!(run.inputs["event"]["kind"], "build");
    assert_eq!(run.inputs["event"]["count"], 0);
    run.state = "finished".into();
    m.store.save(&mut run, "finished", "Done").unwrap();

    // A build that was waiting to start a run is what this run answers.
    let notice = ProjectNotice {
        kind: EventKind::Build,
        workspace_id: "ws".into(),
        summary: "main.tex built".into(),
        at: now(),
        succeeded: Some(true),
        paths: Vec::new(),
        modified_ms: Default::default(),
        scan_from_ms: None,
        ids: Vec::new(),
        profile_id: None,
        session_id: None,
    };
    assert_eq!(m.store.take_project_event(&notice, now()).unwrap(), 1);
    let run = m
        .store
        .run_schedule_now("builds", schedule.revision, now() + 1)
        .unwrap();
    assert_eq!(run.inputs["event"]["summary"], "main.tex built");
    let kept = m.store.schedules().unwrap().remove(0);
    assert!(kept.pending_event.is_none() && kept.next_due_at.is_none());
}

#[test]
fn new_steps_keep_the_permissions_and_checks_already_approved() {
    let scope = |access: &str, checks: &[(&str, &str)]| Scope {
        access: Some(access.into()),
        checks: checks
            .iter()
            .map(|(id, pin)| (id.to_string(), pin.to_string()))
            .collect(),
        ..Scope::default()
    };
    let saved = scope("approved", &[("tables", "v1"), ("dropped", "v1")]);
    let edited = keep_pins(
        &saved,
        scope("wider", &[("tables", "v2"), ("figures", "v2")]),
    );
    assert_eq!(edited.access.as_deref(), Some("approved"));
    assert_eq!(
        edited.checks,
        scope("", &[("tables", "v1"), ("figures", "v2")]).checks
    );
}

#[tokio::test]
async fn an_edit_prepares_only_what_the_schedule_does_not_have() {
    let check = |id: &str| {
        chain(vec![step(
            id,
            Action::Check {
                profile_id: id.into(),
            },
        )])
    };
    // This check needs approval again, or is gone; the schedule still has it.
    let saved = Scope {
        checks: [("tables".to_string(), "v1".to_string())].into(),
        ..Scope::default()
    };
    let inputs = json!({});
    let kept = adapters::prepare_with(&check("tables"), None, &inputs, &saved)
        .await
        .unwrap();
    assert_eq!(kept.checks, saved.checks);
    assert!(
        adapters::prepare_with(&check("figures"), None, &inputs, &saved)
            .await
            .is_err()
    );
}

#[test]
fn archived_attempt_time_survives_restart_and_caps_the_next_attempt() {
    let (_temp, m) = coordinator_fixture();
    let (mut r, _) = searching(&m, "retry-time");
    r.progress.active_allowance = Some(60);
    let failed = r.progress.receipts.get_mut("search").unwrap();
    failed.state = RETRYING.into();
    failed.started_at = 100;
    failed.finished_at = Some(140);
    failed.wake_at = Some(250);
    let moved = r.progress.due_retries(250);
    r.progress.archive_time(&moved, 60);
    m.store.save(&mut r, "retry", "test").unwrap();
    let mut r = m.store.get(&r.id).unwrap();
    assert_eq!(r.progress.remaining_active(), 20);
    let Advance::Ready(ready) = state::advance(&r.chain, &mut r.progress, &r.inputs) else {
        panic!()
    };
    assert_eq!(ready[0].cutoff(&r.progress, 400, 250), 270);
    assert!(r.progress.due_retries(300).is_empty());
}
