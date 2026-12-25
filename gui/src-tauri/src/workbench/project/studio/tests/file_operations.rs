use super::super::super::decode;
use super::super::super::{agent_locks, inventory, records, session_task_root, Checkpoint};
use super::*;
use std::path::Path;

#[test]
fn file_operations_run_through_studio_and_stay_on_record() {
    let f = fixture();
    fs::write(f.root.join("one.txt"), "one").unwrap();
    fs::write(f.root.join("two.txt"), "two").unwrap();
    act(
        &f,
        StudioAction::CreateFolder {
            path: "archive".into(),
        },
    );
    let moved = act(
        &f,
        StudioAction::MoveEntry {
            from: "one.txt".into(),
            to: "archive/one.txt".into(),
        },
    );
    assert_eq!(moved["to"], "archive/one.txt");
    assert_eq!(
        fs::read_to_string(f.root.join("archive/one.txt")).unwrap(),
        "one"
    );
    let recorded: i64 = f
        .store
        .connection()
        .unwrap()
        .query_row(
            "SELECT COUNT(*) FROM project_operations WHERE response_json LIKE '%archive/one.txt%'",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(recorded, 1);
    let collision = studio_mutate(
        &f.store,
        StudioMutation {
            workspace_id: f.ws.clone(),
            operation_id: id("test").unwrap(),
            action: StudioAction::MoveEntry {
                from: "two.txt".into(),
                to: "archive/one.txt".into(),
            },
        },
    )
    .unwrap_err();
    assert!(collision.message.contains("Already exists"));
    assert_eq!(fs::read_to_string(f.root.join("two.txt")).unwrap(), "two");
    assert_eq!(
        fs::read_to_string(f.root.join("archive/one.txt")).unwrap(),
        "one"
    );
    let outside = f._temp.path().join("outside.csv");
    fs::write(&outside, "a,b\n").unwrap();
    act(
        &f,
        StudioAction::ImportFile {
            directory: "archive".into(),
            source: outside.to_string_lossy().into_owned(),
        },
    );
    assert_eq!(
        fs::read_to_string(f.root.join("archive/outside.csv")).unwrap(),
        "a,b\n"
    );
    assert!(fs::metadata(&outside).is_ok());
    let taken = |action| {
        studio_mutate(
            &f.store,
            StudioMutation {
                workspace_id: f.ws.clone(),
                operation_id: id("test").unwrap(),
                action,
            },
        )
        .unwrap_err()
        .message
    };
    assert_eq!(
        taken(StudioAction::ImportFile {
            directory: "archive".into(),
            source: outside.to_string_lossy().into_owned(),
        }),
        "Already exists: archive/outside.csv"
    );
    act(
        &f,
        StudioAction::CreateFile {
            checkpoint_id: None,
            path: "archive/empty.md".into(),
            base64: String::new(),
        },
    );
    assert_eq!(
        taken(StudioAction::CreateFile {
            checkpoint_id: None,
            path: "archive/empty.md".into(),
            base64: String::new(),
        }),
        "Already exists: archive/empty.md"
    );
    assert_eq!(
        fs::metadata(f.root.join("archive/empty.md")).unwrap().len(),
        0
    );
}

fn working_copy(f: &Fixture, paths: &[&str]) -> String {
    let task = tasks::create_task(&f.store, &f.ws, "Edit".into(), None, vec![], vec![]).unwrap();
    tasks::checkpoint(
        &f.store,
        &f.ws,
        &task.id,
        paths.iter().map(|p| p.to_string()).collect(),
        "copy",
    )
    .unwrap()
    .id
}

#[test]
fn a_copy_with_a_job_in_it_takes_no_staged_edit() {
    let f = fixture();
    fs::write(f.root.join("notes.md"), "notes").unwrap();
    let cp = working_copy(&f, &["notes.md"]);
    let copy = session_task_root(&f.store, &f.ws, &cp).unwrap();
    let held = research::jobs::hold_folder_for_test(&f.ws, &copy);
    // The job declared none of this file, but capture would refuse the copy.
    let error = save_text(
        &f.store,
        &f.ws,
        Some(&cp),
        "notes.md",
        &hash(b"notes"),
        "edited",
        tasks::Author::Researcher,
    )
    .unwrap_err();
    assert!(error.message.contains("this working copy"), "{error:?}");
    assert_eq!(fs::read_to_string(copy.join("notes.md")).unwrap(), "notes");
    drop(held);
    save_text(
        &f.store,
        &f.ws,
        Some(&cp),
        "notes.md",
        &hash(b"notes"),
        "edited",
        tasks::Author::Researcher,
    )
    .unwrap();
    assert_eq!(fs::read_to_string(copy.join("notes.md")).unwrap(), "edited");
}

#[test]
fn a_build_in_a_working_copy_subfolder_can_be_saved() {
    let f = fixture();
    fs::create_dir(f.root.join("paper")).unwrap();
    fs::write(f.root.join("paper/main.tex"), "\\documentclass{article}").unwrap();
    let cp = working_copy(&f, &["paper/main.tex"]);
    let config = BuildConfig {
        document_id: None,
        name: "Paper".into(),
        checkpoint_id: Some(cp.clone()),
        directory: "paper".into(),
        root_document: "main.tex".into(),
        expected_pdf: "main.pdf".into(),
        engine: "pdflatex".into(),
        automatic_dependencies: false,
        executable: None,
        timeout_seconds: 120,
        inputs: vec!["main.tex".into()],
        advanced_argv: None,
    };
    save_build(&f.store, &f.ws, None, 0, config.clone()).unwrap();
    let mut escape = config;
    escape.directory = "..".into();
    assert!(save_build(&f.store, &f.ws, None, 0, escape).is_err());
}

#[test]
fn direct_and_inherited_assistant_locks_allow_researcher_saves() {
    for locked in ["paper/main.tex", "paper"] {
        let f = fixture();
        let path = "paper/main.tex";
        fs::create_dir(f.root.join("paper")).unwrap();
        fs::write(f.root.join(path), "old").unwrap();
        agent_locks::set(&f.store, &f.ws, locked, true).unwrap();
        let saved = act(
            &f,
            StudioAction::SaveText {
                checkpoint_id: None,
                path: path.into(),
                expected_hash: hash(b"old"),
                content: "new".into(),
            },
        );
        assert_eq!(fs::read_to_string(f.root.join(path)).unwrap(), "new");
        assert!(agent_locks::admit(&f.store, &f.ws, &f.root, path).is_err());
        assert!(open_tasks(&f).is_empty());
        tasks::undo(
            &f.store,
            &f.ws,
            saved["application"]["id"].as_str().unwrap(),
        )
        .unwrap();
        assert_eq!(fs::read_to_string(f.root.join(path)).unwrap(), "old");
    }
}

#[test]
fn a_save_racing_an_external_edit_retires_its_copy_and_can_be_retried() {
    let f = fixture();
    let path = f.root.join("main.tex");
    fs::write(&path, "old").unwrap();
    let external = path.clone();
    // The project changes while the private copy's new contents are captured.
    inventory::AFTER_LISTING.with(|hook| {
        *hook.borrow_mut() = Some(Box::new(move || fs::write(&external, "external").unwrap()));
    });
    let saved = save_text(
        &f.store,
        &f.ws,
        None,
        "main.tex",
        &hash(b"old"),
        "new",
        tasks::Author::Researcher,
    );
    inventory::AFTER_LISTING.with(|hook| *hook.borrow_mut() = None);
    assert!(saved.unwrap_err().message.contains("External change"));
    assert_eq!(fs::read_to_string(&path).unwrap(), "external");
    assert!(open_tasks(&f).is_empty());
    let checkpoints = records(&f.store, &f.ws, "checkpoint").unwrap();
    assert_eq!(checkpoints.len(), 1);
    let checkpoint: Checkpoint = decode(&checkpoints[0]).unwrap();
    assert_eq!(checkpoint.state, "rejected");
    assert!(!Path::new(&checkpoint.task_root).exists());
    save_text(
        &f.store,
        &f.ws,
        None,
        "main.tex",
        &hash(b"external"),
        "new",
        tasks::Author::Researcher,
    )
    .unwrap();
    assert_eq!(fs::read_to_string(&path).unwrap(), "new");
}

#[test]
fn a_save_that_landed_is_reported_as_saved_when_removing_its_copy_fails() {
    let f = fixture();
    fs::write(f.root.join("notes.md"), "first").unwrap();
    let opened = editor_file(&f.store, &f.ws, None, "notes.md").unwrap();
    tasks::FAIL_SAVE_TIDY_UP.with(|fail| fail.set(true));
    let saved = act(
        &f,
        StudioAction::SaveText {
            checkpoint_id: None,
            path: "notes.md".into(),
            expected_hash: opened.hash,
            content: "second".into(),
        },
    );
    assert!(!tasks::FAIL_SAVE_TIDY_UP.with(|fail| fail.get()));
    assert_eq!(saved["saved"], true);
    assert_eq!(saved["hash"], json!(hash(b"second")));
    assert_eq!(
        fs::read_to_string(f.root.join("notes.md")).unwrap(),
        "second"
    );
    // The editor's next save starts from the hash it was given.
    let again = act(
        &f,
        StudioAction::SaveText {
            checkpoint_id: None,
            path: "notes.md".into(),
            expected_hash: saved["hash"].as_str().unwrap().into(),
            content: "third".into(),
        },
    );
    assert_eq!(again["saved"], true);
    assert_eq!(
        fs::read_to_string(f.root.join("notes.md")).unwrap(),
        "third"
    );
}

#[test]
fn comments_follow_a_renamed_file_and_folder() {
    let f = fixture();
    fs::create_dir(f.root.join("sections")).unwrap();
    fs::write(f.root.join("sections/intro.tex"), "Buses run late.").unwrap();
    fs::write(f.root.join("sections.tex"), "Another file.").unwrap();
    let conn = f.store.connection().unwrap();
    for (id, key) in [
        ("file", r#"source:[null,"sections/intro.tex"]"#),
        ("sibling", r#"source:[null,"sections.tex"]"#),
        ("copy", r#"source:["task","sections/intro.tex"]"#),
        ("pdf", "pdf-bytes:sections"),
    ] {
        conn.execute(
            "INSERT INTO passage_comments(id,workspace_id,document_key,anchor_json,body) VALUES(?1,?2,?3,'{}','Comment')",
            rusqlite::params![id, f.ws, key],
        )
        .unwrap();
    }
    for (from, to) in [
        ("sections", "text"),
        ("text/intro.tex", "text/Über \"uns\".tex"),
    ] {
        if cfg!(windows) && to.contains('"') {
            continue;
        }
        act(
            &f,
            StudioAction::MoveEntry {
                from: from.into(),
                to: to.into(),
            },
        );
    }
    let key = |id: &str| -> String {
        conn.query_row(
            "SELECT document_key FROM passage_comments WHERE id=?1",
            [id],
            |row| row.get(0),
        )
        .unwrap()
    };
    let expected = if cfg!(windows) {
        r#"source:[null,"text/intro.tex"]"#
    } else {
        // As `JSON.stringify` writes it, which the reader looks up.
        r#"source:[null,"text/Über \"uns\".tex"]"#
    };
    assert_eq!(key("file"), expected);
    assert_eq!(key("sibling"), r#"source:[null,"sections.tex"]"#);
    assert_eq!(key("copy"), r#"source:["task","sections/intro.tex"]"#);
    assert_eq!(key("pdf"), "pdf-bytes:sections");
}
