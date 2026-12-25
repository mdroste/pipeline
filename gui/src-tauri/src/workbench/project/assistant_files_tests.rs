//! File creation shares acceptance, conflict detection, and undo with text edits.
use super::test_support::*;
use super::*;
use base64::Engine as _;

fn create(
    f: &Fixture,
    checkpoint: Option<&str>,
    path: &str,
    bytes: &[u8],
    operation: &str,
) -> WorkbenchResult<Value> {
    studio_mutate(
        &f.store,
        StudioMutation {
            workspace_id: f.ws.clone(),
            operation_id: operation.into(),
            action: StudioAction::CreateFile {
                checkpoint_id: checkpoint.map(str::to_owned),
                path: path.into(),
                base64: base64::engine::general_purpose::STANDARD.encode(bytes),
            },
        },
    )
}

#[test]
fn new_binary_files_are_recoverable_and_never_replace_existing_paths() {
    let f = fixture();
    let created = create(&f, None, "downloads/data.bin", &[0, 255, 1], "create").unwrap();
    assert_eq!(
        fs::read(f.root.join("downloads/data.bin")).unwrap(),
        [0, 255, 1]
    );
    assert_eq!(
        create(&f, None, "downloads/data.bin", &[0, 255, 1], "create").unwrap(),
        created
    );
    assert!(create(&f, None, "downloads/data.bin", b"clobber", "other").is_err());
    let application = created["application"]["id"].as_str().unwrap();
    tasks::undo(&f.store, &f.ws, application).unwrap();
    assert!(!f.root.join("downloads/data.bin").exists());
}

#[test]
fn new_working_copy_files_wait_for_acceptance() {
    let f = fixture();
    let cp = copy(&f, &[]);
    let created = create(&f, Some(&cp.id), "new/paper.md", b"Draft", "create").unwrap();
    assert!(created["application"].is_null());
    assert!(!f.root.join("new/paper.md").exists());
    let cp = record(&f.store, &f.ws, &cp.id, "checkpoint").unwrap();
    tasks::apply(
        &f.store,
        &f.ws,
        &cp.id,
        vec!["new/paper.md".into()],
        cp.revision,
    )
    .unwrap();
    assert_eq!(fs::read(f.root.join("new/paper.md")).unwrap(), b"Draft");
}

#[test]
fn a_draft_whose_file_went_can_become_a_new_file_but_never_replaces_one() {
    let f = fixture();
    let working = f.root.clone();
    let cp = copy(&f, &[]);
    let edit_copy = PathBuf::from(cp.body["taskRoot"].as_str().unwrap());
    for (checkpoint, root) in [(None, &working), (Some(cp.id.as_str()), &edit_copy)] {
        fs::write(root.join("draft.tex"), "saved").unwrap();
        let opened = editor_file(&f.store, &f.ws, checkpoint, "draft.tex").unwrap();
        fs::remove_file(root.join("draft.tex")).unwrap();
        let save = |operation: &str| {
            studio_mutate(
                &f.store,
                StudioMutation {
                    workspace_id: f.ws.clone(),
                    operation_id: format!("{operation}-{}", checkpoint.is_some()),
                    action: StudioAction::SaveText {
                        checkpoint_id: checkpoint.map(str::to_owned),
                        path: "draft.tex".into(),
                        expected_hash: opened.hash.clone(),
                        content: "my draft".into(),
                    },
                },
            )
        };
        // Both editors tell this apart from every other failure by its code.
        assert_eq!(save("save").unwrap_err().code, "file_missing");
        let missing = editor_file(&f.store, &f.ws, checkpoint, "draft.tex").unwrap_err();
        assert_eq!(missing.code, "file_missing");
        let operation = |name: &str| format!("{name}-{}", checkpoint.is_some());
        create(
            &f,
            checkpoint,
            "draft.tex",
            b"my draft",
            &operation("create"),
        )
        .unwrap();
        assert_eq!(
            fs::read_to_string(root.join("draft.tex")).unwrap(),
            "my draft"
        );
        assert!(create(&f, checkpoint, "draft.tex", b"other", &operation("again")).is_err());
        assert_eq!(
            fs::read_to_string(root.join("draft.tex")).unwrap(),
            "my draft"
        );
    }
}

#[test]
fn creates_reject_traversal_metadata_and_linked_parents() {
    let f = fixture();
    for path in ["../escape", "/tmp/escape", ".git/config"] {
        assert!(create(&f, None, path, b"bad", path).is_err());
    }
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(f._temp.path(), f.root.join("linked")).unwrap();
        assert!(create(&f, None, "linked/escape", b"bad", "linked").is_err());
        assert!(!f._temp.path().join("escape").exists());
    }
}

#[test]
fn a_taken_path_is_named_for_a_person_and_explained_to_an_assistant() {
    let f = fixture();
    fs::write(f.root.join("notes.md"), "mine").unwrap();
    let person = create(&f, None, "notes.md", b"new", "person").unwrap_err();
    assert_eq!(person.message, "Already exists: notes.md");

    let session = f
        .store
        .create_session(crate::workbench::store::CreateSessionRequest {
            workspace_id: Some(f.ws.clone()),
            title: "Paper chat".into(),
            operation_id: "session".into(),
        })
        .unwrap()
        .record;
    f.store
        .update_session(crate::workbench::store::UpdateSessionRequest {
            session_id: session.id.clone(),
            expected_revision: session.revision,
            operation_id: "edit".into(),
            overrides: Some(
                json!({"mode":"edit","fileMode":"direct","runtime":"openai-api","model":"fixture"}),
            ),
            draft: None,
            title: None,
            archived: None,
            preset_id: None,
            paper_id: None,
            clear_paper: None,
        })
        .unwrap();
    let assistant = assistant_files::call(
        &f.store,
        &session.id,
        "project_create",
        &json!({"path":"notes.md","content":"new"}),
        "assistant",
    )
    .unwrap_err();
    assert!(assistant.message.contains("project_edit"), "{assistant:?}");
    assert_eq!(fs::read_to_string(f.root.join("notes.md")).unwrap(), "mine");
}

#[test]
fn project_files_lists_without_hashes_and_leaves_out_excluded_folders() {
    let f = fixture();
    fs::write(f.root.join("paper.tex"), "draft").unwrap();
    fs::create_dir(f.root.join("data")).unwrap();
    fs::write(f.root.join("data/raw.csv"), "1,2").unwrap();
    mutation(
        &f,
        ProjectAction::SaveHome {
            expected_revision: 0,
            settings: ProjectHomeSettings {
                ignored_paths: vec!["data".into()],
                ..Default::default()
            },
        },
    );
    let session = f
        .store
        .create_session(crate::workbench::store::CreateSessionRequest {
            workspace_id: Some(f.ws.clone()),
            title: "Paper chat".into(),
            operation_id: "session".into(),
        })
        .unwrap()
        .record;
    let listed =
        assistant_files::call(&f.store, &session.id, "project_files", &json!({}), "list").unwrap();
    assert_eq!(
        listed["files"],
        json!([{"path":"paper.tex","size":5,"status":"current"}])
    );
    assert_eq!(listed["truncated"], false);
}

#[test]
fn project_read_gives_a_data_files_dictionary_and_never_its_rows() {
    let f = fixture();
    fs::create_dir(f.root.join("data")).unwrap();
    fs::write(
        f.root.join("data/survey.dta"),
        crate::workbench::data::stata_fixture(),
    )
    .unwrap();
    fs::write(
        f.root.join("data/panel.PARQUET"),
        crate::workbench::data::parquet_fixture(),
    )
    .unwrap();
    fs::write(f.root.join("data/renamed.dta"), "id,wage\n1,2\n").unwrap();
    let session = f
        .store
        .create_session(crate::workbench::store::CreateSessionRequest {
            workspace_id: Some(f.ws.clone()),
            title: "Data chat".into(),
            operation_id: "session".into(),
        })
        .unwrap()
        .record;
    let read = |path: &str| {
        assistant_files::call(
            &f.store,
            &session.id,
            "project_read",
            &json!({ "path": path }),
            "read",
        )
    };
    let stata = read("data/survey.dta").unwrap();
    assert_eq!(
        (
            &stata["kind"],
            &stata["format"],
            &stata["rows"],
            &stata["variables"]
        ),
        (
            &json!("data_dictionary"),
            &json!("stata"),
            &json!(4),
            &json!(7)
        )
    );
    // No hash: a data file is not something project_edit can replace.
    assert!(stata.get("hash").is_none());
    let text = stata["text"].as_str().unwrap();
    assert!(text.starts_with("data/survey.dta: Stata data (format 118) file"));
    assert!(text.contains("sex | byte | %8.0g | sexlbl | Sex of respondent\n"));
    for value in ["1234.5", "Zoë", "A long answer"] {
        assert!(!stata.to_string().contains(value), "{value}");
    }
    let parquet = read("data/panel.PARQUET").unwrap();
    assert_eq!(
        (&parquet["rows"], &parquet["variables"]),
        (&json!(3), &json!(12))
    );
    assert!(parquet["text"]
        .as_str()
        .unwrap()
        .contains("\nwage | double\n"));
    assert!(!parquet.to_string().contains("SECRET"));
    // A text file under a data name is refused, not read as text.
    let renamed = read("data/renamed.dta").unwrap_err();
    assert!(
        renamed.message.contains("dictionary of this data file"),
        "{}",
        renamed.message
    );
    assert!(!renamed.message.contains("wage"));
    let description = &assistant_files::catalog(false)[1]["description"];
    assert!(description
        .as_str()
        .unwrap()
        .contains("returns its dictionary"));
}

#[test]
fn agent_locks_block_file_tools_but_keep_other_project_files_editable() {
    let f = fixture();
    fs::write(f.root.join("notes.md"), "mine").unwrap();
    let session = f
        .store
        .create_session(crate::workbench::store::CreateSessionRequest {
            workspace_id: Some(f.ws.clone()),
            title: "Paper chat".into(),
            operation_id: "session".into(),
        })
        .unwrap()
        .record;
    f.store
        .update_session(crate::workbench::store::UpdateSessionRequest {
            session_id: session.id.clone(),
            expected_revision: session.revision,
            operation_id: "edit".into(),
            overrides: Some(
                json!({"mode":"edit","fileMode":"direct","runtime":"openai-api","model":"fixture"}),
            ),
            draft: None,
            title: None,
            archived: None,
            preset_id: None,
            paper_id: None,
            clear_paper: None,
        })
        .unwrap();

    agent_locks::set(&f.store, &f.ws, "notes.md", true).unwrap();
    let result = assistant_files::call(
        &f.store,
        &session.id,
        "project_edit",
        &json!({"path":"notes.md","expectedHash":hash(b"mine"),"content":"changed"}),
        "locked-edit",
    )
    .unwrap_err();
    assert!(result.message.contains("locked"), "{result:?}");
    assert_eq!(fs::read(f.root.join("notes.md")).unwrap(), b"mine");
    assistant_files::call(
        &f.store,
        &session.id,
        "project_create",
        &json!({"path":"other.md","content":"new"}),
        "allowed-create",
    )
    .unwrap();
    assert_eq!(fs::read(f.root.join("other.md")).unwrap(), b"new");
}
