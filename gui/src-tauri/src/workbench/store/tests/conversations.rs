//! Projects and conversations: creating, changing, moving, deleting and listing.
use super::*;

#[test]
fn workspace_and_session_lifecycle_survive_reopen_without_review_state() {
    let (temporary, store, workspace_root) = fixture();
    let review_state = temporary.path().join("review-project.json");
    std::fs::write(&review_state, b"review-owned").unwrap();
    let workspace = store
        .create_workspace(CreateWorkspaceRequest {
            name: "Macro paper".to_string(),
            root: Some(workspace_root.to_string_lossy().into_owned()),
            operation_id: "workspace-create-1".to_string(),
        })
        .unwrap();
    assert_eq!(workspace.record.revision, 1);
    assert!(workspace.record.id.starts_with("workspace_"));

    let created = store
        .create_session(CreateSessionRequest {
            workspace_id: Some(workspace.record.id.clone()),
            title: "Identification notes".to_string(),
            operation_id: "session-create-1".to_string(),
        })
        .unwrap();
    let updated = store
        .update_session(UpdateSessionRequest {
            draft: Some("Check the normalization.".to_string()),
            overrides: Some(json!({ "reasoningEffort": "high" })),
            archived: Some(true),
            ..UpdateSessionRequest::at(created.record.id.clone(), 1, "session-update-1")
        })
        .unwrap();
    assert_eq!(updated.record.revision, 2);
    assert!(updated.record.archived_at.is_some());
    assert!(store
        .list_sessions(Some(&workspace.record.id), false)
        .unwrap()
        .sessions
        .is_empty());
    assert_eq!(
        store
            .list_sessions(Some(&workspace.record.id), true)
            .unwrap()
            .sessions
            .len(),
        1
    );

    let reopened = Store::open_at(&store.root).unwrap();
    let snapshot = reopened.session_snapshot(&created.record.id).unwrap();
    assert_eq!(snapshot.workspace.as_ref().unwrap().id, workspace.record.id);
    assert_eq!(snapshot.session.draft, "Check the normalization.");
    assert_eq!(snapshot.session.overrides["reasoningEffort"], "high");
    assert!(snapshot.sequence >= 3);

    let stale = reopened
        .update_session(UpdateSessionRequest {
            title: Some("Stale".to_string()),
            ..UpdateSessionRequest::at(created.record.id, 1, "stale-update")
        })
        .unwrap_err();
    assert_eq!(stale.code, "storage_conflict");

    let archived_workspace = reopened
        .update_workspace(UpdateWorkspaceRequest {
            workspace_id: workspace.record.id.clone(),
            expected_revision: 1,
            operation_id: "workspace-archive-1".to_string(),
            name: Some("Renamed macro paper".to_string()),
            archived: Some(true),
        })
        .unwrap();
    assert!(archived_workspace.record.archived_at.is_some());
    assert!(reopened
        .list_workspaces(false)
        .unwrap()
        .workspaces
        .is_empty());
    assert_eq!(reopened.list_workspaces(true).unwrap().workspaces.len(), 1);
    assert_eq!(std::fs::read(review_state).unwrap(), b"review-owned");
}

#[test]
fn legacy_rootless_projects_can_attach_folders_and_unfiled_chats_still_work() {
    let (_temporary, store, workspace_root) = fixture();
    let workspace = store
        .create_legacy_workspace(CreateWorkspaceRequest {
            name: "Ideas".to_string(),
            root: None,
            operation_id: "rootless-workspace".to_string(),
        })
        .unwrap();
    assert!(workspace.record.root.is_none());
    let rooted = store
        .register_workspace_root(RegisterWorkspaceRootRequest {
            workspace_id: workspace.record.id.clone(),
            root: workspace_root.to_string_lossy().into_owned(),
            operation_id: "register-root".to_string(),
            expected_revision: 1,
        })
        .unwrap();
    assert!(rooted.record.root.is_some());
    assert!(store
        .workspace(&workspace.record.id)
        .unwrap()
        .root
        .is_some());
    let session = store
        .create_session(CreateSessionRequest {
            workspace_id: None,
            title: "Unfiled chat".to_string(),
            operation_id: "unfiled-session".to_string(),
        })
        .unwrap();
    assert!(session.record.workspace_id.is_none());
    assert!(store
        .session_snapshot(&session.record.id)
        .unwrap()
        .workspace
        .is_none());
    assert_eq!(store.list_sessions(None, false).unwrap().sessions.len(), 1);
    assert!(store
        .list_sessions(Some(&workspace.record.id), false)
        .unwrap()
        .sessions
        .is_empty());
}

#[test]
fn rejects_workspace_overlap_and_duplicate_operations() {
    let (_temporary, store, workspace_root) = fixture();
    let overlap = store
        .create_workspace(CreateWorkspaceRequest {
            name: "Overlap".to_string(),
            root: Some(store.root.to_string_lossy().into_owned()),
            operation_id: "overlap".to_string(),
        })
        .unwrap_err();
    assert_eq!(overlap.code, "invalid_input");

    let request = CreateWorkspaceRequest {
        name: "Macro project".to_string(),
        root: Some(workspace_root.to_string_lossy().into_owned()),
        operation_id: "duplicate-op".to_string(),
    };
    store.create_workspace(request.clone()).unwrap();
    let duplicate = store
        .create_session(CreateSessionRequest {
            workspace_id: None,
            title: "Duplicate".to_string(),
            operation_id: request.operation_id,
        })
        .unwrap_err();
    assert_eq!(duplicate.code, "storage_conflict");
}

#[test]
fn moving_a_conversation_refiles_it_and_clears_workspace_bound_context() {
    let (_temporary, store, workspace_root) = fixture();
    let workspace = store
        .create_workspace(CreateWorkspaceRequest {
            name: "Labor".to_string(),
            root: Some(workspace_root.to_string_lossy().into_owned()),
            operation_id: "move-workspace".to_string(),
        })
        .unwrap()
        .record;
    let unfiled = store
        .create_session(CreateSessionRequest {
            workspace_id: None,
            title: "New conversation".to_string(),
            operation_id: "move-session".to_string(),
        })
        .unwrap()
        .record;
    let wrong_target = store
        .move_session(MoveSessionRequest {
            session_id: unfiled.id.clone(),
            expected_revision: unfiled.revision,
            operation_id: "move-same".to_string(),
            workspace_id: None,
        })
        .unwrap_err();
    assert_eq!(wrong_target.code, "invalid_input");
    let moved = store
        .move_session(MoveSessionRequest {
            session_id: unfiled.id.clone(),
            expected_revision: unfiled.revision,
            operation_id: "move-into".to_string(),
            workspace_id: Some(workspace.id.clone()),
        })
        .unwrap()
        .record;
    assert_eq!(moved.workspace_id.as_deref(), Some(workspace.id.as_str()));
    assert_eq!(moved.revision, unfiled.revision + 1);
    assert!(store
        .list_sessions(Some(&workspace.id), false)
        .unwrap()
        .sessions
        .iter()
        .any(|session| session.id == unfiled.id));
    assert!(store
        .list_sessions(None, false)
        .unwrap()
        .sessions
        .is_empty());

    // A stale revision conflicts; a task conversation stays with its project.
    assert_eq!(
        store
            .move_session(MoveSessionRequest {
                session_id: unfiled.id.clone(),
                expected_revision: unfiled.revision,
                operation_id: "move-stale".to_string(),
                workspace_id: None,
            })
            .unwrap_err()
            .code,
        "storage_conflict"
    );
    let task = store
        .update_session(UpdateSessionRequest {
            overrides: Some(json!({"projectCheckpointId":"checkpoint-1"})),
            ..UpdateSessionRequest::at(unfiled.id.clone(), moved.revision, "move-task")
        })
        .unwrap()
        .record;
    assert_eq!(
        store
            .move_session(MoveSessionRequest {
                session_id: task.id.clone(),
                expected_revision: task.revision,
                operation_id: "move-task-out".to_string(),
                workspace_id: None,
            })
            .unwrap_err()
            .code,
        "invalid_input"
    );
}

#[test]
fn deleting_a_conversation_removes_its_native_projection_graph() {
    use crate::agent_runtime::events::NormalizedEvent;
    let (_temporary, store, _workspace_root) = fixture();
    let session = store
        .create_session(CreateSessionRequest {
            workspace_id: None,
            title: "Disposable".to_string(),
            operation_id: "delete-session-create".to_string(),
        })
        .unwrap()
        .record;
    let binding = store
        .bind_session(&session.id, "runtime-9", "thread-delete-1")
        .unwrap();
    store
        .record_turn_submission(&binding.id, "submission-1", "turn-delete-1")
        .unwrap();
    store
        .project_event(
            &binding.id,
            &NormalizedEvent::ItemCompleted {
                epoch: 9,
                thread_id: "thread-delete-1".to_string(),
                turn_id: "turn-delete-1".to_string(),
                item_id: "item-delete-1".to_string(),
                item_kind: "agentMessage".to_string(),
                item: json!({"id":"item-delete-1","type":"agentMessage","text":"gone"}),
            },
        )
        .unwrap();
    assert_eq!(
        store
            .session_for_thread("runtime-9", "thread-delete-1")
            .unwrap()
            .as_deref(),
        Some(session.id.as_str())
    );
    store
        .delete_session(DeleteSessionRequest {
            session_id: session.id.clone(),
            operation_id: "delete-session".to_string(),
        })
        .unwrap();
    assert!(store.session_snapshot(&session.id).is_err());
    assert_eq!(
        store
            .session_for_thread("runtime-9", "thread-delete-1")
            .unwrap(),
        None
    );
    let connection = store.connection().unwrap();
    for table in ["session_bindings", "turns", "transcript_items"] {
        let remaining: i64 = connection
            .query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |row| {
                row.get(0)
            })
            .unwrap();
        assert_eq!(remaining, 0, "{table} should be empty after deletion");
    }
    assert_eq!(
        store
            .delete_session(DeleteSessionRequest {
                session_id: session.id,
                operation_id: "delete-session".to_string(),
            })
            .unwrap_err()
            .code,
        "storage_conflict",
        "a replayed operation id is rejected"
    );
}

#[test]
fn a_session_can_start_with_its_settings() {
    let (_temp, store, _root) = fixture();
    let request = |operation_id: &str| CreateSessionRequest {
        workspace_id: None,
        title: "New conversation".into(),
        operation_id: operation_id.into(),
    };
    let overrides = json!({"runtime":"claude","model":"opus"});
    let session = store
        .create_session_with_overrides(request("first"), Some(&overrides))
        .unwrap()
        .record;
    assert_eq!(session.overrides, overrides);
    assert_eq!(session.revision, 1);

    let plain = store.create_session(request("second")).unwrap().record;
    assert_eq!(plain.overrides, json!({}));
    assert!(store
        .create_session_with_overrides(request("third"), Some(&json!({"runtime":"other"})))
        .is_err());
}

#[test]
fn global_conversation_index_pages_ties_and_matches_old_titles() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open_at(dir.path()).unwrap();
    let mut c = store.connection().unwrap();
    let tx = c.transaction().unwrap();
    for i in 0..201 {
        tx.execute(
            "INSERT INTO sessions(id,title,draft,created_at,updated_at) VALUES(?1,?2,'Draft','now','now')",
            params![format!("chat-{i:03}"), format!("Résumé {i}")],
        )
        .unwrap();
    }
    tx.commit().unwrap();
    let first = store
        .conversation_index(false, false, "", false, None)
        .unwrap();
    assert_eq!(first["items"].as_array().unwrap().len(), 200);
    let cursor = serde_json::from_value(first["nextCursor"].clone()).unwrap();
    let last = store
        .conversation_index(false, false, "", false, Some(&cursor))
        .unwrap();
    assert_eq!(last["items"][0]["session"]["id"], "chat-200");
    assert!(last["nextCursor"].is_null());
    let search = store
        .conversation_index(false, false, "conversation RÉSUMÉ 200", true, None)
        .unwrap();
    assert_eq!(search["items"], last["items"]);
}

#[test]
fn folder_checks_preserve_search_progress_but_home_exclusions_reset_it() {
    let (_dir, store, _root) = fixture();
    let c = store.connection().unwrap();
    c.execute(
        "INSERT INTO workspaces(id,name,created_at,updated_at) VALUES('ws','test','now','now')",
        [],
    )
    .unwrap();
    c.execute("INSERT INTO research_index_state(workspace_id,generation,cursor,byte_offset,complete) VALUES('ws',7,'here',10,1)",[]).unwrap();
    c.execute("INSERT INTO project_records(id,workspace_id,kind,revision,body_json,updated_at) VALUES('inventory','ws','inventory',1,'{}','now')",[]).unwrap();
    c.execute(
        "UPDATE project_records SET revision=2 WHERE id='inventory'",
        [],
    )
    .unwrap();
    let state = || {
        c.query_row(
            "SELECT generation,complete FROM research_index_state WHERE workspace_id='ws'",
            [],
            |r| Ok((r.get::<_, i64>(0)?, r.get::<_, bool>(1)?)),
        )
        .unwrap()
    };
    assert_eq!(state(), (7, true));
    c.execute(
        "UPDATE project_records SET kind='home' WHERE id='inventory'",
        [],
    )
    .unwrap();
    assert_eq!(state(), (8, false));
}
