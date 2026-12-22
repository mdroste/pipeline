//! When a run past its deadline comes due again.
use super::*;

#[test]
fn a_stopping_run_past_its_deadline_waits_for_its_child() {
    let temp = tempfile::tempdir().unwrap();
    let s = store::Store::open(temp.path()).unwrap();
    let mut p = fixture(Mode::Supervised, 50);
    storage::create(&s, &p.run, "start", "fingerprint").unwrap();
    p.run.state = "stopping".into();
    p.run.stop_outcome = Some("exhausted".into());
    p.run.active_child = Some("child-cancelling".into());
    p.run.deadline_at = now() - 1;
    p.run.due_at = Some(now() + 60);
    storage::save(&s, &mut p, "deadline", None).unwrap();
    assert!(storage::due(&s).unwrap().is_empty());
    assert!(
        s.next_due().unwrap().is_none_or(|t| t > now() + 30),
        "the coordinator must not spin"
    );
    // Its own poll time still wakes it.
    storage::touch_due(&s, &p.run.id, Some(now() - 1)).unwrap();
    assert_eq!(storage::due(&s).unwrap(), [p.run.id.clone()]);
}

/// Retry is refused once the time limit passes, so a run that needs the
/// researcher would otherwise stay on Active until someone stopped it.
#[tokio::test]
async fn a_run_that_needs_you_ends_at_its_deadline_and_keeps_what_went_wrong() {
    let temp = tempfile::tempdir().unwrap();
    let c = coordinator(&temp);
    let mut p = fixture(Mode::Supervised, 50);
    storage::create(&c.store, &p.run, "start", "fingerprint").unwrap();
    p.run.state = "attention".into();
    p.run.reason = "The request was refused.".into();
    p.run.due_at = None;
    storage::save(&c.store, &mut p, "attention", None).unwrap();
    tick(&c).await.unwrap();
    assert_eq!(
        storage::get(&c.store, &p.run.id).unwrap().state,
        "attention",
        "it can still be retried"
    );

    p.run.deadline_at = now() - 1;
    storage::save(&c.store, &mut p, "fixture", None).unwrap();
    tick(&c).await.unwrap();
    let ended = storage::get(&c.store, &p.run.id).unwrap();
    assert_eq!(ended.state, "exhausted");
    assert!(ended.terminal());
    assert!(ended.reason.contains("time limit passed"));
    assert!(ended.reason.contains("The request was refused."));
    assert!(storage::due(&c.store).unwrap().is_empty());
}

/// The step a run stopped on is ended with it.
#[tokio::test]
async fn ending_a_run_that_needs_you_also_ends_the_step_it_stopped_on() {
    let _turn = crate::orchestration::tests::exclusive_turn_state().await;
    let temp = tempfile::tempdir().unwrap();
    let c = coordinator(&temp);
    let (_w, mut p, child, _) = author_turn(&c, "codex-app-server-v1");
    after_restart(&c, &mut p);
    tick(&c).await.unwrap();
    let mut p = storage::load(&c.store, &p.run.id).unwrap();
    assert_eq!(p.run.state, "attention");
    p.run.deadline_at = now() - 1;
    storage::save(&c.store, &mut p, "fixture", None).unwrap();
    tick(&c).await.unwrap();
    assert_eq!(c.store.get(&child.id).unwrap().state, "cancelled");
    let stopping = storage::load(&c.store, &p.run.id).unwrap().run;
    assert_eq!(stopping.state, "stopping");
    storage::touch_due(&c.store, &p.run.id, Some(now() - 1)).unwrap();
    tick(&c).await.unwrap();
    let ended = storage::get(&c.store, &p.run.id).unwrap();
    assert_eq!(ended.state, "exhausted");
}

/// A run that can't be ended waits between tries and records the reason once.
#[tokio::test]
async fn a_run_that_cannot_be_ended_does_not_spin() {
    let temp = tempfile::tempdir().unwrap();
    let c = coordinator(&temp);
    let mut p = fixture(Mode::Supervised, 50);
    storage::create(&c.store, &p.run, "start", "fingerprint").unwrap();
    p.run.state = "attention".into();
    p.run.active_child = Some("missing".into());
    p.run.deadline_at = now() - 1;
    p.run.due_at = None;
    storage::save(&c.store, &mut p, "attention", None).unwrap();
    tick(&c).await.unwrap_err();
    // The failed read of its step backs off instead of coming straight back.
    assert!(storage::due(&c.store).unwrap().is_empty());
}
