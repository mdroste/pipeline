use super::*;

#[test]
fn followup_queue_is_durable_scoped_reorderable_and_does_not_send() {
    let f = fixture(false);
    let a = followups::enqueue(&f.store, &f.session, "First question", None, None, "a").unwrap();
    followups::enqueue(&f.store, &f.session, "Second question", None, None, "b").unwrap();
    let rows = followups::list(&f.store, &f.session).unwrap();
    let second = &rows[1];
    followups::control(
        &f.store,
        &f.session,
        second["id"].as_str().unwrap(),
        1,
        "up",
    )
    .unwrap();
    let rows = followups::list(&f.store, &f.session).unwrap();
    assert_eq!(rows[0]["request"]["text"], "Second question");
    assert!(followups::control(
        &f.store,
        &f.session,
        a[0]["id"].as_str().unwrap(),
        1,
        "cancel"
    )
    .is_err());
    assert!(f
        .store
        .conversation_snapshot(&f.session)
        .unwrap()
        .turns
        .is_empty());
    assert!(
        followups::enqueue(&f.store, &f.session, "Different content", None, None, "a").is_err()
    );
}
#[test]
fn followup_unknown_acknowledgement_cannot_be_dispatched_again() {
    let f = fixture(false);
    let rows = followups::enqueue(&f.store, &f.session, "One request", None, None, "a").unwrap();
    let id = rows[0]["id"].as_str().unwrap();
    let fp = rows[0]["fingerprint"].as_str().unwrap();
    followups::prepare_dispatch(&f.store, &f.session, id, fp).unwrap();
    let rows = followups::reconcile(&f.store, &f.session, id, None).unwrap();
    assert_eq!(rows[0]["state"], "attention");
    assert!(followups::prepare_dispatch(&f.store, &f.session, id, fp).is_err());
}
/// Puts a turn in the conversation's saved history, or changes how it ended.
fn saved_turn(f: &Fixture, id: &str, state: &str) {
    let c = f.store.connection().unwrap();
    c.execute("INSERT OR IGNORE INTO session_bindings(id,session_id,runtime_namespace,provider_thread_id,incarnation,created_at) VALUES('b',?1,'test','thread',1,'t')", [&f.session]).unwrap();
    c.execute("INSERT INTO turns(id,binding_id,client_submission_id,provider_turn_id,state,created_at,updated_at) VALUES(?1,'b',?1,?1,?2,?1,'t') ON CONFLICT(id) DO UPDATE SET state=excluded.state", [id, state]).unwrap();
}
fn send(f: &Fixture, row: &Value) -> WorkbenchResult<crate::workbench::runtime::SendTurnRequest> {
    followups::prepare_dispatch(
        &f.store,
        &f.session,
        row["id"].as_str().unwrap(),
        row["fingerprint"].as_str().unwrap(),
    )
}
#[test]
fn a_queued_message_waits_like_a_typed_one_whatever_happened_meanwhile() {
    let f = fixture(false);
    saved_turn(&f, "1", "inProgress");
    followups::enqueue(&f.store, &f.session, "Second", None, None, "a").unwrap();
    followups::enqueue(&f.store, &f.session, "Third", None, None, "b").unwrap();
    let rows = followups::enqueue(&f.store, &f.session, "Fourth", None, None, "c").unwrap();
    // The response completes, and each message is a turn of its own.
    saved_turn(&f, "1", "completed");
    assert_eq!(send(&f, &rows[0]).unwrap().text, "Second");
    saved_turn(&f, "2", "completed");
    assert_eq!(send(&f, &rows[1]).unwrap().text, "Third");
    // A stopped response and a draft typed since change nothing either.
    saved_turn(&f, "3", "interrupted");
    f.store
        .connection()
        .unwrap()
        .execute("UPDATE sessions SET draft='And also check'", [])
        .unwrap();
    let sent = send(&f, &rows[2]).unwrap();
    assert_eq!(sent.text, "Fourth");
    assert!(sent.keeps_draft(), "the message box's text is not its own");
    assert_eq!(
        f.store.session_snapshot(&f.session).unwrap().session.draft,
        "And also check"
    );
}
#[test]
fn a_queued_message_goes_only_where_it_was_written_for() {
    let f = fixture(true);
    let rows = followups::enqueue(&f.store, &f.session, "Local only", None, None, "a").unwrap();
    let c = f.store.connection().unwrap();
    let before: String = c
        .query_row(
            "SELECT overrides_json FROM sessions WHERE id=?1",
            [&f.session],
            |r| r.get(0),
        )
        .unwrap();
    c.execute(
        "UPDATE sessions SET overrides_json=json_set(overrides_json,'$.runtime','local') WHERE id=?1",
        [&f.session],
    )
    .unwrap();
    let refused = send(&f, &rows[0]).unwrap_err();
    assert!(
        refused.message.contains("Choose Edit"),
        "{}",
        refused.message
    );
    c.execute(
        "UPDATE sessions SET overrides_json=?2 WHERE id=?1",
        [&f.session, &before],
    )
    .unwrap();
    c.execute(
        "UPDATE sessions SET workspace_id=NULL WHERE id=?1",
        [&f.session],
    )
    .unwrap();
    assert!(send(&f, &rows[0]).is_err());
    c.execute(
        "UPDATE sessions SET workspace_id=?2 WHERE id=?1",
        [&f.session, &f.ws],
    )
    .unwrap();
    let sent = send(&f, &rows[0]).unwrap();
    // The connection is checked once more when the turn is prepared.
    assert!(sent.check_primary(&json!({"runtime":"claude"})).is_err());
    assert!(sent.check_primary(&json!({})).is_ok());
}
#[test]
fn a_message_added_to_a_running_response_is_sent_once() {
    let f = fixture(false);
    let state = |rows: &Value| rows[0]["state"].as_str().unwrap().to_owned();
    let rows = followups::enqueue(&f.store, &f.session, "Check it", None, None, "a").unwrap();
    let id = rows[0]["id"].as_str().unwrap();
    let fp = rows[0]["fingerprint"].as_str().unwrap();
    assert!(followups::prepare_steer(&f.store, &f.session, id, "changed").is_err());
    let (text, message) = followups::prepare_steer(&f.store, &f.session, id, fp).unwrap();
    assert_eq!(text, "Check it");
    // While it is on its way, nothing else can send it.
    assert!(followups::prepare_steer(&f.store, &f.session, id, fp).is_err());
    assert!(followups::prepare_dispatch(&f.store, &f.session, id, fp).is_err());

    // A definite refusal returns it to the queue, still sendable either way.
    let refusal = json!({"code":"turn_not_sent"});
    assert!(followups::requeue_unsent(&f.store, &f.session, id, &refusal).unwrap());
    assert_eq!(
        state(&followups::list(&f.store, &f.session).unwrap()),
        "queued"
    );
    assert_eq!(
        followups::prepare_steer(&f.store, &f.session, id, fp)
            .unwrap()
            .1,
        message
    );
    let rows = followups::finish_steer(&f.store, &f.session, id, "turn-1").unwrap();
    assert_eq!(state(&rows), "completed");
    assert_eq!(rows[0]["result"]["addedToTurn"], "turn-1");
    assert!(followups::prepare_steer(&f.store, &f.session, id, fp).is_err());
}
#[test]
fn an_unconfirmed_added_message_waits_for_the_researcher() {
    let f = fixture(false);
    let rows = followups::enqueue(&f.store, &f.session, "Check it", None, None, "a").unwrap();
    let id = rows[0]["id"].as_str().unwrap();
    let fp = rows[0]["fingerprint"].as_str().unwrap();
    followups::prepare_steer(&f.store, &f.session, id, fp).unwrap();
    let lost = json!({"error":{"code":"timeout"}});
    let rows = followups::reconcile(&f.store, &f.session, id, Some(lost)).unwrap();
    assert_eq!(rows[0]["state"], "attention");
    assert!(followups::prepare_steer(&f.store, &f.session, id, fp).is_err());
}
#[test]
fn local_monitor_deduplicates_backoff_and_coalesces_missed_checks() {
    let f = fixture(true);
    fs::write(f.root.join("paper.md"), "v1").unwrap();
    let m = monitors::Monitor {
        kind: "accepted_file".into(),
        target: "paper.md".into(),
        interval_seconds: 60,
        notify: true,
        network_consent: false,
    };
    let r = monitors::save(&f.store, &f.ws, "Paper changes", m.clone(), "monitor").unwrap();
    let v1 = monitors::local(&f.store, &f.ws, &m).unwrap();
    assert!(!monitors::record_outcome(&f.store, &f.ws, &r.id, 1, Ok(v1.clone()), 1000).unwrap());
    fs::write(f.root.join("paper.md"), "v2").unwrap();
    let v2 = monitors::local(&f.store, &f.ws, &m).unwrap();
    assert!(monitors::record_outcome(&f.store, &f.ws, &r.id, 2, Ok(v2.clone()), 2000).unwrap());
    assert!(!monitors::record_outcome(&f.store, &f.ws, &r.id, 3, Ok(v2), 3000).unwrap());
    assert!(monitors::record_outcome(&f.store, &f.ws, &r.id, 4, Ok(v1), 4000).unwrap()); // returning to the initial baseline is still a distinct changed state
    assert_eq!(
        monitors::list(&f.store, &f.ws).unwrap()["checks"][0]["nextDueAt"],
        4060
    );
    for (revision, t) in [(5, 5000), (6, 6000), (7, 7000)] {
        monitors::record_outcome(
            &f.store,
            &f.ws,
            &r.id,
            revision,
            Err(WorkbenchError::invalid("Network unavailable")),
            t,
        )
        .unwrap();
    }
    let list = monitors::list(&f.store, &f.ws).unwrap();
    assert_eq!(list["checks"][0]["nextDueAt"], 7480);
    assert_eq!(monitors::due(&f.store, 100000).unwrap().len(), 1);
}
#[test]
fn monitor_repeated_transitions_and_failure_episodes_have_distinct_occurrences() {
    let f = fixture(true);
    fs::write(f.root.join("paper.md"), "v1").unwrap();
    let r = monitors::save(
        &f.store,
        &f.ws,
        "Paper changes",
        monitors::Monitor {
            kind: "accepted_file".into(),
            target: "paper.md".into(),
            interval_seconds: 60,
            notify: true,
            network_consent: false,
        },
        "monitor",
    )
    .unwrap();
    for (revision, value, notify) in [
        (1, "A", false),
        (2, "B", true),
        (3, "A", true),
        (4, "B", true),
        (5, "B", false),
    ] {
        assert_eq!(
            monitors::record_outcome(
                &f.store,
                &f.ws,
                &r.id,
                revision,
                Ok(json!(value)),
                revision * 1000
            )
            .unwrap(),
            notify
        );
        // Retrying even with a different completion time must not consume another occurrence.
        assert!(!monitors::record_outcome(
            &f.store,
            &f.ws,
            &r.id,
            revision,
            Ok(json!(value)),
            revision * 1000 + 1
        )
        .unwrap());
        if revision == 2 {
            let attention = monitors::list(&f.store, &f.ws).unwrap();
            monitors::control(
                &f.store,
                &f.ws,
                attention["attention"][0]["id"].as_str().unwrap(),
                0,
                "acknowledge",
            )
            .unwrap();
        }
    }
    for revision in 6..=8 {
        assert_eq!(
            monitors::record_outcome(
                &f.store,
                &f.ws,
                &r.id,
                revision,
                Err(WorkbenchError::invalid("Unavailable")),
                revision * 1000
            )
            .unwrap(),
            revision == 8
        );
        assert!(!monitors::record_outcome(
            &f.store,
            &f.ws,
            &r.id,
            revision,
            Err(WorkbenchError::invalid("Unavailable")),
            revision * 1000 + 1
        )
        .unwrap());
    }
    assert!(!monitors::record_outcome(&f.store, &f.ws, &r.id, 9, Ok(json!("B")), 9000).unwrap());
    for revision in 10..=12 {
        assert_eq!(
            monitors::record_outcome(
                &f.store,
                &f.ws,
                &r.id,
                revision,
                Err(WorkbenchError::invalid("Unavailable")),
                revision * 1000
            )
            .unwrap(),
            revision == 12
        );
    }
    let list = monitors::list(&f.store, &f.ws).unwrap();
    assert_eq!(list["attention"].as_array().unwrap().len(), 5);
    assert_eq!(list["checks"][0]["revision"], 13);
    let (_, captured_revision) = &monitors::due(&f.store, 100000).unwrap()[0];
    assert_eq!(*captured_revision, 13);
    monitors::control(&f.store, &f.ws, &r.id, 13, "pause").unwrap();
    monitors::control(&f.store, &f.ws, &r.id, 14, "resume").unwrap();
    assert!(!monitors::record_outcome(
        &f.store,
        &f.ws,
        &r.id,
        *captured_revision,
        Ok(json!("C")),
        100000
    )
    .unwrap());
    assert_eq!(
        monitors::list(&f.store, &f.ws).unwrap()["checks"][0]["revision"],
        15
    );
}
#[test]
fn remote_monitor_requires_both_explicit_consents() {
    let f = fixture(false);
    let m = monitors::Monitor {
        kind: "metadata_query".into(),
        target: "macroeconomic mechanisms".into(),
        interval_seconds: 3600,
        notify: true,
        network_consent: true,
    };
    assert!(monitors::save(&f.store, &f.ws, "Query", m.clone(), "monitor").is_err());
    crate::workbench::acquisition::set_network(&f.store, &f.ws, true).unwrap();
    assert!(monitors::save(&f.store, &f.ws, "Query", m, "monitor").is_ok());
}

#[test]
fn followup_history_pages_never_hide_the_active_queue() {
    let f = fixture(false);
    for i in 0..105 {
        let rows = followups::enqueue(
            &f.store,
            &f.session,
            &format!("History {i}"),
            None,
            None,
            &format!("history-{i}"),
        )
        .unwrap();
        let row = &rows[0];
        followups::control(
            &f.store,
            &f.session,
            row["id"].as_str().unwrap(),
            row["revision"].as_i64().unwrap(),
            "cancel",
        )
        .unwrap();
    }
    let rows =
        followups::enqueue(&f.store, &f.session, "Still visible", None, None, "pending").unwrap();
    assert_eq!(rows.as_array().unwrap().len(), 101);
    assert_eq!(rows[0]["request"]["text"], "Still visible");
    assert_eq!(rows[1]["request"]["text"], "History 104");
    let older = followups::list_history(&f.store, &f.session, 100).unwrap();
    assert_eq!(older.as_array().unwrap().len(), 6);
    assert_eq!(older[0]["request"]["text"], "Still visible");
    assert_eq!(older[5]["request"]["text"], "History 0");
    followups::control(
        &f.store,
        &f.session,
        older[0]["id"].as_str().unwrap(),
        older[0]["revision"].as_i64().unwrap(),
        "cancel",
    )
    .unwrap();
    let next =
        followups::enqueue(&f.store, &f.session, "Runnable", None, None, "runnable").unwrap();
    let request = followups::prepare_dispatch(
        &f.store,
        &f.session,
        next[0]["id"].as_str().unwrap(),
        next[0]["fingerprint"].as_str().unwrap(),
    )
    .unwrap();
    assert_eq!(request.text, "Runnable");
}

#[test]
fn followup_refresh_reviews_new_turns_and_preserves_the_saved_request() {
    let f = fixture(false);
    let first =
        followups::enqueue(&f.store, &f.session, "First", None, None, "first").unwrap()[0].clone();
    let second = followups::enqueue(
        &f.store,
        &f.session,
        "Keep this wording",
        Some("saved-model".into()),
        Some("high".into()),
        "second",
    )
    .unwrap()[1]
        .clone();
    let id = second["id"].as_str().unwrap();
    let old_fingerprint = second["fingerprint"].as_str().unwrap();
    let sent = followups::prepare_dispatch(
        &f.store,
        &f.session,
        first["id"].as_str().unwrap(),
        first["fingerprint"].as_str().unwrap(),
    )
    .unwrap();
    let c = f.store.connection().unwrap();
    c.execute("INSERT INTO session_bindings(id,session_id,runtime_namespace,provider_thread_id,incarnation,created_at) VALUES('b',?1,'test','thread',1,'t')", [&f.session]).unwrap();
    c.execute("INSERT INTO turns(id,binding_id,client_submission_id,state,created_at,updated_at,terminal_at) VALUES('first-turn','b',?1,'completed','t','t','t')", [sent.client_submission_id]).unwrap();
    followups::reconcile(&f.store, &f.session, first["id"].as_str().unwrap(), None).unwrap();
    let review = followups::review_context(&f.store, &f.session, id, 1).unwrap();
    assert!(review.conversation_changed);
    assert_eq!(review.request.text, "Keep this wording");
    assert_eq!(review.request.model.as_deref(), Some("saved-model"));
    assert_eq!(review.request.effort.as_deref(), Some("high"));
    assert!(followups::refresh_context(&f.store, &f.session, id, 1, "unreviewed").is_err());
    // A selection change after preview must invalidate the confirmation.
    desk::save_context(&f.store, &f.session, 0, vec![]).unwrap();
    assert!(followups::refresh_context(&f.store, &f.session, id, 1, &review.fingerprint).is_err());
    let review = followups::review_context(&f.store, &f.session, id, 1).unwrap();
    research::save_config(
        &f.store,
        research::SaveWorkspaceConfigRequest {
            workspace_id: Some(f.ws.clone()),
            expected_revision: Some(0),
            body: json!({"contextBudgetBytes":16384,"commandNetwork":true}),
            operation_id: "changed-settings".into(),
        },
    )
    .unwrap();
    assert!(followups::refresh_context(&f.store, &f.session, id, 1, &review.fingerprint).is_err());
    let review = followups::review_context(&f.store, &f.session, id, 1).unwrap();
    assert!(review.settings_changed);
    let updated =
        followups::refresh_context(&f.store, &f.session, id, 1, &review.fingerprint).unwrap();
    let row = updated
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["id"] == id)
        .unwrap();
    assert_eq!(row["state"], "queued");
    assert_eq!(row["revision"], 2);
    assert!(followups::prepare_dispatch(&f.store, &f.session, id, old_fingerprint).is_err());
    let request = followups::prepare_dispatch(
        &f.store,
        &f.session,
        id,
        row["fingerprint"].as_str().unwrap(),
    )
    .unwrap();
    assert_eq!(request.text, "Keep this wording");
    assert_eq!(request.model.as_deref(), Some("saved-model"));
    assert!(followups::prepare_dispatch(
        &f.store,
        &f.session,
        id,
        row["fingerprint"].as_str().unwrap()
    )
    .is_err());
    assert!(followups::review_context(&f.store, &f.session, id, 2).is_err());
}

#[test]
fn followup_refresh_rejects_changed_roots_and_stale_queue_revisions() {
    let f = fixture(true);
    let rows = followups::enqueue(&f.store, &f.session, "Question", None, None, "q").unwrap();
    let id = rows[0]["id"].as_str().unwrap();
    let review = followups::review_context(&f.store, &f.session, id, 1).unwrap();
    fs::rename(&f.root, f.root.with_file_name("old-project")).unwrap();
    fs::create_dir(&f.root).unwrap();
    assert!(followups::refresh_context(&f.store, &f.session, id, 1, &review.fingerprint).is_err());
    assert!(followups::review_context(&f.store, &f.session, id, 1).is_err());
    followups::control(&f.store, &f.session, id, 1, "cancel").unwrap();
    assert!(followups::refresh_context(&f.store, &f.session, id, 1, &review.fingerprint).is_err());
}

#[test]
fn followup_refused_before_sending_returns_to_the_queue_with_its_reason() {
    let f = fixture(false);
    let rows = followups::enqueue(&f.store, &f.session, "Not sent", None, None, "a").unwrap();
    let id = rows[0]["id"].as_str().unwrap();
    let fp = rows[0]["fingerprint"].as_str().unwrap();
    followups::prepare_dispatch(&f.store, &f.session, id, fp).unwrap();
    let refusal = json!({"code":"turn_not_sent","message":"A local job holds the project"});
    assert!(followups::requeue_unsent(&f.store, &f.session, id, &refusal).unwrap());
    let rows = followups::list(&f.store, &f.session).unwrap();
    assert_eq!(rows[0]["state"], "queued");
    assert_eq!(rows[0]["result"]["lastAttempt"]["notSent"], true);
    assert_eq!(rows[0]["result"]["lastAttempt"]["error"], refusal);
    let sent = followups::prepare_dispatch(&f.store, &f.session, id, fp).unwrap();

    // Once a turn exists for the operation, the row is no longer provably unsent.
    let c = f.store.connection().unwrap();
    c.execute("INSERT INTO session_bindings(id,session_id,runtime_namespace,provider_thread_id,incarnation,created_at) VALUES('b',?1,'test','thread',1,'t')", [&f.session]).unwrap();
    c.execute("INSERT INTO turns(id,binding_id,client_submission_id,state,created_at,updated_at) VALUES('turn','b',?1,'inProgress','t','t')", [sent.client_submission_id]).unwrap();
    assert!(!followups::requeue_unsent(&f.store, &f.session, id, &refusal).unwrap());
    assert_eq!(
        followups::list(&f.store, &f.session).unwrap()[0]["state"],
        "dispatching"
    );
}

#[test]
fn followups_whose_turn_finished_settle_and_free_the_queue() {
    let f = fixture(false);
    let c = f.store.connection().unwrap();
    c.execute("INSERT INTO session_bindings(id,session_id,runtime_namespace,provider_thread_id,incarnation,created_at) VALUES('b',?1,'test','thread',1,'t')", [&f.session]).unwrap();
    for i in 0..20 {
        let rows = followups::enqueue(
            &f.store,
            &f.session,
            &format!("Sent {i}"),
            None,
            None,
            &format!("sent-{i}"),
        )
        .unwrap();
        let row = rows
            .as_array()
            .unwrap()
            .iter()
            .find(|r| r["state"] == "queued")
            .unwrap();
        let id = row["id"].as_str().unwrap();
        let sent = followups::prepare_dispatch(
            &f.store,
            &f.session,
            id,
            row["fingerprint"].as_str().unwrap(),
        )
        .unwrap();
        c.execute("INSERT INTO turns(id,binding_id,client_submission_id,state,created_at,updated_at) VALUES(?1,'b',?2,'inProgress','t','t')", params![format!("turn-{i}"), sent.client_submission_id]).unwrap();
        let row = |rows: Value| {
            rows.as_array()
                .unwrap()
                .iter()
                .find(|r| r["id"] == id)
                .cloned()
        };
        let rows =
            followups::reconcile(&f.store, &f.session, id, Some(json!({"accepted":i}))).unwrap();
        assert_eq!(row(rows).unwrap()["state"], "running");
        // A status check without a transport result keeps the one from dispatch.
        let rows = followups::reconcile(&f.store, &f.session, id, None).unwrap();
        assert_eq!(row(rows).unwrap()["result"]["transport"]["accepted"], i);
    }
    c.execute(
        "UPDATE turns SET state='completed',terminal_at='t' WHERE id<>'turn-0'",
        [],
    )
    .unwrap();
    c.execute(
        "UPDATE turns SET state='failed',terminal_at='t' WHERE id='turn-0'",
        [],
    )
    .unwrap();
    let rows = followups::enqueue(&f.store, &f.session, "Next", None, None, "next").unwrap();
    let rows = rows.as_array().unwrap();
    assert_eq!(rows[0]["request"]["text"], "Next");
    assert_eq!(rows[0]["state"], "queued");
    assert_eq!(
        rows.iter().filter(|r| r["state"] == "completed").count(),
        19
    );
    let failed = rows.iter().find(|r| r["state"] == "failed").unwrap();
    assert_eq!(failed["request"]["text"], "Sent 0");
    assert_eq!(failed["result"]["receipt"]["state"], "failed");
    assert_eq!(failed["result"]["transport"]["accepted"], 0);
}

#[test]
fn a_provider_switch_clears_the_saved_model_in_the_reviewed_context() {
    let f = fixture(true);
    let rows = followups::enqueue(
        &f.store,
        &f.session,
        "Question for Codex",
        Some("gpt-codex-model".into()),
        Some("high".into()),
        "provider",
    )
    .unwrap();
    let id = rows[0]["id"].as_str().unwrap().to_owned();
    let unchanged = followups::review_context(&f.store, &f.session, &id, 1).unwrap();
    assert!(!unchanged.model_reset);
    assert_eq!(unchanged.request.model.as_deref(), Some("gpt-codex-model"));
    let session = f.store.session_snapshot(&f.session).unwrap().session;
    f.store
        .update_session(crate::workbench::store::UpdateSessionRequest {
            session_id: session.id,
            expected_revision: session.revision,
            operation_id: "switch-provider".into(),
            title: None,
            draft: None,
            overrides: Some(json!({"runtime":"claude"})),
            archived: None,
            preset_id: None,
            paper_id: None,
            clear_paper: None,
        })
        .unwrap();
    let review = followups::review_context(&f.store, &f.session, &id, 1).unwrap();
    assert!(review.model_reset);
    assert_eq!(review.previous_model.as_deref(), Some("gpt-codex-model"));
    assert_eq!(review.request.model, None);
    assert_eq!(review.request.effort, None);
    let updated =
        followups::refresh_context(&f.store, &f.session, &id, 1, &review.fingerprint).unwrap();
    let row = updated
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["id"] == id.as_str())
        .unwrap()
        .clone();
    let request = followups::prepare_dispatch(
        &f.store,
        &f.session,
        &id,
        row["fingerprint"].as_str().unwrap(),
    )
    .unwrap();
    assert_eq!(request.model, None);
    assert_eq!(request.effort, None);
}

#[test]
fn an_unreadable_check_is_turned_off_once_and_leaves_the_due_set() {
    let f = fixture(true);
    fs::write(f.root.join("paper.md"), "v1").unwrap();
    let m = monitors::Monitor {
        kind: "accepted_file".into(),
        target: "paper.md".into(),
        interval_seconds: 60,
        notify: true,
        network_consent: false,
    };
    let r = monitors::save(&f.store, &f.ws, "Paper changes", m, "unreadable").unwrap();
    // A field this version doesn't know, as a later schema could write.
    f.store
        .connection()
        .unwrap()
        .execute(
            "UPDATE desk_records SET body_json=json_set(body_json,'$.newField',1) WHERE id=?1",
            [&r.id],
        )
        .unwrap();
    let at = chrono::Utc::now().timestamp() + 10;
    let running = Default::default();
    let (claimed, unreadable) = monitors::take_due(&f.store, at, &running).unwrap();
    assert!(claimed.is_empty());
    assert_eq!(unreadable, vec![(f.ws.clone(), r.id.clone())]);
    assert!(monitors::due(&f.store, at + 100_000).unwrap().is_empty());
    let list = monitors::list(&f.store, &f.ws).unwrap();
    assert_eq!(list["checks"][0]["enabled"], false);
    assert_eq!(list["checks"][0]["lastOutcome"]["status"], "failed");
    assert_eq!(list["attention"].as_array().unwrap().len(), 1);
    // A paused check's changes are not counted in Activity.
    assert_eq!(
        monitors::open_attention(&f.store.connection().unwrap()).unwrap(),
        0
    );
    let (_, again) = monitors::take_due(&f.store, at + 100_000, &running).unwrap();
    assert!(again.is_empty());
}

#[test]
fn a_claimed_check_waits_out_its_claim_before_running_again() {
    let f = fixture(true);
    fs::write(f.root.join("paper.md"), "v1").unwrap();
    let m = monitors::Monitor {
        kind: "accepted_file".into(),
        target: "paper.md".into(),
        interval_seconds: 60,
        notify: true,
        network_consent: false,
    };
    let r = monitors::save(&f.store, &f.ws, "Paper changes", m, "claimed").unwrap();
    let at = chrono::Utc::now().timestamp() + 10;
    let running = Default::default();
    let (claimed, _) = monitors::take_due(&f.store, at, &running).unwrap();
    assert_eq!(claimed.len(), 1);
    // No result was recorded: the next passes skip it until the claim ends.
    assert!(monitors::take_due(&f.store, at + 1, &running)
        .unwrap()
        .0
        .is_empty());
    let (again, _) = monitors::take_due(&f.store, at + monitors::CLAIM_SECONDS, &running).unwrap();
    assert_eq!(again.len(), 1);
    // A check still in flight is never taken twice.
    let busy = std::collections::HashSet::from([r.id.clone()]);
    assert!(monitors::take_due(&f.store, at + 10_000, &busy)
        .unwrap()
        .0
        .is_empty());
    // The claimed occurrence still records its result.
    let value = monitors::local(&f.store, &f.ws, &again[0].monitor).unwrap();
    monitors::record_outcome(&f.store, &f.ws, &r.id, again[0].revision, Ok(value), at).unwrap();
    assert_eq!(
        monitors::list(&f.store, &f.ws).unwrap()["checks"][0]["nextDueAt"],
        at + 60
    );
}
