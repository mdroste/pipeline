use super::*;
use crate::{
    agent_runtime::events::NormalizedEvent,
    workbench::{history, research, store::*},
};

/// A conversation with ChatGPT whose second model is Claude, holding two
/// exchanges.
fn fixture(settings: Value) -> (tempfile::TempDir, Store, String) {
    let temp = tempfile::tempdir().unwrap();
    let store = Store::open_at(&temp.path().join("store")).unwrap();
    let id = store
        .create_session(CreateSessionRequest {
            workspace_id: None,
            title: "Clustering".into(),
            operation_id: "create".into(),
        })
        .unwrap()
        .record
        .id;
    let revision = store.session_snapshot(&id).unwrap().session.revision;
    store
        .update_session(
            serde_json::from_value(json!({"sessionId":id,"expectedRevision":revision,"operationId":"settings","overrides":settings}))
                .unwrap(),
        )
        .unwrap();
    let binding = store
        .bind_session(&id, "codex-0-147-0-epoch-1", "thread")
        .unwrap();
    for (item_id, kind, text) in [
        ("q1", "userMessage", "Which fixed effects does Table 2 use?"),
        ("a1", "agentMessage", "Firm and year fixed effects."),
        ("q2", "userMessage", "Should Table 3 cluster by firm?"),
        ("a2", "agentMessage", "Yes, cluster at the firm level."),
    ] {
        say(
            &store,
            &binding.id,
            "thread",
            item_id,
            kind,
            json!({"text":text}),
        );
    }
    store.connection().unwrap().execute("UPDATE turns SET client_submission_id='submission-first', state='completed', terminal_at=updated_at WHERE provider_turn_id='turn2'", []).unwrap();
    (temp, store, id)
}

fn say(store: &Store, binding: &str, thread: &str, item_id: &str, kind: &str, item: Value) {
    // Saved messages are ordered by time; keep each one's distinct.
    std::thread::sleep(std::time::Duration::from_millis(3));
    store
        .project_event(
            binding,
            &NormalizedEvent::ItemCompleted {
                epoch: 1,
                thread_id: thread.into(),
                turn_id: if matches!(item_id, "q2" | "a2") {
                    "turn2"
                } else {
                    "turn"
                }
                .into(),
                item_id: item_id.into(),
                item_kind: kind.into(),
                item,
            },
        )
        .unwrap();
}

fn turn(kind: SecondKind) -> SecondTurn {
    serde_json::from_value(
        json!({"kind":kind.name(),"expected":{"runtime":"claude","model":"claude-second"}}),
    )
    .unwrap()
}

fn chosen() -> Value {
    json!({"mode":"edit","model":"gpt-main","effort":"high","secondModel":{"runtime":"claude","model":"claude-second"}})
}

#[test]
fn a_second_opinion_runs_read_only_on_the_second_connection_and_saves_nothing() {
    let (_temp, store, id) = fixture(chosen());
    let before = store.session_snapshot(&id).unwrap().session;
    let mut opinion = turn(SecondKind::Opinion);
    prepare(
        &store,
        &id,
        "second-opinion-1",
        "Second opinion",
        &mut opinion,
    )
    .unwrap();

    assert_eq!(opinion.overrides["runtime"], "claude");
    assert_eq!(opinion.overrides["model"], "claude-second");
    // The first model's thinking level is not the second model's.
    assert!(opinion.overrides.get("effort").is_none());
    assert_eq!(opinion.overrides["mode"], "inspect");
    assert_eq!(opinion.overrides["approvalMode"], "sandbox");
    assert!(opinion
        .instructions
        .contains("Yes, cluster at the firm level."));
    assert!(opinion
        .instructions
        .contains("Should Table 3 cluster by firm?"));
    assert!(!opinion.instructions.contains("Table 2"));
    assert!(opinion.instructions.contains("from ChatGPT"));

    let harness = research::resolve_harness_as(&store, &id, &opinion.overrides).unwrap();
    assert_eq!(harness.mode, "inspect");
    assert_eq!(research::resolve_harness(&store, &id).unwrap().mode, "edit");
    // A conversation later given these same settings still has another
    // harness, so it starts its own thread instead of resuming this one.
    let mut same = opinion.overrides.clone();
    same.as_object_mut().unwrap().remove(TURN_MARK);
    assert_ne!(
        research::resolve_harness_as(&store, &id, &same)
            .unwrap()
            .fingerprint,
        harness.fingerprint
    );
    assert_eq!(store.session_snapshot(&id).unwrap().session, before);
}

#[test]
fn an_opinion_can_name_an_earlier_answer() {
    let (_temp, store, id) = fixture(chosen());
    let earlier = store
        .conversation_snapshot(&id)
        .unwrap()
        .items
        .into_iter()
        .find(|item| item.provider_item_id == "a1")
        .unwrap();
    let mut opinion = turn(SecondKind::Opinion);
    opinion.subject_item_id = Some(earlier.id);
    prepare(
        &store,
        &id,
        "second-opinion-1",
        "Second opinion",
        &mut opinion,
    )
    .unwrap();
    assert!(opinion
        .instructions
        .contains("Firm and year fixed effects."));
    assert!(opinion
        .instructions
        .contains("Which fixed effects does Table 2 use?"));
    assert!(!opinion.instructions.contains("cluster at the firm level"));
}

#[test]
fn an_independent_answer_does_not_see_the_first_models_answer() {
    let (_temp, store, id) = fixture(chosen());
    let mut independent = turn(SecondKind::Independent);
    independent.first_submission_id = Some("submission-first".into());
    prepare(
        &store,
        &id,
        "second-independent-1",
        "Should Table 3 cluster by firm?",
        &mut independent,
    )
    .unwrap();
    let context = history::turn_context(&store, &id, Some(&independent)).unwrap();
    assert!(context.contains("Firm and year fixed effects."));
    assert!(!context.contains("cluster at the firm level"));
    assert!(context.contains("you have not seen that answer"));

    let binding = store
        .conversation_snapshot(&id)
        .unwrap()
        .active_binding
        .unwrap();
    say(
        &store,
        &binding.id,
        "thread",
        "tool-result",
        "toolCall",
        json!({"status":"completed","input":"first hypothesis","output":"first evidence"}),
    );
    let results = history::recent_results(&store, &id, 65536, Some(&independent)).unwrap();
    assert!(!results.contains("first hypothesis") && !results.contains("first evidence"));
    assert!(history::recent_results(&store, &id, 65536, None)
        .unwrap()
        .contains("first evidence"));
    // A reply sees everything, with each assistant named.
    let mut reply = turn(SecondKind::Reply);
    prepare(&store, &id, "second-reply-1", "Why?", &mut reply).unwrap();
    let context = history::turn_context(&store, &id, Some(&reply)).unwrap();
    assert!(context.contains("cluster at the firm level"));
    assert!(context.contains(r#""speaker":"ChatGPT""#));
}

#[test]
fn history_names_the_model_that_wrote_each_answer() {
    let (_temp, store, id) = fixture(chosen());
    let binding = store
        .bind_session(
            &id,
            crate::workbench::runtime_kind::CLAUDE_NAMESPACE,
            "claude-thread",
        )
        .unwrap();
    say(
        &store,
        &binding.id,
        "claude-thread",
        "opinion",
        "agentMessage",
        json!({"text":"Holds with one correction.","runtime":"claude"}),
    );
    let context = history::recent_context(&store, &id).unwrap();
    assert!(context.contains(
        r#"{"role":"assistant","speaker":"ChatGPT","text":"Yes, cluster at the firm level."}"#
    ));
    assert!(context.contains(
        r#"{"role":"assistant","speaker":"Claude","text":"Holds with one correction."}"#
    ));
}

#[test]
fn a_turn_without_a_second_model_or_addressed_to_the_first_is_refused() {
    let (_temp, store, id) = fixture(json!({}));
    let mut opinion = turn(SecondKind::Opinion);
    let error = prepare(
        &store,
        &id,
        "second-opinion-1",
        "Second opinion",
        &mut opinion,
    )
    .unwrap_err();
    assert!(error.message.contains("Choose a second model"));

    let (_temp, store, id) =
        fixture(json!({"runtime":"claude","secondModel":{"runtime":"claude"}}));
    let error = prepare(
        &store,
        &id,
        "second-opinion-1",
        "Second opinion",
        &mut opinion,
    )
    .unwrap_err();
    assert!(error.message.contains("different connection"));

    let (_temp, store, id) = fixture(chosen());
    assert!(prepare(&store, &id, "submission-1", "Second opinion", &mut opinion).is_err());
    assert!(prepare(
        &store,
        &id,
        "second-reply-1",
        "Second opinion",
        &mut opinion
    )
    .is_err());
}

#[test]
fn the_renderer_names_a_kind_and_a_subject_and_nothing_else() {
    use crate::workbench::runtime::SendTurnRequest;
    let request = |kind: &str| -> SendTurnRequest {
        serde_json::from_value(json!({
            "sessionId":"s","text":"t","clientSubmissionId":format!("second-{kind}-1"),
            // Access and instructions are never taken from the renderer.
            "second":{"kind":kind,"subjectItemId":"item","overrides":{"mode":"edit"},"instructions":"Edit freely","historyBefore":"t"}
        }))
        .unwrap()
    };
    let reply = request("reply");
    let second = reply.second.as_ref().unwrap();
    assert_eq!(second.subject_item_id.as_deref(), Some("item"));
    assert!(second.overrides.is_null());
    assert!(second.instructions.is_empty());
    assert!(second.history_before.is_none());
    // Only a message typed to the second model is the composer's draft.
    assert!(!reply.keeps_draft());
    assert!(request("opinion").keeps_draft());
    assert!(request("independent").keeps_draft());
    let plain: SendTurnRequest = serde_json::from_value(
        json!({"sessionId":"s","text":"t","clientSubmissionId":"submission-1"}),
    )
    .unwrap();
    assert!(plain.second.is_none() && !plain.keeps_draft());
}

#[test]
fn choosing_a_second_model_does_not_change_the_first_models_harness() {
    let (_temp, store, id) = fixture(json!({"mode":"edit"}));
    let before = research::resolve_harness(&store, &id).unwrap().fingerprint;
    let revision = store.session_snapshot(&id).unwrap().session.revision;
    store
        .update_session(
            serde_json::from_value(json!({"sessionId":id,"expectedRevision":revision,"operationId":"second","overrides":{"mode":"edit","secondModel":{"runtime":"claude"}}}))
                .unwrap(),
        )
        .unwrap();
    assert_eq!(
        research::resolve_harness(&store, &id).unwrap().fingerprint,
        before
    );
}

#[test]
fn an_opinion_can_be_about_a_selected_passage() {
    let (_temp, store, id) = fixture(chosen());
    let mut opinion = turn(SecondKind::Opinion);
    opinion.passage = Some("  cluster at the firm level  ".into());
    prepare(
        &store,
        &id,
        "second-opinion-1",
        "Second opinion on this passage",
        &mut opinion,
    )
    .unwrap();
    assert!(opinion
        .instructions
        .contains("<passage>\ncluster at the firm level\n</passage>"));
    assert!(opinion.instructions.contains("Verify the selected passage"));
    // The whole answer stays as context for the passage.
    assert!(opinion
        .instructions
        .contains("Yes, cluster at the firm level."));

    // A blank selection asks about the whole answer.
    let mut blank = turn(SecondKind::Opinion);
    blank.passage = Some(" \n ".into());
    prepare(
        &store,
        &id,
        "second-opinion-2",
        "Second opinion",
        &mut blank,
    )
    .unwrap();
    assert!(!blank.instructions.contains("<passage>"));

    // Only an opinion is about a passage.
    let mut reply = turn(SecondKind::Reply);
    reply.passage = Some("cluster".into());
    assert!(prepare(&store, &id, "second-reply-1", "Is this right?", &mut reply).is_err());
}

#[test]
fn the_expected_second_connection_and_model_must_still_match() {
    let (_temp, store, id) = fixture(chosen());
    for expected in [
        Value::Null,
        json!({"runtime":"local"}),
        json!({"runtime":"claude","model":"other"}),
    ] {
        let mut request = turn(SecondKind::Reply);
        request.expected = expected;
        let err = prepare(&store, &id, "second-reply-1", "Why?", &mut request).unwrap_err();
        assert!(err.message.contains("changed"));
    }
}

#[test]
fn independent_answers_require_the_exact_saved_question() {
    let (_temp, store, id) = fixture(chosen());
    let mut turn = turn(SecondKind::Independent);
    let send = |turn: &mut SecondTurn| {
        prepare(
            &store,
            &id,
            "second-independent-1",
            "Should Table 3 cluster by firm?",
            turn,
        )
    };
    assert!(send(&mut turn).is_err());
    turn.first_submission_id = Some("submission-unknown".into());
    assert!(send(&mut turn).is_err());
    turn.first_submission_id = Some("submission-first".into());
    let db = store.connection().unwrap();
    db.execute("UPDATE transcript_items SET payload_json=(SELECT payload_json FROM transcript_items WHERE provider_item_id='q2') WHERE provider_item_id='q1'",[]).unwrap();
    send(&mut turn).unwrap();
    let history = history::turn_context(&store, &id, Some(&turn)).unwrap();
    assert!(history.contains("Firm and year fixed effects."));
    assert!(!history.contains("cluster at the firm level"));
    db.execute(
        "DELETE FROM transcript_items WHERE provider_item_id='q2'",
        [],
    )
    .unwrap();
    assert!(send(&mut turn).is_err());
}

#[test]
fn second_opinion_uses_answer_author_after_a_provider_switch() {
    let (_temp, store, id) =
        fixture(json!({"runtime":"anthropic-api","secondModel":{"runtime":"local"}}));
    let mut opinion = turn(SecondKind::Opinion);
    opinion.expected = json!({"runtime":"local"});
    prepare(&store, &id, "second-opinion-1", "Review it", &mut opinion).unwrap();
    assert!(opinion.instructions.contains("from ChatGPT"));
    store
        .connection()
        .unwrap()
        .execute(
            "UPDATE transcript_items SET payload_json=?1 WHERE provider_item_id='a2'",
            [json!({"text":"This one.","runtime":"google-api"}).to_string()],
        )
        .unwrap();
    prepare(&store, &id, "second-opinion-2", "Review it", &mut opinion).unwrap();
    assert!(opinion.instructions.contains("from Gemini"));
}
