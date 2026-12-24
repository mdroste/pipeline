use super::{record_local_submission, turn_lease, LocalSubmission};
use crate::agent_runtime::events::NormalizedEvent;
use crate::workbench::store::{CreateSessionRequest, SessionBinding, Store};
use serde_json::json;

const FINGERPRINT: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";

fn fixture() -> (tempfile::TempDir, Store, String) {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open_at(dir.path()).unwrap();
    let session = store
        .create_session(CreateSessionRequest {
            workspace_id: None,
            title: "Local".into(),
            operation_id: "create".into(),
        })
        .unwrap()
        .record
        .id;
    (dir, store, session)
}

fn submission(store: &Store, session: &str, item_thread: &str) -> LocalSubmission {
    let prepared = crate::workbench::research::prepare_turn(store, session).unwrap();
    LocalSubmission {
        session: session.into(),
        namespace: crate::workbench::runtime::kind::API_NAMESPACE,
        thread: "api-thread".into(),
        turn: "api-turn".into(),
        client_submission: "submission".into(),
        fingerprint: FINGERPRINT.into(),
        instruction_source: "API connection".into(),
        config_snapshot: prepared.config_snapshot_id,
        context_snapshot: prepared.context_snapshot_id,
        user_item: NormalizedEvent::ItemCompleted {
            epoch: 7,
            thread_id: item_thread.into(),
            turn_id: "api-turn".into(),
            item_id: "api-turn-user".into(),
            item_kind: "userMessage".into(),
            item: json!({"id":"api-turn-user","type":"userMessage","text":"Question"}),
        },
    }
}

fn bind_previous(store: &Store, session: &str) -> SessionBinding {
    let previous = store
        .bind_session(session, "codex-test", "codex-thread")
        .unwrap();
    store
        .set_binding_harness(&previous.id, FINGERPRINT, &["Codex profile".into()])
        .unwrap();
    store.active_binding(session).unwrap().unwrap()
}

/// Every binding the conversation has had, oldest first, as (id, retired
/// reason).
fn bindings(store: &Store, session: &str) -> Vec<(String, Option<String>)> {
    let connection = store.connection().unwrap();
    let mut statement = connection
        .prepare("SELECT id, retirement_reason FROM session_bindings WHERE session_id = ?1 ORDER BY incarnation")
        .unwrap();
    let rows = statement
        .query_map([session], |row| Ok((row.get(0)?, row.get(1)?)))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    rows
}

#[test]
fn the_message_is_saved_with_the_turn() {
    let (_dir, store, session) = fixture();
    let previous = bind_previous(&store, &session);
    let bound =
        record_local_submission(&store, &submission(&store, &session, "api-thread")).unwrap();
    let snapshot = store.conversation_snapshot(&session).unwrap();
    assert_eq!(snapshot.active_binding.unwrap().id, bound.id);
    assert_eq!(bound.harness_fingerprint.as_deref(), Some(FINGERPRINT));
    assert_eq!(snapshot.turns.len(), 1);
    assert!(snapshot.turns[0].terminal_at.is_none());
    assert_eq!(snapshot.items.len(), 1);
    // A sent message retires the binding it replaced.
    assert_eq!(
        bindings(&store, &session),
        [
            (previous.id, Some("superseded".to_string())),
            (bound.id, None)
        ]
    );
}

#[test]
fn a_failed_message_write_leaves_the_conversation_as_it_was() {
    let (_dir, store, session) = fixture();
    let previous = bind_previous(&store, &session);
    let before = store.conversation_snapshot(&session).unwrap().sequence;
    // The user item names another thread, so its write fails after the
    // binding and the turn were written, like a store failure at that point.
    assert!(record_local_submission(&store, &submission(&store, &session, "other")).is_err());
    let snapshot = store.conversation_snapshot(&session).unwrap();
    // The Codex binding is active again, with its harness, so the next Codex
    // send continues its thread. The API binding was never kept.
    assert_eq!(snapshot.active_binding.as_ref(), Some(&previous));
    assert_eq!(bindings(&store, &session), [(previous.id.clone(), None)]);
    assert!(!store.has_unfinished_turn(&session).unwrap());
    assert!(snapshot.turns.is_empty());
    assert!(snapshot.items.is_empty());
    assert_eq!(snapshot.sequence, before);
    // The same send can be made again: nothing it wrote is left to collide.
    let bound =
        record_local_submission(&store, &submission(&store, &session, "api-thread")).unwrap();
    assert_eq!(
        bindings(&store, &session),
        [
            (previous.id, Some("superseded".to_string())),
            (bound.id, None)
        ]
    );
}

#[test]
fn a_failed_send_on_the_same_thread_keeps_its_binding() {
    let (_dir, store, session) = fixture();
    let first =
        record_local_submission(&store, &submission(&store, &session, "api-thread")).unwrap();
    let mut again = submission(&store, &session, "other");
    again.turn = "api-turn-2".into();
    again.client_submission = "submission-2".into();
    assert!(record_local_submission(&store, &again).is_err());
    let snapshot = store.conversation_snapshot(&session).unwrap();
    assert_eq!(snapshot.active_binding.unwrap().id, first.id);
    assert_eq!(bindings(&store, &session), [(first.id, None)]);
    assert_eq!(snapshot.turns.len(), 1);
    assert_eq!(snapshot.items.len(), 1);
}

#[test]
fn a_failure_before_the_turn_is_recorded_creates_no_turn() {
    let (_dir, store, session) = fixture();
    let previous = bind_previous(&store, &session);
    let mut failing = submission(&store, &session, "api-thread");
    failing.fingerprint = "not a fingerprint".into();
    assert!(record_local_submission(&store, &failing).is_err());
    let snapshot = store.conversation_snapshot(&session).unwrap();
    assert!(snapshot.turns.is_empty());
    assert_eq!(snapshot.active_binding, Some(previous));
}

#[tokio::test]
async fn a_lease_this_process_holds_is_waited_for_and_named() {
    let store = crate::orchestration::tests::disposable_workspace();
    let session = store
        .create_session(CreateSessionRequest {
            workspace_id: None,
            title: "Lease".into(),
            operation_id: "create-local-lease".into(),
        })
        .unwrap()
        .record
        .id;
    // Released while the turn waits, as a reconciliation would be: the turn
    // gets the lease.
    let held = crate::workbench::submission::session_lease(&store, &session)
        .unwrap()
        .unwrap();
    let release = tokio::spawn(async move {
        tokio::time::sleep(std::time::Duration::from_millis(150)).await;
        drop(held);
    });
    let lease = turn_lease(&session).await.unwrap();
    release.await.unwrap();
    drop(lease);
    // Held for longer: the refusal says Pipeline is checking it, not that
    // another instance owns it.
    let _held = crate::workbench::submission::session_lease(&store, &session)
        .unwrap()
        .unwrap();
    let error = turn_lease(&session).await.err().unwrap();
    assert!(
        error.message.starts_with("Pipeline is checking"),
        "{}",
        error.message
    );
}
