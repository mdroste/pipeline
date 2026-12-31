use super::commands::label_for;
use super::*;

#[test]
fn the_concurrency_limit_is_read_again_only_after_it_expires() {
    let start = std::time::Instant::now();
    let mut cache = None;
    assert_eq!(cached_limit(&mut cache, start, || 3), 3);
    let unread = || -> u32 { panic!("Settings were read again") };
    assert_eq!(cached_limit(&mut cache, start + LIMIT_TTL / 2, unread), 3);
    assert_eq!(cached_limit(&mut cache, start + LIMIT_TTL, || 9), 4);
    cache = None;
    assert_eq!(cached_limit(&mut cache, start, || 0), 1);
}

pub(super) fn finished(key: &str, at: u64, result: bool) -> Entry {
    Entry {
        info: QueuedRun {
            batch_id: None,
            key: key.into(),
            kind: "review".into(),
            label: key.into(),
            input_path: String::new(),
            profile_name: String::new(),
            status: QueuedRunStatus::Done,
            stage: None,
            stage_label: None,
            plan: Vec::new(),
            stages: Vec::new(),
            pass_times: Default::default(),
            usage: Default::default(),
            review_routing: None,
            paddle_paused: None,
            waiting: None,
            queued_at: at,
            started_at: Some(at),
            finished_at: Some(at),
            run_id: None,
            resumable: false,
            error: None,
            partial: false,
            result_available: result,
            result_retained: result,
        },
        set_up: SetUp::default(),
        launch: None,
        run: None,
        result: result.then(|| std::sync::Arc::new(Retained::new(serde_json::json!({})))),
    }
}

#[test]
fn the_waiting_list_names_queued_reviews_without_their_options_or_secrets() {
    let secret = "secret-value";
    let options = || std::collections::HashMap::from([("token".to_string(), secret.into())]);
    let queued = |key: &str, launch: Launch| {
        let mut entry = finished(key, 7, false);
        entry.info.status = QueuedRunStatus::Queued;
        entry.info.input_path = "/papers/draft.pdf".into();
        entry.info.profile_name = "Paper Review".into();
        entry.set_up = launch.set_up();
        entry.launch = Some(launch);
        entry
    };
    let review = Launch::Review(Box::new(ReviewLaunch {
        paper_path: "/papers/draft.pdf".into(),
        input_interpretation: Some("document".into()),
        diff: false,
        setup: std::sync::Arc::new(ReviewSetup {
            variables: options(),
            extra_inputs: options(),
            snapshot: fixture_snapshot(secret),
        }),
    }));
    let rerun = Launch::rerun(
        "parent-run".into(),
        crate::runs::hold_from_retention("waiting-list-parent"),
        None,
        false,
        options(),
        super::super::rerun::RerunPlan::fixture(),
    );
    let queue = Queue {
        entries: vec![queued("new", review), queued("again", rerun)],
        ..Default::default()
    };
    let waiting = waiting_reviews(&queue);
    assert_eq!(waiting.len(), 2);
    assert!(waiting.iter().all(|review| !review.started));
    assert_eq!(waiting[0].profile_id, "auto-paper-review");
    assert_eq!(waiting[0].input_interpretation.as_deref(), Some("document"));
    assert_eq!(waiting[0].run_id, None);
    assert_eq!(waiting[0].review_handoff_id.as_deref(), Some("handoff-1"));
    assert_eq!(waiting[1].run_id.as_deref(), Some("parent-run"));
    let json = serde_json::to_string(&waiting).unwrap();
    assert!(!json.contains(secret), "{json}");
}

/// Reading a document can take minutes, and nothing is in Review history yet.
#[test]
fn a_started_review_is_listed_until_it_has_a_folder_or_is_stopped() {
    let setup = std::sync::Arc::new(ReviewSetup {
        variables: Default::default(),
        extra_inputs: Default::default(),
        snapshot: fixture_snapshot("test"),
    });
    let paths = [
        "/papers/saved.pdf".to_string(),
        "/papers/stopped.pdf".into(),
    ];
    let mut queue = Queue {
        entries: commands::batch_entries(&paths, setup),
        ..Default::default()
    };
    let before = waiting_reviews(&queue);
    let mut scopes = Vec::new();
    for entry in &mut queue.entries {
        let run = crate::run_scope::ActiveScope::begin(&entry.info.key);
        scopes.push(run.scope().clone());
        entry.info.status = QueuedRunStatus::Running;
        entry.run = Some(run);
        // The scheduler hands this to the worker.
        entry.launch = None;
    }
    let reading = waiting_reviews(&queue);
    assert_eq!(reading.len(), 2);
    for (reading, before) in reading.iter().zip(before) {
        assert!(reading.started);
        // Everything needed to set it up again is still known.
        let expected = waiting::WaitingReview {
            started: true,
            ..before
        };
        assert_eq!(*reading, expected);
    }
    assert!(owns(&queue, &scopes[0]));
    assert!(!owns(&queue, &crate::run_scope::current()));
    scopes[0].set_run_id(Some("0123456789abcdef_20261223-120000".into()));
    scopes[1].request_cancel();
    assert!(waiting_reviews(&queue).is_empty());
}

#[test]
fn only_the_active_parse_exposes_controls_in_the_queue() {
    let mut queue = Queue::default();
    let mut entry = finished("parser-controls", 0, false);
    entry.info.status = QueuedRunStatus::Running;
    let run = crate::run_scope::ActiveScope::begin(&entry.info.key);
    let scope = run.scope().clone();
    entry.run = Some(run);
    queue.entries.push(entry);
    let paused = || snapshot(&queue, 1).runs[0].paddle_paused;
    assert_eq!(paused(), None);
    let input = tempfile::tempdir().unwrap();
    let bus: crate::emit::EventBus = std::sync::Arc::new(crate::emit::NullEvents);
    let session = scope.paddle_session(&bus, input.path().join(".pause"));
    assert_eq!(paused(), Some(false));
    scope.set_paddle_paused(true).unwrap();
    assert_eq!(paused(), Some(true));
    drop(session);
    assert_eq!(paused(), None);
}

#[test]
fn queued_rerun_protects_parent_until_cancel_or_worker_finishes() {
    for start in [false, true] {
        let parent = format!("queue-retention-parent-{start}");
        let mut entry = finished("pending", 0, false);
        entry.info.status = QueuedRunStatus::Queued;
        entry.launch = Some(Launch::rerun(
            parent.clone(),
            crate::runs::hold_from_retention(&parent),
            None,
            false,
            Default::default(),
            super::super::rerun::RerunPlan::fixture(),
        ));
        let prune_parent = || crate::runs::trash_unheld(vec![parent.clone()], |_| Ok(()));
        assert_eq!(prune_parent(), 0, "queued parents survive retention");
        if start {
            let worker = entry.launch.take().unwrap();
            drop(entry);
            assert_eq!(prune_parent(), 0, "handoff keeps the same hold alive");
            drop(worker);
        } else {
            entry.launch = None; // The queued cancellation path.
        }
        assert_eq!(prune_parent(), 1, "terminal work releases its parent");
    }
}

#[test]
fn prune_keeps_recent_finished_entries_and_results() {
    let mut queue = Queue::default();
    for index in 0..(MAX_FINISHED as u64 + 3) {
        queue
            .entries
            .push(finished(&format!("run-{index}"), index, true));
    }
    prune(&mut queue);
    assert_eq!(queue.entries.len(), MAX_FINISHED);
    assert_eq!(queue.entries[0].info.key, "run-3");
    let with_results: Vec<&str> = queue
        .entries
        .iter()
        .filter(|entry| entry.result.is_some())
        .map(|entry| entry.info.key.as_str())
        .collect();
    assert_eq!(with_results.len(), MAX_FINISHED);
    assert_eq!(with_results[0], "run-3");
    assert_eq!(
        queue.entries[0].result.as_ref().unwrap().json().unwrap(),
        "{}"
    );
    assert!(queue
        .entries
        .iter()
        .all(|entry| entry.result.is_some() == entry.info.result_available));
}

#[test]
fn the_latest_batch_keeps_every_row_but_not_every_result() {
    let of = |batch: &str, index: u64| {
        let mut entry = finished(&format!("{batch}-{index}"), index, true);
        entry.info.batch_id = Some(batch.into());
        entry
    };
    let mut queue = Queue::default();
    queue.entries.extend((0..25).map(|index| of("old", index)));
    queue
        .entries
        .extend((100..125).map(|index| of("new", index)));
    let mut running = finished("new-running", 0, false);
    running.info.status = QueuedRunStatus::Running;
    running.info.batch_id = Some("new".into());
    queue.entries.push(running);
    for _ in 0..2 {
        prune(&mut queue);
        let rows = queue.entries.iter();
        assert_eq!(
            rows.filter(|e| e.info.batch_id.as_deref() == Some("new"))
                .count(),
            26
        );
        assert_eq!(queue.entries.len(), 26, "an earlier batch makes room");
        let results = queue.entries.iter().filter(|e| e.result.is_some());
        assert_eq!(results.count(), MAX_FINISHED);
        // The rows stay after the last review ends too.
        queue.entries.last_mut().unwrap().info.status = QueuedRunStatus::Failed;
    }
    assert!(queue
        .entries
        .iter()
        .all(|entry| entry.result.is_some() == entry.info.result_available));
}

#[test]
fn a_stopped_review_keeps_the_id_of_its_saved_run() {
    for (saved, error) in [
        (true, "The model stopped answering"),
        (false, "No such file"),
    ] {
        let key = format!("stopped-with-folder-{saved}");
        let mut entry = finished(&key, 0, false);
        entry.info.status = QueuedRunStatus::Running;
        let run = crate::run_scope::ActiveScope::begin(&key);
        if saved {
            run.scope()
                .set_run_id(Some("0123456789abcdef_20261223-120000".into()));
        }
        entry.run = Some(run);
        lock_queue().entries.push(entry);
        finish(&key, Err(error.into()));
        let mut queue = lock_queue();
        let index = queue
            .entries
            .iter()
            .position(|e| e.info.key == key)
            .unwrap();
        let entry = queue.entries.remove(index);
        assert_eq!(entry.info.status, QueuedRunStatus::Failed);
        assert_eq!(entry.info.run_id.is_some(), saved);
        // Nothing was saved under that ID here, so nothing can resume.
        assert!(!entry.info.resumable);
    }
}

#[test]
fn queued_run_events_tag_pipeline_events_only() {
    let recorder = std::sync::Arc::new(crate::emit::Recorded::default());
    let bus = QueuedRunEvents {
        inner: recorder.clone(),
        key: "run-test-tag".into(),
    };
    use crate::emit::Events as _;
    bus.emit_event("pipeline:log", serde_json::json!({"line": "x"}))
        .unwrap();
    bus.emit_event("batch:progress", serde_json::json!({"line": "y"}))
        .unwrap();
    let events = recorder.0.lock().unwrap();
    assert_eq!(events[0].1["runKey"], "run-test-tag");
    assert!(events[1].1.get("runKey").is_none());
}

#[test]
fn labels_use_the_input_name_or_workflow() {
    assert_eq!(label_for("/papers/draft.pdf", "Review"), "draft.pdf");
    assert_eq!(label_for("/papers/project/", "Review"), "project");
    assert_eq!(label_for("", "Referee report"), "Referee report");
}

fn fixture_snapshot(secret: &str) -> RunSnapshot {
    RunSnapshot {
        review_handoff_id: Some("handoff-1".into()),
        author_note: Some(secret.into()),
        style_examples: None,
        settings: crate::settings::Settings {
            active_profile: "auto-paper-review".into(),
            openai_api_key: secret.into(),
            ..Default::default()
        },
        config: serde_json::from_value(serde_json::json!({ "steps": [] })).unwrap(),
        profile_name: "Paper Review".into(),
        config_fingerprint: String::new(),
        fingerprint: String::new(),
        workflow_source: String::new(),
        workflow_fingerprint: String::new(),
        workflow_json: secret.into(),
        specialist_catalog_revision: String::new(),
        agent_overrides: None,
    }
}

#[test]
fn waiting_documents_share_a_single_frozen_setup() {
    use std::sync::Arc;
    let setup = Arc::new(ReviewSetup {
        variables: Default::default(),
        extra_inputs: Default::default(),
        snapshot: fixture_snapshot(&"x".repeat(512 * 1024)),
    });
    let paths: Vec<_> = (0..500).map(|n| format!("paper-{n}.pdf")).collect();
    let queued = commands::batch_entries(&paths, setup.clone());
    assert_eq!(queued.len(), 500);
    for (entry, path) in queued.iter().zip(paths) {
        let Some(Launch::Review(review)) = &entry.launch else {
            panic!("Missing batch launch")
        };
        assert!(Arc::ptr_eq(&review.setup, &setup));
        assert_eq!(review.paper_path, path);
    }
    let mut running = Arc::unwrap_or_clone(setup.clone());
    running.snapshot.workflow_json.clear();
    assert_eq!(setup.snapshot.workflow_json.len(), 512 * 1024);
}

#[test]
fn batch_identity_is_returned_and_bulk_stop_cannot_start_another_member() {
    let mut queue = Queue::default();
    let setup = std::sync::Arc::new(ReviewSetup {
        variables: Default::default(),
        extra_inputs: Default::default(),
        snapshot: fixture_snapshot("test"),
    });
    let paths: Vec<_> = (0..1_000).map(|i| format!("paper{i}.pdf")).collect();
    queue
        .entries
        .extend(commands::batch_entries(&paths, setup.clone()));
    queue
        .entries
        .extend(commands::batch_entries(&paths[..2], setup));
    let batch = queue.entries.last().unwrap().info.batch_id.clone().unwrap();
    let active = crate::run_scope::ActiveScope::begin("bulk-running");
    let scope = active.scope().clone();
    queue.entries[1000].info.status = QueuedRunStatus::Running;
    queue.entries[1000].run = Some(active);
    // The scheduler moves the launch into the running task before releasing the queue.
    let _in_flight = queue.entries[1000].launch.take().unwrap();
    let before = snapshot(&queue, 2);
    assert_eq!(
        serde_json::to_value(&before.runs[1001]).unwrap()["batchId"],
        batch
    );
    let handles = stop_matching(&mut queue, Some(&batch));
    assert_eq!(handles.len(), 1);
    assert!(std::sync::Arc::ptr_eq(&scope, &handles[0]));
    assert!(queue.entries[..1000]
        .iter()
        .all(|e| e.info.status == QueuedRunStatus::Queued && e.run.is_none()));
    assert_eq!(queue.entries[1001].info.status, QueuedRunStatus::Cancelled);
    assert!(queue.entries[1001].launch.is_none());
    let after = snapshot(&queue, 2);
    assert!(after.sequence > before.sequence);
    assert_eq!(before.runs[1001].status, QueuedRunStatus::Queued);
    stop_matching(&mut queue, None);
    assert!(queue
        .entries
        .iter()
        .all(|e| e.info.status != QueuedRunStatus::Queued && e.launch.is_none()));
}
