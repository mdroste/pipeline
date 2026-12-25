//! The review copy an Edit conversation works in, followed through everything
//! that uses it: turns, tools, instructions, acceptance and automations.
use super::super::store::{CreateSessionRequest, UpdateSessionRequest};
use super::test_support::*;
use super::*;
use crate::orchestration::missions::model::Policy;
use crate::workbench::{missions, tasks as bindings};
use std::path::Path;

pub(super) fn chat_with(f: &Fixture, title: &str, overrides: Value) -> String {
    let session = f
        .store
        .create_session(CreateSessionRequest {
            workspace_id: Some(f.ws.clone()),
            title: title.into(),
            operation_id: id("session").unwrap(),
        })
        .unwrap()
        .record;
    set(f, &session.id, overrides);
    session.id
}
pub(super) fn set(f: &Fixture, session: &str, overrides: Value) {
    let current = f.store.session_snapshot(session).unwrap().session;
    f.store
        .update_session(UpdateSessionRequest {
            session_id: session.into(),
            expected_revision: current.revision,
            operation_id: id("settings").unwrap(),
            overrides: Some(overrides),
            title: None,
            draft: None,
            archived: None,
            preset_id: None,
            paper_id: None,
            clear_paper: None,
        })
        .unwrap();
}
pub(super) fn chat(f: &Fixture) -> String {
    chat_with(
        f,
        "Paper chat",
        json!({"mode":"edit","runtime":"openai-api","model":"fixture"}),
    )
}
pub(super) fn prepare(f: &Fixture, session: &str) -> (String, PathBuf) {
    conversation_copy::prepare(&f.store, session).unwrap();
    let copy = live(f, session).expect("a live copy");
    (copy, f.store.runtime_root(session).unwrap())
}
pub(super) fn live(f: &Fixture, session: &str) -> Option<String> {
    let snapshot = f.store.session_snapshot(session).unwrap();
    conversation_copy::live_copy(&f.store, &snapshot).unwrap()
}
pub(super) fn finish_turn(f: &Fixture, session: &str) {
    assistant_files::capture_session(&f.store, session).unwrap();
}
pub(super) fn edit_record(f: &Fixture, copy: &str) -> (i64, Checkpoint) {
    let r = record(&f.store, &f.ws, copy, "checkpoint").unwrap();
    (r.revision, decode(&r).unwrap())
}
pub(super) fn accept(f: &Fixture, copy: &str, paths: &[&str]) -> WorkbenchResult<ProjectRecord> {
    let (revision, _) = edit_record(f, copy);
    let paths = paths.iter().map(|path| path.to_string()).collect();
    tasks::apply(&f.store, &f.ws, copy, paths, revision)
}
pub(super) fn tool(f: &Fixture, session: &str, name: &str, input: Value) -> WorkbenchResult<Value> {
    assistant_files::call(&f.store, session, name, &input, &id("call").unwrap())
}
pub(super) fn read(f: &Fixture, session: &str, path: &str) -> String {
    tool(f, session, "project_read", json!({ "path": path })).unwrap()["text"]
        .as_str()
        .unwrap()
        .to_owned()
}
pub(super) fn text(path: impl AsRef<Path>) -> String {
    fs::read_to_string(path).unwrap()
}
pub(super) fn write(path: impl AsRef<Path>, content: &str) {
    fs::create_dir_all(path.as_ref().parent().unwrap()).unwrap();
    fs::write(path, content).unwrap();
}
pub(super) fn waiting(f: &Fixture) -> usize {
    folders::states(&f.store, &f.ws).unwrap()[0].edits_to_review
}

#[test]
fn an_edit_that_changed_nothing_does_not_wait_for_a_decision() {
    let f = fixture();
    write(f.root.join("paper.md"), "Text");
    let session = chat(&f);
    let (copy, root) = prepare(&f, &session);
    finish_turn(&f, &session);
    assert_eq!(edit_record(&f, &copy).1.state, "isolated");
    assert_eq!(waiting(&f), 0);
    write(root.join("paper.md"), "Better text");
    finish_turn(&f, &session);
    assert_eq!(edit_record(&f, &copy).1.state, "review");
    assert_eq!(waiting(&f), 1);
    // An earlier version left such an edit in review.
    let (revision, mut c) = edit_record(&f, &copy);
    c.proposed = c.base.clone();
    put(&f.store, &f.ws, &copy, "checkpoint", revision, &c).unwrap();
    assert_eq!(waiting(&f), 0);
}

#[test]
fn files_of_one_edit_are_accepted_one_at_a_time_and_undone_in_either_order() {
    for order in [[0, 1, 2], [2, 0, 1]] {
        let f = fixture();
        write(f.root.join("paper.md"), "Text");
        write(f.root.join("old.md"), "Old");
        let session = chat(&f);
        let (copy, root) = prepare(&f, &session);
        write(root.join("paper.md"), "Better text");
        write(root.join("tables/new.md"), "New");
        fs::remove_file(root.join("old.md")).unwrap();
        finish_turn(&f, &session);
        let paths = ["paper.md", "tables/new.md", "old.md"];
        let mut accepted = Vec::new();
        for (n, path) in paths.iter().enumerate() {
            accepted.push(accept(&f, &copy, &[path]).unwrap());
            let (_, c) = edit_record(&f, &copy);
            assert_eq!(tasks::changed(&c).len(), 2 - n);
            assert_eq!(c.state, if n == 2 { "accepted" } else { "review" });
            // The conversation keeps its copy until everything is settled.
            assert_eq!(live(&f, &session).is_some(), n < 2);
        }
        assert_eq!(text(f.root.join("paper.md")), "Better text");
        assert_eq!(text(f.root.join("tables/new.md")), "New");
        assert!(!f.root.join("old.md").exists());
        for (n, at) in order.into_iter().enumerate() {
            tasks::undo(&f.store, &f.ws, &accepted[at].id).unwrap();
            let (_, c) = edit_record(&f, &copy);
            assert_eq!(c.state, "review");
            assert_eq!(tasks::changed(&c).len(), n + 1);
        }
        assert_eq!(text(f.root.join("paper.md")), "Text");
        assert_eq!(text(f.root.join("old.md")), "Old");
        assert!(!f.root.join("tables/new.md").exists());
        // Everything can be accepted again.
        accept(&f, &copy, &paths).unwrap();
        assert_eq!(text(f.root.join("paper.md")), "Better text");
        assert!(!f.root.join("old.md").exists());
    }
}

#[test]
fn undoing_one_file_after_the_copy_is_gone_leaves_the_others_accepted() {
    let f = fixture();
    write(f.root.join("a.md"), "a");
    write(f.root.join("b.md"), "b");
    let session = chat(&f);
    let (copy, root) = prepare(&f, &session);
    write(root.join("a.md"), "a2");
    write(root.join("b.md"), "b2");
    finish_turn(&f, &session);
    let first = accept(&f, &copy, &["a.md"]).unwrap();
    let second = accept(&f, &copy, &["b.md"]).unwrap();
    prepare(&f, &session);
    assert!(!root.exists(), "the next turn reclaimed the settled copy");
    tasks::undo(&f.store, &f.ws, &first.id).unwrap();
    assert_eq!(edit_record(&f, &copy).1.state, "accepted");
    tasks::undo(&f.store, &f.ws, &second.id).unwrap();
    assert_eq!(edit_record(&f, &copy).1.state, "undone");
    assert_eq!(
        (text(f.root.join("a.md")), text(f.root.join("b.md"))),
        ("a".into(), "b".into())
    );
}

#[test]
fn an_acceptance_that_stopped_before_its_edit_was_saved_is_settled_or_undone() {
    for undo_first in [false, true] {
        let f = fixture();
        for name in ["paper.md", "old.md", "rest.md"] {
            write(f.root.join(name), "Text");
        }
        let session = chat(&f);
        let (copy, root) = prepare(&f, &session);
        write(root.join("paper.md"), "Better");
        write(root.join("rest.md"), "Better");
        write(root.join("new.md"), "New");
        fs::remove_file(root.join("old.md")).unwrap();
        finish_turn(&f, &session);
        let (_, before) = edit_record(&f, &copy);
        let app = accept(&f, &copy, &["paper.md", "new.md", "old.md"]).unwrap();
        // The files and the journal were saved, and the edit was not.
        let (revision, _) = edit_record(&f, &copy);
        put(&f.store, &f.ws, &copy, "checkpoint", revision, &before).unwrap();
        if !undo_first {
            prepare(&f, &session);
            let (_, c) = edit_record(&f, &copy);
            assert_eq!(
                tasks::changed(&c).into_iter().collect::<Vec<_>>(),
                ["rest.md"]
            );
            assert!(c.newer_in_folder.is_empty());
        }
        tasks::undo(&f.store, &f.ws, &app.id).unwrap();
        let (_, c) = edit_record(&f, &copy);
        assert_eq!((tasks::changed(&c).len(), c.state.as_str()), (4, "review"));
        assert_eq!(text(f.root.join("paper.md")), "Text");
        assert_eq!(text(f.root.join("old.md")), "Text");
        assert!(!f.root.join("new.md").exists());
        accept(&f, &copy, &["paper.md", "new.md", "old.md", "rest.md"]).unwrap();
        assert_eq!(text(f.root.join("rest.md")), "Better");
    }
}

#[test]
fn an_acceptance_stopped_while_copying_holds_the_next_message_until_it_is_restored() {
    let f = fixture();
    write(f.root.join("paper.md"), "Text");
    let session = chat(&f);
    let (copy, root) = prepare(&f, &session);
    write(root.join("paper.md"), "Better");
    finish_turn(&f, &session);
    let app = accept(&f, &copy, &["paper.md"]).unwrap();
    let mut body: Application = decode(&app).unwrap();
    body.state = "applying".into();
    put(&f.store, &f.ws, &app.id, "application", app.revision, &body).unwrap();
    let (revision, mut c) = edit_record(&f, &copy);
    c.state = "review".into();
    put(&f.store, &f.ws, &copy, "checkpoint", revision, &c).unwrap();
    let error = conversation_copy::prepare(&f.store, &session).unwrap_err();
    assert!(
        error.message.contains("Restore original files"),
        "{error:?}"
    );
    tasks::recover(&f.store, &f.ws, &app.id).unwrap();
    assert_eq!(text(f.root.join("paper.md")), "Text");
    prepare(&f, &session);
    accept(&f, &copy, &["paper.md"]).unwrap();
    assert_eq!(text(f.root.join("paper.md")), "Better");
}

/// An edit of a.md, b.md and c.md as an earlier version left it: its first two
/// files accepted, and the edit closed.
fn closed_by_an_earlier_version(f: &Fixture) -> (String, String) {
    for name in ["a.md", "b.md", "c.md"] {
        write(f.root.join(name), name);
    }
    let c = copy(f, &["a.md", "b.md", "c.md"]);
    let root = PathBuf::from(decode::<Checkpoint>(&c).unwrap().task_root);
    for name in ["a.md", "b.md", "c.md"] {
        write(root.join(name), &format!("{name} revised"));
    }
    capture(f, &c);
    let (_, before) = edit_record(f, &c.id);
    let app = accept(f, &c.id, &["a.md", "b.md"]).unwrap();
    let (revision, mut edit) = edit_record(f, &c.id);
    edit.base = before.base;
    edit.state = "partially_accepted".into();
    put(&f.store, &f.ws, &c.id, "checkpoint", revision, &edit).unwrap();
    let mut body: Application = decode(&app).unwrap();
    body.direction = "accept".into();
    put(&f.store, &f.ws, &app.id, "application", app.revision, &body).unwrap();
    (c.id, app.id)
}

#[test]
fn an_edit_an_earlier_version_closed_half_accepted_is_reopened_once() {
    let f = fixture();
    let (edit, app) = closed_by_an_earlier_version(&f);
    assert!(accept(&f, &edit, &["c.md"]).is_err());
    // Stopped after the acceptance was converted and before the edit was saved,
    // the next start finishes the work.
    let (revision, closed) = edit_record(&f, &edit);
    tasks::reopen_partly_accepted(&f.store).unwrap();
    let (reopened, _) = edit_record(&f, &edit);
    put(&f.store, &f.ws, &edit, "checkpoint", reopened, &closed).unwrap();
    assert!(revision < reopened);
    tasks::reopen_partly_accepted(&f.store).unwrap();
    let (revision, c) = edit_record(&f, &edit);
    assert_eq!(c.state, "review");
    assert_eq!(tasks::changed(&c).into_iter().collect::<Vec<_>>(), ["c.md"]);
    tasks::reopen_partly_accepted(&f.store).unwrap();
    assert_eq!(edit_record(&f, &edit).0, revision, "only once");
    accept(&f, &edit, &["c.md"]).unwrap();
    assert_eq!(text(f.root.join("c.md")), "c.md revised");
    tasks::undo(&f.store, &f.ws, &app).unwrap();
    assert_eq!(text(f.root.join("a.md")), "a.md");
    assert_eq!(text(f.root.join("c.md")), "c.md revised");
    assert_eq!(edit_record(&f, &edit).1.state, "review");
}

#[test]
fn an_edit_whose_copy_was_deleted_on_purpose_stays_closed() {
    let f = fixture();
    let (edit, _) = closed_by_an_earlier_version(&f);
    let (revision, _) = edit_record(&f, &edit);
    tasks::discard_settled_copy(&f.store, &f.ws, &edit, revision).unwrap();
    tasks::reopen_partly_accepted(&f.store).unwrap();
    assert_eq!(edit_record(&f, &edit).1.state, "partially_accepted");
}

#[test]
fn a_settled_copy_is_no_copy_for_files_instructions_tools_and_checks_alike() {
    let f = fixture();
    write(f.root.join("paper.md"), "Text");
    for discard in [false, true] {
        let session = chat(&f);
        // Review copy is on and there is none yet: nothing may write.
        let refused = |path: &str| {
            let input = json!({"path":path,"content":"x"});
            tool(&f, &session, "project_create", input).unwrap_err()
        };
        assert!(refused("early.md").message.contains("review copy"));
        let (copy, root) = prepare(&f, &session);
        let harness = crate::workbench::research::resolve_harness(&f.store, &session).unwrap();
        assert!(harness.capabilities.shell_write);
        tool(
            &f,
            &session,
            "project_create",
            json!({"path":"note.md","content":"n"}),
        )
        .unwrap();
        assert!(root.join("note.md").exists() && !f.root.join("note.md").exists());
        finish_turn(&f, &session);
        if discard {
            tasks::reject(&f.store, &f.ws, &copy).unwrap();
        } else {
            let app = accept(&f, &copy, &["note.md"]).unwrap();
            assert_eq!(text(f.root.join("note.md")), "n");
            tasks::undo(&f.store, &f.ws, &app.id).unwrap();
            assert_eq!(live(&f, &session).as_deref(), Some(copy.as_str()));
            accept(&f, &copy, &["note.md"]).unwrap();
            fs::remove_file(f.root.join("note.md")).unwrap();
        }
        assert_eq!(live(&f, &session), None);
        assert_eq!(
            f.store.runtime_root(&session).unwrap(),
            f.root.canonicalize().unwrap()
        );
        let harness = crate::workbench::research::resolve_harness(&f.store, &session).unwrap();
        assert!(!harness.capabilities.shell_write, "commands can't write");
        assert_eq!(harness.project_checkpoint_id, None);
        assert!(!harness
            .developer_instructions
            .contains("isolated project working copy"));
        assert!(refused("late.md").message.contains("review copy"));
        assert!(!f.root.join("late.md").exists());
        // Reading still works, from the project, and a late capture is harmless.
        assert_eq!(read(&f, &session, "paper.md"), "Text");
        finish_turn(&f, &session);
    }
}

#[test]
fn each_message_sees_the_folder_as_it_is_now_in_the_same_copy() {
    let f = fixture();
    write(f.root.join("paper.md"), "Monday text");
    write(f.root.join("gone.md"), "Gone");
    write(f.root.join("edited.md"), "Original");
    let session = chat(&f);
    let (copy, root) = prepare(&f, &session);
    let harness = || {
        crate::workbench::research::resolve_harness(&f.store, &session)
            .unwrap()
            .fingerprint
    };
    let fingerprint = harness();
    write(root.join("edited.md"), "Assistant");
    write(root.join("made.md"), "Made by the assistant");
    finish_turn(&f, &session);
    write(f.root.join("paper.md"), "Tuesday text");
    write(f.root.join("sections/new.md"), "New section");
    fs::remove_file(f.root.join("gone.md")).unwrap();
    assert_eq!(prepare(&f, &session), (copy.clone(), root.clone()));
    assert_eq!(read(&f, &session, "paper.md"), "Tuesday text");
    assert_eq!(read(&f, &session, "sections/new.md"), "New section");
    assert!(!root.join("gone.md").exists());
    assert_eq!(text(root.join("made.md")), "Made by the assistant");
    assert_eq!(harness(), fingerprint, "the ChatGPT thread goes on");
    // None of it reads as the assistant's change, before or after a capture.
    for _ in 0..2 {
        let (_, c) = edit_record(&f, &copy);
        assert_eq!(
            tasks::changed(&c).into_iter().collect::<Vec<_>>(),
            ["edited.md", "made.md"]
        );
        finish_turn(&f, &session);
    }
    accept(&f, &copy, &["edited.md", "made.md"]).unwrap();
    assert_eq!(text(f.root.join("paper.md")), "Tuesday text");
    assert_eq!(text(f.root.join("edited.md")), "Assistant");
    assert!(!f.root.join("gone.md").exists());
}

#[test]
fn a_file_both_sides_changed_keeps_the_edit_and_is_named() {
    let f = fixture();
    write(f.root.join("paper.md"), "Original");
    write(f.root.join("deleted.md"), "Original");
    let session = chat(&f);
    let (copy, root) = prepare(&f, &session);
    write(root.join("paper.md"), "Assistant");
    write(root.join("table.md"), "Assistant's table");
    fs::remove_file(root.join("deleted.md")).unwrap();
    finish_turn(&f, &session);
    write(f.root.join("paper.md"), "Researcher");
    write(f.root.join("deleted.md"), "Researcher");
    write(f.root.join("table.md"), "Researcher's table");
    prepare(&f, &session);
    let (_, c) = edit_record(&f, &copy);
    let newer = ["deleted.md", "paper.md", "table.md"];
    assert_eq!(c.newer_in_folder, newer);
    assert_eq!(text(root.join("paper.md")), "Assistant");
    assert_eq!(text(root.join("table.md")), "Assistant's table");
    assert!(!root.join("deleted.md").exists());
    let harness = crate::workbench::research::resolve_harness(&f.store, &session).unwrap();
    assert!(harness
        .developer_instructions
        .contains("deleted.md; paper.md; table.md"));
    // Accepting is still refused, and nothing in the folder was touched.
    for path in newer {
        assert!(accept(&f, &copy, &[path]).is_err());
        assert!(text(f.root.join(path)).starts_with("Researcher"));
    }
    // Once the folder holds the edit's own text, there is nothing left to say.
    write(f.root.join("paper.md"), "Assistant");
    write(f.root.join("table.md"), "Assistant's table");
    fs::remove_file(f.root.join("deleted.md")).unwrap();
    prepare(&f, &session);
    let (_, c) = edit_record(&f, &copy);
    assert!(c.newer_in_folder.is_empty() && tasks::changed(&c).is_empty());
    assert_eq!(c.state, "isolated");
}

#[test]
fn an_update_of_the_copy_that_stopped_partway_is_finished_by_the_next_message() {
    let f = fixture();
    for name in ["a.md", "b.md", "gone.md"] {
        write(f.root.join(name), "Monday");
    }
    let session = chat(&f);
    let (copy, root) = prepare(&f, &session);
    finish_turn(&f, &session);
    let (_, before) = edit_record(&f, &copy);
    write(f.root.join("a.md"), "Tuesday");
    write(f.root.join("b.md"), "Tuesday");
    fs::remove_file(f.root.join("gone.md")).unwrap();
    prepare(&f, &session);
    // The state a stop leaves: files in the copy moved on, the record did not.
    let (revision, _) = edit_record(&f, &copy);
    put(&f.store, &f.ws, &copy, "checkpoint", revision, &before).unwrap();
    write(root.join("b.md"), "Monday");
    prepare(&f, &session);
    let (_, c) = edit_record(&f, &copy);
    assert!(tasks::changed(&c).is_empty() && c.newer_in_folder.is_empty());
    assert_eq!(
        (text(root.join("a.md")), text(root.join("b.md"))),
        ("Tuesday".into(), "Tuesday".into())
    );
    finish_turn(&f, &session);
    assert_eq!(edit_record(&f, &copy).1.state, "isolated");
}

#[test]
fn work_the_assistant_never_reported_survives_an_update() {
    let f = fixture();
    write(f.root.join("paper.md"), "Monday");
    let session = chat(&f);
    let (copy, root) = prepare(&f, &session);
    // The app stopped before this turn's changes were collected.
    write(root.join("paper.md"), "Assistant");
    write(f.root.join("paper.md"), "Researcher");
    prepare(&f, &session);
    assert_eq!(text(root.join("paper.md")), "Assistant");
    assert_eq!(edit_record(&f, &copy).1.newer_in_folder, ["paper.md"]);
    finish_turn(&f, &session);
    assert_eq!(waiting(&f), 1);
}

#[test]
fn a_copy_made_by_hand_is_never_updated_or_replaced() {
    let f = fixture();
    write(f.root.join("paper.md"), "Monday");
    let own = copy(&f, &["paper.md"]);
    let session = chat_with(
        &f,
        "Edit",
        json!({"mode":"edit","projectCheckpointId":own.id}),
    );
    write(f.root.join("paper.md"), "Tuesday");
    let (copy, _) = prepare(&f, &session);
    assert_eq!(copy, own.id);
    assert_eq!(read(&f, &session, "paper.md"), "Monday");
    tasks::reject(&f.store, &f.ws, &own.id).unwrap();
    // It has ended, and nothing sends its conversation to the project instead.
    conversation_copy::prepare(&f.store, &session).unwrap();
    let error = f.store.runtime_root(&session).unwrap_err();
    assert!(error.message.contains("accepted or discarded"), "{error:?}");
    assert!(bindings::binding(&f.store, &session).is_err());
}

#[cfg(unix)]
#[test]
fn links_and_large_files_are_left_out_of_the_copy_and_named() {
    let f = fixture();
    write(f.root.join("paper.md"), "Text");
    write(f._temp.path().join("dropbox/raw.csv"), "1,2");
    std::os::unix::fs::symlink(f._temp.path().join("dropbox"), f.root.join("data")).unwrap();
    let large = fs::File::create(f.root.join("panel.dta")).unwrap();
    large.set_len(MAX_FILE + 1).unwrap();
    let session = chat(&f);
    let (copy, root) = prepare(&f, &session);
    let (_, c) = edit_record(&f, &copy);
    let named: Vec<_> = c
        .left_out
        .iter()
        .map(|out| (out.path.as_str(), out.reason.as_str()))
        .collect();
    assert_eq!(named, [("data", "link"), ("panel.dta", "large")]);
    assert!(!root.join("data").exists() && !root.join("panel.dta").exists());
    let harness = crate::workbench::research::resolve_harness(&f.store, &session).unwrap();
    assert!(harness
        .developer_instructions
        .contains("data (a link); panel.dta (over 32 MB)"));
    // They never read as deleted, and a new file can't take their place.
    write(root.join("paper.md"), "Better");
    write(root.join("panel.dta"), "assistant");
    finish_turn(&f, &session);
    let (_, c) = edit_record(&f, &copy);
    assert_eq!(
        tasks::changed(&c).into_iter().collect::<Vec<_>>(),
        ["panel.dta", "paper.md"]
    );
    assert!(accept(&f, &copy, &["panel.dta"]).is_err());
    accept(&f, &copy, &["paper.md"]).unwrap();
    assert_eq!(large.metadata().unwrap().len(), MAX_FILE + 1);
    assert!(f.root.join("data/raw.csv").exists());
}

#[test]
fn a_file_that_grows_too_large_leaves_the_copy_and_returns_when_it_shrinks() {
    let f = fixture();
    write(f.root.join("panel.csv"), "small");
    write(f.root.join("paper.md"), "Text");
    let session = chat(&f);
    let (copy, root) = prepare(&f, &session);
    finish_turn(&f, &session);
    let file = fs::File::create(f.root.join("panel.csv")).unwrap();
    file.set_len(MAX_FILE + 1).unwrap();
    prepare(&f, &session);
    assert!(!root.join("panel.csv").exists());
    let (_, c) = edit_record(&f, &copy);
    assert_eq!(c.left_out.len(), 1);
    assert!(tasks::changed(&c).is_empty(), "not a deletion");
    write(f.root.join("panel.csv"), "small again");
    prepare(&f, &session);
    assert_eq!(text(root.join("panel.csv")), "small again");
    assert!(edit_record(&f, &copy).1.left_out.is_empty());
}

#[test]
fn the_largest_files_give_way_when_a_copy_is_full() {
    let f = fixture();
    write(f.root.join("paper.md"), "Text");
    for n in 0..9 {
        let file = fs::File::create(f.root.join(format!("wave{n}.dta"))).unwrap();
        file.set_len(30 * 1024 * 1024 + n).unwrap();
    }
    let contents = tasks::contents(&f.root, &[]).unwrap();
    let left_out: Vec<_> = contents.left_out.iter().map(|out| &out.path).collect();
    assert_eq!(left_out, ["wave8.dta"]);
    assert_eq!(contents.files[0].path, "paper.md");
    assert!(!contents.incomplete);
}

#[test]
fn switching_to_direct_edits_needs_no_decision_when_nothing_changed() {
    let f = fixture();
    write(f.root.join("paper.md"), "Text");
    let session = chat(&f);
    let (copy, root) = prepare(&f, &session);
    let direct = |copy: &str| json!({"mode":"edit","fileMode":"direct","projectCheckpointId":copy,"automaticWorkingCopy":true});
    write(root.join("paper.md"), "Assistant");
    finish_turn(&f, &session);
    set(&f, &session, direct(&copy));
    assert!(conversation_copy::prepare(&f.store, &session).is_err());
    write(root.join("paper.md"), "Text");
    conversation_copy::prepare(&f.store, &session).unwrap();
    assert_eq!(live(&f, &session), None);
    assert!(!root.exists());
}

#[test]
fn an_automation_remembers_the_project_folder_through_copies_and_acceptance() {
    let f = fixture();
    write(f.root.join("paper.md"), "Text");
    let session = chat(&f);
    let saved = bindings::binding(&f.store, &session).unwrap();
    assert_eq!(
        Path::new(&saved.runtime_root).canonicalize().unwrap(),
        f.root.canonicalize().unwrap()
    );
    let same = || bindings::validate_binding(&f.store, &saved).unwrap();
    let (copy, root) = prepare(&f, &session);
    same();
    write(root.join("paper.md"), "Better");
    finish_turn(&f, &session);
    same();
    accept(&f, &copy, &["paper.md"]).unwrap();
    same();
    prepare(&f, &session);
    same();
    // One saved by an earlier version names the copy it had, now gone.
    let mut legacy = saved.clone();
    legacy.runtime_root = root.to_string_lossy().into_owned();
    legacy.root_identity = "copy".into();
    bindings::validate_binding(&f.store, &legacy).unwrap();
    legacy.runtime_root = f._temp.path().to_string_lossy().into_owned();
    assert!(bindings::validate_binding(&f.store, &legacy).is_err());
    // Access that does change still stops it.
    set(
        &f,
        &session,
        json!({"mode":"inspect","runtime":"openai-api","model":"fixture"}),
    );
    assert!(bindings::validate_binding(&f.store, &saved).is_err());
}

#[test]
fn a_schedule_goes_on_after_acceptance_and_each_run_has_its_own_copy() {
    let f = fixture();
    write(f.root.join("paper.md"), "Text");
    let session = chat(&f);
    // Saved by an earlier version, before the conversation had any copy.
    let mut legacy = bindings::binding(&f.store, &session).unwrap();
    let plain = crate::workbench::research::resolve_harness(&f.store, &session).unwrap();
    legacy.access = Some(bindings::access(&plain));
    legacy.permission_profile = Some(plain.permission_profile);
    let (copy, root) = prepare(&f, &session);
    let schedule = bindings::binding(&f.store, &session).unwrap();
    write(root.join("paper.md"), "Better");
    finish_turn(&f, &session);
    accept(&f, &copy, &["paper.md"]).unwrap();
    bindings::occurrence_session(&f.store, &legacy, "legacy", "Nightly").unwrap();
    let run = |name: &str| {
        let binding = bindings::occurrence_session(&f.store, &schedule, name, "Nightly").unwrap();
        assert_eq!(live(&f, &binding.session_id), None);
        let copy = prepare(&f, &binding.session_id);
        bindings::validate_binding(&f.store, &binding).unwrap();
        (binding.session_id, copy)
    };
    let (first, (first_copy, first_root)) = run("one");
    let (second, (second_copy, second_root)) = run("two");
    assert_ne!(first_copy, second_copy);
    write(first_root.join("paper.md"), "Nightly edit");
    finish_turn(&f, &first);
    finish_turn(&f, &second);
    conversation_copy::give_back_unchanged(&f.store, &first);
    conversation_copy::give_back_unchanged(&f.store, &second);
    assert_eq!(text(f.root.join("paper.md")), "Better");
    assert_eq!(waiting(&f), 1, "the edit waits");
    assert!(first_root.exists() && live(&f, &first).is_some());
    assert!(!second_root.exists() && live(&f, &second).is_none());
}

#[test]
fn an_investigation_edits_a_copy_of_its_own_that_its_reviewer_reads() {
    let f = fixture();
    write(f.root.join("paper.md"), "Text");
    let session = chat(&f);
    let (source_copy, _) = prepare(&f, &session);
    let source = bindings::binding(&f.store, &session).unwrap();
    let policy = Policy {
        allow_edits: true,
        ..Policy::default()
    };
    let (scopes, fingerprints, _) =
        missions::roles(&f.store, &source, "study", "Study", &policy).unwrap();
    let ids: Vec<_> = scopes
        .iter()
        .map(|scope| scope.session_id.clone().unwrap())
        .collect();
    let refresh = || {
        for (scope, id) in scopes.iter().zip(&ids) {
            missions::refresh_scope(&f.store, scope, &fingerprints[id]).unwrap();
        }
    };
    refresh();
    // The reviewer can be asked first; it still shares the investigator's copy.
    let (shared, root) = prepare(&f, &ids[2]);
    assert_ne!(shared, source_copy);
    assert_eq!(prepare(&f, &ids[0]), (shared.clone(), root.clone()));
    write(root.join("paper.md"), "Studied");
    finish_turn(&f, &ids[0]);
    assert_eq!(prepare(&f, &ids[1]).0, shared);
    assert_eq!(read(&f, &ids[2], "paper.md"), "Studied");
    assert!(tool(
        &f,
        &ids[2],
        "project_create",
        json!({"path":"x.md","content":"x"})
    )
    .is_err());
    refresh();
    // Accepting its edits while it runs does not end it.
    accept(&f, &shared, &["paper.md"]).unwrap();
    refresh();
    let (next, next_root) = prepare(&f, &ids[0]);
    assert_ne!(next, shared);
    assert_eq!(text(next_root.join("paper.md")), "Studied");
    for reader in &ids[1..] {
        assert_eq!(prepare(&f, reader).0, next);
    }
    assert!(!root.exists(), "nothing works in the settled copy any more");
    refresh();
}

#[test]
fn a_path_that_names_the_conversations_own_folder_is_a_path_in_it() {
    let f = fixture();
    let code = f._temp.path().join("code");
    write(code.join("main.do"), "use data\r\n");
    let folder = f
        .store
        .add_project_folder(crate::workbench::store::AddFolderRequest {
            workspace_id: f.ws.clone(),
            root: code.to_string_lossy().into_owned(),
            name: Some("Code".into()),
            operation_id: "folder".into(),
        })
        .unwrap()
        .id;
    let session = chat_with(&f, "Code", json!({"mode":"edit","fileMode":"direct"}));
    conversation_copy::work_in(&f.store, &session, Some(&folder)).unwrap();
    let create = |path: &str| {
        tool(
            &f,
            &session,
            "project_create",
            json!({"path":path,"content":"new"}),
        )
    };
    create("@Code/analysis/new.do").unwrap();
    assert_eq!(text(code.join("analysis/new.do")), "new");
    assert!(!code.join("@Code").exists());
    assert_eq!(read(&f, &session, "@code/analysis/new.do"), "new");
    let listed = tool(&f, &session, "project_files", json!({"folder":"@Code"})).unwrap();
    assert_eq!(listed["files"].as_array().unwrap().len(), 2);
    // Another project folder's name is never a new folder here.
    let main = f.store.project_folders(&f.ws).unwrap()[0].name.clone();
    assert!(create(&format!("@{main}/x.md")).is_err());
    // Any other name that starts with @ is an ordinary one.
    create("@private/x.md").unwrap();
    assert_eq!(text(code.join("@private/x.md")), "new");
}

#[test]
fn an_edit_keeps_the_files_own_line_endings_and_mark() {
    let f = fixture();
    let session = chat_with(&f, "Direct", json!({"mode":"edit","fileMode":"direct"}));
    let edit = |path: &str, before: &str, content: &str| {
        write(f.root.join(path), before);
        let input = json!({"path":path,"expectedHash":hash(before.as_bytes()),"content":content});
        let saved = tool(&f, &session, "project_edit", input).unwrap();
        (text(f.root.join(path)), saved["note"].is_string())
    };
    assert_eq!(
        edit("a.do", "\u{feff}one\r\ntwo\r\n", "one\nTWO\nthree\r\n"),
        ("\u{feff}one\r\nTWO\r\nthree\r\n".into(), true)
    );
    assert_eq!(
        edit("b.do", "one\ntwo\n", "one\r\nTWO\r\n"),
        ("one\nTWO\n".into(), true)
    );
    assert_eq!(
        edit("c.do", "one\r\ntwo\r\n", "one\r\nTWO\r\n"),
        ("one\r\nTWO\r\n".into(), false)
    );
    assert_eq!(
        edit("d.do", "one\r\ntwo\n", "one\nTWO\n"),
        ("one\nTWO\n".into(), false)
    );
}
