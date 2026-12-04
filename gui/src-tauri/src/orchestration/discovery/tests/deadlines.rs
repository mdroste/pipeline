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
