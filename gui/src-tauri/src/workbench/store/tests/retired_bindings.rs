//! Open turns left on a retired binding are orphans: nothing runs them, so
//! they must not hold the conversation or the project as busy.
use crate::agent_runtime::events::NormalizedEvent;
use crate::workbench::store::{CreateSessionRequest, CreateWorkspaceRequest, Store};
use serde_json::json;

#[test]
fn open_turns_on_a_retired_binding_do_not_block_context_or_data_policy() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("project");
    std::fs::create_dir(&root).unwrap();
    let store = Store::open_at(&temp.path().join("store")).unwrap();
    let ws = store
        .create_workspace(CreateWorkspaceRequest {
            name: "Retired".into(),
            root: Some(root.to_string_lossy().into_owned()),
            operation_id: "workspace".into(),
        })
        .unwrap()
        .record
        .id;
    let session = store
        .create_session(CreateSessionRequest {
            workspace_id: Some(ws.clone()),
            title: "Conversation".into(),
            operation_id: "session".into(),
        })
        .unwrap()
        .record
        .id;
    let old = store
        .bind_session(&session, "codex-0-147-0-epoch-2", "thread-1")
        .unwrap();
    let started = |epoch: u64| NormalizedEvent::TurnStarted {
        epoch,
        thread_id: "thread-1".into(),
        turn_id: "turn-1".into(),
        turn: json!({"id":"turn-1","status":"inProgress","items":[]}),
    };
    store.project_codex_event(&old.id, &started(2)).unwrap();
    let save_context = || {
        let revision = crate::workbench::desk::context(&store, &session)
            .unwrap()
            .revision;
        crate::workbench::desk::save_context(&store, &session, revision, Vec::new())
    };
    // A turn on the live binding holds the conversation.
    assert!(save_context().is_err());

    // A new App Server connection binds the thread again and replays the turn.
    let new = store
        .bind_session(&session, "codex-0-147-0-epoch-3", "thread-1")
        .unwrap();
    assert_ne!(new.id, old.id);
    store
        .project_codex_event(
            &new.id,
            &NormalizedEvent::TurnCompleted {
                epoch: 3,
                thread_id: "thread-1".into(),
                turn_id: "turn-1".into(),
                status: "completed".into(),
                turn: json!({"id":"turn-1","status":"completed","items":[]}),
            },
        )
        .unwrap();
    assert_eq!(
        store.retired_bindings_with_open_turns(&session).unwrap(),
        [(
            old.id.clone(),
            "codex-0-147-0-epoch-2".to_string(),
            "thread-1".to_string()
        )]
    );
    save_context().unwrap();
    crate::workbench::data::save_policy(&store, &ws, Default::default()).unwrap();
}
