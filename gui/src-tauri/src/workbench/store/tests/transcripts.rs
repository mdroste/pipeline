//! What a turn's events leave in the store, as the interface reads it.
use super::*;

#[test]
fn rust_dto_accepts_the_shared_frontend_fixture() {
    let fixture = include_str!("../../../../../tests/fixtures/workbench/store-dto-v2.json");
    let snapshot: SessionSnapshot = serde_json::from_str(fixture).unwrap();
    assert_eq!(snapshot.workspace.as_ref().unwrap().id, "workspace_fixture");
    assert_eq!(snapshot.session.id, "session_fixture");
    assert_eq!(snapshot.session.overrides["reasoningEffort"], "high");
    assert_eq!(snapshot.sequence, 12);
    let encoded = serde_json::to_value(snapshot).unwrap();
    assert!(encoded
        .get("workspace")
        .unwrap()
        .get("rootIdentity")
        .is_some());
    assert!(encoded.get("session").unwrap().get("workspaceId").is_some());
}

#[test]
fn completed_codex_events_reconcile_into_durable_app_owned_projection() {
    use crate::agent_runtime::events::NormalizedEvent;

    let (_temporary, store, workspace_root) = fixture();
    let workspace = store
        .create_workspace(CreateWorkspaceRequest {
            name: "Projection workspace".to_string(),
            root: Some(workspace_root.to_string_lossy().into_owned()),
            operation_id: "projection-workspace".to_string(),
        })
        .unwrap()
        .record;
    let session = store
        .create_session(CreateSessionRequest {
            workspace_id: Some(workspace.id),
            title: "Durable transcript".to_string(),
            operation_id: "projection-session".to_string(),
        })
        .unwrap()
        .record;
    let binding = store
        .bind_session(&session.id, "runtime-7", "thread-provider-1")
        .unwrap();
    let started = NormalizedEvent::TurnStarted {
        epoch: 7,
        thread_id: "thread-provider-1".to_string(),
        turn_id: "turn-provider-1".to_string(),
        turn: json!({
            "id":"turn-provider-1",
            "status":"inProgress",
            "items":[]
        }),
    };
    store.project_event(&binding.id, &started).unwrap();
    store
        .record_turn_submission(&binding.id, "submission-1", "turn-provider-1")
        .unwrap();
    let completed_item = NormalizedEvent::ItemCompleted {
        epoch: 7,
        thread_id: "thread-provider-1".to_string(),
        turn_id: "turn-provider-1".to_string(),
        item_id: "item-provider-1".to_string(),
        item_kind: "agentMessage".to_string(),
        item: json!({
            "id":"item-provider-1",
            "type":"agentMessage",
            "text":"The normalization is locally identified."
        }),
    };
    let first_sequence = store
        .project_event(&binding.id, &completed_item)
        .unwrap()
        .unwrap();
    assert_eq!(
        store.project_event(&binding.id, &completed_item).unwrap(),
        Some(first_sequence),
        "replayed provider events must be idempotent"
    );
    let completed_turn = NormalizedEvent::TurnCompleted {
        epoch: 7,
        thread_id: "thread-provider-1".to_string(),
        turn_id: "turn-provider-1".to_string(),
        status: "completed".to_string(),
        turn: json!({
            "id":"turn-provider-1",
            "status":"completed",
            "items":[{
                "id":"item-provider-1",
                "type":"agentMessage",
                "text":"The final normalization result."
            }]
        }),
    };
    store.project_event(&binding.id, &completed_turn).unwrap();

    let reopened = Store::open_at(&store.root).unwrap();
    let connection = reopened.connection().unwrap();
    assert_eq!(
            connection
                .query_row(
                    "SELECT state FROM turns WHERE binding_id = ?1 AND provider_turn_id = 'turn-provider-1' AND client_submission_id = 'submission-1'",
                    [&binding.id],
                    |row| row.get::<_, String>(0),
                )
                .unwrap(),
            "completed"
        );
    let (payload, is_final): (String, bool) = connection
            .query_row(
                "SELECT payload_json, is_final FROM transcript_items WHERE binding_id = ?1 AND provider_item_id = 'item-provider-1'",
                [&binding.id],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .unwrap();
    assert!(is_final);
    assert_eq!(
        serde_json::from_str::<Value>(&payload).unwrap()["text"],
        "The final normalization result."
    );
    let hydrated = reopened.conversation_snapshot(&session.id).unwrap();
    assert_eq!(hydrated.active_binding.as_ref().unwrap().id, binding.id);
    assert_eq!(hydrated.turns.len(), 1);
    assert_eq!(hydrated.turns[0].state, "completed");
    assert_eq!(hydrated.items.len(), 1);
    assert_eq!(
        hydrated.items[0].payload["text"],
        "The final normalization result."
    );

    let resumed = reopened
        .bind_session(&session.id, "runtime-8", "thread-provider-1")
        .unwrap();
    reopened
        .project_event(
            &resumed.id,
            &NormalizedEvent::ItemCompleted {
                epoch: 8,
                thread_id: "thread-provider-1".to_string(),
                turn_id: "turn-provider-1".to_string(),
                item_id: "item-provider-1".to_string(),
                item_kind: "agentMessage".to_string(),
                item: json!({
                    "id":"item-provider-1",
                    "type":"agentMessage",
                    "text":"The reconciled result."
                }),
            },
        )
        .unwrap();
    let reconciled = reopened.conversation_snapshot(&session.id).unwrap();
    assert_eq!(reconciled.items.len(), 1);
    assert_eq!(
        reconciled.items[0].payload["text"],
        "The reconciled result."
    );
}

#[test]
fn reprojection_under_a_new_incarnation_keeps_transcript_order() {
    use crate::agent_runtime::events::NormalizedEvent;

    let (_temporary, store, _workspace_root) = fixture();
    let session = store
        .create_session(CreateSessionRequest {
            workspace_id: None,
            title: "Ordered transcript".to_string(),
            operation_id: "ordered-session".to_string(),
        })
        .unwrap()
        .record;
    let first = store
        .bind_session(&session.id, "codex-epoch-1", "thread-1")
        .unwrap();
    let item = |id: &str, kind: &str, text: &str| json!({"id": id, "type": kind, "text": text});
    let completed = |epoch: u64, id: &str, kind: &str, text: &str| NormalizedEvent::ItemCompleted {
        epoch,
        thread_id: "thread-1".to_string(),
        turn_id: "turn-1".to_string(),
        item_id: id.to_string(),
        item_kind: kind.to_string(),
        item: item(id, kind, text),
    };
    store
        .project_event(
            &first.id,
            &completed(1, "item-user", "userMessage", "Question"),
        )
        .unwrap();
    std::thread::sleep(std::time::Duration::from_millis(2));
    store
        .project_event(
            &first.id,
            &completed(1, "item-agent", "agentMessage", "Answer"),
        )
        .unwrap();

    // A later connection epoch binds a new incarnation and reconciles the
    // finished turn in one batch; the items must keep their original order.
    let second = store
        .bind_session(&session.id, "codex-epoch-2", "thread-1")
        .unwrap();
    assert_ne!(first.id, second.id);
    store
        .project_event(
            &second.id,
            &NormalizedEvent::TurnCompleted {
                epoch: 2,
                thread_id: "thread-1".to_string(),
                turn_id: "turn-1".to_string(),
                status: "completed".to_string(),
                turn: json!({
                    "id": "turn-1",
                    "status": "completed",
                    "items": [
                        item("item-user", "userMessage", "Question"),
                        item("item-agent", "agentMessage", "Answer"),
                        item("item-new", "agentMessage", "Late addition"),
                    ]
                }),
            },
        )
        .unwrap();
    let items = store.transcript_page(&session.id, None).unwrap().items;
    let ids: Vec<&str> = items.iter().map(|i| i.provider_item_id.as_str()).collect();
    assert_eq!(ids, ["item-user", "item-agent", "item-new"]);
    assert!(items[0].created_at < items[1].created_at);
    assert!(items[1].created_at < items[2].created_at);
    let snapshot = store.conversation_snapshot(&session.id).unwrap();
    let ordered: Vec<&str> = snapshot
        .items
        .iter()
        .map(|i| i.provider_item_id.as_str())
        .collect();
    assert_eq!(ordered, ["item-user", "item-agent", "item-new"]);
}
