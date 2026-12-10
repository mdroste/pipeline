//! A turn that is still stopping when the run looks at it again.
use super::*;

/// A timed-out turn, once its interrupt is sent, can still have a live owner
/// for a moment. That is ordinary, so the run waits rather than ending.
#[tokio::test]
async fn a_turn_still_stopping_is_waited_for_and_never_ends_the_run() {
    let _turn = crate::orchestration::tests::exclusive_turn_state().await;
    let temp = tempfile::tempdir().unwrap();
    let c = coordinator(&temp);
    let (w, mut p, child, thread) = author_turn(&c, "codex-app-server-v1");
    after_restart(&c, &mut p);
    let count = |id: &str| storage::events(&c.store, id, 0).unwrap().len();
    crate::workbench::runtime::turns::run_test_turn(
        child.scope.session_id.as_deref().unwrap(),
        1,
        &thread,
        "turn-1",
    );
    let result = tick(&c).await;
    let settling = storage::load(&c.store, &p.run.id).unwrap();
    let events = count(&p.run.id);
    // Later polls change only the next check.
    p.run.revision = settling.run.revision;
    c.store
        .connection()
        .unwrap()
        .execute(
            "UPDATE discovery_runs SET due_at=?2 WHERE id=?1",
            rusqlite::params![p.run.id, now()],
        )
        .unwrap();
    let repeat = tick(&c).await;
    crate::workbench::runtime::finish_local_turn(1, &thread, "turn-1");
    result.unwrap();
    repeat.unwrap();
    let again = storage::load(&c.store, &p.run.id).unwrap();
    assert_eq!(settling.run.state, "running");
    assert!(settling.run.stop_outcome.is_none());
    assert_eq!(settling.run.active_child.as_ref(), Some(&child.id));
    assert_eq!(again.run.revision, settling.run.revision);
    assert_eq!(count(&p.run.id), events);
    drop(w);
}

/// A turn that outlasts the wait goes to attention. It never ends the run.
#[tokio::test]
async fn a_turn_that_never_stops_needs_attention_after_the_wait() {
    let _turn = crate::orchestration::tests::exclusive_turn_state().await;
    let temp = tempfile::tempdir().unwrap();
    let c = coordinator(&temp);
    let (_w, mut p, child, thread) = author_turn(&c, "codex-app-server-v1");
    after_restart(&c, &mut p);
    c.store
        .connection()
        .unwrap()
        .execute(
            "UPDATE runs SET body=json_set(body,'$.updatedAt',?2) WHERE id=?1",
            rusqlite::params![child.id, now() - SETTLE_SECS - 1],
        )
        .unwrap();
    crate::workbench::runtime::turns::run_test_turn(
        child.scope.session_id.as_deref().unwrap(),
        1,
        &thread,
        "turn-1",
    );
    let result = tick(&c).await;
    crate::workbench::runtime::finish_local_turn(1, &thread, "turn-1");
    result.unwrap();
    let p = storage::load(&c.store, &p.run.id).unwrap();
    assert_eq!(p.run.state, "attention");
    assert!(p.run.stop_outcome.is_none());
    assert_eq!(p.run.active_child.as_ref(), Some(&child.id));
}
