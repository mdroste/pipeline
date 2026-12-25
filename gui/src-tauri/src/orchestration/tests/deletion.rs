//! Deleting an ended step automation: what goes, what stays, what refuses.
#[cfg(unix)]
use super::coordinator::old_blob;
use super::coordinator::{coordinator_fixture, finished_run};
use super::*;
use crate::orchestration::coordinator::deletion::Kind;

fn count(m: &Coordinator, sql: &str) -> i64 {
    m.store
        .connection()
        .unwrap()
        .query_row(sql, [], |r| r.get(0))
        .unwrap()
}

#[cfg(unix)]
#[tokio::test]
async fn a_finished_run_goes_with_its_journal_and_the_blobs_only_it_named() {
    let (_temp, m) = coordinator_fixture();
    let digest = |c: char| c.to_string().repeat(64);
    let own_blob = old_blob(&m, &digest('a'));
    let shared_blob = old_blob(&m, &digest('b'));
    // Nobody has opened it and it just finished, so retention would keep it.
    let run = finished_run(&m, "unwanted", false, 0, &digest('a'));
    let shared = finished_run(&m, "shared", false, 0, &digest('b'));
    let other = finished_run(&m, "other", false, 0, &digest('b'));
    let journal = |run: &TaskRun| {
        m.store
            .root
            .join("actions")
            .join(&run.progress.receipts["step"].operation)
    };
    assert!(journal(&run).is_dir());

    m.delete_automation(Kind::Task, run.id.clone())
        .await
        .unwrap();
    m.delete_automation(Kind::Task, shared.id.clone())
        .await
        .unwrap();

    assert!(m.store.get(&run.id).is_err());
    assert!(m.store.events(&run.id, 0).unwrap().is_empty());
    assert!(!journal(&run).exists());
    assert!(!own_blob.exists());
    assert!(m.store.get(&other.id).is_ok());
    assert!(journal(&other).is_dir());
    assert!(shared_blob.is_dir(), "another run still names this");
    // A second request, as from another window, says why nothing happened.
    assert_eq!(
        m.delete_automation(Kind::Task, run.id).await.unwrap_err(),
        store::DELETED
    );
}

/// A blob too new to judge at deletion is swept by the pass a day later.
#[cfg(unix)]
#[tokio::test]
async fn a_new_blob_of_a_deleted_run_goes_on_a_later_pass() {
    const DAY: i64 = 86_400;
    let (_temp, m) = coordinator_fixture();
    let run = finished_run(&m, "unwanted", false, 0, &"a".repeat(64));
    let blob = old_blob(&m, &"a".repeat(64));
    let touched = |at: std::time::SystemTime| {
        std::fs::File::open(&blob)
            .unwrap()
            .set_modified(at)
            .unwrap()
    };
    touched(std::time::SystemTime::now());
    m.delete_automation(Kind::Task, run.id).await.unwrap();
    assert!(blob.is_dir());
    m.tick().await.unwrap();
    assert!(blob.is_dir());

    touched(std::time::SystemTime::now() - std::time::Duration::from_secs(2 * DAY as u64));
    for (key, at) in [("retentionAt", 0), ("blobsUnnamedAt", now() - 2 * DAY)] {
        m.store.set_preference(key, &json!(at)).unwrap();
    }
    m.tick().await.unwrap();
    assert!(!blob.exists());
    assert_eq!(
        m.store.preference("blobsUnnamedAt").unwrap(),
        Some(Value::Null),
        "later passes have nothing left to sweep"
    );
}

#[tokio::test]
async fn only_an_ended_run_nothing_depends_on_can_be_deleted() {
    let (_temp, m) = coordinator_fixture();
    let refused = |id: String| {
        let m = m.clone();
        async move { m.delete_automation(Kind::Task, id).await.unwrap_err() }
    };
    let mut waiting = finished_run(&m, "waiting", false, 0, &"a".repeat(64));
    waiting.state = "attention".into();
    m.store.save(&mut waiting, "fixture", "Lost").unwrap();
    assert!(refused(waiting.id.clone()).await.contains("Stop this"));

    let managed = finished_run(&m, "managed", false, 0, &"b".repeat(64));
    let c = m.store.connection().unwrap();
    c.execute("INSERT INTO missions(id,operation,fingerprint,revision,state,workspace_id,updated_at,body) VALUES('mission','op','f',0,'completed','w',0,'{}')",[]).unwrap();
    c.execute(
        "INSERT INTO mission_children(task_id,mission_id,phase,round) VALUES(?1,'mission','plan',0)",
        [&managed.id],
    )
    .unwrap();
    assert!(refused(managed.id.clone()).await.contains("owns this step"));

    // A step whose worker hasn't let go yet could still write its journal.
    let settling = finished_run(&m, "settling", false, 0, &"c".repeat(64));
    let (stop, _) = watch::channel(false);
    m.active
        .lock()
        .unwrap()
        .insert(format!("{}/step", settling.id), ("s".into(), stop));
    assert!(refused(settling.id.clone())
        .await
        .contains("still stopping"));
    for run in [waiting, managed, settling] {
        assert!(m.store.get(&run.id).is_ok());
    }
}

#[tokio::test]
async fn a_review_a_deleted_run_held_is_released_first() {
    let (_temp, m) = coordinator_fixture();
    let reviews = tempfile::tempdir().unwrap();
    let run = finished_run(&m, "review", false, 0, &"a".repeat(64));
    super::recovery::pinned_review(&m, &run, reviews.path(), "abc_1");
    let operation = run.progress.receipts["step"].operation.clone();
    let journal = m.store.root.join("actions").join(&operation);
    let pin = reviews.path().join("abc_1/.task-pin");
    let pinned = |id: &str| -> Result<bool> {
        reviews
            .path()
            .join(id)
            .join(".task-pin")
            .try_exists()
            .map_err(err)
    };
    // Another review is running, so the release waited.
    let busy = m
        .store
        .release_and_clear(std::slice::from_ref(&operation), |_, _| Ok(()), pinned)
        .unwrap_err();
    assert!(busy.contains("another review is running"));
    assert!(journal.is_dir() && pin.is_file());

    let release = |id: &str, operation: &str| {
        crate::commands::orchestration::release_in(&reviews.path().join(id), "done", operation)
    };
    m.store
        .release_and_clear(std::slice::from_ref(&operation), release, pinned)
        .unwrap();
    assert!(!journal.exists());
    assert!(!pin.exists());
    assert!(reviews.path().join("abc_1").is_dir(), "the Review stays");
}

/// The schedule keeps going, never repeats the time the run filled, and the
/// conversation made for the run leaves the project's list.
#[tokio::test]
async fn a_scheduled_run_is_deleted_without_disturbing_its_schedule() {
    let (w, source, schedule) = super::schedules::prepared_schedule().await;
    let (_temp, m) = coordinator_fixture();
    m.store.save_schedule(schedule.clone(), None).unwrap();
    m.tick().await.unwrap();
    let rows = m.store.list("active", None, 0).unwrap();
    let mut run = m.store.get(&rows[0].id).unwrap();
    let conversation = run.progress.occurrence_session.clone().unwrap();
    m.stop_children(&run.id);
    run.state = "cancelled".into();
    run.due_at = None;
    m.store.save(&mut run, "stop", "Stopped").unwrap();
    let filled = count(&m, "SELECT COUNT(*) FROM occurrences");

    m.delete_automation(Kind::Task, run.id.clone())
        .await
        .unwrap();
    assert!(m.store.get(&run.id).is_err());
    assert_eq!(m.store.schedules().unwrap().len(), 1);
    assert_eq!(count(&m, "SELECT COUNT(*) FROM occurrences"), filled);
    assert_eq!(
        count(
            &m,
            "SELECT COUNT(*) FROM occurrences WHERE run_id IS NOT NULL"
        ),
        0
    );
    // When it was at work stays, so files it wrote still don't start a schedule.
    let ran = format!(
        "SELECT COUNT(*) FROM occurrences WHERE json_valid(disposition) AND json_extract(disposition,'$.ran[0]')={}",
        run.created_at
    );
    assert_eq!(count(&m, &ran), 1);
    let archived = |id: &str| w.session_snapshot(id).unwrap().session.archived_at;
    assert!(archived(&conversation).is_some());
    assert!(archived(&source).is_none());

    // The run that set a schedule up stays while the schedule does.
    let seed = finished_run(&m, "seed", false, 0, &"d".repeat(64));
    m.store
        .connection()
        .unwrap()
        .execute(
            "UPDATE schedules SET id=?1,body=json_set(body,'$.id',?1)",
            [&seed.id],
        )
        .unwrap();
    let refused = m
        .delete_automation(Kind::Task, seed.id.clone())
        .await
        .unwrap_err();
    assert!(refused.contains("Delete the schedule first"));
    let schedule = m.store.schedules().unwrap().remove(0);
    m.store
        .delete_schedule(&seed.id, schedule.revision)
        .unwrap();
    m.delete_automation(Kind::Task, seed.id).await.unwrap();
}
