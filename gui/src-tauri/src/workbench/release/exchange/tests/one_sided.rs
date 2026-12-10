//! A change only the sender made since the version both sides last shared is
//! taken without a question, a change made on both sides still asks, and a
//! package from a sender imported before names the project it went into.
use super::*;
use crate::workbench::research::ResearchNote;

fn only_note(store: &Store, ws: &str) -> ResearchNote {
    let mut notes = research::list_notes(store, ws, true).unwrap();
    assert_eq!(notes.len(), 1);
    notes.remove(0)
}

fn edit_note(store: &Store, ws: &str, body: &str, state: Option<&str>, operation: &str) {
    let note = only_note(store, ws);
    research::update_note(
        store,
        research::UpdateNoteRequest {
            note_id: note.id,
            expected_revision: note.revision,
            body: Some(body.into()),
            state: state.map(str::to_string),
            pinned: None,
            operation_id: operation.into(),
        },
    )
    .unwrap();
}

fn set_task_status(store: &Store, ws: &str, status: &str, operation: &str) {
    let task = project::records(store, ws, "task").unwrap().remove(0);
    project::mutate(
        store,
        ProjectMutation {
            workspace_id: ws.into(),
            operation_id: operation.into(),
            action: ProjectAction::UpdateTask {
                task_id: task.id,
                expected_revision: task.revision,
                status: status.into(),
            },
        },
    )
    .unwrap();
}

/// A sender project with a note and a task, and a copy imported from it.
fn sent_and_copied(temp: &tempfile::TempDir, store: &Store, ws: &str, root: &Path) -> String {
    populate(store, ws, root);
    let first = temp.path().join("first.pwex");
    export_to(store, ws, &first, selection());
    import_new(store, &first, "import-1").workspace_id
}

#[test]
fn a_change_only_the_sender_made_is_taken_without_a_question() {
    let (temp, store, ws, root) = fixture();
    let copy = sent_and_copied(&temp, &store, &ws, &root);
    edit_note(&store, &ws, "Use percent", None, "sender-note");
    set_task_status(&store, &ws, "investigating", "sender-task");
    let second = temp.path().join("second.pwex");
    export_to(&store, &ws, &second, selection());

    let target = ExchangeTarget::ExistingWorkspace {
        workspace_id: copy.clone(),
    };
    let preview = preview_import(&store, &second.to_string_lossy(), &target).unwrap();
    let updated: BTreeSet<_> = preview
        .decisions
        .iter()
        .filter(|d| d.outcome == "updated")
        .map(|d| d.kind.as_str())
        .collect();
    assert_eq!(updated, BTreeSet::from(["note", "task"]));
    assert_eq!((preview.updated, preview.conflicts.len()), (2, 0));

    let report = import_into(&store, &second, &copy, "import-2");
    assert_eq!((report.updated, report.conflicts), (2, 0));
    assert!(list_conflicts(&store, &copy).unwrap().is_empty());
    let note = only_note(&store, &copy);
    assert_eq!(note.body, "Use percent");
    // Taken as an update, the sender's acceptance is still held back here.
    assert_eq!(note.state, "proposed");
    assert_eq!(note.imported_status.as_deref(), Some("accepted"));
    let task = project::records(&store, &copy, "task").unwrap().remove(0);
    assert_eq!(task.body["status"], "investigating");

    // What was taken is the new shared version: the same package is quiet.
    let again = import_into(&store, &second, &copy, "import-3");
    assert_eq!((again.updated, again.conflicts, again.identical), (0, 0, 4));
}

#[test]
fn a_change_made_on_both_sides_is_still_a_question() {
    let (temp, store, ws, root) = fixture();
    let copy = sent_and_copied(&temp, &store, &ws, &root);
    edit_note(&store, &copy, "Use basis points", None, "recipient-note");
    edit_note(&store, &ws, "Use percent", None, "sender-note");
    let second = temp.path().join("second.pwex");
    export_to(&store, &ws, &second, selection());

    let report = import_into(&store, &second, &copy, "import-2");
    assert_eq!((report.updated, report.conflicts), (0, 1));
    assert_eq!(only_note(&store, &copy).body, "Use basis points");
    let conflict = list_conflicts(&store, &copy).unwrap().remove(0);
    assert_eq!(conflict.object_kind, "note");
    assert_eq!(conflict.base.unwrap()["body"], "Use log points");
    assert_eq!(conflict.imported["body"], "Use percent");
    assert_eq!(conflict.local["body"], "Use basis points");
}

#[test]
fn a_package_names_the_projects_that_imported_from_its_sender() {
    let (temp, store, ws, root) = fixture();
    populate(&store, &ws, &root);
    let first = temp.path().join("first.pwex");
    export_to(&store, &ws, &first, selection());
    let inspect = |path: &Path| {
        inspect_exchange(&store, &path.to_string_lossy())
            .unwrap()
            .imported_into
    };
    assert!(inspect(&first).is_empty());
    let copy = import_new(&store, &first, "import-1").workspace_id;

    // A later package from the same project names the copy, so importing it
    // merges by default instead of making a second copy.
    edit_note(&store, &ws, "Use percent", None, "sender-note");
    let second = temp.path().join("second.pwex");
    export_to(&store, &ws, &second, selection());
    assert_eq!(inspect(&second), vec![copy.clone()]);

    // A package from another project names nothing.
    let other_root = temp.path().join("other-project");
    fs::create_dir(&other_root).unwrap();
    let other = store
        .create_workspace(CreateWorkspaceRequest {
            name: "Other".into(),
            root: Some(other_root.to_string_lossy().into_owned()),
            operation_id: "create-other".into(),
        })
        .unwrap()
        .record
        .id;
    research::create_note(
        &store,
        CreateNoteRequest {
            workspace_id: other.clone(),
            paper_id: None,
            kind: "decision".into(),
            body: "Unrelated".into(),
            state: None,
            origin: "user".into(),
            pinned: false,
            operation_id: "other-note".into(),
        },
        false,
    )
    .unwrap();
    let unrelated = temp.path().join("unrelated.pwex");
    export_to(&store, &other, &unrelated, selection());
    assert!(inspect(&unrelated).is_empty());
}

/// A coauthor accepts a note they received and rewords it; the sender takes
/// it back. Its origin is marked once, so the next import of the same package
/// finds nothing new.
#[test]
fn a_note_taken_back_from_a_coauthor_is_marked_once() {
    let (temp, store, ws, root) = fixture();
    populate(&store, &ws, &root);
    let first = temp.path().join("first.pwex");
    export_to(&store, &ws, &first, selection());
    let coauthor = Store::open_at(&temp.path().join("coauthor-store")).unwrap();
    let theirs = import_new(&coauthor, &first, "import-1").workspace_id;
    assert_eq!(
        only_note(&coauthor, &theirs).origin,
        "imported:accepted:user"
    );
    edit_note(
        &coauthor,
        &theirs,
        "Use percent",
        Some("accepted"),
        "accept",
    );
    let back = temp.path().join("back.pwex");
    export_to(&coauthor, &theirs, &back, selection());

    assert_eq!(import_into(&store, &back, &ws, "import-2").conflicts, 1);
    let conflict = list_conflicts(&store, &ws).unwrap().remove(0);
    resolve_conflict(&store, &ws, &conflict.id, true).unwrap();
    let note = only_note(&store, &ws);
    assert_eq!(note.body, "Use percent");
    assert_eq!(note.state, "proposed");
    assert_eq!(note.origin, "imported:accepted:user");
    assert_eq!(import_into(&store, &back, &ws, "import-3").conflicts, 0);

    // A note an earlier version marked twice still compares as sent.
    store
        .connection()
        .unwrap()
        .execute(
            "UPDATE research_notes SET origin='imported:accepted:imported:accepted:user' WHERE id=?1",
            [&note.id],
        )
        .unwrap();
    assert_eq!(import_into(&store, &back, &ws, "import-4").conflicts, 0);
}
