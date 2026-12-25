use super::super::CreateWorkspaceRequest;
use super::super::MAX_SESSIONS_PER_LIST;
use super::*;
use crate::workbench::store::IndexCursor;

#[test]
fn scoped_index_searches_older_metadata_and_preserves_archive_scope() {
    let temporary = tempfile::tempdir().unwrap();
    let store = Store::open_at(&temporary.path().join("store")).unwrap();
    let ws = store
        .create_legacy_workspace(CreateWorkspaceRequest {
            name: "Scope".into(),
            root: None,
            operation_id: "scope-project".into(),
        })
        .unwrap()
        .record
        .id;
    let c = store.connection().unwrap();
    for i in 0..205 {
        c.execute("INSERT INTO sessions(id,workspace_id,title,overrides_json,draft,revision,created_at,updated_at) VALUES(?1,?2,?3,'{}','Draft',1,?4,?4)",params![format!("scope-{i:04}"),ws,if i==0 {"Needle older"} else {"Recent"},format!("{i:04}")]).unwrap();
    }
    c.execute("INSERT INTO sessions(id,title,overrides_json,draft,revision,created_at,updated_at) VALUES('outside','Needle outside','{}','Draft',1,'new','new')",[]).unwrap();
    let found = store
        .scoped_conversation_index(crate::workbench::store::IndexQuery {
            query: "needle",
            workspace_id: Some(&ws),
            ..Default::default()
        })
        .unwrap();
    assert_eq!(found["items"].as_array().unwrap().len(), 1);
    assert_eq!(found["items"][0]["session"]["id"], "scope-0000");
    c.execute(
        "UPDATE sessions SET archived_at='now' WHERE id='scope-0000'",
        [],
    )
    .unwrap();
    assert!(store
        .scoped_conversation_index(crate::workbench::store::IndexQuery {
            query: "needle",
            workspace_id: Some(&ws),
            ..Default::default()
        })
        .unwrap()["items"]
        .as_array()
        .unwrap()
        .is_empty());
    assert_eq!(
        store
            .scoped_conversation_index(crate::workbench::store::IndexQuery {
                archived: true,
                query: "needle",
                workspace_id: Some(&ws),
                ..Default::default()
            })
            .unwrap()["items"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
}

#[test]
fn a_conversation_opened_and_never_used_stays_out_of_lists() {
    let temporary = tempfile::tempdir().unwrap();
    let store = Store::open_at(&temporary.path().join("store")).unwrap();
    let ws = store
        .create_legacy_workspace(CreateWorkspaceRequest {
            name: "Lists".into(),
            root: None,
            operation_id: "lists-project".into(),
        })
        .unwrap()
        .record
        .id;
    let create = |title: &str| {
        store
            .create_session(CreateSessionRequest {
                workspace_id: Some(ws.clone()),
                title: title.into(),
                operation_id: format!("create-{title}"),
            })
            .unwrap()
            .record
    };
    let opened = create("opened");
    let drafted = create("drafted");
    let sent = create("sent");
    let blank = create("blank");
    let draft = |session: &WorkbenchSession, text: &str| {
        store
            .update_session(UpdateSessionRequest {
                draft: Some(text.into()),
                ..UpdateSessionRequest::at(
                    session.id.clone(),
                    session.revision,
                    format!("draft-{}", session.title),
                )
            })
            .unwrap()
    };
    draft(&drafted, "An unsent question");
    draft(&blank, "  \n");
    let binding = store
        .bind_session(&sent.id, "test-runtime", "thread-1")
        .unwrap();
    store
        .record_turn_submission(&binding.id, "submission-1", "turn-1")
        .unwrap();

    let index = store
        .scoped_conversation_index(crate::workbench::store::IndexQuery {
            workspace_id: Some(&ws),
            ..Default::default()
        })
        .unwrap();
    let mut indexed: Vec<_> = index["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|item| item["session"]["title"].as_str().unwrap().to_string())
        .collect();
    indexed.sort();
    assert_eq!(indexed, ["drafted", "sent"]);

    let first = store
        .scoped_conversation_index(crate::workbench::store::IndexQuery {
            workspace_id: Some(&ws),
            limit: Some(1),
            ..Default::default()
        })
        .unwrap();
    let cursor: IndexCursor = serde_json::from_value(first["nextCursor"].clone()).unwrap();
    let second = store
        .scoped_conversation_index(crate::workbench::store::IndexQuery {
            cursor: Some(&cursor),
            workspace_id: Some(&ws),
            limit: Some(1),
            ..Default::default()
        })
        .unwrap();
    assert_eq!(first["items"], serde_json::json!([index["items"][0]]));
    assert_eq!(second["items"], serde_json::json!([index["items"][1]]));
    assert!(second["nextCursor"].is_null());

    // The project's list keeps every conversation and marks the unused ones.
    let listed = store.list_sessions(Some(&ws), false).unwrap().sessions;
    let started = |id: &str| {
        listed
            .iter()
            .find(|session| session.id == id)
            .and_then(|session| session.started)
    };
    assert_eq!(listed.len(), 4);
    assert_eq!(started(&opened.id), Some(false));
    assert_eq!(started(&blank.id), Some(false));
    assert_eq!(started(&drafted.id), Some(true));
    assert_eq!(started(&sent.id), Some(true));
    // A single record read carries no mark.
    let snapshot = store.session_snapshot(&opened.id).unwrap();
    assert_eq!(snapshot.session.started, None);
    assert!(serde_json::to_value(&snapshot.session)
        .unwrap()
        .get("started")
        .is_none());
}

#[test]
fn list_sessions_returns_the_newest_rows_past_its_cap() {
    let temporary = tempfile::tempdir().unwrap();
    let store = Store::open_at(&temporary.path().join("workbench-store")).unwrap();
    let mut connection = store.connection().unwrap();
    let transaction = connection.transaction().unwrap();
    let total = MAX_SESSIONS_PER_LIST + 3;
    for index in 0..total {
        let timestamp = format!("2026-01-01T00:00:00.{index:06}+00:00");
        transaction
            .execute(
                "INSERT INTO sessions (id, workspace_id, title, overrides_json, draft, revision, created_at, updated_at) VALUES (?1, NULL, 'Recurring follow-up', '{}', '', 1, ?2, ?2)",
                params![format!("session_{index:04}"), timestamp],
            )
            .unwrap();
    }
    transaction.commit().unwrap();

    let page = store.list_sessions(None, false).unwrap();
    let listed = page.sessions;
    assert_eq!(listed.len(), MAX_SESSIONS_PER_LIST);
    assert_eq!(listed[0].id, format!("session_{:04}", total - 1));
    assert_eq!(listed.last().unwrap().id, "session_0003");
    assert_eq!(
        store.list_sessions(None, true).unwrap().sessions.len(),
        MAX_SESSIONS_PER_LIST
    );

    // The rest are one page away, and the last page says so.
    let older = store
        .list_sessions_page(None, false, page.next_cursor.as_ref())
        .unwrap();
    let ids: Vec<_> = older.sessions.iter().map(|s| s.id.as_str()).collect();
    assert_eq!(ids, ["session_0002", "session_0001", "session_0000"]);
    assert_eq!(older.next_cursor, None);
}

#[test]
fn a_full_list_with_nothing_older_has_no_next_page() {
    let temporary = tempfile::tempdir().unwrap();
    let store = Store::open_at(&temporary.path().join("workbench-store")).unwrap();
    let mut connection = store.connection().unwrap();
    let transaction = connection.transaction().unwrap();
    for index in 0..MAX_SESSIONS_PER_LIST {
        transaction
            .execute(
                "INSERT INTO sessions (id, workspace_id, title, overrides_json, draft, revision, created_at, updated_at) VALUES (?1, NULL, 'Recurring follow-up', '{}', '', 1, 'same', 'same')",
                params![format!("session_{index:04}")],
            )
            .unwrap();
    }
    transaction.commit().unwrap();
    assert_eq!(store.list_sessions(None, false).unwrap().next_cursor, None);
}

#[test]
fn paging_loses_nothing_when_conversations_share_a_timestamp() {
    let temporary = tempfile::tempdir().unwrap();
    let store = Store::open_at(&temporary.path().join("workbench-store")).unwrap();
    let mut connection = store.connection().unwrap();
    let transaction = connection.transaction().unwrap();
    let total = MAX_SESSIONS_PER_LIST + 2;
    for index in 0..total {
        transaction
            .execute(
                "INSERT INTO sessions (id, workspace_id, title, overrides_json, draft, revision, created_at, updated_at) VALUES (?1, NULL, 'Recurring follow-up', '{}', '', 1, 'same', 'same')",
                params![format!("session_{index:04}")],
            )
            .unwrap();
    }
    transaction.commit().unwrap();
    let first = store.list_sessions(None, false).unwrap();
    let second = store
        .list_sessions_page(None, false, first.next_cursor.as_ref())
        .unwrap();
    let mut ids: Vec<_> = first
        .sessions
        .iter()
        .chain(&second.sessions)
        .map(|session| session.id.clone())
        .collect();
    ids.dedup();
    assert_eq!(ids.len(), total);
}

#[test]
fn projected_turn_states_follow_the_newest_incarnation_of_the_thread() {
    use crate::agent_runtime::events::NormalizedEvent;
    let temporary = tempfile::tempdir().unwrap();
    let store = Store::open_at(&temporary.path().join("workbench-store")).unwrap();
    let session = store
        .create_session(CreateSessionRequest {
            workspace_id: None,
            title: "Identification notes".to_string(),
            operation_id: "session-create".to_string(),
        })
        .unwrap()
        .record;
    let project_on = |binding: &str, thread: &str, epoch: u64, turn: &str, status: &str| {
        let thread_id = thread.to_string();
        let turn_id = turn.to_string();
        let payload = json!({ "id": turn, "status": status, "items": [] });
        let event = if status == "inProgress" {
            NormalizedEvent::TurnStarted {
                epoch,
                thread_id,
                turn_id,
                turn: payload,
            }
        } else {
            NormalizedEvent::TurnCompleted {
                epoch,
                thread_id,
                turn_id,
                status: status.to_string(),
                turn: payload,
            }
        };
        store.project_event(binding, &event).unwrap();
    };
    let project = |binding: &str, epoch: u64, turn: &str, status: &str| {
        project_on(binding, "thread-1", epoch, turn, status)
    };
    let first = store
        .bind_session(&session.id, "codex-0-147-0-epoch-1", "thread-1")
        .unwrap();
    project(&first.id, 1, "turn-a", "completed");
    project(&first.id, 1, "turn-b", "inProgress");
    let second = store
        .bind_session(&session.id, "codex-0-147-0-epoch-2", "thread-1")
        .unwrap();
    project(&second.id, 2, "turn-a", "inProgress");
    project(&second.id, 2, "turn-c", "interrupted");

    let states = store.projected_turn_states(&second.id).unwrap();
    assert_eq!(states.len(), 3);
    assert!(!states["turn-a"]);
    assert!(!states["turn-b"]);
    assert!(states["turn-c"]);

    let successor = store
        .bind_session(&session.id, "codex-0-147-0-epoch-3", "thread-2")
        .unwrap();
    assert!(store
        .projected_turn_states(&successor.id)
        .unwrap()
        .is_empty());

    // Another thread repeating a turn id doesn't hide this thread's turn.
    project_on(&successor.id, "thread-2", 3, "turn-c", "completed");
    let returned = store
        .bind_session(&session.id, "codex-0-147-0-epoch-4", "thread-1")
        .unwrap();
    let states = store.projected_turn_states(&returned.id).unwrap();
    assert!(states.contains_key("turn-c"), "{states:?}");
    assert!(states.contains_key("turn-a"), "{states:?}");
}
