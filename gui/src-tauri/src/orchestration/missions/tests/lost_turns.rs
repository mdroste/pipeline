//! A turn that a restart cut off.
use super::*;

#[test]
fn a_lost_action_is_never_charged_for_the_time_the_app_was_closed() {
    let (_temp, s, mut m) = fixture();
    m.definition.budget.active_seconds = 3600;
    m.definition.budget.action_timeout_seconds = 3600;
    storage::save(&s, &mut m, "budget", "Limits").unwrap();
    let chain = child_chain(&m).unwrap();
    let scope = m.planner_scope.clone();
    let mut child = storage::admit(&s, &mut m, chain, scope).unwrap();
    child.state = "running".into();
    // Started three days ago, last seen running ten minutes in.
    let started = now() - 3 * 86400;
    child
        .progress
        .receipts
        .insert("action".into(), timed_receipt("running", started, None));
    s.save(&mut child, "running", "Started").unwrap();
    s.set_preference(store::HEARTBEAT, &json!(started + 600))
        .unwrap();
    s.recover().unwrap();
    let child = s.get(&child.id).unwrap();
    assert_eq!(
        child.progress.receipts["action"].finished_at,
        Some(started + 600)
    );
    let mut lost = m.clone();
    account(&mut lost, &child);
    assert_eq!(lost.active_seconds, 600);
    assert!(!exhausted(&lost));

    // With no record of the last moment, the action's own time limit applies.
    let mut unrecorded = child.clone();
    unrecorded
        .progress
        .receipts
        .get_mut("action")
        .unwrap()
        .finished_at = None;
    let mut bounded = m.clone();
    account(&mut bounded, &unrecorded);
    assert_eq!(
        bounded.active_seconds,
        u64::from(child.chain.limits.action_timeout_secs)
    );
}

/// A mission whose planner conversation is real, with its turn lost in a restart.
fn lost_turn(s: &Store, mut m: Mission) -> (crate::workbench::store::Store, Mission, TaskRun) {
    let w = crate::orchestration::tests::disposable_workspace();
    let source =
        crate::workbench::discovery::legacy_source(&w, &store::id(), "Mission", false).unwrap();
    let b = crate::workbench::tasks::binding(&w, &source).unwrap();
    let planner = Scope {
        session_id: Some(b.session_id),
        workspace_id: b.workspace_id,
        session_cursor: Some(b.cursor),
        harness_fingerprint: Some(b.harness_fingerprint),
        connection_id: b.connection_id,
        runtime_root: Some(b.runtime_root),
        root_identity: Some(b.root_identity),
        ..Scope::default()
    };
    m.planner_scope = planner.clone();
    m.authority_fingerprints
        .insert(source.clone(), workspace::authority(&w, &source).unwrap());
    let chain = child_chain(&m).unwrap();
    let mut child = storage::admit(s, &mut m, chain, planner).unwrap();
    let operation = store::id();
    let thread = format!("thread-{operation}");
    let binding = w
        .bind_session(
            &source,
            crate::workbench::runtime_kind::API_NAMESPACE,
            &thread,
        )
        .unwrap();
    w.record_turn_submission(&binding.id, &format!("task-{operation}"), "turn-1")
        .unwrap();
    child.state = "running".into();
    let mut started = timed_receipt("running", now() - 3 * 86400, None);
    started.operation = operation;
    child.progress.receipts.insert("action".into(), started);
    s.save(&mut child, "running", "Started").unwrap();
    s.recover().unwrap();
    let mut m = storage::get(s, &m.id).unwrap();
    m.state = "attention".into();
    m.due_at = None;
    storage::save(s, &mut m, "attention", "Interrupted").unwrap();
    (w, m, s.get(&child.id).unwrap())
}

#[tokio::test]
async fn check_saved_results_settles_a_lost_turn_and_explains_what_it_found() {
    let _turn = crate::orchestration::tests::exclusive_turn_state().await;
    let (_temp, s, m) = fixture();
    let c = coordinator(s.clone());
    let (w, mut m, child) = lost_turn(&s, m);
    let session = child.scope.session_id.clone().unwrap();
    let operation = child.progress.receipts["action"].operation.clone();
    let error = commands::reconcile(&c, &mut m).await.unwrap_err();
    assert_eq!(
        error,
        "This step did not finish. Choose Retry interrupted action to run it again."
    );
    assert_eq!(
        crate::workbench::tasks::outcome(&w, &session, &format!("task-{operation}"))
            .unwrap()
            .unwrap()["state"],
        "interrupted"
    );
    // The result of the check is on record, not recomputed each time.
    assert_eq!(
        s.get(&child.id).unwrap().progress.receipts["action"].state,
        "failed"
    );
    assert_eq!(m.state, "attention");
}

#[tokio::test]
async fn check_saved_results_adopts_a_journaled_result_without_replaying_it() {
    let _turn = crate::orchestration::tests::exclusive_turn_state().await;
    let (_temp, s, m) = fixture();
    let c = coordinator(s.clone());
    let (_w, mut m, child) = lost_turn(&s, m);
    let operation = child.progress.receipts["action"].operation.clone();
    let result = json!({"state":"completed","text":serde_json::to_string(&plan()).unwrap()});
    crate::orchestration::durable::atomic_json(
        &s.root.join("actions").join(&operation).join("result.json"),
        &result,
    )
    .unwrap();
    commands::reconcile(&c, &mut m).await.unwrap();
    assert_eq!(m.state, "running");
    let stored = s.get(&child.id).unwrap();
    assert_eq!(stored.state, "queued");
    assert_eq!(stored.progress.receipts["action"].state, "completed");
    assert_eq!(stored.progress.outputs["action"], result);
    assert_eq!(m.active_child.as_ref(), Some(&child.id));
}

#[tokio::test]
async fn retry_after_a_restart_keeps_the_budget_the_closed_time_would_have_used() {
    let _turn = crate::orchestration::tests::exclusive_turn_state().await;
    let (_temp, s, m) = fixture();
    let c = coordinator(s.clone());
    let (_w, mut m, _child) = lost_turn(&s, m);
    commands::retry(&c, &mut m).await.unwrap();
    assert_eq!(m.state, "queued");
    assert!(m.active_child.is_none());
    assert!(m.active_seconds <= u64::from(m.definition.budget.action_timeout_seconds));
    assert!(!exhausted(&m));
}
