use super::*;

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
    let error = stage_text(
        &f.store,
        &f.ws,
        &cp,
        "notes.md",
        Some(&hash(b"notes")),
        "edited",
    )
    .unwrap_err();
    assert!(error.message.contains("this working copy"), "{error:?}");
    assert_eq!(fs::read_to_string(copy.join("notes.md")).unwrap(), "notes");
    drop(held);
    stage_text(
        &f.store,
        &f.ws,
        &cp,
        "notes.md",
        Some(&hash(b"notes")),
        "edited",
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
