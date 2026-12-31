use super::super::test_support::*;
use super::super::{
    assistant_files, preview_conversation_file, put, save_conversation_file, ConversationFileSave,
    MAX_FILES,
};
use super::super::{record, records};
use super::*;
use std::fs;
fn session(f: &Fixture, mode: &str) -> String {
    let session = f
        .store
        .create_session(crate::workbench::store::CreateSessionRequest {
            workspace_id: Some(f.ws.clone()),
            title: "Paper chat".into(),
            operation_id: id("session").unwrap(),
        })
        .unwrap()
        .record;
    f.store
        .update_session(crate::workbench::store::UpdateSessionRequest {
            overrides: Some(json!({"mode":mode,"runtime":"openai-api","model":"fixture"})),
            draft: Some("Keep my draft".into()),
            ..crate::workbench::store::UpdateSessionRequest::at(
                session.id.clone(),
                session.revision,
                id("edit").unwrap(),
            )
        })
        .unwrap();
    session.id
}
#[test]
fn ordinary_chat_reuses_copy_and_acceptance_and_undo_preserve_originals() {
    let f = fixture();
    fs::write(f.root.join("paper.md"), "original").unwrap();
    let session = session(&f, "edit");
    prepare(&f.store, &session).unwrap();
    let snapshot = f.store.session_snapshot(&session).unwrap();
    assert_eq!(snapshot.session.draft, "Keep my draft");
    assert_eq!(snapshot.session.overrides["model"], "fixture");
    let cp = snapshot.session.overrides["projectCheckpointId"]
        .as_str()
        .unwrap();
    let root = f.store.runtime_root(&session).unwrap();
    fs::write(root.join("paper.md"), "revised").unwrap();
    fs::write(root.join("new.md"), "new").unwrap();
    let file = preview_conversation_file(&f.store, &session, "paper.md").unwrap();
    save_conversation_file(
        &f.store,
        ConversationFileSave {
            session_id: session.clone(),
            path: file.path,
            scope_root: file.scope_root.unwrap(),
            expected_hash: file.hash,
            content: "researcher revision".into(),
        },
    )
    .unwrap();
    prepare(&f.store, &session).unwrap();
    assert_eq!(f.store.runtime_root(&session).unwrap(), root);
    assistant_files::capture_session(&f.store, &session).unwrap();
    assert_eq!(
        fs::read_to_string(f.root.join("paper.md")).unwrap(),
        "original"
    );
    let captured = record(&f.store, &f.ws, cp, "checkpoint").unwrap();
    let app = tasks::apply(
        &f.store,
        &f.ws,
        cp,
        vec!["paper.md".into(), "new.md".into()],
        captured.revision,
    )
    .unwrap();
    assert_eq!(
        fs::read_to_string(f.root.join("paper.md")).unwrap(),
        "researcher revision"
    );
    tasks::undo(&f.store, &f.ws, &app.id).unwrap();
    assert_eq!(
        fs::read_to_string(f.root.join("paper.md")).unwrap(),
        "original"
    );
    assert!(!f.root.join("new.md").exists());
}
#[test]
fn inspect_stays_in_project_and_accepted_copy_is_replaced_next_turn() {
    let f = fixture();
    fs::write(f.root.join("paper.md"), "original").unwrap();
    let inspect = session(&f, "inspect");
    prepare(&f.store, &inspect).unwrap();
    assert_eq!(
        f.store.runtime_root(&inspect).unwrap(),
        f.root.canonicalize().unwrap()
    );
    let edit = session(&f, "edit");
    prepare(&f.store, &edit).unwrap();
    let root = f.store.runtime_root(&edit).unwrap();
    let cp = f.store.session_snapshot(&edit).unwrap().session.overrides["projectCheckpointId"]
        .as_str()
        .unwrap()
        .to_owned();
    tasks::reject(&f.store, &f.ws, &cp).unwrap();
    prepare(&f.store, &edit).unwrap();
    assert_ne!(f.store.runtime_root(&edit).unwrap(), root);
}
fn working_copy(f: &Fixture, session: &str) -> (String, PathBuf) {
    prepare(&f.store, session).unwrap();
    let cp = f.store.session_snapshot(session).unwrap().session.overrides["projectCheckpointId"]
        .as_str()
        .unwrap()
        .to_owned();
    (cp, f.store.runtime_root(session).unwrap())
}
#[test]
fn the_next_turn_removes_a_settled_copy_and_undo_still_works() {
    let f = fixture();
    fs::write(f.root.join("paper.md"), "original").unwrap();
    let session = session(&f, "edit");
    let (cp, root) = working_copy(&f, &session);
    fs::write(root.join("paper.md"), "revised").unwrap();
    assistant_files::capture_session(&f.store, &session).unwrap();
    let captured = record(&f.store, &f.ws, &cp, "checkpoint").unwrap();
    let app = tasks::apply(
        &f.store,
        &f.ws,
        &cp,
        vec!["paper.md".into()],
        captured.revision,
    )
    .unwrap();
    assert!(root.exists(), "kept until the conversation moves on");
    let (next, next_root) = working_copy(&f, &session);
    assert_ne!(next, cp);
    assert!(!root.exists());
    assert!(next_root.exists());
    tasks::undo(&f.store, &f.ws, &app.id).unwrap();
    assert_eq!(
        fs::read_to_string(f.root.join("paper.md")).unwrap(),
        "original"
    );
    // With no folder left, Undo finishes the edit instead of reopening it.
    let undone = record(&f.store, &f.ws, &cp, "checkpoint").unwrap();
    assert_eq!(undone.body["state"], "undone");
    assert!(session_task_root(&f.store, &f.ws, &cp).is_err());
    assert!(tasks::apply(
        &f.store,
        &f.ws,
        &cp,
        vec!["paper.md".into()],
        undone.revision
    )
    .is_err());
    assert_eq!(
        fs::read_to_string(f.root.join("paper.md")).unwrap(),
        "original"
    );
}
#[test]
fn a_reviewable_edit_whose_copy_vanished_says_so_plainly() {
    let f = fixture();
    fs::write(f.root.join("paper.md"), "original").unwrap();
    let session = session(&f, "edit");
    let (cp, root) = working_copy(&f, &session);
    fs::remove_dir_all(&root).unwrap();
    let error = session_task_root(&f.store, &f.ws, &cp).unwrap_err();
    assert!(
        error.message.contains("The edit’s copy is missing"),
        "{error:?}"
    );
}
#[test]
fn a_copy_from_an_earlier_build_still_settles_with_a_generated_file_in_it() {
    let f = fixture();
    fs::write(f.root.join("paper.md"), "original").unwrap();
    let session = session(&f, "edit");
    let (cp, root) = working_copy(&f, &session);
    // Earlier builds copied Pipeline's generated inputs with everything else.
    let generated = ".pipeline-workbench/generated/a/plot.py";
    let saved = record(&f.store, &f.ws, &cp, "checkpoint").unwrap();
    let mut body: Checkpoint = decode(&saved).unwrap();
    let entry = body.base["paper.md"].clone();
    body.base.insert(generated.to_string(), entry);
    put(&f.store, &f.ws, &cp, "checkpoint", saved.revision, &body).unwrap();

    fs::write(root.join("paper.md"), "revised").unwrap();
    assistant_files::capture_session(&f.store, &session).unwrap();
    let captured = record(&f.store, &f.ws, &cp, "checkpoint").unwrap();
    // Selecting every change must not reach a file nothing can read.
    tasks::apply(
        &f.store,
        &f.ws,
        &cp,
        vec!["paper.md".into()],
        captured.revision,
    )
    .unwrap();
    let settled: Checkpoint = decode(&record(&f.store, &f.ws, &cp, "checkpoint").unwrap()).unwrap();
    assert_eq!(settled.state, "accepted");
    assert_eq!(
        fs::read_to_string(f.root.join("paper.md")).unwrap(),
        "revised"
    );
}

#[test]
fn files_in_build_and_cache_folders_keep_their_copy() {
    for unseen in [
        "output/target/estimates.csv",
        "table1.out",
        ".cache/results.bin",
        "node_modules/x/y.js",
    ] {
        let f = fixture();
        fs::write(f.root.join("paper.md"), "original").unwrap();
        let session = session(&f, "edit");
        let (cp, root) = working_copy(&f, &session);
        let file = root.join(unseen);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(&file, "work the review never showed").unwrap();
        fs::write(root.join("paper.md"), "revised").unwrap();
        assistant_files::capture_session(&f.store, &session).unwrap();
        let captured = record(&f.store, &f.ws, &cp, "checkpoint").unwrap();
        let body: Checkpoint = decode(&captured).unwrap();
        assert!(!body.proposed.contains_key(unseen), "the review skips it");
        tasks::apply(
            &f.store,
            &f.ws,
            &cp,
            vec!["paper.md".into()],
            captured.revision,
        )
        .unwrap();
        let (next, _) = working_copy(&f, &session);
        assert_ne!(next, cp);
        assert_eq!(
            fs::read_to_string(&file).unwrap(),
            "work the review never showed",
            "{unseen}"
        );
    }
}
#[test]
fn a_discarded_copy_goes_but_undo_can_return_before_the_next_turn() {
    let f = fixture();
    fs::write(f.root.join("paper.md"), "original").unwrap();
    let session = session(&f, "edit");
    let (cp, root) = working_copy(&f, &session);
    fs::write(root.join("paper.md"), "revised").unwrap();
    assistant_files::capture_session(&f.store, &session).unwrap();
    let captured = record(&f.store, &f.ws, &cp, "checkpoint").unwrap();
    let app = tasks::apply(
        &f.store,
        &f.ws,
        &cp,
        vec!["paper.md".into()],
        captured.revision,
    )
    .unwrap();
    tasks::undo(&f.store, &f.ws, &app.id).unwrap();
    // Undo reopened the edit, so its copy is still the conversation's.
    assert_eq!(working_copy(&f, &session), (cp.clone(), root.clone()));
    tasks::reject(&f.store, &f.ws, &cp).unwrap();
    working_copy(&f, &session);
    assert!(!root.exists());
}
#[test]
fn unaccepted_edits_keep_their_copy() {
    let f = fixture();
    fs::write(f.root.join("a.md"), "a").unwrap();
    fs::write(f.root.join("b.md"), "b").unwrap();
    // Part of the edit was never accepted, so it stays the conversation's.
    let partial = session(&f, "edit");
    let (cp, root) = working_copy(&f, &partial);
    fs::write(root.join("a.md"), "a2").unwrap();
    fs::write(root.join("b.md"), "b2").unwrap();
    assistant_files::capture_session(&f.store, &partial).unwrap();
    let captured = record(&f.store, &f.ws, &cp, "checkpoint").unwrap();
    tasks::apply(&f.store, &f.ws, &cp, vec!["a.md".into()], captured.revision).unwrap();
    assert_eq!(working_copy(&f, &partial), (cp, root.clone()));
    assert_eq!(fs::read_to_string(root.join("b.md")).unwrap(), "b2");
    // Nobody has reviewed what changed after the last capture.
    let unreviewed = session(&f, "edit");
    let (cp, root) = working_copy(&f, &unreviewed);
    assistant_files::capture_session(&f.store, &unreviewed).unwrap();
    fs::write(root.join("b.md"), "written after review").unwrap();
    tasks::reject(&f.store, &f.ws, &cp).unwrap();
    working_copy(&f, &unreviewed);
    assert_eq!(
        fs::read_to_string(root.join("b.md")).unwrap(),
        "written after review"
    );
    let never_captured = session(&f, "edit");
    let (cp, root) = working_copy(&f, &never_captured);
    fs::write(root.join("new.md"), "never reviewed").unwrap();
    tasks::reject(&f.store, &f.ws, &cp).unwrap();
    working_copy(&f, &never_captured);
    assert!(root.join("new.md").exists());
}
#[test]
fn a_copy_another_conversation_is_bound_to_stays() {
    let f = fixture();
    fs::write(f.root.join("paper.md"), "original").unwrap();
    let first = session(&f, "edit");
    let (cp, root) = working_copy(&f, &first);
    let other = session(&f, "edit");
    let current = f.store.session_snapshot(&other).unwrap().session;
    f.store
        .update_session(crate::workbench::store::UpdateSessionRequest {
            overrides: Some(json!({"mode":"edit","projectCheckpointId":cp})),
            ..crate::workbench::store::UpdateSessionRequest::at(
                other,
                current.revision,
                id("bind").unwrap(),
            )
        })
        .unwrap();
    tasks::reject(&f.store, &f.ws, &cp).unwrap();
    working_copy(&f, &first);
    assert!(root.exists());
}
fn open_tasks(f: &Fixture) -> Vec<String> {
    let mut open: Vec<String> = records(&f.store, &f.ws, "task")
        .unwrap()
        .into_iter()
        .filter(|t| t.body["status"] == "open")
        .map(|t| t.body["objective"].as_str().unwrap().to_owned())
        .collect();
    open.sort();
    open
}
fn task_status(f: &Fixture, cp: &str) -> String {
    let checkpoint = record(&f.store, &f.ws, cp, "checkpoint").unwrap();
    let task = checkpoint.body["taskId"].as_str().unwrap();
    record(&f.store, &f.ws, task, "task").unwrap().body["status"]
        .as_str()
        .unwrap()
        .to_owned()
}
#[test]
fn a_conversation_task_follows_its_edit_and_leaves_the_researchers_tasks_alone() {
    let f = fixture();
    fs::write(f.root.join("paper.md"), "original").unwrap();
    let mine =
        tasks::create_task(&f.store, &f.ws, "Draft intro".into(), None, vec![], vec![]).unwrap();
    let manual =
        tasks::checkpoint(&f.store, &f.ws, &mine.id, vec!["paper.md".into()], "copy").unwrap();
    tasks::reject(&f.store, &f.ws, &manual.id).unwrap();
    let session = session(&f, "edit");
    let (cp, root) = working_copy(&f, &session);
    assert_eq!(open_tasks(&f), ["Conversation: Paper chat", "Draft intro"]);
    fs::write(root.join("paper.md"), "revised").unwrap();
    assistant_files::capture_session(&f.store, &session).unwrap();
    let captured = record(&f.store, &f.ws, &cp, "checkpoint").unwrap();
    let app = tasks::apply(
        &f.store,
        &f.ws,
        &cp,
        vec!["paper.md".into()],
        captured.revision,
    )
    .unwrap();
    assert_eq!(task_status(&f, &cp), "completed");
    // Undo while the copy is still there reopens the edit, and its task.
    tasks::undo(&f.store, &f.ws, &app.id).unwrap();
    assert_eq!(task_status(&f, &cp), "open");
    tasks::reject(&f.store, &f.ws, &cp).unwrap();
    assert_eq!(task_status(&f, &cp), "rejected");
    assert_eq!(open_tasks(&f), ["Draft intro"]);
    // The next turn's copy has its own task; the settled one stays closed.
    let (next, _) = working_copy(&f, &session);
    assert_ne!(next, cp);
    assert_eq!(open_tasks(&f), ["Conversation: Paper chat", "Draft intro"]);
}
#[test]
fn only_confirmed_conversation_tasks_are_closed_on_send() {
    let f = fixture();
    fs::write(f.root.join("paper.md"), "original").unwrap();
    // A legacy edit still belongs to the session, but its task predates
    // the automatic flag and won't be settled by reject().
    let (cp, _) = working_copy(&f, &session(&f, "edit"));
    let checkpoint = record(&f.store, &f.ws, &cp, "checkpoint").unwrap();
    let task_id = checkpoint.body["taskId"].as_str().unwrap();
    let mut legacy = record(&f.store, &f.ws, task_id, "task").unwrap();
    legacy.body.as_object_mut().unwrap().remove("automatic");
    put(
        &f.store,
        &f.ws,
        task_id,
        "task",
        legacy.revision,
        &legacy.body,
    )
    .unwrap();
    tasks::reject(&f.store, &f.ws, &cp).unwrap();
    let orphan =
        tasks::create_conversation_task(&f.store, &f.ws, "Conversation: Old chat".into()).unwrap();
    let title = "Conversation: discuss robustness with coauthor";
    tasks::create_task(&f.store, &f.ws, title.into(), None, vec![], vec![]).unwrap();
    assert_eq!(open_tasks(&f).len(), 3);
    prepare(&f.store, &session(&f, "inspect")).unwrap();
    assert_eq!(open_tasks(&f), [title]);
    assert_eq!(task_status(&f, &cp), "rejected");
    assert_eq!(
        record(&f.store, &f.ws, &orphan.id, "task").unwrap().body["status"],
        "rejected"
    );
}
#[test]
fn a_turn_waits_briefly_for_a_scan_and_needs_no_lock_without_a_copy() {
    let f = fixture();
    fs::write(f.root.join("paper.md"), "original").unwrap();
    let held = lock(&f.store, &f.ws).unwrap();
    // An inspect turn has no copy to make, so a running scan cannot stop it.
    prepare(&f.store, &session(&f, "inspect")).unwrap();
    // An edit turn waits for the scan to finish instead of failing.
    let edit = session(&f, "edit");
    let release = std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(300));
        drop(held);
    });
    prepare(&f.store, &edit).unwrap();
    release.join().unwrap();
    assert!(
        f.store.session_snapshot(&edit).unwrap().session.overrides["projectCheckpointId"]
            .is_string()
    );
}
#[test]
fn a_copy_that_cannot_be_made_leaves_no_open_task() {
    let f = fixture();
    fs::write(f.root.join("paper.md"), "original").unwrap();
    // The folder for private copies cannot be created, so the copy fails
    // after its task exists.
    fs::write(f.store.root_path().join("project-copies"), "").unwrap();
    let session = session(&f, "edit");
    for _ in 0..2 {
        assert!(prepare(&f.store, &session).is_err());
    }
    assert!(open_tasks(&f).is_empty());
    assert_eq!(records(&f.store, &f.ws, "task").unwrap().len(), 2);
    assert!(records(&f.store, &f.ws, "checkpoint").unwrap().is_empty());
}
#[test]
fn too_many_files_refuse_a_copy_without_binding_one() {
    let f = fixture();
    for n in 0..=MAX_FILES {
        fs::write(f.root.join(format!("{n}.txt")), "").unwrap();
    }
    let session = session(&f, "edit");
    let error = prepare(&f.store, &session).unwrap_err();
    assert!(error.message.contains("more than 5,000 files"), "{error:?}");
    assert!(f
        .store
        .session_snapshot(&session)
        .unwrap()
        .session
        .overrides["projectCheckpointId"]
        .is_null());
    assert!(records(&f.store, &f.ws, "checkpoint").unwrap().is_empty());
}

#[test]
fn concurrent_project_edits_are_never_overwritten() {
    let f = fixture();
    fs::write(f.root.join("paper.md"), "original").unwrap();
    let session = session(&f, "edit");
    prepare(&f.store, &session).unwrap();
    let snapshot = f.store.session_snapshot(&session).unwrap();
    let cp = snapshot.session.overrides["projectCheckpointId"]
        .as_str()
        .unwrap();
    fs::write(
        f.store.runtime_root(&session).unwrap().join("paper.md"),
        "assistant",
    )
    .unwrap();
    assistant_files::capture_session(&f.store, &session).unwrap();
    fs::write(f.root.join("paper.md"), "researcher").unwrap();
    let record = record(&f.store, &f.ws, cp, "checkpoint").unwrap();
    assert!(tasks::apply(
        &f.store,
        &f.ws,
        cp,
        vec!["paper.md".into()],
        record.revision
    )
    .is_err());
    assert_eq!(
        fs::read_to_string(f.root.join("paper.md")).unwrap(),
        "researcher"
    );
}

#[test]
fn direct_edits_and_manually_scoped_copies_are_preserved() {
    let f = fixture();
    fs::write(f.root.join("paper.md"), "original").unwrap();
    let session = session(&f, "edit");
    let set = |overrides| {
        let current = f.store.session_snapshot(&session).unwrap().session;
        f.store
            .update_session(crate::workbench::store::UpdateSessionRequest {
                overrides: Some(overrides),
                ..crate::workbench::store::UpdateSessionRequest::at(
                    session.clone(),
                    current.revision,
                    id("settings").unwrap(),
                )
            })
            .unwrap();
    };
    set(json!({"mode":"edit","fileMode":"direct"}));
    prepare(&f.store, &session).unwrap();
    assert_eq!(
        f.store.runtime_root(&session).unwrap(),
        f.root.canonicalize().unwrap()
    );
    let cp = copy(&f, &["paper.md"]);
    set(json!({"mode":"edit","projectCheckpointId":cp.id}));
    prepare(&f.store, &session).unwrap();
    assert_eq!(
        f.store
            .session_snapshot(&session)
            .unwrap()
            .session
            .overrides["projectCheckpointId"],
        cp.id
    );
    assert_eq!(records(&f.store, &f.ws, "checkpoint").unwrap().len(), 1);
}
