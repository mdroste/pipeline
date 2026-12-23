use super::*;

#[test]
fn text_artifacts_are_immutable_and_hash_checked() {
    let temp = tempfile::tempdir().unwrap();
    let s = Store::open(temp.path()).unwrap();
    let a = adapters::snapshot(&s, &Scope::default(), json!("Original paper"), "paper.md").unwrap();
    let b = adapters::snapshot(&s, &Scope::default(), json!("Revised paper"), "paper.md").unwrap();
    assert_ne!(a["hash"], b["hash"]);
    assert!(adapters::artifact_path(&s, &a).is_ok());
    std::fs::write(a["path"].as_str().unwrap(), "Changed externally").unwrap();
    assert!(adapters::artifact_path(&s, &a).is_err());
    assert!(adapters::snapshot(&s, &Scope::default(), json!("bad"), "../escape").is_err());
}

#[test]
fn file_and_tex_tree_snapshots_are_scoped() {
    let temp = tempfile::tempdir().unwrap();
    let source = temp.path().join("paper");
    std::fs::create_dir(&source).unwrap();
    std::fs::write(source.join("main.tex"), "\\input{chapter}").unwrap();
    std::fs::write(source.join("chapter.tex"), "Research").unwrap();
    let s = Store::open(&temp.path().join("tasks")).unwrap();
    let scope = Scope {
        runtime_root: Some(source.to_string_lossy().into()),
        root_identity: Some(crate::workbench::store::root_identity(&source).unwrap()),
        ..Scope::default()
    };
    let artifact = adapters::snapshot(&s, &scope, json!({"path":source}), "paper").unwrap();
    assert_eq!(artifact["kind"], "artifactTree");
    assert_eq!(artifact["manifest"].as_array().unwrap().len(), 2);
    assert!(adapters::artifact_path(&s, &artifact).is_ok());
    let relative_tree = adapters::snapshot(&s, &scope, json!({"path":"."}), "paper").unwrap();
    assert_eq!(relative_tree["hash"], artifact["hash"]);
    let relative_file =
        adapters::snapshot(&s, &scope, json!({"path":"chapter.tex"}), "chapter.tex").unwrap();
    assert_eq!(relative_file["kind"], "artifact");
    assert_eq!(
        std::fs::read_to_string(adapters::artifact_path(&s, &relative_file).unwrap()).unwrap(),
        "Research"
    );
    let outside = temp.path().join("outside.md");
    std::fs::write(&outside, "Outside").unwrap();
    assert!(adapters::snapshot(&s, &scope, json!({"path":outside}), "paper.md").is_err());
}

#[test]
fn the_review_template_saves_only_the_assistants_final_answer() {
    use crate::agent_runtime::events::NormalizedEvent;
    use crate::workbench::store::{CreateSessionRequest, Store as Workspace};
    let temp = tempfile::tempdir().unwrap();
    let w = Workspace::open_at(&temp.path().join("workspace")).unwrap();
    let session = w
        .create_session(CreateSessionRequest {
            workspace_id: None,
            title: "Draft".into(),
            operation_id: "draft-session".into(),
        })
        .unwrap()
        .record
        .id;
    let binding = w
        .bind_session(&session, "test-runtime", "thread-1")
        .unwrap();
    w.record_turn_submission(&binding.id, "task-draft", "turn-1")
        .unwrap();
    let items = json!([
        {"id":"a","type":"agentMessage","text":"I'll inspect the project files first","phase":"commentary"},
        {"id":"b","type":"commandExecution","command":"ls"},
        {"id":"c","type":"agentMessage","text":"# The paper\n\nThe argument.","phase":"final_answer"},
    ]);
    w.project_codex_event(
        &binding.id,
        &NormalizedEvent::TurnCompleted {
            epoch: 1,
            thread_id: "thread-1".into(),
            turn_id: "turn-1".into(),
            status: "completed".into(),
            turn: json!({"id":"turn-1","status":"completed","items":items}),
        },
    )
    .unwrap();
    let draft = crate::workbench::tasks::outcome(&w, &session, "task-draft")
        .unwrap()
        .unwrap();

    let fixture = include_str!("../fixtures/review-chain.json");
    assert!(!fixture.contains("\"/text\""));
    let chain: Chain = serde_json::from_str(fixture).unwrap();
    let Action::Snapshot {
        input, filename, ..
    } = &chain.steps[1].action
    else {
        panic!("The template saves the draft second");
    };
    let saved = input.resolve(&json!({"draft":draft}), &json!({})).unwrap();
    let s = Store::open(&temp.path().join("tasks")).unwrap();
    let artifact = adapters::snapshot(&s, &Scope::default(), saved, filename).unwrap();
    assert_eq!(
        std::fs::read_to_string(adapters::artifact_path(&s, &artifact).unwrap()).unwrap(),
        "# The paper\n\nThe argument."
    );
}

fn folder_scope(root: &std::path::Path) -> Scope {
    Scope {
        runtime_root: Some(root.to_string_lossy().into_owned()),
        root_identity: Some(crate::workbench::store::root_identity(root).unwrap()),
        ..Scope::default()
    }
}

#[test]
fn a_latex_version_holds_the_whole_paper_and_notices_any_of_its_files() {
    let temp = tempfile::tempdir().unwrap();
    let store = Store::open(&temp.path().join("tasks")).unwrap();
    let project = temp.path().join("project");
    for folder in ["paper/sections", "output"] {
        std::fs::create_dir_all(project.join(folder)).unwrap();
    }
    let write = |name: &str, text: &str| std::fs::write(project.join(name), text).unwrap();
    write(
        "paper/main.tex",
        "\\documentclass{article}\\begin{document}\\input{sections/intro}\\input{../output/table1}\\input{../../secret}\\end{document}",
    );
    write("paper/sections/intro.tex", "First draft");
    write("output/table1.tex", "0.042");
    write("output/panel.csv", "a,b");
    std::fs::write(temp.path().join("secret.tex"), "outside the project").unwrap();
    let scope = folder_scope(&project);
    let save = || {
        let input = json!({"path":"paper/main.tex"});
        adapters::save_version(&store, &scope, input, "main.tex").unwrap()
    };
    let first = save();
    assert_eq!(first["kind"], "artifactTree");
    assert_eq!(first["main"], "paper/main.tex");
    let saved: Vec<_> = first["manifest"]
        .as_array()
        .unwrap()
        .iter()
        .map(|file| file["path"].as_str().unwrap())
        .collect();
    assert_eq!(
        saved,
        [
            "output/table1.tex",
            "paper/main.tex",
            "paper/sections/intro.tex"
        ],
        "only the paper's own files inside the conversation's folder"
    );
    let (path, read_as) = adapters::review_input(&store, &first, "document").unwrap();
    assert!(path.ends_with("main.tex"), "{path}");
    assert_eq!(read_as, "document");
    let whole = crate::pipeline::extract::latex_files(std::path::Path::new(&path)).unwrap();
    assert_eq!(whole.len(), 3, "a Review of the version finds every file");
    assert_eq!(
        adapters::export_file(&store, &first).unwrap().name,
        "main.zip"
    );

    assert_eq!(save()["hash"], first["hash"]);
    write("paper/sections/intro.tex", "Revised");
    assert_ne!(save()["hash"], first["hash"]);
    // A file that stands alone is still saved as itself.
    let table = json!({"path":"output/table1.tex"});
    let table = adapters::save_version(&store, &scope, table, "table1.tex").unwrap();
    assert_eq!(table["kind"], "artifact");
}

#[test]
fn a_review_reads_a_saved_folder_as_what_it_holds() {
    let temp = tempfile::tempdir().unwrap();
    let store = Store::open(&temp.path().join("tasks")).unwrap();
    let project = temp.path().join("project");
    std::fs::create_dir_all(project.join("paper")).unwrap();
    std::fs::create_dir_all(project.join("code")).unwrap();
    let paper = "\\documentclass{article}\\begin{document}Paper\\end{document}";
    std::fs::write(project.join("paper/main.tex"), paper).unwrap();
    std::fs::write(project.join("code/run.do"), "reg y x").unwrap();
    std::fs::write(project.join("notes.md"), "Notes").unwrap();
    let scope = folder_scope(&project);
    for (saved, asked, read_as) in [
        ("paper", "document", "latex_project"),
        ("code", "document", "source_tree"),
        ("paper", "source_tree", "source_tree"),
        ("notes.md", "document", "document"),
    ] {
        let version =
            adapters::save_version(&store, &scope, json!({"path":saved}), "version").unwrap();
        let (_, found) = adapters::review_input(&store, &version, asked).unwrap();
        assert_eq!(found, read_as, "{saved} as {asked}");
    }
}
