//! Recovery after a restart, and the turns a run takes in its conversation.
use super::*;

#[tokio::test]
async fn recovered_failure_is_durable_before_discovery_classifies_it() {
    let temp = tempfile::tempdir().unwrap();
    let store = store::Store::open(temp.path()).unwrap();
    let c = crate::orchestration::tests::coordinator(store);
    let chain = Chain {
        schema_version: 1,
        name: "Recovery".into(),
        description: String::new(),
        limits: Limits::default(),
        steps: vec![Step {
            id: "action".into(),
            label: "Action".into(),
            action: Action::Delay { seconds: 1 },
        }],
    };
    let mut child = c
        .store
        .create(
            "recovered-failure",
            chain,
            store::Scope::default(),
            json!({}),
            now(),
            true,
        )
        .unwrap();
    child.state = "attention".into();
    let operation = store::id();
    child.progress.receipts.insert(
        "action".into(),
        crate::orchestration::state::Receipt {
            label: "Action".into(),
            operation: operation.clone(),
            started_at: now(),
            ..receipt("action", "unknown")
        },
    );
    c.save(&mut child, "fixture", "fixture").await.unwrap();
    crate::orchestration::durable::atomic_json(
        &c.store
            .root
            .join("actions")
            .join(operation)
            .join("result.json"),
        &json!({"state":"failed"}),
    )
    .unwrap();
    c.recover_child(&child).await.unwrap();
    let stored = c.store.get(&child.id).unwrap();
    assert_eq!(stored.progress.receipts["action"].state, "failed");
    assert_eq!(failure_state(Some(&stored), false), "attention");
}

#[tokio::test]
async fn a_turn_lost_in_a_restart_can_be_retried_without_charging_the_closed_time() {
    let _turn = crate::orchestration::tests::exclusive_turn_state().await;
    let temp = tempfile::tempdir().unwrap();
    let c = coordinator(&temp);
    let (w, mut p, child, _) = author_turn(&c, crate::workbench::runtime_kind::API_NAMESPACE);
    let session = child.scope.session_id.clone().unwrap();
    let submission = format!("task-{}", child.progress.receipts["action"].operation);
    after_restart(&c, &mut p);
    assert_eq!(c.store.get(&child.id).unwrap().state, "attention");

    tick(&c).await.unwrap();
    let mut p = storage::load(&c.store, &p.run.id).unwrap();
    assert_eq!(p.run.state, "attention");
    assert!(p.run.due_at.is_none());
    assert!(p.run.stop_outcome.is_none());
    assert_eq!(p.run.active_child.as_ref(), Some(&child.id));
    assert_eq!(
        crate::workbench::tasks::outcome(&w, &session, &submission)
            .unwrap()
            .unwrap()["state"],
        "interrupted"
    );
    assert_eq!(
        c.store.get(&child.id).unwrap().progress.receipts["action"].state,
        "failed"
    );
    assert!(workspace::role_policy(&w, &session).unwrap().is_some());

    let adopted = commands::retry(&c, &mut p).await.unwrap();
    assert_eq!(adopted.as_ref(), Some(&child.id));
    save(&c, &mut p, "retry", adopted).await.unwrap();
    assert!(p.run.active_seconds <= 1800);
    tick(&c).await.unwrap();
    let p = storage::load(&c.store, &p.run.id).unwrap();
    assert_eq!(p.run.state, "running");
    assert_ne!(p.run.active_child.as_ref(), Some(&child.id));
    assert!(p.run.active_child.is_some());
    assert_eq!(p.run.actions_reserved, 2);
}

#[tokio::test]
async fn a_lost_turn_no_runtime_can_settle_still_needs_attention() {
    let _turn = crate::orchestration::tests::exclusive_turn_state().await;
    let temp = tempfile::tempdir().unwrap();
    let c = coordinator(&temp);
    // No desktop handle means the Codex connection is unavailable.
    let (w, mut p, child, _) = author_turn(&c, "codex-app-server-v1");
    let submission = format!("task-{}", child.progress.receipts["action"].operation);
    after_restart(&c, &mut p);
    tick(&c).await.unwrap();
    let p = storage::load(&c.store, &p.run.id).unwrap();
    assert_eq!(p.run.state, "attention");
    assert!(p.run.stop_outcome.is_none());
    assert_eq!(
        c.store.get(&child.id).unwrap().progress.receipts["action"].state,
        "unknown"
    );
    assert_eq!(
        crate::workbench::tasks::outcome(&w, child.scope.session_id.as_ref().unwrap(), &submission)
            .unwrap()
            .unwrap()["state"],
        "running"
    );
}

#[tokio::test]
async fn retry_readopts_the_paper_conversation_after_a_failed_author_turn() {
    use crate::agent_runtime::events::NormalizedEvent;
    let _turn = crate::orchestration::tests::exclusive_turn_state().await;
    let temp = tempfile::tempdir().unwrap();
    let c = coordinator(&temp);
    let (w, mut p, mut child, thread) =
        author_turn(&c, crate::workbench::runtime_kind::API_NAMESPACE);
    let session = child.scope.session_id.clone().unwrap();
    let binding = w.active_binding(&session).unwrap().unwrap();
    w.project_event(
        &binding.id,
        &NormalizedEvent::TurnCompleted {
            epoch: 1,
            thread_id: thread,
            turn_id: "turn-1".into(),
            status: "failed".into(),
            turn: json!({"id":"turn-1","status":"failed"}),
        },
    )
    .unwrap();
    let receipt = child.progress.receipts.get_mut("action").unwrap();
    receipt.state = "failed".into();
    let finished = now();
    receipt.started_at = finished - 90;
    receipt.finished_at = Some(finished);
    child.progress.archived_seconds = 40;
    child.state = "attention".into();
    c.store.save(&mut child, "attention", "Failed").unwrap();
    p.run.state = "attention".into();
    p.run.due_at = None;
    storage::save(&c.store, &mut p, "attention", None).unwrap();
    let stale = p.papers[0].scope.clone().unwrap();
    let authority = p.papers[0].authority.clone().unwrap();
    assert!(research::refresh_scope(&w, &stale, &authority).is_err());

    let adopted = commands::retry(&c, &mut p).await.unwrap();
    assert_eq!(adopted.as_ref(), Some(&child.id));
    save(&c, &mut p, "retry", adopted).await.unwrap();
    assert_eq!(p.run.active_seconds, 130);
    assert!(p.run.active_child.is_none());
    assert!(storage::save(&c.store, &mut p, "again", Some(&child.id)).is_err());

    tick(&c).await.unwrap();
    let p = storage::load(&c.store, &p.run.id).unwrap();
    assert_eq!(p.run.state, "running", "{}", p.run.reason);
    assert_ne!(p.run.active_child.as_ref(), Some(&child.id));
    assert!(p.run.active_child.is_some());
    assert_eq!(p.run.actions_reserved, 2);
}

#[tokio::test]
async fn a_discovery_action_reaches_the_runtime_boundary_of_a_real_submission() {
    let _turn = crate::orchestration::tests::exclusive_turn_state().await;
    let temp = tempfile::tempdir().unwrap();
    let c = coordinator(&temp);
    let (_w, p) = started(&c);
    c.tick().await.unwrap();
    let dispatched = storage::load(&c.store, &p.run.id).unwrap();
    let id = dispatched.run.active_child.as_ref().unwrap();
    let child = crate::orchestration::tests::settled(&c, id).await;
    assert_eq!(
        child.progress.receipts["action"].error.as_deref(),
        Some("Workspace execution requires the desktop runtime")
    );
    // Nothing was sent, so a Retry remains available.
    // The receipt can settle before completion finishes updating its parent.
    // Use the coordinator gate, just as the production scheduler does.
    c.tick().await.unwrap();
    let p = storage::load(&c.store, &p.run.id).unwrap();
    assert_eq!(p.run.state, "attention");
}

#[tokio::test]
async fn the_final_delivery_tolerates_a_draft_and_moved_research_context() {
    let _turn = crate::orchestration::tests::exclusive_turn_state().await;
    let temp = tempfile::tempdir().unwrap();
    let c = coordinator(&temp);
    let (w, mut p) = started(&c);
    for _ in 0..300 {
        if p.run.phase == Phase::Deliver {
            break;
        }
        adopt(&mut p).unwrap();
    }
    assert_eq!(p.run.phase, Phase::Deliver);
    p.run.definition.review_profile_id = None;
    storage::save(&c.store, &mut p, "ready", None).unwrap();
    let session = p.run.source_session_id.clone();
    // The conversation's research context moves, and the researcher starts a draft.
    let before = crate::workbench::tasks::binding(&w, &session).unwrap();
    crate::workbench::tasks::deliver(&w, &session, &store::id(), json!({"report":"Earlier"}))
        .unwrap();
    let current = w.session_snapshot(&session).unwrap().session;
    w.update_session(crate::workbench::store::UpdateSessionRequest {
        draft: Some("An unsent idea".into()),
        ..crate::workbench::store::UpdateSessionRequest::at(
            session.clone(),
            current.revision,
            store::id(),
        )
    })
    .unwrap();
    let after = crate::workbench::tasks::binding(&w, &session).unwrap();
    assert_ne!(before.harness_fingerprint, after.harness_fingerprint);

    c.tick().await.unwrap();
    let dispatched = storage::load(&c.store, &p.run.id).unwrap();
    let id = dispatched.run.active_child.clone().unwrap();
    let child = crate::orchestration::tests::settled(&c, &id).await;
    assert_eq!(
        child.progress.receipts["action"].state, "completed",
        "{:?}",
        child.progress.receipts["action"].error
    );
    for _ in 0..4 {
        c.tick().await.unwrap();
    }
    let done = storage::load(&c.store, &p.run.id).unwrap();
    assert!(
        matches!(done.run.state.as_str(), "completed" | "partial"),
        "{}: {}",
        done.run.state,
        done.run.reason
    );
    assert_eq!(
        w.session_snapshot(&session).unwrap().session.draft,
        "An unsent idea"
    );
}

#[test]
fn the_shortlist_waits_past_the_deadline_and_keeps_the_time_left() {
    let temp = tempfile::tempdir().unwrap();
    let s = store::Store::open(temp.path()).unwrap();
    let mut p = fixture(Mode::Supervised, 50);
    storage::create(&s, &p.run, "start", "fingerprint").unwrap();
    until_selection(&mut p);
    assert_eq!(p.run.state, "awaitingSelection");
    let waited = 10 * 3600;
    let left = p.run.deadline_at - now();
    p.run.selection_since = Some(now() - waited);
    p.run.deadline_at = now() + left - waited;
    assert!(p.run.deadline_at <= now());
    storage::save(&s, &mut p, "shortlist", None).unwrap();
    assert!(!p.run.deadline_passed());
    // Past the old deadline, the run is not due at all.
    assert!(storage::due(&s).unwrap().is_empty());
    assert!(
        s.next_due().unwrap().is_none_or(|t| t > now() + 30),
        "the coordinator must not spin"
    );
    let shortlist = p.run.selection.as_ref().unwrap().shortlist.clone();
    let chosen = vec![shortlist[0]];
    let hash = p.run.selection_hash.clone().unwrap();
    storage::select(&s, &mut p, &hash, chosen, "choose").unwrap();
    assert_eq!(p.run.state, "running");
    assert!(p.run.selection_since.is_none());
    assert!((left - 5..=left + 5).contains(&(p.run.deadline_at - now())));
    assert!(!p.run.deadline_passed());
}

#[tokio::test]
async fn a_paused_shortlist_resumes_past_the_old_deadline_and_stops_polling() {
    let temp = tempfile::tempdir().unwrap();
    let c = coordinator(&temp);
    let mut p = fixture(Mode::Supervised, 50);
    storage::create(&c.store, &p.run, "start", "fingerprint").unwrap();
    until_selection(&mut p);
    p.run.selection_since = Some(now() - 100);
    p.run.deadline_at = now() - 1;
    // A resumed shortlist comes due once, and nothing else happens until a choice.
    p.run.due_at = Some(now());
    storage::save(&c.store, &mut p, "resume", None).unwrap();
    let revision = p.run.revision;
    tick(&c).await.unwrap();
    let stored = storage::load(&c.store, &p.run.id).unwrap();
    assert_eq!(stored.run.state, "awaitingSelection");
    assert_eq!(stored.run.revision, revision);
    assert!(storage::due(&c.store).unwrap().is_empty());
}

#[tokio::test]
async fn a_running_action_polls_without_writing_a_revision_or_event() {
    let _turn = crate::orchestration::tests::exclusive_turn_state().await;
    let temp = tempfile::tempdir().unwrap();
    let c = coordinator(&temp);
    let (_w, mut p, _child, _) = author_turn(&c, crate::workbench::runtime_kind::API_NAMESPACE);
    let revision = p.run.revision;
    let events = storage::events(&c.store, &p.run.id, 0).unwrap().len();
    for _ in 0..3 {
        advance(&c, &mut p).await.unwrap();
    }
    assert_eq!(
        storage::get(&c.store, &p.run.id).unwrap().revision,
        revision
    );
    assert_eq!(
        storage::events(&c.store, &p.run.id, 0).unwrap().len(),
        events
    );
}

#[tokio::test]
async fn a_reply_too_long_to_use_gets_a_repair_turn_and_keeps_its_cursor() {
    let _turn = crate::orchestration::tests::exclusive_turn_state().await;
    let temp = tempfile::tempdir().unwrap();
    let c = coordinator(&temp);
    let (_w, mut p, child, _) = author_turn(&c, crate::workbench::runtime_kind::API_NAMESPACE);
    let reply = json!({"state":"completed","replyTooLong":true,"cursor":"turn:completed","text":"Part of it"});
    c.complete(&child.id, "action", Ok(reply)).await.unwrap();
    let failed = c.store.get(&child.id).unwrap();
    assert_eq!(failed.state, "attention");
    assert_eq!(failed.progress.receipts["action"].state, "failed");
    assert_eq!(
        failed.scope.session_cursor.as_deref(),
        Some("turn:completed")
    );
    p = storage::load(&c.store, &p.run.id).unwrap();
    advance(&c, &mut p).await.ok();
    let stored = storage::load(&c.store, &p.run.id).unwrap();
    assert_eq!(stored.run.state, "running", "{}", stored.run.reason);
    assert_eq!(stored.run.repairs, 1);
    assert!(
        stored.run.reason.contains("too long"),
        "{}",
        stored.run.reason
    );
    assert_eq!(
        stored.papers[0]
            .scope
            .as_ref()
            .unwrap()
            .session_cursor
            .as_deref(),
        Some("turn:completed")
    );
}
