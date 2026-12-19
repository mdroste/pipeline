//! A local turn's bookkeeping commits whole or not at all.
use super::LocalTurnRecord;
use crate::agent_runtime::events::NormalizedEvent;
use crate::workbench::store::{CreateSessionRequest, SessionBinding, Store};
use serde_json::json;

const FINGERPRINT: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";

fn conversation() -> (tempfile::TempDir, Store, String, SessionBinding) {
    let directory = tempfile::tempdir().unwrap();
    let store = Store::open_at(&directory.path().join("store")).unwrap();
    let session = store
        .create_session(CreateSessionRequest {
            workspace_id: None,
            title: "Local turn".into(),
            operation_id: "create-local-turn".into(),
        })
        .unwrap()
        .record
        .id;
    let codex = store
        .bind_session(&session, "codex-0-147-0-epoch-1", "codex-thread")
        .unwrap();
    store
        .set_binding_harness(&codex.id, FINGERPRINT, &["Codex profile".into()])
        .unwrap();
    let codex = store.active_binding(&session).unwrap().unwrap();
    (directory, store, session, codex)
}

fn user_item(thread: &str) -> NormalizedEvent {
    NormalizedEvent::ItemCompleted {
        epoch: 3,
        thread_id: thread.into(),
        turn_id: "local-turn".into(),
        item_id: "local-turn-user".into(),
        item_kind: "userMessage".into(),
        item: json!({"id":"local-turn-user","type":"userMessage","text":"Question"}),
    }
}

/// Bindings, turns and journal entries, so a rollback can be compared whole.
fn counts(store: &Store) -> (i64, i64, i64) {
    store
        .connection()
        .unwrap()
        .query_row(
            "SELECT (SELECT COUNT(*) FROM session_bindings), (SELECT COUNT(*) FROM turns), (SELECT COUNT(*) FROM change_log)",
            [],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .unwrap()
}

#[test]
fn a_failure_at_any_step_keeps_the_previous_binding() {
    let (_directory, store, session, codex) = conversation();
    let prepared = crate::workbench::research::prepare_turn(&store, &session).unwrap();
    let sources = ["API connection".to_string()];
    let item = user_item("local-thread");
    let other = user_item("another-thread");
    let record = LocalTurnRecord {
        session_id: &session,
        runtime_namespace: "api-local-v1",
        provider_thread_id: "local-thread",
        harness_fingerprint: FINGERPRINT,
        instruction_sources: &sources,
        client_submission_id: "submission",
        provider_turn_id: "local-turn",
        config_snapshot_id: &prepared.config_snapshot_id,
        context_snapshot_id: &prepared.context_snapshot_id,
        user_item: &item,
    };
    let before = counts(&store);
    // Each step fails after the binding was replaced inside the transaction:
    // the harness, the turn's snapshots, and the researcher's message.
    for failing in [
        LocalTurnRecord {
            harness_fingerprint: "not a fingerprint",
            ..record
        },
        LocalTurnRecord {
            config_snapshot_id: "missing-snapshot",
            ..record
        },
        LocalTurnRecord {
            user_item: &other,
            ..record
        },
    ] {
        assert!(store.record_local_turn(&failing).is_err());
        assert_eq!(store.active_binding(&session).unwrap(), Some(codex.clone()));
        assert_eq!(counts(&store), before);
    }
    let bound = store.record_local_turn(&record).unwrap();
    assert_eq!(bound.harness_fingerprint.as_deref(), Some(FINGERPRINT));
    assert_eq!(bound.instruction_sources, sources);
    let snapshot = store.conversation_snapshot(&session).unwrap();
    assert_eq!(snapshot.active_binding, Some(bound));
    assert_eq!(snapshot.turns.len(), 1);
    assert_eq!(snapshot.items.len(), 1);
    let retired = store
        .connection()
        .unwrap()
        .query_row(
            "SELECT retirement_reason FROM session_bindings WHERE id = ?1",
            [&codex.id],
            |row| row.get::<_, Option<String>>(0),
        )
        .unwrap();
    assert_eq!(retired.as_deref(), Some("superseded"));
}
