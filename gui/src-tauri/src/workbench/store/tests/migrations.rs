//! Upgrading a store from an earlier version.
use super::*;

#[test]
fn project_read_indexes_upgrade_and_avoid_full_scans_and_sorts() {
    let connection = reference_schema(25).unwrap();
    connection
        .execute_batch(include_str!(
            "../../migrations/026_project_read_indexes.sql"
        ))
        .unwrap();
    for (query, index) in [
        ("SELECT * FROM evidence_links WHERE workspace_id='ws' ORDER BY updated_at DESC LIMIT 1000", "evidence_workspace_updated"),
        ("SELECT * FROM change_log WHERE workspace_id='ws' AND entity_type='research_note' AND action='updated' ORDER BY created_at DESC LIMIT 100", "change_log_note_history"),
    ] {
        let mut statement = connection.prepare(&format!("EXPLAIN QUERY PLAN {query}")).unwrap();
        let plan = statement.query_map([], |row| row.get::<_, String>(3)).unwrap().collect::<Result<Vec<_>, _>>().unwrap().join("\n");
        assert!(plan.contains(index), "{plan}");
        assert!(!plan.contains("TEMP B-TREE"), "{plan}");
    }
}

#[test]
fn rejects_newer_store_without_modifying_it() {
    let temporary = tempfile::tempdir().unwrap();
    let root = temporary.path().join("workbench");
    std::fs::create_dir_all(&root).unwrap();
    let connection = Connection::open(root.join("research.sqlite3")).unwrap();
    connection
        .pragma_update(None, "user_version", CURRENT_SCHEMA_VERSION + 1)
        .unwrap();
    drop(connection);
    let error = Store::open_at(&root).unwrap_err();
    assert_eq!(error.code, "newer_store_schema");
}

#[test]
fn migration_backs_up_an_existing_store() {
    let temporary = tempfile::tempdir().unwrap();
    let root = temporary.path().join("workbench");
    std::fs::create_dir_all(&root).unwrap();
    let connection = Connection::open(root.join("research.sqlite3")).unwrap();
    connection
        .execute("CREATE TABLE legacy_fixture (value TEXT)", [])
        .unwrap();
    connection
        .execute("INSERT INTO legacy_fixture VALUES ('kept')", [])
        .unwrap();
    drop(connection);
    let _store = Store::open_at(&root).unwrap();
    let backup = std::fs::read_dir(root.join("backups"))
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    let backup = Connection::open(backup).unwrap();
    assert_eq!(
        backup
            .query_row("SELECT value FROM legacy_fixture", [], |row| row
                .get::<_, String>(0))
            .unwrap(),
        "kept"
    );
}

#[test]
fn migration_two_preserves_the_complete_transitional_conversation_graph() {
    let temporary = tempfile::tempdir().unwrap();
    let root = temporary.path().join("workbench");
    let workspace_root = temporary.path().join("research-root");
    let review_state = temporary.path().join("review-project.json");
    std::fs::create_dir_all(&root).unwrap();
    std::fs::create_dir(&workspace_root).unwrap();
    std::fs::write(&review_state, b"review-owned").unwrap();
    let database = root.join("research.sqlite3");
    let connection = Connection::open(&database).unwrap();
    connection
        .execute_batch(include_str!("../../migrations/001_initial.sql"))
        .unwrap();
    let root_text = workspace_root.to_string_lossy().into_owned();
    connection
            .execute(
                "INSERT INTO project_workspaces (project_id, root, root_identity, created_at, updated_at) VALUES ('legacy-project', ?1, 'legacy-root-id', '2026-09-06T00:00:00Z', '2026-09-06T00:00:00Z')",
                [&root_text],
            )
            .unwrap();
    connection
            .execute("INSERT INTO sessions (id, project_id, title, overrides_json, draft, revision, created_at, updated_at) VALUES ('session-legacy', 'legacy-project', 'Preserved chat', '{}', 'draft', 2, '2026-09-06T00:00:00Z', '2026-09-06T00:00:00Z')", [])
            .unwrap();
    connection
            .execute("INSERT INTO session_bindings (id, session_id, runtime_namespace, provider_thread_id, incarnation, created_at) VALUES ('binding-legacy', 'session-legacy', 'runtime-legacy', 'thread-legacy', 1, '2026-09-06T00:00:00Z')", [])
            .unwrap();
    connection
            .execute("INSERT INTO turns (id, binding_id, client_submission_id, provider_turn_id, state, created_at, updated_at) VALUES ('turn-legacy', 'binding-legacy', 'submission-legacy', 'provider-turn-legacy', 'completed', '2026-09-06T00:00:00Z', '2026-09-06T00:00:00Z')", [])
            .unwrap();
    connection
            .execute("INSERT INTO transcript_items (id, binding_id, turn_id, provider_item_id, item_kind, payload_json, is_final, created_at, updated_at) VALUES ('item-legacy', 'binding-legacy', 'turn-legacy', 'provider-item-legacy', 'agentMessage', '{\"text\":\"preserved\"}', 1, '2026-09-06T00:00:00Z', '2026-09-06T00:00:00Z')", [])
            .unwrap();
    connection
            .execute("INSERT INTO change_log (operation_id, entity_type, entity_id, action, project_id, session_id, details_json, created_at) VALUES ('operation-legacy', 'session', 'session-legacy', 'session_created', 'legacy-project', 'session-legacy', '{}', '2026-09-06T00:00:00Z')", [])
            .unwrap();
    connection.pragma_update(None, "user_version", 1).unwrap();
    drop(connection);

    let store = Store::open_at(&root).unwrap();
    let workspace = store.workspace("legacy-project").unwrap();
    assert_eq!(workspace.name, "legacy-project");
    assert_eq!(workspace.root.as_deref(), Some(root_text.as_str()));
    assert!(workspace.missing_root_at.is_none());
    let snapshot = store.session_snapshot("session-legacy").unwrap();
    assert_eq!(
        snapshot.session.workspace_id.as_deref(),
        Some("legacy-project")
    );
    assert_eq!(snapshot.workspace.unwrap().id, "legacy-project");
    let connection = store.connection().unwrap();
    assert_eq!(schema_version(&connection).unwrap(), CURRENT_SCHEMA_VERSION);
    for table in ["session_bindings", "turns", "transcript_items"] {
        let count: i64 = connection
            .query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |row| {
                row.get(0)
            })
            .unwrap();
        assert_eq!(count, 1, "{table} row should survive migration");
    }
    assert_eq!(
        connection
            .query_row(
                "SELECT workspace_id FROM change_log WHERE operation_id = 'operation-legacy'",
                [],
                |row| row.get::<_, String>(0),
            )
            .unwrap(),
        "legacy-project"
    );
    assert!(!connection
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE name = 'project_workspaces')",
            [],
            |row| row.get::<_, bool>(0),
        )
        .unwrap());
    assert!(connection
        .query_row("PRAGMA foreign_key_check", [], |row| row
            .get::<_, String>(0))
        .optional()
        .unwrap()
        .is_none());
    assert_eq!(std::fs::read_dir(root.join("backups")).unwrap().count(), 1);
    assert_eq!(std::fs::read(review_state).unwrap(), b"review-owned");
}

#[test]
fn failed_migration_rolls_back_and_preserves_a_usable_backup() {
    let temporary = tempfile::tempdir().unwrap();
    let root = temporary.path().join("workbench");
    std::fs::create_dir_all(&root).unwrap();
    let database = root.join("research.sqlite3");
    let connection = Connection::open(&database).unwrap();
    connection
        .execute("CREATE TABLE legacy_fixture (value TEXT)", [])
        .unwrap();
    connection
        .execute("INSERT INTO legacy_fixture VALUES ('kept')", [])
        .unwrap();
    drop(connection);

    secure_directory(&root.join("backups")).unwrap();
    let store = Store {
        root: root.clone(),
        database: database.clone(),
        backups: root.join("backups"),
        codex_home: root.join("codex"),
    };
    let error = store
        .initialize_with(|connection, _version| {
            let transaction = connection
                .transaction_with_behavior(TransactionBehavior::Immediate)
                .unwrap();
            transaction
                .execute("CREATE TABLE partial_migration (value TEXT)", [])
                .unwrap();
            Err(WorkbenchError::storage(
                "Injected migration failure",
                "fixture",
            ))
        })
        .unwrap_err();
    assert_eq!(error.code, "storage_error");

    let connection = Connection::open(&database).unwrap();
    assert_eq!(
        connection
            .query_row("SELECT value FROM legacy_fixture", [], |row| {
                row.get::<_, String>(0)
            })
            .unwrap(),
        "kept"
    );
    assert!(!connection
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE name = 'partial_migration')",
            [],
            |row| row.get::<_, bool>(0)
        )
        .unwrap());

    let backup = std::fs::read_dir(root.join("backups"))
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    let backup = Connection::open(backup).unwrap();
    assert_eq!(
        backup
            .query_row("SELECT value FROM legacy_fixture", [], |row| {
                row.get::<_, String>(0)
            })
            .unwrap(),
        "kept"
    );
}

#[test]
fn migration_eight_keeps_project_record_history_trigger_and_new_kinds() {
    let (_temporary, store, _workspace_root) = fixture();
    let workspace = store
        .create_legacy_workspace(CreateWorkspaceRequest {
            name: "Theory".into(),
            root: None,
            operation_id: "create".into(),
        })
        .unwrap()
        .record;
    let connection = store.connection().unwrap();
    for kind in ["theory", "check", "direction"] {
        connection
            .execute(
                "INSERT INTO project_records(id,workspace_id,kind,revision,body_json,updated_at) VALUES(?1,?2,?3,1,'{}','t1')",
                rusqlite::params![format!("{kind}_1"), workspace.id, kind],
            )
            .unwrap();
    }
    assert!(connection
        .execute(
            "INSERT INTO project_records(id,workspace_id,kind,revision,body_json,updated_at) VALUES('bad',?1,'unknown',1,'{}','t1')",
            [&workspace.id],
        )
        .is_err());
    connection
        .execute(
            "UPDATE project_records SET revision=2, body_json='{\"a\":1}', updated_at='t2' WHERE id='theory_1'",
            [],
        )
        .unwrap();
    let (revision, body): (i64, String) = connection
        .query_row(
            "SELECT revision, body_json FROM project_record_history WHERE object_id='theory_1'",
            [],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .unwrap();
    assert_eq!((revision, body.as_str()), (1, "{}"));
}

#[test]
fn document_type_migration_preserves_revision_ids_and_infers_legacy_types() {
    let connection = reference_schema(24).unwrap();
    connection
        .execute(
            "INSERT INTO workspaces(id,name,created_at,updated_at) VALUES('ws','Research','t','t')",
            [],
        )
        .unwrap();
    for (id, role) in [
        ("main", "manuscript"),
        ("appendix", "appendix"),
        ("reference", "other"),
    ] {
        connection.execute("INSERT INTO papers(id,workspace_id,title,role,current_revision_id,created_at,updated_at) VALUES(?1,'ws',?1,?2,?3,'t','t')", rusqlite::params![id,role,format!("rev-{id}")]).unwrap();
        connection.execute("INSERT INTO paper_revisions(id,paper_id,input_kind,entrypoint,dependency_manifest_json,content_hash,extraction_json,capture_complete,captured_at) VALUES(?1,?2,'text','draft.txt','{}',?2,'{}',1,'t')", rusqlite::params![format!("rev-{id}"),id]).unwrap();
    }
    connection
        .execute_batch(include_str!("../../migrations/025_document_types.sql"))
        .unwrap();
    for (id, expected) in [
        ("main", "paper"),
        ("appendix", "appendix"),
        ("reference", "other"),
    ] {
        let (kind, revision, pinned, archived): (String, String, bool, bool) = connection
            .query_row(
                "SELECT document_type,current_revision_id,pinned,archived FROM papers WHERE id=?1",
                [id],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
            )
            .unwrap();
        assert_eq!(kind, expected);
        assert_eq!(revision, format!("rev-{id}"));
        assert!(!pinned && !archived);
    }
    assert_eq!(
        connection
            .query_row("SELECT count(*) FROM paper_revisions", [], |row| row
                .get::<_, i64>(0))
            .unwrap(),
        3
    );
}
