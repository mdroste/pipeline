//! What an update of the review copy does when a file was renamed, replaced by
//! a folder or a link, or can't be read, and when Pipeline stops partway.
use super::review_copy_tests::*;
use super::test_support::*;
use super::*;
use std::fs;
use std::path::Path;

fn changes(f: &Fixture, copy: &str) -> Vec<String> {
    tasks::changed(&edit_record(f, copy).1)
        .into_iter()
        .collect()
}
/// What the assistant's copy proposes once a turn that changed nothing ends.
fn proposed_after_idle_turn(f: &Fixture, session: &str, copy: &str) -> Vec<String> {
    prepare(f, session);
    finish_turn(f, session);
    changes(f, copy)
}
fn names(folder: &Path) -> Vec<String> {
    let listing = listing_at(folder, &[], false).unwrap();
    listing.files.into_iter().map(|file| file.path).collect()
}

#[cfg(any(target_os = "macos", windows))]
#[test]
fn a_rename_that_changes_only_case_proposes_nothing() {
    for captured in [false, true] {
        for new_text in ["Text", "New text"] {
            let f = fixture();
            write(f.root.join("Paper.tex"), "Text");
            write(f.root.join("Figures/Plot.R"), "plot");
            let session = chat(&f);
            let (copy, root) = prepare(&f, &session);
            if captured {
                finish_turn(&f, &session);
            }
            fs::rename(f.root.join("Paper.tex"), f.root.join("paper.tex")).unwrap();
            fs::rename(f.root.join("Figures"), f.root.join("figures")).unwrap();
            write(f.root.join("paper.tex"), new_text);
            write(f.root.join("figures/New.R"), "new");
            for _ in 0..2 {
                assert_eq!(proposed_after_idle_turn(&f, &session, &copy), [""; 0]);
                assert_eq!(text(root.join("paper.tex")), new_text);
                // The copy keeps its own spelling.
                assert_eq!(
                    names(&root),
                    ["Figures/New.R", "Figures/Plot.R", "Paper.tex"]
                );
            }
            fs::remove_file(f.root.join("figures/New.R")).unwrap();
            assert_eq!(proposed_after_idle_turn(&f, &session, &copy), [""; 0]);
            assert_eq!(names(&root), ["Figures/Plot.R", "Paper.tex"]);
            assert_eq!(names(&f.root), ["figures/Plot.R", "paper.tex"]);
        }
    }
}

#[cfg(any(target_os = "macos", windows))]
#[test]
fn a_case_rename_of_a_file_the_assistant_changed_keeps_its_work() {
    let f = fixture();
    write(f.root.join("Paper.tex"), "Text");
    let session = chat(&f);
    let (copy, root) = prepare(&f, &session);
    write(root.join("Paper.tex"), "Assistant");
    finish_turn(&f, &session);
    fs::rename(f.root.join("Paper.tex"), f.root.join("paper.tex")).unwrap();
    assert_eq!(proposed_after_idle_turn(&f, &session, &copy), ["Paper.tex"]);
    assert_eq!(edit_record(&f, &copy).1.newer_in_folder, [""; 0]);
    let app = accept(&f, &copy, &["Paper.tex"]).unwrap();
    assert_eq!(text(f.root.join("paper.tex")), "Assistant");
    assert_eq!(names(&f.root).len(), 1);
    tasks::undo(&f.store, &f.ws, &app.id).unwrap();
    assert_eq!(text(f.root.join("paper.tex")), "Text");
}

#[test]
fn a_file_and_a_folder_can_trade_names() {
    let f = fixture();
    write(f.root.join("data"), "a file");
    write(f.root.join("code/main.do"), "use data");
    write(f.root.join("code/deep/more.do"), "use data");
    let session = chat(&f);
    let (copy, root) = prepare(&f, &session);
    fs::remove_file(f.root.join("data")).unwrap();
    write(f.root.join("data/panel.csv"), "1,2");
    fs::remove_dir_all(f.root.join("code")).unwrap();
    write(f.root.join("code"), "one script now");
    assert_eq!(proposed_after_idle_turn(&f, &session, &copy), [""; 0]);
    let (_, c) = edit_record(&f, &copy);
    assert_eq!(c.newer_in_folder, [""; 0]);
    assert_eq!(names(&root), ["code", "data/panel.csv"]);
}

#[cfg(unix)]
#[test]
fn a_file_or_folder_that_cannot_be_read_now_never_reads_as_deleted() {
    use std::os::unix::fs::PermissionsExt;
    let f = fixture();
    write(f.root.join("paper.md"), "Text");
    write(f.root.join("changed.md"), "Text");
    write(f.root.join("data/panel.csv"), "1,2");
    let session = chat(&f);
    let (copy, root) = prepare(&f, &session);
    write(root.join("changed.md"), "Assistant");
    finish_turn(&f, &session);
    let set = |path: &str, mode| {
        fs::set_permissions(f.root.join(path), fs::Permissions::from_mode(mode)).unwrap()
    };
    set("paper.md", 0o000);
    set("changed.md", 0o000);
    set("data", 0o000);
    write(f.root.join("new.md"), "New");
    set("new.md", 0o000);
    let proposed = proposed_after_idle_turn(&f, &session, &copy);
    let (_, c) = edit_record(&f, &copy);
    for path in ["paper.md", "changed.md", "new.md"] {
        set(path, 0o644);
    }
    set("data", 0o755);
    assert_eq!(proposed, ["changed.md"]);
    assert_eq!(text(root.join("paper.md")), "Text");
    assert_eq!(text(root.join("data/panel.csv")), "1,2");
    assert!(c.left_out.iter().any(|out| out.path == "new.md"));
    assert_eq!(
        proposed_after_idle_turn(&f, &session, &copy),
        ["changed.md"]
    );
    assert_eq!(text(root.join("new.md")), "New");
}

#[cfg(unix)]
#[test]
fn a_file_or_folder_that_became_a_link_leaves_the_copy_without_a_deletion() {
    let f = fixture();
    write(f.root.join("paper.md"), "Text");
    write(f.root.join("changed.md"), "Text");
    write(f.root.join("data/panel.csv"), "1,2");
    let session = chat(&f);
    let (copy, root) = prepare(&f, &session);
    write(root.join("changed.md"), "Assistant");
    finish_turn(&f, &session);
    let away = f._temp.path().join("away");
    fs::create_dir(&away).unwrap();
    for name in ["paper.md", "changed.md", "data"] {
        fs::rename(f.root.join(name), away.join(name)).unwrap();
        std::os::unix::fs::symlink(away.join(name), f.root.join(name)).unwrap();
    }
    assert_eq!(
        proposed_after_idle_turn(&f, &session, &copy),
        ["changed.md"]
    );
    assert_eq!(text(root.join("changed.md")), "Assistant");
    assert!(!root.join("paper.md").exists() && !root.join("data/panel.csv").exists());
    let (_, c) = edit_record(&f, &copy);
    assert_eq!(c.newer_in_folder, ["changed.md"]);
    assert!(accept(&f, &copy, &["changed.md"]).is_err());
    assert_eq!(text(away.join("changed.md")), "Text");
}

/// An update stopped after its files landed and before its edit was saved, and
/// then the folder may go back to what it was, as switching branches twice does.
#[test]
fn an_update_that_stopped_is_taken_back_and_never_reads_as_the_assistants() {
    for (reverted, finish_first) in [(false, false), (false, true), (true, false), (true, true)] {
        let f = fixture();
        for name in ["paper.md", "gone.md", "mine.md"] {
            write(f.root.join(name), "Monday");
        }
        let session = chat(&f);
        let (copy, root) = prepare(&f, &session);
        write(root.join("mine.md"), "Assistant");
        finish_turn(&f, &session);
        write(f.root.join("paper.md"), "Tuesday");
        write(f.root.join("sections/new.md"), "Tuesday");
        fs::remove_file(f.root.join("gone.md")).unwrap();
        tasks::STOP_BEFORE_SAVING.set(true);
        assert!(conversation_copy::prepare(&f.store, &session).is_err());
        assert_eq!(text(root.join("paper.md")), "Tuesday");
        assert!(root.join("sections/new.md").exists() && !root.join("gone.md").exists());
        if reverted {
            write(f.root.join("paper.md"), "Monday");
            write(f.root.join("gone.md"), "Monday");
            fs::remove_file(f.root.join("sections/new.md")).unwrap();
        }
        if finish_first {
            // Check for changes, before any other message.
            finish_turn(&f, &session);
            assert_eq!(changes(&f, &copy), ["mine.md"]);
            assert_eq!(names(&root), ["gone.md", "mine.md", "paper.md"]);
        }
        assert_eq!(proposed_after_idle_turn(&f, &session, &copy), ["mine.md"]);
        assert_eq!(text(root.join("mine.md")), "Assistant");
        let paper = if reverted { "Monday" } else { "Tuesday" };
        assert_eq!(text(root.join("paper.md")), paper);
        assert_eq!(root.join("gone.md").exists(), reverted);
        assert_eq!(root.join("sections/new.md").exists(), !reverted);
        // Nothing is left to take back once the edit is saved.
        prepare(&f, &session);
        assert_eq!(text(root.join("paper.md")), paper);
    }
}

#[cfg(unix)]
#[test]
fn an_update_the_disk_refuses_leaves_the_copy_as_it_was() {
    let f = fixture();
    write(f.root.join("paper.md"), "Monday");
    let session = chat(&f);
    let (copy, root) = prepare(&f, &session);
    finish_turn(&f, &session);
    write(f.root.join("paper.md"), "Tuesday");
    crate::safety::simulate_sync_failure(Some((libc::EIO, true)));
    let _ = conversation_copy::prepare(&f.store, &session);
    crate::safety::simulate_sync_failure(None);
    assert_eq!(text(root.join("paper.md")), "Monday");
    finish_turn(&f, &session);
    assert_eq!(changes(&f, &copy), [""; 0]);
    prepare(&f, &session);
    assert_eq!(text(root.join("paper.md")), "Tuesday");
}

#[test]
fn a_copy_that_was_full_still_takes_new_work_and_longer_text() {
    let f = fixture();
    let bytes = |size: usize| "x".repeat(size);
    write(f.root.join("paper.md"), &bytes(10));
    write(f.root.join("large.csv"), &bytes(95));
    write(f.root.join("small.csv"), &bytes(85));
    inventory::CAPTURE_BUDGET.set(Some(100));
    let session = chat(&f);
    let (copy, root) = prepare(&f, &session);
    assert_eq!(names(&root), ["paper.md", "small.csv"]);
    write(root.join("table.md"), &bytes(20));
    finish_turn(&f, &session);
    assert_eq!(changes(&f, &copy), ["table.md"]);
    write(f.root.join("paper.md"), &bytes(30));
    write(f.root.join("intro.md"), &bytes(5));
    let proposed = proposed_after_idle_turn(&f, &session, &copy);
    inventory::CAPTURE_BUDGET.set(None);
    assert_eq!(proposed, ["table.md"]);
    assert_eq!(text(root.join("paper.md")), bytes(30));
    assert_eq!(text(root.join("intro.md")), bytes(5));
    let (_, c) = edit_record(&f, &copy);
    let out: Vec<_> = c.left_out.iter().map(|out| out.path.as_str()).collect();
    assert_eq!(out, ["large.csv"]);
}

/// Only a file whose size or times differ is read again, and a program that
/// puts the modified time back changes the other one.
#[cfg(unix)]
#[test]
fn a_file_changed_with_its_size_and_modified_time_kept_is_still_updated() {
    let f = fixture();
    write(f.root.join("paper.md"), "Monday text");
    write(f.root.join("notes.md"), "Monday text");
    let session = chat(&f);
    // Times this recent are never trusted.
    std::thread::sleep(std::time::Duration::from_millis(3100));
    let (_, root) = prepare(&f, &session);
    prepare(&f, &session);
    let file = f.root.join("paper.md");
    let modified = fs::metadata(&file).unwrap().modified().unwrap();
    fs::write(&file, "Sunday text").unwrap();
    let opened = fs::File::options().write(true).open(&file).unwrap();
    opened.set_modified(modified).unwrap();
    assert_eq!(fs::metadata(&file).unwrap().modified().unwrap(), modified);
    prepare(&f, &session);
    assert_eq!(text(root.join("paper.md")), "Sunday text");
    assert_eq!(text(root.join("notes.md")), "Monday text");
}

#[test]
fn bringing_an_edit_up_to_date_ends_the_note_about_that_file() {
    let f = fixture();
    write(f.root.join("paper.md"), "one\ntwo\nthree\nfour\nfive\n");
    let session = chat(&f);
    let (copy, root) = prepare(&f, &session);
    write(root.join("paper.md"), "ONE\ntwo\nthree\nfour\nfive\n");
    finish_turn(&f, &session);
    write(f.root.join("paper.md"), "one\ntwo\nthree\nfour\nFIVE\n");
    prepare(&f, &session);
    let (revision, c) = edit_record(&f, &copy);
    assert_eq!(c.newer_in_folder, ["paper.md"]);
    let updated = tasks::bring_up_to_date(&f.store, &f.ws, &copy, revision).unwrap();
    assert!(updated.conflicts.is_empty());
    assert_eq!(edit_record(&f, &copy).1.newer_in_folder, [""; 0]);
    accept(&f, &copy, &["paper.md"]).unwrap();
    assert_eq!(
        text(f.root.join("paper.md")),
        "ONE\ntwo\nthree\nfour\nFIVE\n"
    );
}

#[test]
fn a_reviewer_leaves_the_copy_alone_while_the_investigator_works_in_it() {
    use crate::workbench::runtime::{hold_turns, TurnScope};
    let f = fixture();
    write(f.root.join("paper.md"), "Monday");
    let source = crate::workbench::tasks::binding(&f.store, &chat(&f)).unwrap();
    let policy = crate::orchestration::missions::model::Policy {
        allow_edits: true,
        ..Default::default()
    };
    let (scopes, _, _) =
        crate::workbench::missions::roles(&f.store, &source, "study", "Study", &policy).unwrap();
    let id = |n: usize| scopes[n].session_id.clone().unwrap();
    let (shared, root) = prepare(&f, &id(0));
    write(f.root.join("paper.md"), "Tuesday");
    let working = hold_turns(TurnScope::Conversation(id(0))).unwrap();
    assert_eq!(prepare(&f, &id(2)).0, shared);
    assert_eq!(text(root.join("paper.md")), "Monday");
    drop(working);
    assert_eq!(prepare(&f, &id(2)).0, shared);
    assert_eq!(text(root.join("paper.md")), "Tuesday");
}
