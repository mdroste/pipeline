use super::*;

pub(super) fn coordinator_fixture() -> (tempfile::TempDir, Arc<Coordinator>) {
    let temp = tempfile::tempdir().unwrap();
    let store = Store::open(temp.path()).unwrap();
    let manager = Arc::new(super::coordinator(store));
    (temp, manager)
}

#[tokio::test]
async fn delivery_waits_for_the_workspace_slot_without_creating_attempts() {
    let (_temp, m) = coordinator_fixture();
    let run = m
        .store
        .create(
            "busy-delivery",
            chain(vec![step(
                "deliver",
                Action::Deliver {
                    input: Binding::Literal {
                        value: json!("result"),
                    },
                },
            )]),
            Scope::default(),
            json!({}),
            now(),
            true,
        )
        .unwrap();
    let (stop, _) = watch::channel(false);
    m.active
        .lock()
        .unwrap()
        .insert("other/turn".into(), ("workspace".into(), stop));
    for _ in 0..12 {
        m.store
            .connection()
            .unwrap()
            .execute("UPDATE runs SET due_at=0 WHERE id=?1", [&run.id])
            .unwrap();
        m.tick().await.unwrap();
        let waiting = m.store.get(&run.id).unwrap();
        assert!(waiting.progress.receipts.is_empty());
        assert_eq!(waiting.progress.actions, 0);
    }
    let actions = m.store.root.join("actions");
    assert!(!actions.exists() || std::fs::read_dir(actions).unwrap().next().is_none());
}

#[tokio::test]
async fn a_busy_attempt_keeps_its_directory_owned_until_retention() {
    let (_temp, m) = coordinator_fixture();
    let mut run = m
        .store
        .create(
            "busy-race",
            chain(vec![delay("step")]),
            Scope::default(),
            json!({}),
            now(),
            true,
        )
        .unwrap();
    let Advance::Ready(ready) = state::advance(&run.chain, &mut run.progress, &run.inputs) else {
        panic!()
    };
    done(&mut run.progress, &ready[0], json!({}));
    let receipt = run.progress.receipts.get_mut("step").unwrap();
    receipt.state = "running".into();
    receipt.operation = store::id();
    let operation = receipt.operation.clone();
    adapters::contract::mark(&m.store, &operation, definition::Kind::Deliver).unwrap();
    run.state = "running".into();
    m.store.save(&mut run, "stepStarted", "Started").unwrap();
    m.complete(&run.id, "step", Err("task_busy: active turn".into()))
        .await
        .unwrap();
    let mut run = m.store.get(&run.id).unwrap();
    assert!(run.progress.receipts.is_empty());
    // The bounce reads back like any retry and never counts as a retried action.
    let events = m.store.events(&run.id, 0).unwrap();
    let busy = events.iter().find(|e| e.kind == "retry").unwrap();
    assert_eq!(busy.detail, "Waiting for an execution slot: active turn");
    assert_eq!(busy.attempts.len(), 1);
    assert!(m.store.retried_addresses(&run.id).unwrap().is_empty());
    // Bounces 1.7.0 journaled with "reason", and any unparsable detail, stay readable.
    let legacy = json!({"reason": "task_busy: old", "attempts": [busy.attempts[0].clone()]});
    m.store
        .save(&mut run, "retry", &legacy.to_string())
        .unwrap();
    m.store.save(&mut run, "retry", "{not json").unwrap();
    let events = m.store.events(&run.id, 0).unwrap();
    let details: Vec<_> = events
        .iter()
        .filter(|e| e.kind == "retry")
        .map(|e| e.detail.as_str())
        .collect();
    assert_eq!(
        details,
        [
            "Waiting for an execution slot: active turn",
            "task_busy: old",
            "{not json"
        ]
    );
    assert!(m.store.retried_addresses(&run.id).unwrap().is_empty());
    run.state = "cancelled".into();
    run.due_at = None;
    m.store.save(&mut run, "cancelled", "Cancelled").unwrap();
    m.store
        .connection()
        .unwrap()
        .execute(
            "UPDATE runs SET updated_at=?2 WHERE id=?1",
            rusqlite::params![run.id, now() - 40 * 86400],
        )
        .unwrap();
    m.store.set_preference("retentionAt", &json!(0)).unwrap();
    m.tick().await.unwrap();
    assert!(!m.store.root.join("actions").join(operation).exists());
}
pub(super) async fn drive(manager: &Arc<Coordinator>, id: &str, state: &str) -> TaskRun {
    tokio::time::timeout(std::time::Duration::from_secs(5), async {
        loop {
            manager.tick().await.unwrap();
            let run = manager.store.get(id).unwrap();
            if run.state == state {
                return run;
            }
            if run.state == "attention" {
                panic!("{:?}", run.reason);
            }
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap()
}
#[tokio::test]
async fn recovery_adopts_the_committed_result_before_inspecting_child_artifacts() {
    let (_temp, m) = coordinator_fixture();
    let mut run = m
        .store
        .create(
            "recover-result",
            chain(vec![delay("step")]),
            Scope::default(),
            json!({}),
            now(),
            true,
        )
        .unwrap();
    let Advance::Ready(ready) = state::advance(&run.chain, &mut run.progress, &run.inputs) else {
        panic!()
    };
    done(&mut run.progress, &ready[0], json!({}));
    let receipt = run.progress.receipts.get_mut("step").unwrap();
    receipt.state = "unknown".into();
    let path = m.store.root.join("actions").join(&receipt.operation);
    crate::orchestration::durable::atomic_json(
        &path.join("result.json"),
        &json!({"answer":"Recorded result"}),
    )
    .unwrap();
    std::fs::write(path.join("review-input.json"), "damaged child metadata").unwrap();
    m.recover_results(&mut run).await.unwrap();
    assert_eq!(run.progress.receipts["step"].state, "completed");
    assert_eq!(run.progress.outputs["step"]["answer"], "Recorded result");
}
#[tokio::test]
async fn coordinator_wait_signal_snapshot_and_finish_use_real_store_and_artifacts() {
    let (_temp, m) = coordinator_fixture();
    let chain = chain(vec![
        step(
            "input",
            Action::Input {
                prompt: "Supply paper".into(),
                timeout_seconds: None,
            },
        ),
        step(
            "paper",
            Action::Snapshot {
                input: output("input", ""),
                filename: "paper.md".into(),
                require_change: false,
            },
        ),
    ]);
    let run = m
        .store
        .create("flow", chain, Scope::default(), json!({}), now(), true)
        .unwrap();
    let waiting = drive(&m, &run.id, "waiting").await;
    assert!(m.active.lock().unwrap().is_empty());
    assert_eq!(waiting.progress.actions, 1);
    m.store
        .signal(&run.id, "input", "input-op", json!("A complete paper"))
        .unwrap();
    let finished = drive(&m, &run.id, "finished").await;
    assert_eq!(finished.progress.actions, 2);
    assert_eq!(finished.progress.receipts.len(), 2);
    let artifact = &finished.progress.outputs["paper"];
    assert_eq!(
        std::fs::read_to_string(adapters::artifact_path(&m.store, artifact).unwrap()).unwrap(),
        "A complete paper"
    );
    let receipt = &finished.progress.receipts["paper"];
    assert!(m
        .store
        .root
        .join("actions")
        .join(&receipt.operation)
        .join("result.json")
        .is_file());
}
#[tokio::test]
async fn coordinator_parallel_waits_release_all_slots_and_join_once() {
    let (_temp, m) = coordinator_fixture();
    let c = chain(vec![
        step(
            "parallel",
            Action::Parallel {
                branches: vec![
                    vec![step("zero", Action::Delay { seconds: 0 })],
                    vec![step(
                        "answer",
                        Action::Input {
                            prompt: "Continue?".into(),
                            timeout_seconds: None,
                        },
                    )],
                ],
            },
        ),
        step(
            "result",
            Action::Snapshot {
                input: output("answer", ""),
                filename: "answer.md".into(),
                require_change: false,
            },
        ),
    ]);
    let r = m
        .store
        .create("parallel-flow", c, Scope::default(), json!({}), now(), true)
        .unwrap();
    m.tick().await.unwrap();
    m.tick().await.unwrap();
    let waiting = m.store.get(&r.id).unwrap();
    assert_eq!(waiting.state, "waiting");
    assert_eq!(
        waiting.progress.receipts["parallel/0/zero"].state,
        "completed"
    );
    assert!(m.active.lock().unwrap().is_empty());
    m.store
        .signal(&r.id, "parallel/1/answer", "signal", json!("Yes"))
        .unwrap();
    let done = drive(&m, &r.id, "finished").await;
    assert_eq!(done.progress.actions, 3);
}
#[tokio::test]
async fn paused_timer_does_not_advance_until_resumed() {
    let (_temp, m) = coordinator_fixture();
    let mut r = m
        .store
        .create(
            "paused-timer",
            chain(vec![step("wait", Action::Delay { seconds: 0 })]),
            Scope::default(),
            json!({}),
            now(),
            true,
        )
        .unwrap();
    m.tick().await.unwrap();
    r = m.store.get(&r.id).unwrap();
    r.state = "paused".into();
    m.store.save(&mut r, "pause", "Paused").unwrap();
    m.tick().await.unwrap();
    assert_eq!(
        m.store.get(&r.id).unwrap().progress.receipts["wait"].state,
        "timer"
    );
    r.state = "queued".into();
    r.due_at = Some(now());
    m.store.save(&mut r, "resume", "Resumed").unwrap();
    assert_eq!(drive(&m, &r.id, "finished").await.progress.actions, 1);
}

#[tokio::test]
async fn context_overflow_before_dispatch_enters_attention_without_starting_child() {
    let (_temp, m) = coordinator_fixture();
    let mut run = m
        .store
        .create(
            "budget",
            chain(vec![step(
                "snapshot",
                Action::Snapshot {
                    input: Binding::Literal {
                        value: json!("unused"),
                    },
                    filename: "out.md".into(),
                    require_change: false,
                },
            )]),
            Scope::default(),
            json!({}),
            now(),
            true,
        )
        .unwrap();
    run.progress.outputs = json!({"large":""});
    let overhead = serde_json::to_vec(&run.progress).unwrap().len();
    run.progress.outputs["large"] = json!("x".repeat(state::MAX_PROGRESS_BYTES - overhead - 1));
    m.store.save(&mut run, "fixture", "Near budget").unwrap();
    m.tick().await.unwrap();
    let saved = m.store.get(&run.id).unwrap();
    assert_eq!(saved.state, "attention");
    assert!(saved.progress.receipts.is_empty());
    assert!(m.active.lock().unwrap().is_empty());
    assert!(state::context_within_budget(&saved.progress));
}
#[tokio::test]
async fn oversized_progress_never_replaces_the_durable_record() {
    let (_temp, m) = coordinator_fixture();
    let mut run = m
        .store
        .create(
            "oversize",
            chain(vec![delay("wait")]),
            Scope::default(),
            json!({}),
            now(),
            true,
        )
        .unwrap();
    let revision = run.revision;
    let original_outputs = run.progress.outputs.clone();
    run.progress.outputs = json!({"large":"x".repeat(state::MAX_PROGRESS_BYTES)});
    assert!(m.store.save(&mut run, "test", "Oversized").is_err());
    let saved = m.store.get(&run.id).unwrap();
    assert_eq!(saved.revision, revision);
    assert_eq!(saved.progress.outputs, original_outputs);
    m.save(&mut run, "stepCompleted", "Oversized result")
        .await
        .unwrap();
    assert_eq!(run.state, "attention");
    assert!(state::context_within_budget(&run.progress));
}

#[tokio::test]
async fn abandonment_is_recoverable_from_stop_and_retry_records() {
    let (_temp, m) = coordinator_fixture();
    let mut run = m
        .store
        .create(
            "abandoned",
            chain(vec![delay("work")]),
            Scope::default(),
            json!({}),
            now(),
            true,
        )
        .unwrap();
    let Advance::Ready(ready) = state::advance(&run.chain, &mut run.progress, &run.inputs) else {
        panic!()
    };
    done(&mut run.progress, &ready[0], json!({}));
    let operation = run.progress.receipts["work"].operation.clone();
    run.state = "attention".into();
    run.progress.receipts.get_mut("work").unwrap().state = "unknown".into();
    m.store.save(&mut run, "fixture", "uncertain").unwrap();
    assert!(m.store.abandoned_operations().unwrap().is_empty());
    m.store.retry(&mut run).unwrap();
    assert_eq!(m.store.abandoned_operations().unwrap(), vec![operation]);
    let mut run = m
        .store
        .create(
            "stopped",
            chain(vec![delay("wait")]),
            Scope::default(),
            json!({}),
            now(),
            true,
        )
        .unwrap();
    let Advance::Ready(ready) = state::advance(&run.chain, &mut run.progress, &run.inputs) else {
        panic!()
    };
    done(&mut run.progress, &ready[0], json!({}));
    let operation = run.progress.receipts["wait"].operation.clone();
    run.state = "cancelled".into();
    m.store.save(&mut run, "stop", "stopped").unwrap();
    assert!(m.store.abandoned_operations().unwrap().contains(&operation));
}

#[tokio::test]
async fn terminal_workspace_failure_is_retryable_and_recoverable() {
    let (_temp, m) = coordinator_fixture();
    let mut run = m
        .store
        .create(
            "failure",
            chain(vec![delay("step")]),
            Scope::default(),
            json!({}),
            now(),
            true,
        )
        .unwrap();
    let Advance::Ready(ready) = state::advance(&run.chain, &mut run.progress, &run.inputs) else {
        panic!()
    };
    done(&mut run.progress, &ready[0], json!({}));
    run.progress.receipts.get_mut("step").unwrap().state = "running".into();
    m.save(&mut run, "fixture", "fixture").await.unwrap();
    m.complete(&run.id, "step", Ok(json!({"state":"failed"})))
        .await
        .unwrap();
    let run = m.store.get(&run.id).unwrap();
    assert_eq!(run.progress.receipts["step"].state, "failed");
    assert_eq!(run.state, "attention");
    let mut recovered = run.clone();
    let receipt = recovered.progress.receipts.get_mut("step").unwrap();
    receipt.state = "unknown".into();
    crate::orchestration::durable::atomic_json(
        &m.store
            .root
            .join("actions")
            .join(&receipt.operation)
            .join("result.json"),
        &json!({"state":"interrupted"}),
    )
    .unwrap();
    m.recover_results(&mut recovered).await.unwrap();
    assert_eq!(recovered.progress.receipts["step"].state, "failed");
}

#[tokio::test]
async fn a_wait_past_its_deadline_takes_late_input_and_finishes() {
    let (_temp, m) = coordinator_fixture();
    let c = chain(vec![step(
        "ask",
        Action::Input {
            prompt: "Supply the data".into(),
            timeout_seconds: None,
        },
    )]);
    let run = m
        .store
        .create("expire", c, Scope::default(), json!({}), now(), true)
        .unwrap();
    let mut waiting = drive(&m, &run.id, "waiting").await;
    waiting.deadline_at = now() - 1;
    m.store
        .save(&mut waiting, "fixture", "Past deadline")
        .unwrap();
    m.tick().await.unwrap();
    let expired = m.store.get(&run.id).unwrap();
    assert_eq!(expired.state, "attention");
    assert_eq!(expired.progress.receipts["ask"].state, "input");
    m.store
        .signal(&run.id, "ask", "late", json!("Data"))
        .unwrap();
    let finished = drive(&m, &run.id, "finished").await;
    assert_eq!(finished.progress.outputs["ask"], "Data");
}

/// Old finished runs with the given journal and blob, opened or not.
pub(super) fn finished_run(
    m: &Coordinator,
    name: &str,
    seen: bool,
    age: i64,
    blob: &str,
) -> TaskRun {
    let mut run = m
        .store
        .create(
            name,
            chain(vec![delay("step")]),
            Scope::default(),
            json!({}),
            now(),
            true,
        )
        .unwrap();
    let operation = store::id();
    let digest = blob.to_string();
    let hash = digest.clone();
    run.progress.receipts.insert(
        "step".into(),
        Receipt {
            label: "Step".into(),
            operation: operation.clone(),
            finished_at: Some(1),
            output: Some(json!({"hash":hash})),
            ..receipt("step", "completed")
        },
    );
    run.state = "finished".into();
    m.store.save(&mut run, "finished", "Done").unwrap();
    let journal = m.store.root.join("actions").join(&operation);
    crate::orchestration::durable::atomic_json(
        &journal.join("result.json"),
        &json!({"hash":digest}),
    )
    .unwrap();
    if seen {
        m.store.mark_seen(&run.id).unwrap();
    }
    m.store
        .connection()
        .unwrap()
        .execute(
            "UPDATE runs SET updated_at=?2 WHERE id=?1",
            rusqlite::params![run.id, now() - age],
        )
        .unwrap();
    run
}

#[cfg(unix)]
pub(super) fn old_blob(m: &Coordinator, digest: &str) -> std::path::PathBuf {
    let dir = m.store.root.join("blobs").join(digest);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("paper.md"), "A paper").unwrap();
    let old = std::time::SystemTime::now() - std::time::Duration::from_secs(3 * 86400);
    std::fs::File::open(&dir)
        .unwrap()
        .set_modified(old)
        .unwrap();
    dir
}

#[cfg(unix)]
#[tokio::test]
async fn retention_removes_only_opened_old_runs_and_blobs_nothing_else_names() {
    const DAY: i64 = 86_400;
    let (_temp, m) = coordinator_fixture();
    let digest = |c: char| c.to_string().repeat(64);
    let (shared, kept, removed) = (digest('a'), digest('b'), digest('c'));
    let shared_blob = old_blob(&m, &shared);
    let kept_blob = old_blob(&m, &kept);
    let removed_blob = old_blob(&m, &removed);
    let tree_blob = old_blob(&m, &format!("tree-{}", digest('d')));

    let opened = finished_run(&m, "opened", true, 40 * DAY, &removed);
    let sharing = finished_run(&m, "sharing", true, 40 * DAY, &shared);
    let unseen = finished_run(&m, "unseen", false, 40 * DAY, &kept);
    let recent = finished_run(&m, "recent", true, DAY, &shared);
    let journal = m
        .store
        .root
        .join("actions")
        .join(&opened.progress.receipts["step"].operation);
    assert!(journal.is_dir());

    m.tick().await.unwrap();

    assert!(m.store.get(&opened.id).is_err());
    assert!(m.store.get(&sharing.id).is_err());
    assert!(m.store.get(&unseen.id).is_ok(), "unseen result kept");
    assert!(m.store.get(&recent.id).is_ok(), "recent result kept");
    assert!(!journal.exists());
    assert!(shared_blob.is_dir(), "a surviving run still names this");
    assert!(kept_blob.is_dir());
    assert!(!removed_blob.exists());
    assert!(!tree_blob.exists());
    assert!(m.store.events(&opened.id, 0).unwrap().is_empty());
}

#[tokio::test]
async fn retention_waits_while_work_is_in_progress_and_keeps_a_new_blob() {
    const DAY: i64 = 86_400;
    let (_temp, m) = coordinator_fixture();
    let run = finished_run(&m, "opened", true, 40 * DAY, &"e".repeat(64));
    let fresh = m.store.root.join("blobs").join("f".repeat(64));
    std::fs::create_dir_all(&fresh).unwrap();
    let (stop, _) = watch::channel(false);
    m.active
        .lock()
        .unwrap()
        .insert("other/step".into(), ("other".into(), stop));
    m.tick().await.unwrap();
    assert!(m.store.get(&run.id).is_ok());
    m.active.lock().unwrap().clear();
    m.tick().await.unwrap();
    assert!(m.store.get(&run.id).is_err());
    assert!(fresh.is_dir());
}

#[tokio::test]
async fn retention_leaves_managed_actions_schedules_and_a_seen_result_run() {
    const DAY: i64 = 86_400;
    let (_temp, m) = coordinator_fixture();
    let managed = finished_run(&m, "managed", true, 40 * DAY, &"a".repeat(64));
    let seed = finished_run(&m, "seed", true, 40 * DAY, &"b".repeat(64));
    let c = m.store.connection().unwrap();
    c.execute("INSERT INTO missions(id,operation,fingerprint,revision,state,workspace_id,updated_at,body) VALUES('mission','op','f',0,'completed','w',0,'{}')",[]).unwrap();
    c.execute(
        "INSERT INTO mission_children(task_id,mission_id,phase,round) VALUES(?1,'mission','plan',0)",
        [&managed.id],
    )
    .unwrap();
    let schedule = Schedule {
        name: "Weekly".into(),
        enabled: false,
        ..schedule(
            &seed.id,
            Trigger::Interval {
                seconds: 60,
                anchor: 0,
            },
        )
    };
    m.store.save_schedule(schedule, None).unwrap();
    m.tick().await.unwrap();
    assert!(m.store.get(&managed.id).is_ok());
    assert!(m.store.get(&seed.id).is_ok());
}

#[test]
fn opening_a_run_in_progress_is_not_seeing_its_result() {
    let temp = tempfile::tempdir().unwrap();
    let s = Store::open(temp.path()).unwrap();
    let run = s
        .create(
            "open",
            chain(vec![delay("x")]),
            Scope::default(),
            json!({}),
            now(),
            true,
        )
        .unwrap();
    s.mark_seen(&run.id).unwrap();
    let count = |s: &Store| -> i64 {
        s.connection()
            .unwrap()
            .query_row("SELECT COUNT(*) FROM events WHERE kind='seen'", [], |r| {
                r.get(0)
            })
            .unwrap()
    };
    assert_eq!(count(&s), 0);
    let mut run = s.get(&run.id).unwrap();
    run.state = "finished".into();
    s.save(&mut run, "finished", "Done").unwrap();
    s.mark_seen(&run.id).unwrap();
    s.mark_seen(&run.id).unwrap();
    assert_eq!(count(&s), 1);
    // The researcher's Activity log is unchanged by it.
    assert!(s
        .events(&run.id, 0)
        .unwrap()
        .iter()
        .all(|e| e.kind != "seen"));
}

#[tokio::test]
async fn resuming_keeps_a_later_run_for_its_time() {
    let (_temp, m) = coordinator_fixture();
    let later = now() + 7 * 86400;
    let run = m
        .store
        .create(
            "later",
            chain(vec![delay("first")]),
            Scope::default(),
            json!({}),
            later,
            true,
        )
        .unwrap();
    let paused = commands::control(&m, run.id.clone(), run.revision, "pause".into())
        .await
        .unwrap();
    let resumed = commands::control(&m, run.id.clone(), paused.revision, "resume".into())
        .await
        .unwrap();
    assert_eq!(resumed.state, "queued");
    assert_eq!(resumed.due_at, Some(later));
    m.tick().await.unwrap();
    let held = m.store.get(&run.id).unwrap();
    assert_eq!(held.state, "queued");
    assert!(held.progress.receipts.is_empty());
}

#[tokio::test]
async fn resuming_a_time_that_passed_during_the_pause_runs_now() {
    let (_temp, m) = coordinator_fixture();
    let run = m
        .store
        .create(
            "passed",
            chain(vec![delay("first")]),
            Scope::default(),
            json!({}),
            now() - 60,
            true,
        )
        .unwrap();
    let paused = commands::control(&m, run.id.clone(), run.revision, "pause".into())
        .await
        .unwrap();
    let resumed = commands::control(&m, run.id.clone(), paused.revision, "resume".into())
        .await
        .unwrap();
    assert!(resumed.due_at.unwrap() >= now() - 1);
}

#[tokio::test]
async fn resuming_a_started_run_goes_back_to_what_it_was_waiting_for() {
    let (_temp, m) = coordinator_fixture();
    let run = m
        .store
        .create(
            "timer",
            chain(vec![delay("first")]),
            Scope::default(),
            json!({}),
            now(),
            true,
        )
        .unwrap();
    m.tick().await.unwrap();
    let waiting = m.store.get(&run.id).unwrap();
    assert_eq!(waiting.state, "waiting");
    let wake = waiting.due_at.unwrap();
    assert!(wake > now());
    let paused = commands::control(&m, run.id.clone(), waiting.revision, "pause".into())
        .await
        .unwrap();
    commands::control(&m, run.id.clone(), paused.revision, "resume".into())
        .await
        .unwrap();
    m.tick().await.unwrap();
    let resumed = m.store.get(&run.id).unwrap();
    assert_eq!(resumed.state, "waiting");
    assert_eq!(resumed.due_at, Some(wake));
}

#[tokio::test]
async fn a_coordinator_that_is_stopping_dispatches_nothing() {
    let (_temp, m) = coordinator_fixture();
    let run = m
        .store
        .create(
            "late",
            chain(vec![delay("step")]),
            Scope::default(),
            json!({}),
            now(),
            true,
        )
        .unwrap();
    m.stopping.store(true, Ordering::Release);
    m.tick().await.unwrap();
    assert!(m.store.get(&run.id).unwrap().progress.receipts.is_empty());
    m.stopping.store(false, Ordering::Release);
    m.tick().await.unwrap();
    assert!(!m.store.get(&run.id).unwrap().progress.receipts.is_empty());
}

/// A run with every step of `c` dispatched and running. Notices are saved
/// rather than raised, so a test can count them.
async fn all_running(m: &Arc<Coordinator>, c: Chain) -> (TaskRun, Vec<String>) {
    m.listening.store(false, Ordering::Release);
    let mut run = m
        .store
        .create("running", c, Scope::default(), json!({}), now(), true)
        .unwrap();
    let Advance::Ready(ready) = state::advance(&run.chain, &mut run.progress, &run.inputs) else {
        panic!()
    };
    for step in &ready {
        done(&mut run.progress, step, json!({}));
        run.progress.receipts.get_mut(&step.address).unwrap().state = "running".into();
    }
    run.state = "running".into();
    m.save(&mut run, "fixture", "fixture").await.unwrap();
    let addresses = ready.into_iter().map(|step| step.address).collect();
    (run, addresses)
}

#[tokio::test]
async fn a_failed_branch_keeps_its_reason_when_its_stopped_sibling_ends() {
    let (_temp, m) = coordinator_fixture();
    let c = chain(vec![step(
        "parallel",
        Action::Parallel {
            branches: vec![vec![delay("review")], vec![delay("ask")]],
        },
    )]);
    let (run, addresses) = all_running(&m, c).await;
    let failure = "The Review could not read the document";
    m.complete(
        &run.id,
        &addresses[0],
        Ok(json!({"state":"failed","reviewRunId":"review-run","error":failure})),
    )
    .await
    .unwrap();
    let notices = m.store.take_notices().unwrap();
    assert_eq!(notices.len(), 1);
    assert_eq!(notices[0].payload["reason"], failure);
    // The failure stopped the other branch, whose turn ends as interrupted.
    let stopped = "Task stopped; the conversation turn was interrupted";
    m.complete(&run.id, &addresses[1], Err(stopped.into()))
        .await
        .unwrap();
    let run = m.store.get(&run.id).unwrap();
    assert_eq!(run.state, "attention");
    assert_eq!(run.reason.as_deref(), Some(failure));
    assert_eq!(
        run.progress.receipts[&addresses[1]].error.as_deref(),
        Some(stopped)
    );
    assert!(m.store.take_notices().unwrap().is_empty());
}

#[tokio::test]
async fn a_step_stopped_by_quitting_says_pipeline_quit() {
    let (_temp, m) = coordinator_fixture();
    let (run, addresses) = all_running(&m, chain(vec![delay("ask")])).await;
    m.stopping.store(true, Ordering::Release);
    let stopped = "Task stopped; the conversation turn was interrupted";
    m.complete(&run.id, &addresses[0], Err(stopped.into()))
        .await
        .unwrap();
    let run = m.store.get(&run.id).unwrap();
    assert_eq!(run.state, "attention");
    assert_eq!(
        run.reason.as_deref(),
        Some(crate::orchestration::coordinator::completion::QUIT_DURING_STEP)
    );
    assert_eq!(
        run.progress.receipts[&addresses[0]].error.as_deref(),
        Some(stopped)
    );
    // The notice waits for the next launch and says why.
    let notices = m.store.take_notices().unwrap();
    assert_eq!(
        notices[0].payload["reason"],
        crate::orchestration::coordinator::completion::QUIT_DURING_STEP
    );
}

/// A run set for a time gets its whole deadline from when it starts, whether
/// it is approved late or Pipeline was closed when it was due. Runs started
/// now and runs that have begun keep theirs.
#[tokio::test]
async fn a_run_set_for_a_time_that_starts_late_gets_its_whole_deadline() {
    let (_temp, m) = coordinator_fixture();
    let hours = Limits::default().deadline_hours as i64 * 3600;
    // Its deadline, counted from the planned time, passed an hour ago.
    let planned = now() - hours - 3600;
    let create = |operation: &str, trigger: Trigger, steps: Vec<Step>, approved: bool| {
        m.store
            .create(
                operation,
                chain(steps),
                Scope::default(),
                json!({"__trigger": trigger}),
                planned,
                approved,
            )
            .unwrap()
    };
    let once = Trigger::Once { at: planned };

    let draft = create("approved-late", once.clone(), vec![delay("wait")], false);
    assert_eq!(draft.deadline_at, planned + hours);
    let started = commands::control(&m, draft.id.clone(), draft.revision, "start".into())
        .await
        .unwrap();
    assert!(started.deadline_at >= now() + hours - 5);

    let queued = create("closed-when-due", once.clone(), vec![delay("wait")], true);
    let mut begun = create("begun", once, vec![delay("first"), delay("second")], true);
    let Advance::Ready(ready) = state::advance(&begun.chain, &mut begun.progress, &begun.inputs)
    else {
        panic!()
    };
    done(&mut begun.progress, &ready[0], json!({}));
    m.store.save(&mut begun, "fixture", "fixture").unwrap();
    let now_run = create("started-now", Trigger::Now, vec![delay("wait")], true);
    m.tick().await.unwrap();

    let ran = m.store.get(&queued.id).unwrap();
    assert_eq!(ran.progress.receipts["wait"].state, "timer");
    assert!(ran.deadline_at >= now() + hours - 5);
    let moved = ran.deadline_at;
    m.tick().await.unwrap();
    assert_eq!(m.store.get(&queued.id).unwrap().deadline_at, moved);
    for kept in [begun.id, now_run.id] {
        let run = m.store.get(&kept).unwrap();
        assert_eq!(run.state, "attention");
        assert_eq!(run.reason.as_deref(), Some("Task deadline reached"));
        assert_eq!(run.deadline_at, planned + hours);
    }
}

#[tokio::test]
async fn one_question_is_announced_once_while_other_branches_go_on() {
    let (_temp, m) = coordinator_fixture();
    // No window is listening, so each notice is kept to be counted.
    m.listening.store(false, Ordering::Release);
    let wait = |id: &str| step(id, Action::Delay { seconds: 0 });
    let ask = step(
        "ask",
        Action::Input {
            prompt: "Which sample?".into(),
            timeout_seconds: None,
        },
    );
    let both = chain(vec![step(
        "both",
        Action::Parallel {
            branches: vec![vec![ask], vec![wait("a"), wait("b"), wait("c")]],
        },
    )]);
    let run = m
        .store
        .create("both", both, Scope::default(), json!({}), now(), true)
        .unwrap();
    for _ in 0..6 {
        m.tick().await.unwrap();
    }
    let run = m.store.get(&run.id).unwrap();
    assert_eq!(run.progress.receipts["both/1/c"].state, "completed");
    assert_eq!(run.progress.receipts["both/0/ask"].state, "input");
    assert_eq!(m.release_notices().await.unwrap().len(), 1);
}

#[tokio::test]
async fn the_step_limit_is_named_and_retry_allows_as_many_again() {
    let (_temp, m) = coordinator_fixture();
    let mut two = chain(vec![note("a"), note("b")]);
    two.limits.max_actions = 1;
    let run = m
        .store
        .create("two", two, Scope::default(), json!({}), now(), true)
        .unwrap();
    let run = drive(&m, &run.id, "attention").await;
    let reason = run.reason.as_deref().unwrap();
    assert!(reason.contains("maximum of 1 actions"), "{reason}");
    let run = commands::control(&m, run.id.clone(), run.revision, "retry".into())
        .await
        .unwrap();
    assert_eq!(run.progress.extra_actions, 1);
    let run = drive(&m, &run.id, "finished").await;
    assert_eq!(run.progress.actions, 2);
}

#[tokio::test]
async fn steps_that_only_wait_use_up_no_step_limit() {
    let (_temp, m) = coordinator_fixture();
    let wait = |id: &str| step(id, Action::Delay { seconds: 0 });
    let waits_around = |prefix: &str| {
        let id = |name: &str| format!("{prefix}-{name}");
        let mut steps = chain(vec![
            wait(&id("before")),
            note(&id("note")),
            wait(&id("after")),
            step(&id("until"), Action::Until { at: now() - 1 }),
        ]);
        steps.limits.max_actions = 1;
        steps
    };
    let mut grouped = chain(vec![step(
        "group",
        Action::Chain {
            chain: Box::new(waits_around("inner")),
        },
    )]);
    grouped.limits.max_actions = 1;
    for (name, plan) in [("plain", waits_around("outer")), ("grouped", grouped)] {
        let run = m
            .store
            .create(name, plan, Scope::default(), json!({}), now(), true)
            .unwrap();
        let run = drive(&m, &run.id, "finished").await;
        assert_eq!(run.progress.actions, 4);
        // The one that did something used the limit up.
        assert!(run.actions_spent());
    }
}

#[test]
fn retention_pages_by_serialized_size_before_materializing_runs() {
    let (_temp, m) = coordinator_fixture();
    let mut ids = Vec::new();
    for i in 0..4 {
        ids.push(finished_run(&m, &format!("old-{i}"), true, 40 * 86400, &"a".repeat(64)).id);
    }
    let pages = m.store.old_pages(now(), 1).unwrap();
    assert!(pages.iter().all(|p| p.len() == 1));
    let mut actual: Vec<_> = pages.into_iter().flatten().collect();
    actual.sort();
    ids.sort();
    assert_eq!(actual, ids);
    assert_eq!(m.store.old_pages(now(), 1024 * 1024).unwrap().len(), 1);
}
