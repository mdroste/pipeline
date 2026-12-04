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
