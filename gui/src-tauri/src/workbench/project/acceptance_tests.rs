//! Task copies, acceptance, undo, and crash recovery on every supported platform.
use super::test_support::*;
use super::*;
use std::fs;
use std::path::Path;

#[test]
fn task_copy_acceptance_and_undo_preserve_unrelated_work() {
    let f = fixture();
    fs::write(f.root.join("main.tex"), "dirty initial text").unwrap();
    fs::write(f.root.join("other.md"), "unrelated edit").unwrap();
    let c = copy(&f, &["main.tex"]);
    let body: Checkpoint = decode(&c).unwrap();
    let task = Path::new(&body.task_root);
    fs::write(task.join("main.tex"), "proposal").unwrap();
    fs::write(task.join("new.md"), "new artifact").unwrap();
    assert_eq!(
        fs::read_to_string(f.root.join("main.tex")).unwrap(),
        "dirty initial text"
    );
    let c = capture(&f, &c);
    let applied = mutation(
        &f,
        ProjectAction::Apply {
            checkpoint_id: c.id.clone(),
            paths: vec!["main.tex".into(), "new.md".into()],
            expected_revision: c.revision,
        },
    );
    assert_eq!(
        fs::read_to_string(f.root.join("main.tex")).unwrap(),
        "proposal"
    );
    assert_eq!(
        fs::read_to_string(f.root.join("other.md")).unwrap(),
        "unrelated edit"
    );
    mutation(
        &f,
        ProjectAction::Undo {
            application_id: applied.id,
        },
    );
    assert_eq!(
        fs::read_to_string(f.root.join("main.tex")).unwrap(),
        "dirty initial text"
    );
    assert!(!f.root.join("new.md").exists());
}
#[test]
fn partial_acceptance_invalidates_checks_and_external_changes_block_overwrite() {
    let f = fixture();
    for name in ["a.md", "b.md"] {
        fs::write(f.root.join(name), "original").unwrap();
    }
    let c = copy(&f, &["a.md", "b.md"]);
    let body: Checkpoint = decode(&c).unwrap();
    for name in ["a.md", "b.md"] {
        fs::write(Path::new(&body.task_root).join(name), "proposal").unwrap();
    }
    let c = capture(&f, &c);
    fs::write(f.root.join("b.md"), "external").unwrap();
    let result = tasks::apply(
        &f.store,
        &f.ws,
        &c.id,
        vec!["a.md".into(), "b.md".into()],
        c.revision,
    );
    assert!(result.is_err());
    assert_eq!(fs::read_to_string(f.root.join("a.md")).unwrap(), "original");
    let applied = mutation(
        &f,
        ProjectAction::Apply {
            checkpoint_id: c.id.clone(),
            paths: vec!["a.md".into()],
            expected_revision: c.revision,
        },
    );
    assert!(!decode::<Application>(&applied).unwrap().checks_valid);
    assert_eq!(fs::read_to_string(f.root.join("b.md")).unwrap(), "external");
    fs::write(f.root.join("a.md"), "later edit").unwrap();
    assert!(tasks::undo(&f.store, &f.ws, &applied.id).is_err());
    assert_eq!(
        fs::read_to_string(f.root.join("a.md")).unwrap(),
        "later edit"
    );
}
#[test]
fn recovery_reconciles_crash_between_file_replacement_and_db_update() {
    let f = fixture();
    fs::write(f.root.join("a.md"), "original").unwrap();
    let c = copy(&f, &["a.md"]);
    let body: Checkpoint = decode(&c).unwrap();
    let before = body.base["a.md"].hash.clone();
    let after = blob(&f.store, &f.ws, b"proposal", "test").unwrap();
    let a = Application {
        checkpoint_id: c.id.clone(),
        root_identity: body.root_identity.clone(),
        state: "applying".into(),
        files: vec![AppliedFile {
            path: "a.md".into(),
            before: before.clone(),
            after: Some(after),
            before_executable: false,
            after_executable: false,
            claim: "crashed-0".into(),
            state: "pending".into(),
        }],
        direction: "accept".into(),
        error: None,
        checks_valid: false,
    };
    put(&f.store, &f.ws, "crashed", "application", 0, &a).unwrap();
    files::SafeRoot::open(&f.root)
        .unwrap()
        .replace(
            "a.md",
            before.as_deref(),
            false,
            Some(b"proposal"),
            false,
            "crashed-0",
        )
        .unwrap();
    let reopened = Store::open_at(f.store.root_path()).unwrap();
    let result = tasks::recover(&reopened, &f.ws, "crashed").unwrap();
    assert_eq!(decode::<Application>(&result).unwrap().state, "rolled_back");
    assert_eq!(fs::read_to_string(f.root.join("a.md")).unwrap(), "original");
}
#[test]
fn acceptance_creates_folders_removes_deleted_files_and_leaves_no_claims() {
    let f = fixture();
    fs::write(f.root.join("draft.md"), "draft").unwrap();
    fs::write(f.root.join("obsolete.md"), "old").unwrap();
    let c = copy(&f, &["draft.md", "obsolete.md"]);
    let body: Checkpoint = decode(&c).unwrap();
    let task = Path::new(&body.task_root);
    fs::create_dir_all(task.join("figures/notes")).unwrap();
    fs::write(task.join("figures/notes/new.md"), "nested").unwrap();
    fs::remove_file(task.join("obsolete.md")).unwrap();
    let c = capture(&f, &c);
    let applied = mutation(
        &f,
        ProjectAction::Apply {
            checkpoint_id: c.id.clone(),
            paths: vec!["figures/notes/new.md".into(), "obsolete.md".into()],
            expected_revision: c.revision,
        },
    );
    let claims = |dir: &Path| {
        fs::read_dir(dir).unwrap().any(|entry| {
            entry
                .unwrap()
                .file_name()
                .to_string_lossy()
                .starts_with(".pipeline-apply-")
        })
    };
    assert_eq!(
        fs::read_to_string(f.root.join("figures/notes/new.md")).unwrap(),
        "nested"
    );
    assert!(!f.root.join("obsolete.md").exists());
    assert_eq!(
        fs::read_to_string(f.root.join("draft.md")).unwrap(),
        "draft"
    );
    assert!(!claims(&f.root) && !claims(&f.root.join("figures/notes")));
    mutation(
        &f,
        ProjectAction::Undo {
            application_id: applied.id,
        },
    );
    assert_eq!(
        fs::read_to_string(f.root.join("obsolete.md")).unwrap(),
        "old"
    );
    assert!(!f.root.join("figures/notes/new.md").exists());
    assert!(!claims(&f.root) && !claims(&f.root.join("figures/notes")));
}

/// An edit of two files, the first with two separate changes.
fn edit_with_two_hunks(f: &Fixture) -> ProjectRecord {
    fs::write(f.root.join("a.md"), "one\nmiddle\ntwo\n").unwrap();
    fs::write(f.root.join("b.md"), "other\n").unwrap();
    let c = copy(f, &["a.md", "b.md"]);
    let body: Checkpoint = decode(&c).unwrap();
    let task = Path::new(&body.task_root);
    fs::write(task.join("a.md"), "ONE\nmiddle\nTWO\n").unwrap();
    fs::write(task.join("b.md"), "OTHER\n").unwrap();
    capture(f, &c)
}
fn accept_changes(f: &Fixture, c: &ProjectRecord, path: &str, content: &str) -> ProjectRecord {
    mutation(
        f,
        ProjectAction::AcceptChanges {
            checkpoint_id: c.id.clone(),
            path: path.into(),
            content: content.into(),
            expected_revision: c.revision,
        },
    )
}
fn reread(f: &Fixture, c: &ProjectRecord) -> ProjectRecord {
    record(&f.store, &f.ws, &c.id, "checkpoint").unwrap()
}
fn changed_paths(c: &ProjectRecord) -> Vec<String> {
    let body: Checkpoint = decode(c).unwrap();
    body.proposed
        .iter()
        .filter(|(path, file)| body.base[*path].hash != file.hash)
        .map(|(path, _)| path.clone())
        .collect()
}
#[test]
fn accepting_part_of_a_file_shrinks_the_edit_and_leaves_it_acceptable() {
    let f = fixture();
    let c = edit_with_two_hunks(&f);
    accept_changes(&f, &c, "a.md", "ONE\nmiddle\ntwo\n");
    assert_eq!(
        fs::read_to_string(f.root.join("a.md")).unwrap(),
        "ONE\nmiddle\ntwo\n"
    );
    let c = reread(&f, &c);
    let body: Checkpoint = decode(&c).unwrap();
    assert_eq!(body.state, "review");
    assert_eq!(body.base["a.md"].size, 15);
    assert_eq!(
        blob_read(&f.store, &f.ws, body.base["a.md"].hash.as_ref().unwrap()).unwrap(),
        b"ONE\nmiddle\ntwo\n"
    );
    assert_eq!(changed_paths(&c), ["a.md", "b.md"]);

    // The second hunk of the same file completes that file and drops it.
    accept_changes(&f, &c, "a.md", "ONE\nmiddle\nTWO\n");
    let c = reread(&f, &c);
    assert_eq!(changed_paths(&c), ["b.md"]);

    // A file-level acceptance of the rest of the edit still applies.
    mutation(
        &f,
        ProjectAction::Apply {
            checkpoint_id: c.id.clone(),
            paths: vec!["b.md".into()],
            expected_revision: c.revision,
        },
    );
    assert_eq!(fs::read_to_string(f.root.join("b.md")).unwrap(), "OTHER\n");
    assert_eq!(
        decode::<Checkpoint>(&reread(&f, &c)).unwrap().state,
        "accepted"
    );
}
#[test]
fn accepting_every_change_through_the_diff_finishes_the_edit() {
    let f = fixture();
    let c = edit_with_two_hunks(&f);
    accept_changes(&f, &c, "a.md", "ONE\nmiddle\nTWO\n");
    let c = reread(&f, &c);
    accept_changes(&f, &c, "b.md", "OTHER\n");
    let c = reread(&f, &c);
    assert!(changed_paths(&c).is_empty());
    assert_eq!(decode::<Checkpoint>(&c).unwrap().state, "accepted");
}
#[test]
fn a_file_level_acceptance_can_finish_a_partly_accepted_file() {
    let f = fixture();
    let c = edit_with_two_hunks(&f);
    accept_changes(&f, &c, "a.md", "ONE\nmiddle\ntwo\n");
    let c = reread(&f, &c);
    let applied = mutation(
        &f,
        ProjectAction::Apply {
            checkpoint_id: c.id.clone(),
            paths: vec!["a.md".into(), "b.md".into()],
            expected_revision: c.revision,
        },
    );
    assert_eq!(
        fs::read_to_string(f.root.join("a.md")).unwrap(),
        "ONE\nmiddle\nTWO\n"
    );
    assert_eq!(fs::read_to_string(f.root.join("b.md")).unwrap(), "OTHER\n");
    // Undoing it returns to the partly accepted file, not the original.
    mutation(
        &f,
        ProjectAction::Undo {
            application_id: applied.id,
        },
    );
    assert_eq!(
        fs::read_to_string(f.root.join("a.md")).unwrap(),
        "ONE\nmiddle\ntwo\n"
    );
    assert_eq!(
        decode::<Checkpoint>(&reread(&f, &c)).unwrap().state,
        "review"
    );
}
#[test]
fn external_changes_are_refused_after_a_partial_acceptance() {
    let f = fixture();
    let c = edit_with_two_hunks(&f);
    fs::write(f.root.join("a.md"), "edited elsewhere\n").unwrap();
    let refused = tasks::accept_changes(
        &f.store,
        &f.ws,
        &c.id,
        "a.md",
        "ONE\nmiddle\ntwo\n",
        c.revision,
    )
    .unwrap_err();
    assert!(refused.message.contains("External change"));
    assert_eq!(
        fs::read_to_string(f.root.join("a.md")).unwrap(),
        "edited elsewhere\n"
    );
    assert_eq!(reread(&f, &c).revision, c.revision);

    fs::write(f.root.join("a.md"), "one\nmiddle\ntwo\n").unwrap();
    accept_changes(&f, &c, "a.md", "ONE\nmiddle\ntwo\n");
    let c = reread(&f, &c);
    fs::write(f.root.join("a.md"), "edited elsewhere\n").unwrap();
    for error in [
        tasks::accept_changes(
            &f.store,
            &f.ws,
            &c.id,
            "a.md",
            "ONE\nmiddle\nTWO\n",
            c.revision,
        ),
        tasks::apply(&f.store, &f.ws, &c.id, vec!["a.md".into()], c.revision),
    ] {
        assert!(error.unwrap_err().message.contains("External change"));
    }
    assert_eq!(
        fs::read_to_string(f.root.join("a.md")).unwrap(),
        "edited elsewhere\n"
    );
}
#[test]
fn undoing_accepted_changes_restores_the_file_and_the_diff_in_order() {
    let f = fixture();
    let c = edit_with_two_hunks(&f);
    let original_base = decode::<Checkpoint>(&c).unwrap().base["a.md"].clone();
    let first = accept_changes(&f, &c, "a.md", "ONE\nmiddle\ntwo\n");
    let c = reread(&f, &c);
    let second = accept_changes(&f, &c, "a.md", "ONE\nmiddle\nTWO\n");

    // The later acceptance is in the way of the earlier one.
    assert!(tasks::undo(&f.store, &f.ws, &first.id).is_err());
    mutation(
        &f,
        ProjectAction::Undo {
            application_id: second.id,
        },
    );
    assert_eq!(
        fs::read_to_string(f.root.join("a.md")).unwrap(),
        "ONE\nmiddle\ntwo\n"
    );
    mutation(
        &f,
        ProjectAction::Undo {
            application_id: first.id,
        },
    );
    assert_eq!(
        fs::read_to_string(f.root.join("a.md")).unwrap(),
        "one\nmiddle\ntwo\n"
    );
    let c = reread(&f, &c);
    let body: Checkpoint = decode(&c).unwrap();
    assert_eq!(body.base["a.md"].hash, original_base.hash);
    assert_eq!(body.base["a.md"].size, original_base.size);

    // Undoing left nothing behind that blocks a fresh acceptance.
    mutation(
        &f,
        ProjectAction::Apply {
            checkpoint_id: c.id.clone(),
            paths: vec!["a.md".into(), "b.md".into()],
            expected_revision: c.revision,
        },
    );
    assert_eq!(
        fs::read_to_string(f.root.join("a.md")).unwrap(),
        "ONE\nmiddle\nTWO\n"
    );
}
#[test]
fn undoing_the_last_change_reopens_an_edit_finished_through_the_diff() {
    let f = fixture();
    let c = edit_with_two_hunks(&f);
    accept_changes(&f, &c, "b.md", "OTHER\n");
    let c = reread(&f, &c);
    let last = accept_changes(&f, &c, "a.md", "ONE\nmiddle\nTWO\n");
    let c = reread(&f, &c);
    assert_eq!(decode::<Checkpoint>(&c).unwrap().state, "accepted");
    mutation(
        &f,
        ProjectAction::Undo {
            application_id: last.id,
        },
    );
    let c = reread(&f, &c);
    assert_eq!(decode::<Checkpoint>(&c).unwrap().state, "review");
    assert_eq!(changed_paths(&c), ["a.md"]);
}
#[test]
fn accepted_changes_leave_the_rest_of_the_edit_open_to_discard_or_continue() {
    let f = fixture();
    let c = edit_with_two_hunks(&f);
    accept_changes(&f, &c, "a.md", "ONE\nmiddle\ntwo\n");
    let c = reread(&f, &c);
    assert!(session_task_root(&f.store, &f.ws, &c.id).is_ok());
    let discarded = mutation(
        &f,
        ProjectAction::Reject {
            checkpoint_id: c.id.clone(),
        },
    );
    assert_eq!(decode::<Checkpoint>(&discarded).unwrap().state, "rejected");
    assert_eq!(
        fs::read_to_string(f.root.join("a.md")).unwrap(),
        "ONE\nmiddle\ntwo\n"
    );
}
#[test]
fn an_interrupted_partial_acceptance_blocks_the_edit_until_recovered() {
    let f = fixture();
    let c = edit_with_two_hunks(&f);
    let body: Checkpoint = decode(&c).unwrap();
    let before = body.base["a.md"].hash.clone();
    let after = blob(&f.store, &f.ws, b"ONE\nmiddle\ntwo\n", "test").unwrap();
    let a = Application {
        checkpoint_id: c.id.clone(),
        root_identity: body.root_identity.clone(),
        state: "applying".into(),
        files: vec![AppliedFile {
            path: "a.md".into(),
            before,
            after: Some(after),
            before_executable: false,
            after_executable: false,
            claim: "crashed-0".into(),
            state: "pending".into(),
        }],
        direction: "accept_changes".into(),
        error: None,
        checks_valid: false,
    };
    put(&f.store, &f.ws, "crashed", "application", 0, &a).unwrap();
    assert!(tasks::accept_changes(
        &f.store,
        &f.ws,
        &c.id,
        "a.md",
        "ONE\nmiddle\ntwo\n",
        c.revision
    )
    .is_err());
    assert!(tasks::apply(&f.store, &f.ws, &c.id, vec!["b.md".into()], c.revision).is_err());
    tasks::recover(&f.store, &f.ws, "crashed").unwrap();
    accept_changes(&f, &reread(&f, &c), "a.md", "ONE\nmiddle\ntwo\n");
}
#[test]
fn partial_acceptance_refuses_stale_and_unchanged_requests() {
    let f = fixture();
    let c = edit_with_two_hunks(&f);
    let accept = |path: &str, content: &str, revision: i64| {
        tasks::accept_changes(&f.store, &f.ws, &c.id, path, content, revision)
            .unwrap_err()
            .message
    };
    assert!(accept("a.md", "x\n", c.revision + 1).contains("refresh"));
    assert!(accept("new.md", "x\n", c.revision).contains("changed file"));
    assert!(accept("a.md", "one\nmiddle\ntwo\n", c.revision).contains("Select a change"));
}

#[test]
fn an_acceptance_stopped_before_its_edit_was_updated_points_at_undo() {
    let f = fixture();
    let c = edit_with_two_hunks(&f);
    let applied = accept_changes(&f, &c, "a.md", "ONE\nmiddle\ntwo\n");
    // The state a crash leaves after the file and journal, before the edit.
    let current = reread(&f, &c);
    let mut stopped: Checkpoint = decode(&current).unwrap();
    let before: Checkpoint = decode(&c).unwrap();
    stopped.base = before.base;
    stopped.limitations = before.limitations;
    let c = put(
        &f.store,
        &f.ws,
        &c.id,
        "checkpoint",
        current.revision,
        &stopped,
    )
    .unwrap();

    let attempt = |f: &Fixture, c: &ProjectRecord| {
        mutate(
            &f.store,
            ProjectMutation {
                workspace_id: f.ws.clone(),
                operation_id: id("test").unwrap(),
                action: ProjectAction::AcceptChanges {
                    checkpoint_id: c.id.clone(),
                    path: "a.md".into(),
                    content: "ONE\nmiddle\nTWO\n".into(),
                    expected_revision: c.revision,
                },
            },
        )
    };
    let message = attempt(&f, &c).unwrap_err().message;
    assert!(message.contains("was interrupted"), "{message}");
    assert!(message.contains("Undo"), "{message}");
    let message = mutate(
        &f.store,
        ProjectMutation {
            workspace_id: f.ws.clone(),
            operation_id: id("test").unwrap(),
            action: ProjectAction::Apply {
                checkpoint_id: c.id.clone(),
                paths: vec!["a.md".into()],
                expected_revision: c.revision,
            },
        },
    )
    .unwrap_err()
    .message;
    assert!(message.contains("was interrupted"), "{message}");

    mutation(
        &f,
        ProjectAction::Undo {
            application_id: applied.id,
        },
    );
    let c = reread(&f, &c);
    attempt(&f, &c).unwrap();
    assert_eq!(
        fs::read_to_string(f.root.join("a.md")).unwrap(),
        "ONE\nmiddle\nTWO\n"
    );
}

/// An edit of the introduction waits for review while a pull changes `pulled`
/// into the folder's copy of the same file.
fn edit_then_pull(f: &Fixture, pulled: &str) -> (ProjectRecord, PathBuf) {
    fs::write(f.root.join("paper.tex"), "intro\n\nmethods\n\nresults\n").unwrap();
    let c = copy(f, &["paper.tex"]);
    let task = PathBuf::from(decode::<Checkpoint>(&c).unwrap().task_root);
    fs::write(task.join("paper.tex"), "INTRO\n\nmethods\n\nresults\n").unwrap();
    let c = capture(f, &c);
    fs::write(f.root.join("paper.tex"), pulled).unwrap();
    (c, task)
}
fn bring_up_to_date(f: &Fixture, c: &ProjectRecord) -> serde_json::Value {
    mutate(
        &f.store,
        ProjectMutation {
            workspace_id: f.ws.clone(),
            operation_id: id("test").unwrap(),
            action: ProjectAction::BringUpToDate {
                checkpoint_id: c.id.clone(),
                expected_revision: c.revision,
            },
        },
    )
    .unwrap()
}
#[test]
fn a_pull_that_changed_other_lines_merges_into_the_edit_for_review() {
    let f = fixture();
    let (c, task) = edit_then_pull(&f, "intro\n\nmethods\n\nRESULTS\n");
    let refused = tasks::apply(&f.store, &f.ws, &c.id, vec!["paper.tex".into()], c.revision);
    assert!(refused.unwrap_err().message.contains("External change"));

    let update = bring_up_to_date(&f, &c);
    assert_eq!(update["conflicts"], serde_json::json!([]));
    let updated: ProjectRecord = serde_json::from_value(update).unwrap();
    assert!(updated.revision > c.revision);
    // The merge is a proposal against the folder's file; the folder is untouched.
    assert_eq!(
        fs::read_to_string(f.root.join("paper.tex")).unwrap(),
        "intro\n\nmethods\n\nRESULTS\n"
    );
    let body: Checkpoint = decode(&updated).unwrap();
    let text =
        |entry: &FileEntry| blob_read(&f.store, &f.ws, entry.hash.as_deref().unwrap()).unwrap();
    assert_eq!(
        text(&body.base["paper.tex"]),
        b"intro\n\nmethods\n\nRESULTS\n"
    );
    assert_eq!(
        text(&body.proposed["paper.tex"]),
        b"INTRO\n\nmethods\n\nRESULTS\n"
    );
    assert!(body
        .limitations
        .iter()
        .any(|l| l.contains("brought up to date")));
    // The edit's copy holds the merge too, so checking for changes keeps it.
    assert_eq!(
        fs::read_to_string(task.join("paper.tex")).unwrap(),
        "INTRO\n\nmethods\n\nRESULTS\n"
    );
    let recaptured = capture(&f, &updated);
    assert_eq!(
        decode::<Checkpoint>(&recaptured).unwrap().proposed["paper.tex"].hash,
        body.proposed["paper.tex"].hash
    );

    mutation(
        &f,
        ProjectAction::Apply {
            checkpoint_id: c.id.clone(),
            paths: vec!["paper.tex".into()],
            expected_revision: recaptured.revision,
        },
    );
    assert_eq!(
        fs::read_to_string(f.root.join("paper.tex")).unwrap(),
        "INTRO\n\nmethods\n\nRESULTS\n"
    );
}
#[test]
fn a_pull_that_changed_the_same_lines_shows_the_overlap_and_changes_nothing() {
    let f = fixture();
    let (c, task) = edit_then_pull(&f, "Introduction\n\nmethods\n\nresults\n");

    let update = bring_up_to_date(&f, &c);
    assert_eq!(
        update["conflicts"],
        serde_json::json!([{
            "path": "paper.tex",
            "conflicts": [{ "folder": "Introduction\n", "edit": "INTRO\n" }],
        }])
    );
    assert_eq!(update["revision"], c.revision);
    assert_eq!(reread(&f, &c).revision, c.revision);
    assert_eq!(
        fs::read_to_string(f.root.join("paper.tex")).unwrap(),
        "Introduction\n\nmethods\n\nresults\n"
    );
    assert_eq!(
        fs::read_to_string(task.join("paper.tex")).unwrap(),
        "INTRO\n\nmethods\n\nresults\n"
    );
}

#[test]
fn interrupted_private_copy_update_resumes_after_the_files_land() {
    let f = fixture();
    let (c, task) = edit_then_pull(&f, "intro\n\nmethods\n\nRESULTS\n");
    f.store.connection().unwrap().execute_batch("CREATE TRIGGER interrupt_update BEFORE DELETE ON project_copy_updates BEGIN SELECT RAISE(ABORT,'interrupted checkpoint write'); END;").unwrap();
    assert!(tasks::bring_up_to_date(&f.store, &f.ws, &c.id, c.revision).is_err());
    assert_eq!(
        fs::read_to_string(task.join("paper.tex")).unwrap(),
        "INTRO\n\nmethods\n\nRESULTS\n"
    );
    assert_eq!(
        record(&f.store, &f.ws, &c.id, "checkpoint")
            .unwrap()
            .revision,
        c.revision
    );
    f.store
        .connection()
        .unwrap()
        .execute_batch("DROP TRIGGER interrupt_update")
        .unwrap();
    let update = tasks::bring_up_to_date(&f.store, &f.ws, &c.id, c.revision).unwrap();
    assert_eq!(update.record.revision, c.revision + 1);
    assert_eq!(
        f.store
            .connection()
            .unwrap()
            .query_row("SELECT COUNT(*) FROM project_copy_updates", [], |r| r
                .get::<_, i64>(0))
            .unwrap(),
        0
    );
}

/// An edit of two files. `a.tex` is accepted, `paper.tex` changed in the folder
/// since, and bringing that up to date stopped after its file landed.
fn interrupted_after_accepting(f: &Fixture) -> (ProjectRecord, ProjectRecord, PathBuf) {
    for path in ["a.tex", "paper.tex"] {
        fs::write(f.root.join(path), "intro\n\nmethods\n\nresults\n").unwrap();
    }
    let c = copy(f, &["a.tex", "paper.tex"]);
    let task = PathBuf::from(decode::<Checkpoint>(&c).unwrap().task_root);
    for path in ["a.tex", "paper.tex"] {
        fs::write(task.join(path), "INTRO\n\nmethods\n\nresults\n").unwrap();
    }
    let c = capture(f, &c);
    let accepted = tasks::apply(&f.store, &f.ws, &c.id, vec!["a.tex".into()], c.revision).unwrap();
    fs::write(f.root.join("paper.tex"), "intro\n\nmethods\n\nRESULTS\n").unwrap();
    let c = reread(f, &c);
    let connection = f.store.connection().unwrap();
    connection.execute_batch("CREATE TRIGGER interrupt_update BEFORE DELETE ON project_copy_updates BEGIN SELECT RAISE(ABORT,'interrupted'); END;").unwrap();
    assert!(tasks::bring_up_to_date(&f.store, &f.ws, &c.id, c.revision).is_err());
    connection
        .execute_batch("DROP TRIGGER interrupt_update")
        .unwrap();
    (c, accepted, task)
}
fn pending_updates(f: &Fixture) -> i64 {
    f.store
        .connection()
        .unwrap()
        .query_row("SELECT COUNT(*) FROM project_copy_updates", [], |r| {
            r.get(0)
        })
        .unwrap()
}

#[test]
fn an_interrupted_update_resumes_after_an_accepted_file_is_undone() {
    let f = fixture();
    let (c, accepted, task) = interrupted_after_accepting(&f);
    mutation(
        &f,
        ProjectAction::Undo {
            application_id: accepted.id,
        },
    );
    let c = reread(&f, &c);
    let update = bring_up_to_date(&f, &c);
    assert_eq!(update["conflicts"], serde_json::json!([]));
    assert_eq!(pending_updates(&f), 0);
    prepare_backup(&f.store).unwrap();
    let c = reread(&f, &c);
    let merged = "INTRO\n\nmethods\n\nRESULTS\n";
    assert_eq!(fs::read_to_string(task.join("paper.tex")).unwrap(), merged);
    let both = vec!["a.tex".into(), "paper.tex".into()];
    tasks::apply(&f.store, &f.ws, &c.id, both, c.revision).unwrap();
    assert_eq!(
        fs::read_to_string(f.root.join("a.tex")).unwrap(),
        "INTRO\n\nmethods\n\nresults\n"
    );
    assert_eq!(
        fs::read_to_string(f.root.join("paper.tex")).unwrap(),
        merged
    );
}

#[test]
fn an_edit_whose_update_cannot_finish_can_still_be_discarded() {
    for copy_is_gone in [false, true] {
        let f = fixture();
        let (c, _, task) = interrupted_after_accepting(&f);
        // The update no longer matches the edit, and stopped with the file of the
        // copy set aside and nothing in its place.
        let connection = f.store.connection().unwrap();
        connection
            .execute("UPDATE project_copy_updates SET revision=revision-1", [])
            .unwrap();
        let claim: String = connection
            .query_row(
                "SELECT json_extract(files_json,'$[0].claim') FROM project_copy_updates",
                [],
                |r| r.get(0),
            )
            .unwrap();
        let set_aside = task.join(format!(".pipeline-apply-{claim}"));
        fs::rename(task.join("paper.tex"), &set_aside).unwrap();
        if copy_is_gone {
            fs::remove_dir_all(&task).unwrap();
        }
        let refused = tasks::bring_up_to_date(&f.store, &f.ws, &c.id, c.revision).err();
        assert!(refused.unwrap().message.contains("Discard the edit"));
        assert!(prepare_backup(&f.store).is_err());

        let discarded = mutation(
            &f,
            ProjectAction::Reject {
                checkpoint_id: c.id.clone(),
            },
        );
        assert_eq!(discarded.body["state"], "rejected");
        assert_eq!(pending_updates(&f), 0);
        assert!(!set_aside.exists());
        assert_eq!(task.join("paper.tex").exists(), !copy_is_gone);
        prepare_backup(&f.store).unwrap();
    }
}

#[test]
fn a_second_file_failure_can_resume_after_reopening_the_private_copy() {
    let f = fixture();
    for path in ["a.do", "b.do"] {
        fs::write(f.root.join(path), format!("{path}\n\ninput\n\nresult\n")).unwrap();
    }
    let c = copy(&f, &["a.do", "b.do"]);
    let task = PathBuf::from(decode::<Checkpoint>(&c).unwrap().task_root);
    for path in ["a.do", "b.do"] {
        fs::write(task.join(path), format!("{path}\n\nINPUT\n\nresult\n")).unwrap();
        fs::write(f.root.join(path), format!("{path}\n\ninput\n\nRESULT\n")).unwrap();
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(task.join("a.do"), fs::Permissions::from_mode(0o755)).unwrap();
    }
    let c = capture(&f, &c);
    // Make the second merged blob temporarily unavailable, after both are staged.
    let second = b"b.do\n\nINPUT\n\nRESULT\n";
    let digest = hash(second);
    f.store.connection().unwrap().execute_batch(&format!("CREATE TRIGGER unavailable_second AFTER INSERT ON project_copy_updates BEGIN DELETE FROM artifacts WHERE content_hash='{digest}'; END;")).unwrap();
    assert!(tasks::bring_up_to_date(&f.store, &f.ws, &c.id, c.revision).is_err());
    assert_eq!(
        fs::read(task.join("a.do")).unwrap(),
        b"a.do\n\nINPUT\n\nRESULT\n"
    );
    assert_eq!(
        fs::read(task.join("b.do")).unwrap(),
        b"b.do\n\nINPUT\n\nresult\n"
    );
    let reopened = Store::open_at(f.store.root_path()).unwrap();
    blob(&reopened, &f.ws, second, &c.id).unwrap();
    fs::write(task.join("b.do"), "hand edit").unwrap();
    let err = tasks::bring_up_to_date(&reopened, &f.ws, &c.id, c.revision).unwrap_err();
    assert!(err.message.contains("separate edit"));
    assert_eq!(fs::read(task.join("b.do")).unwrap(), b"hand edit");
    fs::write(task.join("b.do"), "b.do\n\nINPUT\n\nresult\n").unwrap();
    let update = tasks::bring_up_to_date(&reopened, &f.ws, &c.id, c.revision).unwrap();
    let checkpoint: Checkpoint = decode(&update.record).unwrap();
    for path in ["a.do", "b.do"] {
        let saved = fs::read(task.join(path)).unwrap();
        assert_eq!(saved, format!("{path}\n\nINPUT\n\nRESULT\n").as_bytes());
        assert_eq!(checkpoint.proposed[path].hash, Some(hash(&saved)));
        assert_eq!(
            checkpoint.base[path].hash,
            Some(hash(fs::read(f.root.join(path)).unwrap()))
        );
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert!(checkpoint.proposed["a.do"].executable);
        assert_ne!(
            fs::metadata(task.join("a.do"))
                .unwrap()
                .permissions()
                .mode()
                & 0o111,
            0
        );
    }
}

#[test]
fn locking_after_capture_refuses_both_full_and_partial_acceptance() {
    let f = fixture();
    let c = edit_with_two_hunks(&f);
    agent_locks::set(&f.store, &f.ws, "a.md", true).unwrap();
    for result in [
        tasks::apply(&f.store, &f.ws, &c.id, vec!["a.md".into()], c.revision),
        tasks::accept_changes(
            &f.store,
            &f.ws,
            &c.id,
            "a.md",
            "ONE\nmiddle\ntwo\n",
            c.revision,
        ),
    ] {
        assert!(result.unwrap_err().message.contains("locked"));
    }
    assert_eq!(
        fs::read_to_string(f.root.join("a.md")).unwrap(),
        "one\nmiddle\ntwo\n"
    );
    assert_eq!(reread(&f, &c).revision, c.revision);
}

#[test]
fn application_writes_one_manifest_and_one_completion_for_many_files() {
    let f = fixture();
    let files: Vec<_> = (0..12).map(|i| format!("part-{i}.tex")).collect();
    for path in &files {
        fs::write(f.root.join(path), "before").unwrap();
    }
    let c = copy(&f, &files.iter().map(String::as_str).collect::<Vec<_>>());
    let task = PathBuf::from(decode::<Checkpoint>(&c).unwrap().task_root);
    for path in &files {
        fs::write(task.join(path), "after").unwrap();
    }
    let c = capture(&f, &c);
    let applied = tasks::apply(&f.store, &f.ws, &c.id, files.clone(), c.revision).unwrap();
    assert_eq!(applied.revision, 2);
    for path in &files {
        assert_eq!(fs::read_to_string(f.root.join(path)).unwrap(), "after");
    }
    tasks::undo(&f.store, &f.ws, &applied.id).unwrap();
    for path in files {
        assert_eq!(fs::read_to_string(f.root.join(path)).unwrap(), "before");
    }
}

#[test]
fn last_file_conflict_does_not_publish_staged_merges() {
    let f = fixture();
    let paths = ["a.tex", "b.tex", "c.tex"];
    for path in paths {
        fs::write(f.root.join(path), "intro\n\nmiddle\n\nresult\n").unwrap();
    }
    let c = copy(&f, &paths);
    let task = PathBuf::from(decode::<Checkpoint>(&c).unwrap().task_root);
    let proposal = "INTRO\n\nmiddle\n\nresult\n";
    for path in paths {
        fs::write(task.join(path), proposal).unwrap();
        fs::write(
            f.root.join(path),
            if path == "c.tex" {
                "other\n\nmiddle\n\nresult\n"
            } else {
                "intro\n\nmiddle\n\nRESULT\n"
            },
        )
        .unwrap();
    }
    let c = capture(&f, &c);
    let update = tasks::bring_up_to_date(&f.store, &f.ws, &c.id, c.revision).unwrap();
    assert_eq!(update.conflicts[0].path, "c.tex");
    assert_eq!(update.record.revision, c.revision);
    for path in paths {
        assert_eq!(fs::read_to_string(task.join(path)).unwrap(), proposal);
    }
}
