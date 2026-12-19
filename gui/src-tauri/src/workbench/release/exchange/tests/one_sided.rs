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
    assert_eq!(conflict.relation, "both_changed");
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

#[test]
fn an_older_package_requires_a_decision_but_a_newer_reversion_can_advance() {
    let (temp, store, ws, root) = fixture();
    let copy = sent_and_copied(&temp, &store, &ws, &root);
    edit_note(&store, &ws, "Use percent", None, "sender-note");
    let second = temp.path().join("second.pwex");
    export_to(&store, &ws, &second, selection());
    import_into(&store, &second, &copy, "import-2");
    assert_eq!(only_note(&store, &copy).body, "Use percent");
    let r = import_into(&store, &temp.path().join("first.pwex"), &copy, "import-3");
    assert_eq!((r.updated, r.conflicts), (0, 1));
    // The question says the incoming copy is older than the one received,
    // so Take imported would undo the sender's later change.
    let question = list_conflicts(&store, &copy).unwrap().remove(0);
    assert_eq!(question.relation, "sender_older");
    assert_eq!(question.title, "Use log points");
    assert!(question.can_take);
    edit_note(&store, &ws, "Use log points", None, "revert");
    let third = temp.path().join("third.pwex");
    export_to(&store, &ws, &third, selection());
    let r = import_into(&store, &third, &copy, "import-4");
    assert_eq!((r.updated, r.conflicts), (1, 0));
    assert_eq!(only_note(&store, &copy).body, "Use log points");
}
#[test]
fn convergence_retires_the_outstanding_question() {
    let (temp, store, ws, root) = fixture();
    let copy = sent_and_copied(&temp, &store, &ws, &root);
    edit_note(&store, &copy, "Use basis points", None, "recipient-note");
    for (op, body) in [
        ("first-change", "Use percent"),
        ("second-change", "Use basis points"),
    ] {
        edit_note(&store, &ws, body, None, op);
        let path = temp.path().join(format!("{op}.pwex"));
        export_to(&store, &ws, &path, selection());
        let r = import_into(&store, &path, &copy, &format!("import-{op}"));
        assert_eq!(r.conflicts, usize::from(op == "first-change"));
    }
    let open = list_conflicts(&store, &copy)
        .unwrap()
        .into_iter()
        .find(|c| c.state == "open");
    assert!(open.is_none());
    assert_eq!(only_note(&store, &copy).body, "Use basis points");
}
#[test]
fn resolution_does_not_overwrite_a_racing_edit() {
    let (temp, store, ws, root) = fixture();
    let copy = sent_and_copied(&temp, &store, &ws, &root);
    edit_note(&store, &copy, "Use basis points", None, "recipient-note");
    edit_note(&store, &ws, "Use percent", None, "sender-note");
    let second = temp.path().join("second.pwex");
    export_to(&store, &ws, &second, selection());
    import_into(&store, &second, &copy, "import-2");
    let c = list_conflicts(&store, &copy).unwrap().remove(0);
    let mut db = store.connection().unwrap();
    let tx = db
        .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
        .unwrap();
    tx.execute("UPDATE research_notes SET body='Concurrent edit',revision=revision+1 WHERE workspace_id=?1",[&copy]).unwrap();
    let (started, wait) = std::sync::mpsc::sync_channel(0);
    std::thread::scope(|s| {
        let worker = s.spawn(|| {
            started.send(()).unwrap();
            resolve_conflict(&store, &copy, &c.id, true)
        });
        wait.recv().unwrap();
        tx.commit().unwrap();
        assert!(worker.join().unwrap().is_err());
    });
    assert_eq!(only_note(&store, &copy).body, "Concurrent edit");
}

#[test]
fn replacing_a_previewed_file_requires_a_fresh_preview() {
    let (temp, store, ws, root) = fixture();
    let copy = sent_and_copied(&temp, &store, &ws, &root);
    let path = temp.path().join("first.pwex");
    let target = ExchangeTarget::ExistingWorkspace {
        workspace_id: copy.clone(),
    };
    let preview = preview_import(&store, &path.to_string_lossy(), &target).unwrap();
    assert_eq!(preview.updated, 0);
    edit_note(&store, &ws, "Unreviewed replacement", None, "sender-note");
    let replacement = temp.path().join("later.pwex");
    export_to(&store, &ws, &replacement, selection());
    std::fs::copy(replacement, &path).unwrap();
    let request = ImportExchangeRequest {
        path: path.to_string_lossy().into_owned(),
        target,
        operation_id: "apply-after-swap".into(),
    };
    assert!(import_reviewed(&store, request.clone(), &preview.preview_token).is_err());
    let next = preview_import(&store, &request.path, &request.target).unwrap();
    assert_eq!(next.updated, 1);
    assert_eq!(only_note(&store, &copy).body, "Use log points");
    assert_eq!(
        import_reviewed(&store, request, &next.preview_token)
            .unwrap()
            .updated,
        1
    );
}

#[test]
fn a_new_proposal_refuses_the_previous_decision_id() {
    let (temp, store, ws, root) = fixture();
    let copy = sent_and_copied(&temp, &store, &ws, &root);
    edit_note(&store, &copy, "Use basis points", None, "recipient-note");
    let mut viewed = None;
    for (op, body) in [
        ("first-change", "Use percent"),
        ("second-change", "Third value"),
    ] {
        edit_note(&store, &ws, body, None, op);
        let path = temp.path().join(format!("{op}.pwex"));
        export_to(&store, &ws, &path, selection());
        import_into(&store, &path, &copy, &format!("import-{op}"));
        let c = list_conflicts(&store, &copy)
            .unwrap()
            .into_iter()
            .find(|c| c.state == "open")
            .unwrap();
        viewed.get_or_insert(c.id);
    }
    let answer = resolve_conflict(&store, &copy, &viewed.unwrap(), true);
    assert!(answer.is_err());
    assert_eq!(only_note(&store, &copy).body, "Use basis points");
}

#[test]
fn opposing_decisions_close_a_question_only_once() {
    let (temp, store, ws, root) = fixture();
    let copy = sent_and_copied(&temp, &store, &ws, &root);
    edit_note(&store, &copy, "Local", None, "recipient-note");
    edit_note(&store, &ws, "Remote", None, "sender-note");
    let path = temp.path().join("proposal.pwex");
    export_to(&store, &ws, &path, selection());
    import_into(&store, &path, &copy, "proposal");
    let c = list_conflicts(&store, &copy).unwrap().remove(0);
    let start = std::sync::Barrier::new(2);
    let decide = |take| {
        start.wait();
        resolve_conflict(&store, &copy, &c.id, take)
    };
    std::thread::scope(|s| {
        let keep = s.spawn(|| decide(false));
        let took = decide(true).is_ok();
        assert_ne!(keep.join().unwrap().is_ok(), took);
        assert_eq!(
            only_note(&store, &copy).body,
            if took { "Remote" } else { "Local" }
        );
    });
}

#[test]
fn a_reviewed_import_rejects_an_intervening_target_edit() {
    let (temp, store, ws, root) = fixture();
    let copy = sent_and_copied(&temp, &store, &ws, &root);
    let path = temp
        .path()
        .join("first.pwex")
        .to_string_lossy()
        .into_owned();
    let target = ExchangeTarget::ExistingWorkspace {
        workspace_id: copy.clone(),
    };
    let preview = preview_import(&store, &path, &target).unwrap();
    edit_note(&store, &copy, "Edited after preview", None, "local-edit");
    let request = ImportExchangeRequest {
        path,
        target,
        operation_id: "preview-stale".into(),
    };
    assert!(import_reviewed(&store, request, &preview.preview_token).is_err());
    assert!(list_conflicts(&store, &copy).unwrap().is_empty());
    assert_eq!(only_note(&store, &copy).body, "Edited after preview");
}

#[test]
fn new_project_preview_accepts_generated_ids_and_rejects_a_different_destination() {
    let (temp, store, ws, root) = fixture();
    populate(&store, &ws, &root);
    let file = temp.path().join("package.pwex");
    export_to(&store, &ws, &file, selection());
    let path = file.to_string_lossy().into_owned();
    let target = |name: &str| ExchangeTarget::NewWorkspace {
        name: name.into(),
        root: import_folder(&file),
    };
    let preview = preview_import(&store, &path, &target("Chosen")).unwrap();
    let request = |name: &str| ImportExchangeRequest {
        path: path.clone(),
        target: target(name),
        operation_id: "reviewed-copy".into(),
    };
    assert!(import_reviewed(&store, request("Changed"), &preview.preview_token).is_err());
    let count: i64 = store
        .connection()
        .unwrap()
        .query_row("SELECT count(*) FROM workspaces", [], |r| r.get(0))
        .unwrap();
    assert_eq!(count, 1);
    let copy = import_reviewed(&store, request("Chosen"), &preview.preview_token).unwrap();
    assert_eq!(only_note(&store, &copy.workspace_id).body, "Use log points");
}

/// The same sender project packaged on another of the sender's computers has
/// another namespace. Inspection still names the project that imported it, so
/// the panel can merge instead of making a duplicate.
#[test]
fn a_package_from_the_senders_other_computer_names_the_earlier_copy() {
    let (temp, sender, ws, root) = fixture();
    populate(&sender, &ws, &root);
    let first = temp.path().join("first.pwex");
    export_to(&sender, &ws, &first, selection());
    let recipient = Store::open_at(&temp.path().join("recipient-store")).unwrap();
    let copy = import_new(&recipient, &first, "import-1").workspace_id;

    // Another computer synced with the sender: same project, new namespace.
    fs::remove_file(sender.root_path().join("instance.id")).unwrap();
    edit_note(&sender, &ws, "Use percent", None, "sender-note");
    let second = temp.path().join("second.pwex");
    export_to(&sender, &ws, &second, selection());
    let inspection = inspect_exchange(&recipient, &second.to_string_lossy()).unwrap();
    assert!(inspection.imported_into.is_empty());
    assert_eq!(inspection.same_project_into, vec![copy.clone()]);

    // Merging matches the copy's records; the changed note is a question
    // with no shared version for this computer, not a duplicate.
    let report = import_into(&recipient, &second, &copy, "import-2");
    assert_eq!((report.new, report.remapped, report.conflicts), (0, 0, 1));
    let question = list_conflicts(&recipient, &copy).unwrap().remove(0);
    assert_eq!(question.relation, "no_shared_version");
}

#[test]
fn the_instance_id_is_written_once_and_kept() {
    let (_temp, store, _ws, _root) = fixture();
    let ids: Vec<String> = std::thread::scope(|scope| {
        let handles: Vec<_> = (0..8)
            .map(|_| scope.spawn(|| instance_id(&store).unwrap()))
            .collect();
        handles.into_iter().map(|h| h.join().unwrap()).collect()
    });
    assert!(ids.iter().all(|id| id == &ids[0]), "{ids:?}");
    assert_eq!(
        fs::read_to_string(store.root_path().join("instance.id")).unwrap(),
        ids[0]
    );
    // A damaged file from an older interrupted write is replaced whole.
    fs::write(store.root_path().join("instance.id"), "12").unwrap();
    let replaced = instance_id(&store).unwrap();
    assert_eq!(replaced.len(), 32);
    assert_eq!(instance_id(&store).unwrap(), replaced);
}
