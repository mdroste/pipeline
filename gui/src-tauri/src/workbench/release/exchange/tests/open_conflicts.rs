//! A package imported again while its conflict is open asks one question, and
//! a stale question never overwrites a newer local edit.
use super::*;

fn edit_note(store: &Store, ws: &str, note: &str, body: &str, operation: &str) {
    let current = research::list_notes(store, ws, true)
        .unwrap()
        .into_iter()
        .find(|n| n.id == note)
        .unwrap();
    research::update_note(
        store,
        research::UpdateNoteRequest {
            note_id: note.into(),
            expected_revision: current.revision,
            body: Some(body.into()),
            state: None,
            pinned: None,
            operation_id: operation.into(),
        },
    )
    .unwrap();
}

#[test]
fn reimporting_while_a_conflict_is_open_keeps_one_open_question() {
    let (temp, store, ws, root) = fixture();
    let path = decided_package(&temp, &store, &ws, &root);
    let (imported, note) = conflicting_note(&store, &path);
    let open = || {
        list_conflicts(&store, &imported)
            .unwrap()
            .into_iter()
            .filter(|c| c.state == "open")
            .collect::<Vec<_>>()
    };
    for operation in ["import-2", "import-3"] {
        assert_eq!(
            import_into(&store, &path, &imported, operation).conflicts,
            1
        );
    }
    assert_eq!(open().len(), 1);

    // A newer local edit updates the open question instead of adding one.
    edit_note(&store, &imported, &note, "Use basis points", "edit-2");
    assert_eq!(
        import_into(&store, &path, &imported, "import-4").conflicts,
        1
    );
    let questions = open();
    assert_eq!(questions.len(), 1);
    assert!(questions[0].local.to_string().contains("Use basis points"));

    // Edited again since: taking the imported copy is refused, keeping works.
    edit_note(&store, &imported, &note, "Use percentage points", "edit-3");
    let error = resolve_conflict(&store, &imported, &questions[0].id, true).unwrap_err();
    assert!(error.message.contains("changed"), "{}", error.message);
    resolve_conflict(&store, &imported, &questions[0].id, false).unwrap();
}

#[test]
fn taking_the_imported_copy_works_while_the_local_copy_is_unchanged() {
    let (temp, store, ws, root) = fixture();
    let path = decided_package(&temp, &store, &ws, &root);
    let (imported, note) = conflicting_note(&store, &path);
    import_into(&store, &path, &imported, "import-2");
    let question = list_conflicts(&store, &imported).unwrap().remove(0);
    resolve_conflict(&store, &imported, &question.id, true).unwrap();
    let body = research::list_notes(&store, &imported, true)
        .unwrap()
        .into_iter()
        .find(|n| n.id == note)
        .unwrap()
        .body;
    assert_ne!(body, "Use percent");
}

#[test]
fn keeping_local_evidence_stays_decided_after_its_freshness_changes() {
    let (temp, store, ws, root) = fixture();
    let path = decided_package(&temp, &store, &ws, &root);
    let imported = import_new(&store, &path, "import-1").workspace_id;
    // A local change to the link makes the package's copy a question.
    store
        .connection()
        .unwrap()
        .execute(
            "UPDATE evidence_links SET relation='qualifies' WHERE workspace_id=?1",
            [&imported],
        )
        .unwrap();
    import_into(&store, &path, &imported, "import-2");
    let open_evidence = || {
        list_conflicts(&store, &imported)
            .unwrap()
            .into_iter()
            .filter(|c| c.object_kind == "evidence" && c.state == "open")
            .collect::<Vec<_>>()
    };
    let questions = open_evidence();
    assert_eq!(questions.len(), 1);
    // Evidence is immutable here: only Keep local can settle it.
    assert!(!questions[0].can_take);
    resolve_conflict(&store, &imported, &questions[0].id, false).unwrap();

    // Selecting another paper version marks the link stale without changing
    // what it says. The settled question must not come back.
    store
        .connection()
        .unwrap()
        .execute(
            "UPDATE evidence_links SET freshness='stale', stale_reason='Another version was selected', updated_at='2030-01-01' WHERE workspace_id=?1",
            [&imported],
        )
        .unwrap();
    import_into(&store, &path, &imported, "import-3");
    assert!(open_evidence().is_empty());
}

#[test]
fn only_notes_and_project_records_can_take_the_imported_copy() {
    let note = serde_json::json!({"body": "Use percent", "state": "proposed"});
    assert!(conflicts::taken("note", &note, "ns").is_ok());
    let task = serde_json::json!({"body": {"objective": "Check"}});
    assert!(conflicts::taken("task", &task, "ns").is_ok());
    for kind in ["paper", "source", "execution", "claim", "evidence"] {
        let error = conflicts::taken(kind, &task, "ns").err().unwrap();
        assert!(error.message.contains("can't be replaced"), "{kind}");
    }
}

#[test]
fn a_decision_to_keep_the_local_copy_is_not_asked_again() {
    let (temp, store, ws, root) = fixture();
    let path = decided_package(&temp, &store, &ws, &root);
    let (imported, note) = conflicting_note(&store, &path);
    assert_eq!(
        import_into(&store, &path, &imported, "import-2").conflicts,
        1
    );
    let conflict = list_conflicts(&store, &imported).unwrap().remove(0);
    resolve_conflict(&store, &imported, &conflict.id, false).unwrap();
    assert_eq!(
        import_into(&store, &path, &imported, "import-3").conflicts,
        0
    );
    assert_eq!(list_conflicts(&store, &imported).unwrap().len(), 1);
    // A new local edit is a new question.
    let current = research::list_notes(&store, &imported, true)
        .unwrap()
        .into_iter()
        .find(|n| n.id == note)
        .unwrap();
    research::update_note(
        &store,
        research::UpdateNoteRequest {
            note_id: note,
            expected_revision: current.revision,
            body: Some("Use basis points".into()),
            state: None,
            pinned: None,
            operation_id: "edit-again".into(),
        },
    )
    .unwrap();
    assert_eq!(
        import_into(&store, &path, &imported, "import-4").conflicts,
        1
    );
}
