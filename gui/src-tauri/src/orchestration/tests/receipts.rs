use super::*;

#[test]
fn input_signal_is_consumed_once_and_cannot_resume_cancelled_task() {
    let temp = tempfile::tempdir().unwrap();
    let s = Store::open(temp.path()).unwrap();
    let mut run = s
        .create(
            "create",
            chain(vec![step(
                "answer",
                Action::Input {
                    prompt: "Which calibration?".into(),
                    timeout_seconds: None,
                },
            )]),
            Scope::default(),
            json!({}),
            0,
            true,
        )
        .unwrap();
    run.state = "waiting".into();
    run.progress.receipts.insert(
        "answer".into(),
        Receipt {
            action_kind: None,
            sequence: 0,
            address: "answer".into(),
            step_id: "answer".into(),
            label: "answer".into(),
            state: "input".into(),
            operation: store::id(),
            started_at: 0,
            finished_at: None,
            wake_at: None,
            output: None,
            error: None,
            child: None,
        },
    );
    s.save(&mut run, "wait", "waiting").unwrap();
    let first = s
        .signal(&run.id, "answer", "signal", json!("baseline"))
        .unwrap();
    let second = s
        .signal(&run.id, "answer", "signal", json!("baseline"))
        .unwrap();
    assert_eq!(first.revision, second.revision);
    assert_eq!(first.progress.outputs["answer"], "baseline");
    assert!(s
        .signal(&run.id, "answer", "different", json!("alternative"))
        .is_err());
}

#[test]
fn store_recovery_preserves_uncertain_actions_without_replay() {
    let temp = tempfile::tempdir().unwrap();
    let s = Store::open(temp.path()).unwrap();
    let c = chain(vec![delay("one")]);
    let mut run = s
        .create("create", c.clone(), Scope::default(), json!({}), 0, true)
        .unwrap();
    let duplicate = s
        .create("create", c, Scope::default(), json!({}), 0, true)
        .unwrap();
    assert_eq!(run.id, duplicate.id);
    run.state = "running".into();
    run.progress.receipts.insert(
        "one".into(),
        Receipt {
            action_kind: None,
            sequence: 0,
            address: "one".into(),
            step_id: "one".into(),
            label: "one".into(),
            state: "running".into(),
            operation: store::id(),
            started_at: 0,
            finished_at: None,
            wake_at: None,
            output: None,
            error: None,
            child: None,
        },
    );
    s.save(&mut run, "launch", "launched").unwrap();
    s.recover().unwrap();
    let recovered = s.get(&run.id).unwrap();
    assert_eq!(recovered.state, "attention");
    assert_eq!(recovered.progress.receipts["one"].state, "unknown");
    assert!(s.ready_ids(now()).unwrap().is_empty());
}

#[test]
fn stale_revision_cannot_overwrite_input() {
    let temp = tempfile::tempdir().unwrap();
    let s = Store::open(temp.path()).unwrap();
    let mut a = s
        .create(
            "c",
            chain(vec![delay("x")]),
            Scope::default(),
            json!({}),
            0,
            true,
        )
        .unwrap();
    let mut b = a.clone();
    s.save(&mut a, "pause", "a").unwrap();
    assert!(s.save(&mut b, "resume", "b").is_err());
}

#[test]
fn retry_retains_attempts_and_operation_scoped_outputs_after_reload() {
    for status in ["failed", "unknown"] {
        let temp = tempfile::tempdir().unwrap();
        let s = Store::open(temp.path()).unwrap();
        let mut run = failed_attempt(&s, status);
        let original = run.progress.receipts["action"].clone();
        let mut stale = run.clone();
        let old_result = json!({"text":"Full original result"});
        let original_path = s
            .root
            .join("actions")
            .join(&original.operation)
            .join("result.json");
        if status == "failed" {
            crate::orchestration::durable::atomic_json(&original_path, &old_result).unwrap();
        }
        s.retry(&mut run).unwrap();
        assert!(s.retry(&mut stale).is_err());
        assert_eq!(run.progress.actions, 1);
        assert!(run.progress.receipts.is_empty());
        assert_eq!(run.state, "queued");
        // An uncertain result can arrive after the retry and still be inspected.
        if status == "unknown" {
            crate::orchestration::durable::atomic_json(&original_path, &old_result).unwrap();
        }
        let mut replacement = original.clone();
        replacement.sequence = 2;
        replacement.operation = store::id();
        replacement.state = "completed".into();
        replacement.error = None;
        replacement.output = Some(json!({"text":"Replacement result"}));
        run.progress
            .receipts
            .insert("action".into(), replacement.clone());
        run.progress.actions = 2;
        run.state = "finished".into();
        s.save(&mut run, "finished", "Replacement completed")
            .unwrap();
        let reopened = Store::open(temp.path()).unwrap();
        let events = reopened.events(&run.id, 0).unwrap();
        let attempts: Vec<_> = events.iter().flat_map(|e| &e.attempts).collect();
        assert_eq!(attempts.len(), 1);
        assert_eq!(
            serde_json::to_value(attempts[0]).unwrap(),
            serde_json::to_value(&original).unwrap()
        );
        assert_eq!(
            reopened
                .step_output(&run.id, "action", Some(&original.operation))
                .unwrap(),
            old_result
        );
        assert_eq!(
            reopened.step_output(&run.id, "action", None).unwrap(),
            replacement.output.clone().unwrap()
        );
        assert_eq!(
            reopened
                .step_receipt(&run.id, "action", Some(&replacement.operation))
                .unwrap()
                .sequence,
            2
        );
        assert!(reopened
            .step_output(&run.id, "wrong-address", Some(&original.operation))
            .is_err());
        let other = reopened
            .create(
                "other-task",
                chain(vec![delay("action")]),
                Scope::default(),
                json!({}),
                0,
                true,
            )
            .unwrap();
        assert!(reopened
            .step_output(&other.id, "action", Some(&original.operation))
            .is_err());
    }
}

#[test]
fn retry_rolls_back_receipt_removal_when_journal_write_fails() {
    let temp = tempfile::tempdir().unwrap();
    let s = Store::open(temp.path()).unwrap();
    let mut run = failed_attempt(&s, "unknown");
    let before = serde_json::to_value(&run).unwrap();
    s.connection().unwrap().execute_batch("CREATE TRIGGER fail_retry BEFORE INSERT ON events WHEN NEW.kind='retry' BEGIN SELECT RAISE(ABORT,'injected journal failure'); END;").unwrap();
    assert!(s
        .retry(&mut run)
        .unwrap_err()
        .contains("injected journal failure"));
    assert_eq!(serde_json::to_value(&run).unwrap(), before);
    assert_eq!(
        serde_json::to_value(s.get(&run.id).unwrap()).unwrap(),
        before
    );
    assert!(!s
        .events(&run.id, 0)
        .unwrap()
        .iter()
        .any(|e| e.kind == "retry"));
}

#[test]
fn legacy_retry_events_remain_readable() {
    let temp = tempfile::tempdir().unwrap();
    let s = Store::open(temp.path()).unwrap();
    let mut run = failed_attempt(&s, "failed");
    s.save(&mut run, "retry", "Task updated").unwrap();
    let events = s.events(&run.id, 0).unwrap();
    assert_eq!(events.last().unwrap().detail, "Task updated");
    assert!(events.last().unwrap().attempts.is_empty());
    assert!(s
        .step_output(&run.id, "action", Some("missing-operation"))
        .is_err());
}

#[test]
fn paused_active_actions_are_recovered_too() {
    let temp = tempfile::tempdir().unwrap();
    let s = Store::open(temp.path()).unwrap();
    let mut r = s
        .create(
            "pause",
            chain(vec![delay("a")]),
            Scope::default(),
            json!({}),
            now(),
            true,
        )
        .unwrap();
    r.state = "paused".into();
    r.progress.receipts.insert(
        "a".into(),
        Receipt {
            action_kind: None,
            sequence: 0,
            address: "a".into(),
            step_id: "a".into(),
            label: "a".into(),
            state: "running".into(),
            operation: store::id(),
            started_at: now(),
            finished_at: None,
            wake_at: None,
            output: None,
            error: None,
            child: None,
        },
    );
    s.save(&mut r, "pause", "Paused").unwrap();
    s.recover().unwrap();
    assert_eq!(s.get(&r.id).unwrap().state, "attention");
}

fn waiting_past_its_deadline(s: &Store) -> TaskRun {
    let mut run = s
        .create(
            "late-input",
            chain(vec![
                step(
                    "ask",
                    Action::Input {
                        prompt: "Supply the data".into(),
                        timeout_seconds: None,
                    },
                ),
                step(
                    "paper",
                    Action::Snapshot {
                        input: output("ask", ""),
                        filename: "paper.md".into(),
                        require_change: false,
                    },
                ),
            ]),
            Scope::default(),
            json!({}),
            now(),
            true,
        )
        .unwrap();
    run.progress.receipts.insert(
        "ask".into(),
        Receipt {
            action_kind: None,
            sequence: 1,
            address: "ask".into(),
            step_id: "ask".into(),
            label: "Supply the data".into(),
            state: "input".into(),
            operation: store::id(),
            started_at: now() - 7200,
            finished_at: None,
            wake_at: None,
            output: None,
            error: None,
            child: None,
        },
    );
    run.deadline_at = now() - 1;
    run.state = "attention".into();
    run.reason = Some("Task deadline reached".into());
    s.save(&mut run, "deadline", "Task deadline reached")
        .unwrap();
    run
}

#[test]
fn late_input_is_accepted_and_starts_a_new_deadline() {
    let temp = tempfile::tempdir().unwrap();
    let s = Store::open(temp.path()).unwrap();
    let run = waiting_past_its_deadline(&s);
    let hours = run.chain.limits.deadline_hours as i64;
    let next = s.signal(&run.id, "ask", "late", json!("Data")).unwrap();
    assert_eq!(next.state, "queued");
    assert!(next.deadline_at >= now() + hours * 3600 - 5);
    assert_eq!(next.progress.receipts["ask"].state, "completed");
}

#[test]
fn input_is_still_refused_for_a_stopped_run_or_one_with_a_failed_action() {
    let temp = tempfile::tempdir().unwrap();
    let s = Store::open(temp.path()).unwrap();
    let mut run = waiting_past_its_deadline(&s);
    run.state = "cancelled".into();
    s.save(&mut run, "stop", "Stopped").unwrap();
    assert!(s.signal(&run.id, "ask", "stopped", json!("Data")).is_err());
    run.state = "attention".into();
    run.progress.receipts.insert(
        "other".into(),
        Receipt {
            state: "unknown".into(),
            ..run.progress.receipts["ask"].clone()
        },
    );
    s.save(&mut run, "attention", "Failed").unwrap();
    assert!(s.signal(&run.id, "ask", "failed", json!("Data")).is_err());
}

#[test]
fn retry_past_the_deadline_starts_a_new_one_so_the_run_cannot_bounce_back() {
    let temp = tempfile::tempdir().unwrap();
    let s = Store::open(temp.path()).unwrap();
    let mut run = waiting_past_its_deadline(&s);
    s.retry(&mut run).unwrap();
    assert_eq!(run.state, "queued");
    assert!(run.deadline_at > now());
    // The open wait is not an action to repeat.
    assert_eq!(run.progress.receipts["ask"].state, "input");
    let mut fresh = s
        .create(
            "no-failure",
            chain(vec![delay("wait")]),
            Scope::default(),
            json!({}),
            now(),
            true,
        )
        .unwrap();
    fresh.state = "attention".into();
    s.save(&mut fresh, "attention", "Condition").unwrap();
    assert!(s.retry(&mut fresh).is_err());
}

#[test]
fn checking_saved_results_past_the_deadline_leaves_the_run_to_retry() {
    let temp = tempfile::tempdir().unwrap();
    let s = Store::open(temp.path()).unwrap();
    let mut run = waiting_past_its_deadline(&s);
    run.requeue_after_reconcile();
    assert_eq!(run.state, "attention");
    assert!(run.reason.as_deref().unwrap().contains("Retry unfinished"));
    run.deadline_at = now() + 3600;
    run.requeue_after_reconcile();
    assert_eq!(run.state, "queued");
}

#[test]
fn input_that_would_pass_the_context_budget_is_refused() {
    let temp = tempfile::tempdir().unwrap();
    let s = Store::open(temp.path()).unwrap();
    let mut run = waiting_past_its_deadline(&s);
    run.deadline_at = now() + 3600;
    run.state = "waiting".into();
    let size = serde_json::to_vec(&run.progress).unwrap().len();
    run.progress.outputs["large"] = json!("x".repeat(state::MAX_PROGRESS_BYTES - size - 1024));
    s.save(&mut run, "large", "Large").unwrap();
    assert!(s
        .signal(&run.id, "ask", "over", json!("y".repeat(4096)))
        .is_err());
    assert_eq!(
        s.get(&run.id).unwrap().progress.receipts["ask"].state,
        "input"
    );
}

#[test]
fn startup_recovery_survives_a_bad_record_and_marks_an_over_budget_run() {
    let temp = tempfile::tempdir().unwrap();
    let s = Store::open(temp.path()).unwrap();
    let mut good = waiting_past_its_deadline(&s);
    good.state = "running".into();
    good.progress.receipts.get_mut("ask").unwrap().state = "running".into();
    s.save(&mut good, "running", "Running").unwrap();
    // Input signals could once pass the budget, and old records can hold it.
    let mut large = good.clone();
    large.id = "over-budget".into();
    large.progress.outputs["large"] = json!("x".repeat(state::MAX_PROGRESS_BYTES));
    let bad = "unreadable";
    {
        let c = s.connection().unwrap();
        for (id, operation, body) in [
            (
                large.id.as_str(),
                "large",
                serde_json::to_string(&large).unwrap(),
            ),
            (
                bad,
                "bad",
                r#"{"progress":{"receipts":{"a":{"state":"running"}}}}"#.to_string(),
            ),
        ] {
            c.execute(
                "INSERT INTO runs(id,operation,fingerprint,revision,state,due_at,updated_at,body) VALUES(?1,?2,'f',?3,'running',NULL,0,?4)",
                rusqlite::params![id, operation, large.revision, body],
            )
            .unwrap();
        }
    }
    s.recover().unwrap();
    assert_eq!(s.get(&good.id).unwrap().state, "attention");
    let recovered = s.get("over-budget").unwrap();
    assert_eq!(recovered.state, "attention");
    assert_eq!(recovered.progress.receipts["ask"].state, "unknown");
}

#[tokio::test]
async fn corrected_snapshot_retries_with_new_text_and_preserves_producer() {
    let temp = tempfile::tempdir().unwrap();
    let store = Store::open(temp.path()).unwrap();
    let mut run = failed_attempt(&store, "failed");
    run.chain.steps[0].action = Action::Snapshot {
        input: output("revise", "/answer"),
        filename: "paper.md".into(),
        require_change: true,
    };
    run.progress.receipts.get_mut("action").unwrap().error =
        Some("The revised artifact is unchanged.".into());
    let old = adapters::snapshot(&store, &run.scope, json!("unchanged"), "paper.md").unwrap();
    run.progress.outputs = json!({"paper":old,"revise":{"answer":"unchanged"}});
    let papers =
        |text: &str| std::collections::BTreeMap::from([("action".into(), text.to_string())]);
    assert!(commands::prepare_corrections(&store, &mut run, &papers("unchanged")).is_err());
    commands::prepare_corrections(&store, &mut run, &papers("corrected")).unwrap();
    store.retry(&mut run).unwrap();
    let durable = store.get(&run.id).unwrap();
    assert_eq!(durable.progress.outputs["revise"]["answer"], "unchanged");
    let ready = state::Ready {
        address: "action".into(),
        step: durable.chain.steps[0].clone(),
        inputs: json!({}),
        groups: vec![],
        timeout_secs: 60,
    };
    let (_sender, stop) = tokio::sync::watch::channel(false);
    let captured = adapters::execute(None, store.clone(), durable, ready, store::id(), stop)
        .await
        .unwrap();
    let path = adapters::artifact_path(&store, &captured).unwrap();
    assert_eq!(std::fs::read_to_string(path).unwrap(), "corrected");
}
