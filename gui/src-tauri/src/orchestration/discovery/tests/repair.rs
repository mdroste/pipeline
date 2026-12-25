//! What happens to a run when a reply can't be taken up.
use super::*;
use crate::agent_runtime::events::NormalizedEvent;

#[tokio::test]
async fn a_poll_write_failure_keeps_the_live_child_and_retries_bookkeeping() {
    let _turn = crate::orchestration::tests::exclusive_turn_state().await;
    let temp = tempfile::tempdir().unwrap();
    let c = coordinator(&temp);
    let (_w, p, child, _) = author_turn(&c, crate::workbench::runtime::kind::API_NAMESPACE);
    storage::touch_due(&c.store, &p.run.id, Some(now() - 1)).unwrap();
    c.store
        .connection()
        .unwrap()
        .execute_batch(
            "CREATE TRIGGER reject_poll BEFORE UPDATE OF due_at ON discovery_runs
         WHEN NEW.state = OLD.state AND NEW.due_at != OLD.due_at
         BEGIN SELECT RAISE(FAIL, 'temporary poll write failure'); END;",
        )
        .unwrap();
    assert!(tick(&c)
        .await
        .unwrap_err()
        .contains("temporary poll write failure"));
    let kept = storage::load(&c.store, &p.run.id).unwrap();
    assert_eq!(kept.run.state, p.run.state);
    assert_eq!(kept.run.active_child.as_ref(), Some(&child.id));
    assert_eq!(kept.run.stop_outcome, None);
    assert_eq!(c.store.get(&child.id).unwrap().state, child.state);
    assert_eq!(kept.run.actions_reserved, p.run.actions_reserved);
    c.store
        .connection()
        .unwrap()
        .execute_batch("DROP TRIGGER reject_poll;")
        .unwrap();
    tick(&c).await.unwrap();
    let retried = storage::load(&c.store, &p.run.id).unwrap();
    assert!(retried.run.due_at.unwrap() > now());
    assert_eq!(retried.run.active_child, kept.run.active_child);
    assert_eq!(retried.run.actions_reserved, kept.run.actions_reserved);
}

/// Finishes the active child with this reply, as the coordinator would.
fn reply(c: &Coordinator, p: &Portfolio, text: &str) -> TaskRun {
    let mut child = c.store.get(p.run.active_child.as_ref().unwrap()).unwrap();
    let output = json!({"state":"completed","finalText":text,"cursor":child.scope.session_cursor});
    let receipt = child
        .progress
        .receipts
        .entry("action".into())
        .or_insert_with(|| crate::orchestration::state::Receipt {
            action_kind: None,
            sequence: 1,
            address: "action".into(),
            step_id: "action".into(),
            label: "Investigate".into(),
            state: "completed".into(),
            operation: store::id(),
            started_at: now(),
            finished_at: None,
            wake_at: None,
            output: None,
            error: None,
            child: None,
        });
    receipt.state = "completed".into();
    receipt.finished_at = Some(now());
    child.progress.outputs = json!({"action":output});
    child.state = "finished".into();
    c.store.save(&mut child, "finished", "Finished").unwrap();
    child
}

/// The author's first turn ends, and the paper's scope moves with it.
fn first_turn_ended(c: &Coordinator, w: &crate::workbench::store::Store, child: &mut TaskRun) {
    let session = child.scope.session_id.clone().unwrap();
    let binding = w.active_binding(&session).unwrap().unwrap();
    w.project_codex_event(
        &binding.id,
        &NormalizedEvent::TurnCompleted {
            epoch: 1,
            thread_id: binding.provider_thread_id.clone(),
            turn_id: "turn-1".into(),
            status: "completed".into(),
            turn: json!({"id":"turn-1","status":"completed"}),
        },
    )
    .unwrap();
    child.scope.session_cursor = Some(crate::workbench::tasks::cursor(w, &session).unwrap());
    c.store.save(child, "fixture", "Ended").unwrap();
}

#[tokio::test]
async fn replies_that_keep_failing_wait_for_the_researcher_and_retry_tells_the_model_why() {
    let _turn = crate::orchestration::tests::exclusive_turn_state().await;
    let temp = tempfile::tempdir().unwrap();
    let c = coordinator(&temp);
    let (w, mut p, mut child, _) = author_turn(&c, crate::workbench::runtime::kind::API_NAMESPACE);
    first_turn_ended(&c, &w, &mut child);
    for repairs in 1..=2 {
        reply(&c, &p, "Not the contract");
        advance(&c, &mut p).await.unwrap();
        assert_eq!(p.run.state, "running", "{}", p.run.reason);
        assert_eq!(p.run.repairs, repairs);
    }
    let dispatched = p.run.actions_reserved;
    reply(&c, &p, "Not the contract");
    advance(&c, &mut p).await.unwrap();
    assert_eq!(p.run.state, "attention");
    assert!(p
        .run
        .reason
        .starts_with("Research response could not be adopted"));
    assert!(p.run.active_child.is_none());
    assert!(!p.run.terminal());
    let session = p.papers[0].scope.as_ref().unwrap().session_id.clone();
    assert!(workspace::role_policy(&w, session.as_deref().unwrap())
        .unwrap()
        .is_some());

    assert_eq!(commands::retry(&c, &mut p).await.unwrap(), None);
    save(&c, &mut p, "retry", None).await.unwrap();
    assert_eq!(p.run.state, "running");
    assert_eq!(p.run.repairs, 1);
    let prompt = prompts::prompt(&p).unwrap();
    assert!(prompt.contains("Repair the response contract"), "{prompt}");
    advance(&c, &mut p).await.unwrap();
    assert_eq!(p.run.actions_reserved, dispatched + 1);
    assert!(p.run.active_child.is_some());
}

#[tokio::test]
async fn pausing_does_not_hide_a_reply_that_needs_the_researcher() {
    let _turn = crate::orchestration::tests::exclusive_turn_state().await;
    let temp = tempfile::tempdir().unwrap();
    let c = coordinator(&temp);
    let (_w, mut p, _child, _) = author_turn(&c, crate::workbench::runtime::kind::API_NAMESPACE);
    p.run.repairs = 2;
    p.run.state = "paused".into();
    storage::save(&c.store, &mut p, "pause", None).unwrap();
    reply(&c, &p, "Not the contract");
    advance(&c, &mut p).await.unwrap();
    assert_eq!(p.run.state, "attention");
}

#[tokio::test]
async fn a_reply_naming_a_file_that_is_not_there_gets_a_repair() {
    let _turn = crate::orchestration::tests::exclusive_turn_state().await;
    let temp = tempfile::tempdir().unwrap();
    let c = coordinator(&temp);
    let (w, mut p, mut child, _) = author_turn(&c, crate::workbench::runtime::kind::API_NAMESPACE);
    first_turn_ended(&c, &w, &mut child);
    let mut text = qualification::response(&p);
    text["files"] = json!(["results/missing.csv"]);
    reply(&c, &p, &text.to_string());
    advance(&c, &mut p).await.unwrap();
    assert_eq!(p.run.repairs, 1);
    assert_eq!(p.run.state, "running");
    assert!(p.papers[0].rounds.is_empty());
}

#[tokio::test]
async fn a_failure_to_save_costs_no_repair_and_retry_reads_the_same_reply_again() {
    let _turn = crate::orchestration::tests::exclusive_turn_state().await;
    let temp = tempfile::tempdir().unwrap();
    let c = coordinator(&temp);
    let (w, p, mut child, _) = author_turn(&c, crate::workbench::runtime::kind::API_NAMESPACE);
    first_turn_ended(&c, &w, &mut child);
    let text = qualification::response(&p).to_string();
    let child = reply(&c, &p, &text);
    let reserved = p.run.actions_reserved;
    // A file where artifact storage belongs makes every save fail.
    let blobs = c.store.root.join("blobs");
    let _ = std::fs::remove_dir_all(&blobs);
    std::fs::write(&blobs, "").unwrap();

    tick_run(&c, &p.run.id).await.unwrap();
    let mut p = storage::load(&c.store, &p.run.id).unwrap();
    assert_eq!(p.run.state, "attention", "{}", p.run.reason);
    assert!(p.run.reason.contains("could not save"), "{}", p.run.reason);
    assert_eq!(p.run.repairs, 0);
    assert_eq!(p.run.active_child.as_ref(), Some(&child.id));
    assert_eq!(p.run.actions_reserved, reserved);

    std::fs::remove_file(&blobs).unwrap();
    assert_eq!(commands::retry(&c, &mut p).await.unwrap(), None);
    save(&c, &mut p, "retry", None).await.unwrap();
    tick_run(&c, &p.run.id).await.unwrap();
    let p = storage::load(&c.store, &p.run.id).unwrap();
    assert_eq!(p.papers[0].rounds.len(), 1, "{}", p.run.reason);
    assert_eq!(p.run.repairs, 0);
    assert_ne!(p.run.active_child.as_ref(), Some(&child.id));
}

#[tokio::test]
async fn retry_adopts_a_journaled_child_without_reserving_another_action() {
    let _turn = crate::orchestration::tests::exclusive_turn_state().await;
    let temp = tempfile::tempdir().unwrap();
    let c = coordinator(&temp);
    let (w, mut p, mut child, _) = author_turn(&c, crate::workbench::runtime::kind::API_NAMESPACE);
    first_turn_ended(&c, &w, &mut child);
    let op = child.progress.receipts["action"].operation.clone();
    child.progress.receipts.get_mut("action").unwrap().state = "unknown".into();
    child.state = "attention".into();
    c.store
        .write(&mut child, "recovery", "Interrupted")
        .unwrap();
    let result = json!({"state":"completed","finalText":qualification::response(&p).to_string()});
    crate::orchestration::durable::atomic_json(
        &c.store.root.join("actions").join(&op).join("result.json"),
        &result,
    )
    .unwrap();
    p.run.state = "attention".into();
    storage::save(&c.store, &mut p, "attention", None).unwrap();
    let reserved = p.run.actions_reserved;
    assert!(commands::retry(&c, &mut p).await.unwrap().is_none());
    save(&c, &mut p, "retry", None).await.unwrap();
    advance(&c, &mut p).await.unwrap();
    let recovered = c.store.get(&child.id).unwrap();
    assert_eq!(recovered.progress.receipts["action"].operation, op);
    assert_eq!(recovered.progress.receipts["action"].state, "completed");
    assert_eq!(recovered.progress.outputs["action"], result);
    assert_eq!(p.run.actions_reserved, reserved);
}

/// A reply too long to use, found only when an unknown receipt is recovered:
/// saving the recovered child wakes the run, and the repair must still be saved.
#[tokio::test]
async fn a_recovered_reply_too_long_still_gets_its_repair_turn() {
    let _turn = crate::orchestration::tests::exclusive_turn_state().await;
    let temp = tempfile::tempdir().unwrap();
    let c = coordinator(&temp);
    let (_w, p, mut child, _) = author_turn(&c, crate::workbench::runtime::kind::API_NAMESPACE);
    child.state = "attention".into();
    let receipt = child.progress.receipts.get_mut("action").unwrap();
    receipt.state = "unknown".into();
    let operation = receipt.operation.clone();
    c.store.save(&mut child, "fixture", "Lost").unwrap();
    crate::orchestration::durable::atomic_json(
        &c.store
            .root
            .join("actions")
            .join(operation)
            .join("result.json"),
        &json!({"state":"completed","replyTooLong":true,"cursor":"turn:completed","text":"Part of it"}),
    )
    .unwrap();
    let mut p = storage::load(&c.store, &p.run.id).unwrap();
    // The repair is saved before its turn is sent; this fixture's conversation
    // has no real turn to send it after, as in the test above.
    advance(&c, &mut p).await.ok();
    let stored = storage::load(&c.store, &p.run.id).unwrap();
    assert_eq!(stored.run.state, "running", "{}", stored.run.reason);
    assert_eq!(stored.run.repairs, 1);
    assert!(
        stored.run.reason.contains("too long"),
        "{}",
        stored.run.reason
    );
}
