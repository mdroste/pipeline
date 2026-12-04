use super::*;

/// Exercise recovery of discovery Projects saved before folders were required.
pub(crate) fn legacy_source(
    store: &Store,
    operation: &str,
    title: &str,
    acquire: bool,
) -> WorkbenchResult<String> {
    let project_op = format!("discovery-project-{}", key(operation));
    if existing(store, &project_op, "workspace")?.is_none() {
        store.create_legacy_workspace(CreateWorkspaceRequest {
            name: format!("Research discovery: {title}"),
            root: None,
            operation_id: project_op,
        })?;
    }
    source(store, operation, title, acquire, None)
}

#[test]
fn new_discovery_requires_a_folder_and_retries_keep_its_project() {
    let temporary = tempfile::tempdir().unwrap();
    let store = Store::open_at(&temporary.path().join("store")).unwrap();
    assert_eq!(
        source(&store, "new", "Study", false, None)
            .unwrap_err()
            .code,
        "invalid_input"
    );
    assert!(store.list_workspaces(false).unwrap().workspaces.is_empty());
    let root = temporary.path().join("project");
    std::fs::create_dir(&root).unwrap();
    let session = source(&store, "new", "Study", false, Some(root.to_str().unwrap())).unwrap();
    let snapshot = store.session_snapshot(&session).unwrap();
    assert!(snapshot.workspace.unwrap().root.is_some());
    assert_eq!(
        source(&store, "new", "Study", false, Some(root.to_str().unwrap())).unwrap(),
        session
    );
    assert_eq!(store.list_workspaces(false).unwrap().workspaces.len(), 1);
}

#[cfg(unix)] // Unix tools or journalled project writes
#[test]
fn isolated_roles_are_idempotent_private_and_revocable() {
    for runtime in [
        "codex",
        "claude",
        "openai-api",
        "anthropic-api",
        "google-api",
        "local",
    ] {
        let temporary = tempfile::tempdir().unwrap();
        let store = Store::open_at(&temporary.path().join("store")).unwrap();
        let session = legacy_source(&store, "start-op", "Historical sources", false).unwrap();
        assert_eq!(
            legacy_source(&store, "start-op", "Historical sources", false).unwrap(),
            session
        );
        let current = store.session_snapshot(&session).unwrap().session;
        store
            .update_session(UpdateSessionRequest {
                session_id: session.clone(),
                expected_revision: current.revision,
                operation_id: "select-provider".into(),
                title: None,
                draft: None,
                overrides: Some(json!({"runtime":runtime})),
                archived: None,
                preset_id: None,
                paper_id: None,
                clear_paper: None,
            })
            .unwrap();
        let binding = tasks::binding(&store, &session).unwrap();
        let scope = Scope {
            session_id: Some(session.clone()),
            workspace_id: binding.workspace_id.clone(),
            ..Scope::default()
        };
        let deadline = chrono::Utc::now().timestamp() + 3600;
        let (author, _) = role(&store, &scope, "portfolio", "paper-1", true, deadline).unwrap();
        let (again, _) = role(&store, &scope, "portfolio", "paper-1", true, deadline).unwrap();
        assert_eq!(author.session_id, again.session_id);
        let (referee, _) = role(&store, &scope, "portfolio", "referee-1", false, deadline).unwrap();
        let (other, _) = role(&store, &scope, "portfolio", "paper-2", true, deadline).unwrap();
        assert_ne!(author.runtime_root, referee.runtime_root);
        assert_ne!(author.runtime_root, other.runtime_root);
        assert_ne!(
            author.runtime_root.as_deref(),
            Some(binding.runtime_root.as_str())
        );
        let author_id = author.session_id.as_ref().unwrap();
        let h = research::resolve_harness(&store, author_id).unwrap();
        assert_eq!(h.permission_profile, "discovery-edit");
        assert!(!h.command_network);
        assert_eq!(h.preset.modules, ["paper_tools"]);
        assert!(h.preset.base_instructions.is_none());
        assert_eq!(
            research::resolve_harness(&store, referee.session_id.as_ref().unwrap())
                .unwrap()
                .permission_profile,
            "discovery-inspect"
        );
        let root = runtime_root(&store, author_id).unwrap().unwrap();
        super::super::project::materialize_research_files(
            &root,
            vec![("input.txt".into(), b"captured source".to_vec())],
        )
        .unwrap();
        super::super::project::materialize_research_files(
            &root,
            vec![("input.txt".into(), b"captured source".to_vec())],
        )
        .unwrap();
        assert!(super::super::project::materialize_research_files(
            &root,
            vec![("input.txt".into(), b"changed source".to_vec())]
        )
        .is_err());
        assert_eq!(
            store
                .list_sessions(binding.workspace_id.as_deref(), false)
                .unwrap()
                .sessions
                .len(),
            1
        );
        assert_eq!(tasks::session_choices(&store).unwrap().len(), 1);
        let referee_root = runtime_root(&store, referee.session_id.as_ref().unwrap())
            .unwrap()
            .unwrap();
        super::super::project::materialize_research_files(
            &referee_root,
            vec![("input.txt".into(), b"captured source".to_vec())],
        )
        .unwrap();
        let call = |session: &str, tool, args, operation| {
            super::super::project::assistant_files::call(&store, session, tool, &args, operation)
        };
        let created = call(
            author_id,
            "project_create",
            json!({"path":"draft/paper.tex","content":"draft"}),
            "author-create",
        )
        .unwrap();
        assert_eq!(created["outcome"], "completed");
        assert_eq!(
            call(
                author_id,
                "project_create",
                json!({"path":"draft/paper.tex","content":"draft"}),
                "author-create"
            )
            .unwrap(),
            created
        );
        assert!(call(
            author_id,
            "project_create",
            json!({"path":"draft/paper.tex","content":"overwrite"}),
            "author-overwrite"
        )
        .is_err());
        let read = call(
            author_id,
            "project_read",
            json!({"path":"draft/paper.tex"}),
            "author-read",
        )
        .unwrap();
        call(
            author_id,
            "project_edit",
            json!({"path":"draft/paper.tex","expectedHash":read["hash"],"content":"revised"}),
            "author-edit",
        )
        .unwrap();
        assert!(call(
            author_id,
            "project_edit",
            json!({"path":"draft/paper.tex","expectedHash":read["hash"],"content":"stale"}),
            "author-stale"
        )
        .is_err());
        assert!(!std::path::Path::new(&binding.runtime_root)
            .join("draft/paper.tex")
            .exists());
        assert!(call(
            referee.session_id.as_ref().unwrap(),
            "project_create",
            json!({"path":"draft.tex","content":"forbidden"}),
            "referee-edit"
        )
        .is_err());
        assert!(call(
            author_id,
            "project_create",
            json!({"path":"../escape","content":"forbidden"}),
            "author-escape"
        )
        .is_err());
        revoke(&store, "portfolio").unwrap();
        // Read-only role copies are reclaimed; the writer's paper root stays.
        assert!(!referee_root.exists());
        assert!(root.join("input.txt").is_file());
        assert!(call(
            author_id,
            "project_create",
            json!({"path":"revoked.tex","content":"forbidden"}),
            "author-revoked"
        )
        .is_err());
        assert!(runtime_root(&store, author_id).is_err());
        assert!(research::resolve_harness(&store, author_id).is_err());
        assert!(research::resolve_harness(&store, &session).is_ok());
    }
}

#[test]
fn roles_keep_the_source_conversation_provider() {
    for runtime in [
        "codex",
        "claude",
        "openai-api",
        "anthropic-api",
        "google-api",
        "local",
    ] {
        let temporary = tempfile::tempdir().unwrap();
        let store = Store::open_at(&temporary.path().join("store")).unwrap();
        let session = legacy_source(&store, "claude-start", "Claude sources", false).unwrap();
        let current = store.session_snapshot(&session).unwrap().session;
        store
            .update_session(UpdateSessionRequest {
                session_id: session.clone(),
                expected_revision: current.revision,
                operation_id: "select-claude".into(),
                title: None,
                draft: None,
                overrides: Some(
                    json!({"runtime":runtime,"model":"chosen-model","effort":"high","mode":"edit"}),
                ),
                archived: None,
                preset_id: None,
                paper_id: None,
                clear_paper: None,
            })
            .unwrap();
        let binding = tasks::binding(&store, &session).unwrap();
        let scope = Scope {
            session_id: Some(session),
            workspace_id: binding.workspace_id,
            ..Scope::default()
        };
        let deadline = chrono::Utc::now().timestamp() + 3600;
        for (role_key, writer, mode) in [("paper-1", true, "edit"), ("referee-1", false, "inspect")]
        {
            let (scope, _) = role(&store, &scope, "portfolio", role_key, writer, deadline).unwrap();
            let overrides = store
                .session_snapshot(scope.session_id.as_ref().unwrap())
                .unwrap()
                .session
                .overrides;
            assert_eq!(overrides["runtime"], runtime);
            assert_eq!(overrides["model"], "chosen-model");
            assert_eq!(overrides["effort"], "high");
            assert_eq!(overrides["mode"], mode);
        }
    }
}

fn source_scope(store: &Store, session: &str) -> Scope {
    let binding = tasks::binding(store, session).unwrap();
    Scope {
        session_id: Some(binding.session_id),
        workspace_id: binding.workspace_id,
        session_cursor: Some(binding.cursor),
        harness_fingerprint: Some(binding.harness_fingerprint),
        connection_id: binding.connection_id,
        runtime_root: Some(binding.runtime_root),
        root_identity: Some(binding.root_identity),
        ..Scope::default()
    }
}

#[test]
fn role_scopes_pass_the_check_every_submitted_turn_runs() {
    for runtime in [
        "codex",
        "claude",
        "openai-api",
        "anthropic-api",
        "google-api",
        "local",
    ] {
        let temporary = tempfile::tempdir().unwrap();
        let store = Store::open_at(&temporary.path().join("store")).unwrap();
        let session = legacy_source(&store, "gate-start", "Gate sources", false).unwrap();
        let current = store.session_snapshot(&session).unwrap().session;
        store
            .update_session(UpdateSessionRequest {
                session_id: session.clone(),
                expected_revision: current.revision,
                operation_id: "select-runtime".into(),
                title: None,
                draft: None,
                overrides: Some(json!({"runtime":runtime})),
                archived: None,
                preset_id: None,
                paper_id: None,
                clear_paper: None,
            })
            .unwrap();
        let scope = source_scope(&store, &session);
        let deadline = chrono::Utc::now().timestamp() + 3600;
        for (role_key, writer) in [("paper-1", true), ("action-0", false)] {
            let (role_scope, _) =
                role(&store, &scope, "portfolio", role_key, writer, deadline).unwrap();
            assert_eq!(role_scope.connection_id, scope.connection_id);
            let binding = crate::orchestration::adapters::task_binding(&role_scope).unwrap();
            tasks::validate_binding(&store, &binding).unwrap();
        }
    }
}

#[test]
fn saved_scopes_without_a_connection_recover_through_refresh() {
    let temporary = tempfile::tempdir().unwrap();
    let store = Store::open_at(&temporary.path().join("store")).unwrap();
    let session = legacy_source(&store, "saved-start", "Saved sources", false).unwrap();
    let source = source_scope(&store, &session);
    let connection = source.connection_id;
    let deadline = chrono::Utc::now().timestamp() + 3600;
    let (mut paper, authority) = role(&store, &source, "saved", "paper-1", true, deadline).unwrap();
    paper.connection_id = None;
    let stale = crate::orchestration::adapters::task_binding(&paper).unwrap();
    assert!(tasks::validate_binding(&store, &stale)
        .unwrap_err()
        .message
        .contains("connection"));
    let recovered = missions::refresh_scope(&store, &paper, &authority).unwrap();
    assert_eq!(recovered.connection_id, connection);
    tasks::validate_binding(
        &store,
        &crate::orchestration::adapters::task_binding(&recovered).unwrap(),
    )
    .unwrap();
    let mut saved_source = source.clone();
    saved_source.connection_id = None;
    let source_authority = missions::authority(&store, &session).unwrap();
    assert_eq!(
        missions::refresh_source_scope(&store, &saved_source, &source_authority)
            .unwrap()
            .connection_id,
        connection
    );
}

#[test]
fn partial_setup_recovers_and_expired_grants_cannot_be_reused() {
    let temporary = tempfile::tempdir().unwrap();
    let store = Store::open_at(&temporary.path().join("store")).unwrap();
    let operation = "interrupted-start";
    store
        .create_legacy_workspace(CreateWorkspaceRequest {
            name: "Self-discovery: test".into(),
            root: None,
            operation_id: format!("discovery-project-{}", key(operation)),
        })
        .unwrap();
    let session = legacy_source(&store, operation, "test", true).unwrap();
    assert_eq!(store.list_workspaces(false).unwrap().workspaces.len(), 1);
    let binding = tasks::binding(&store, &session).unwrap();
    assert!(super::super::acquisition::network_enabled(
        &store,
        binding.workspace_id.as_ref().unwrap()
    )
    .unwrap());
    let scope = Scope {
        session_id: Some(session),
        workspace_id: binding.workspace_id,
        ..Scope::default()
    };
    let (author, _) = role(
        &store,
        &scope,
        "portfolio",
        "paper-1",
        true,
        chrono::Utc::now().timestamp() + 3600,
    )
    .unwrap();
    let id = author.session_id.unwrap();
    store
        .connection()
        .unwrap()
        .execute("DELETE FROM discovery_roles WHERE session_id=?1", [&id])
        .unwrap();
    assert_eq!(
        role(
            &store,
            &scope,
            "portfolio",
            "paper-1",
            true,
            chrono::Utc::now().timestamp() + 3600
        )
        .unwrap()
        .0
        .session_id,
        Some(id.clone())
    );
    store
        .connection()
        .unwrap()
        .execute(
            "UPDATE discovery_roles SET deadline_at=0 WHERE session_id=?1",
            [&id],
        )
        .unwrap();
    assert!(role(
        &store,
        &scope,
        "portfolio",
        "paper-1",
        true,
        chrono::Utc::now().timestamp() + 3600
    )
    .is_err());
}

/// A writer role in a discovery with one paper file, and its folder.
fn writer_with_paper(store: &Store) -> (String, PathBuf) {
    let session = legacy_source(store, "start-op", "Historical sources", false).unwrap();
    let binding = tasks::binding(store, &session).unwrap();
    let scope = Scope {
        session_id: Some(session.clone()),
        workspace_id: binding.workspace_id.clone(),
        ..Scope::default()
    };
    let deadline = chrono::Utc::now().timestamp() + 3600;
    let (author, _) = role(store, &scope, "portfolio", "paper-1", true, deadline).unwrap();
    let author = author.session_id.unwrap();
    super::super::project::assistant_files::call(
        store,
        &author,
        "project_create",
        &json!({"path":"paper.tex","content":"draft"}),
        "create",
    )
    .unwrap();
    let root = runtime_root(store, &author).unwrap().unwrap();
    (author, root)
}

fn stored_outcome(store: &Store, operation: &str) -> Option<Value> {
    store
        .connection()
        .unwrap()
        .query_row(
            "SELECT response_json FROM project_operations WHERE operation_id=?1",
            [operation],
            |row| row.get::<_, String>(0),
        )
        .optional()
        .unwrap()
        .map(|text| serde_json::from_str::<Value>(&text).unwrap()["outcome"].clone())
}

#[test]
fn an_interrupted_discovery_edit_puts_the_paper_back() {
    let temporary = tempfile::tempdir().unwrap();
    let store = Store::open_at(&temporary.path().join("store")).unwrap();
    let (author, root) = writer_with_paper(&store);
    // The app stopped after moving the paper aside, before writing the edit.
    let claim = "discovery-edit_interrupted";
    std::fs::rename(
        root.join("paper.tex"),
        root.join(format!(".pipeline-apply-{claim}")),
    )
    .unwrap();
    let response =
        json!({"outcome":"unknown","sessionId":author,"path":"paper.tex","hash":"0","claim":claim});
    store
        .connection()
        .unwrap()
        .execute(
            "INSERT INTO project_operations VALUES('interrupted','digest',?1,'now')",
            [response.to_string()],
        )
        .unwrap();
    super::super::project::assistant_files::call(
        &store,
        &author,
        "project_create",
        &json!({"path":"notes.md","content":"notes"}),
        "next",
    )
    .unwrap();
    assert_eq!(
        std::fs::read_to_string(root.join("paper.tex")).unwrap(),
        "draft"
    );
    assert!(!root.join(format!(".pipeline-apply-{claim}")).exists());
    assert_eq!(stored_outcome(&store, "interrupted"), Some(json!("failed")));
}

#[cfg(windows)]
#[test]
fn a_discovery_edit_that_fails_keeps_the_paper_and_can_be_retried() {
    let temporary = tempfile::tempdir().unwrap();
    let store = Store::open_at(&temporary.path().join("store")).unwrap();
    let (author, root) = writer_with_paper(&store);
    let call = |args: Value| {
        super::super::project::assistant_files::call(&store, &author, "project_edit", &args, "edit")
    };
    let read = super::super::project::assistant_files::call(
        &store,
        &author,
        "project_read",
        &json!({"path":"paper.tex"}),
        "read",
    )
    .unwrap();
    let edit = json!({"path":"paper.tex","expectedHash":read["hash"],"content":"revised"});
    let writer = std::fs::OpenOptions::new()
        .write(true)
        .open(root.join("paper.tex"))
        .unwrap();
    assert!(call(edit.clone()).is_err());
    assert_eq!(
        std::fs::read_to_string(root.join("paper.tex")).unwrap(),
        "draft"
    );
    assert_eq!(stored_outcome(&store, "edit"), None);
    drop(writer);
    assert_eq!(call(edit).unwrap()["outcome"], "completed");
    assert_eq!(
        std::fs::read_to_string(root.join("paper.tex")).unwrap(),
        "revised"
    );
}
