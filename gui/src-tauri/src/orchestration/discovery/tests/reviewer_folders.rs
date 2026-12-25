//! What a step's isolated folder holds, and how long it is kept.
use super::Value;
use super::*;

const MIB: u64 = 1024 * 1024;

fn file(name: &str, hash: &str, bytes: u64) -> Value {
    json!({"kind":"artifact","filename":name,"hash":hash,"bytes":bytes})
}

fn version(cited: &[&str], artifacts: BTreeMap<String, Value>) -> PaperVersion {
    serde_json::from_value(json!({
        "version": 1,
        "hash": "version",
        "manuscript": {
            "title": "T", "abstractText": "A", "markdown": "", "latex": "", "bibliography": "",
            "evidenceIds": cited, "limitations": [], "responseToReview": [], "files": []
        },
        "artifacts": artifacts,
        "reviews": [],
        "externalReview": null
    }))
    .unwrap()
}

/// 30 MiB of inputs, four 10 MiB research rounds, and an input listed again.
fn long_record() -> (BTreeMap<String, Value>, BTreeMap<String, Value>) {
    let inputs: BTreeMap<_, _> = (0..3)
        .map(|n| {
            (
                format!("input-{n}"),
                file("in.csv", &format!("in{n}"), 10 * MIB),
            )
        })
        .collect();
    let mut evidence = inputs.clone();
    for round in 1..=4 {
        evidence.insert(
            format!("r{round}-dossier"),
            file("dossier.json", &format!("d{round}"), 1024),
        );
        evidence.insert(
            format!("r{round}-file0"),
            file("data.csv", &format!("f{round}"), 10 * MIB),
        );
    }
    evidence.insert("r2-file1".into(), file("in.csv", "in0", 10 * MIB));
    (inputs, evidence)
}

#[test]
fn a_challenge_folder_fits_the_limit_and_keeps_the_latest_round() {
    let (inputs, evidence) = long_record();
    let folder = bundle::reviewer_bundle(&inputs, &evidence, None, true);
    check_artifacts(&folder.files).unwrap();
    assert!(folder.files.contains_key("r4-file0-data.csv"));
    assert!(folder.files.contains_key("input-0"));
    assert_eq!(folder.omitted, ["r1-file0"]);
    assert_eq!(folder.duplicates["r2-file1"], "input-0");
}

#[test]
fn a_paper_review_folder_keeps_the_manuscript_and_its_cited_evidence_first() {
    let (inputs, evidence) = long_record();
    let mut artifacts = BTreeMap::new();
    artifacts.insert("paper.md".to_string(), file("paper.md", "md", 1024));
    artifacts.insert(
        "attachment-0-paper.pdf".to_string(),
        file("paper.pdf", "pdf", 20 * MIB),
    );
    let v = version(&["r1-file0"], artifacts);
    let folder = bundle::reviewer_bundle(&inputs, &evidence, Some(&v), false);
    check_artifacts(&folder.files).unwrap();
    for name in ["paper.md", "attachment-0-paper.pdf", "r1-file0-data.csv"] {
        assert!(folder.files.contains_key(name), "{name}");
    }
    // Inputs come next, so newer uncited rounds are what is left out.
    assert!(folder.files.contains_key("input-2"));
    assert!(folder.omitted.contains(&"r4-file0".to_string()));
    assert!(!folder.omitted.contains(&"r1-file0".to_string()));
}

#[test]
fn a_large_pdf_and_large_inputs_still_reach_the_reviewer() {
    let inputs = BTreeMap::from([("input-0".to_string(), file("in.csv", "in", 40 * MIB))]);
    let mut artifacts = BTreeMap::new();
    artifacts.insert("paper.md".to_string(), file("paper.md", "md", 1024));
    artifacts.insert(
        "attachment-0-paper.pdf".to_string(),
        file("paper.pdf", "pdf", 40 * MIB),
    );
    let v = version(&[], artifacts);
    let folder = bundle::reviewer_bundle(&inputs, &inputs, Some(&v), false);
    check_artifacts(&folder.files).unwrap();
    assert!(folder.files.contains_key("attachment-0-paper.pdf"));
    assert_eq!(folder.omitted, ["input-0"]);
}

#[test]
fn the_reviewer_prompt_names_files_left_out_of_its_folder() {
    let mut p = fixture(Mode::Unsupervised, 50);
    until_selection(&mut p);
    assert_eq!(p.run.phase, Phase::Research { paper: 0 });
    let (inputs, evidence) = long_record();
    p.run.input_artifacts = inputs;
    p.papers[0].evidence = evidence;
    p.run.phase = Phase::Challenge { paper: 0 };
    let prompt = prompts::prompt(&p).unwrap();
    assert!(prompt.contains(r#""notInFolder":["r1-file0"]"#), "{prompt}");
    assert!(prompt.contains(r#""inFolder":false"#));
    assert!(prompt.contains(r#""inFolderAs":"input-0""#));
    assert!(prompt.contains("captured but not provided in this folder"));

    p.papers[0].evidence.retain(|id, _| !id.starts_with('r'));
    let prompt = prompts::prompt(&p).unwrap();
    assert!(!prompt.contains("notInFolder"));
    assert!(prompt.contains("Full captured files remain available"));
}

#[test]
fn a_pdf_is_bound_to_the_paper_tex_in_its_own_folder() {
    let files = |paths: &[&str]| paths.iter().map(|p| p.to_string()).collect::<Vec<_>>();
    let sources =
        artifacts::compiled_sources(&files(&["v2/paper.tex", "v2/paper.pdf", "v1/paper.tex"]))
            .unwrap();
    assert_eq!(sources["v2/paper.tex"], "paper.tex");
    assert_eq!(sources["v2/references.bib"], "references.bib");
    assert_eq!(sources["paper.tex"], "paper.tex");
    // An earlier version's source listed as a supporting file is not compared.
    assert!(!sources.contains_key("v1/paper.tex"));
    artifacts::compiled_sources(&files(&["paper.pdf", "paper.tex"])).unwrap();
    for listed in [
        &["v2/paper.pdf"][..],
        &["v2/paper.pdf", "paper.tex"],
        &["paper.pdf", "v2/paper.tex"],
    ] {
        let error = artifacts::compiled_sources(&files(listed)).unwrap_err();
        assert!(error.contains("paper.tex in the same folder"), "{error}");
    }
}

#[test]
fn a_draft_compiled_in_a_version_folder_is_captured_when_its_source_matches() {
    let temp = tempfile::tempdir().unwrap();
    let s = store::Store::open(&temp.path().join("tasks")).unwrap();
    let root = temp.path().join("paper");
    std::fs::create_dir_all(root.join("v2")).unwrap();
    let scope = store::Scope {
        runtime_root: Some(root.to_string_lossy().into_owned()),
        root_identity: Some(crate::workbench::store::root_identity(&root).unwrap()),
        ..store::Scope::default()
    };
    let latex = "\\documentclass{article}\\begin{document}Hi\\end{document}";
    std::fs::write(root.join("v2/paper.tex"), latex).unwrap();
    std::fs::write(root.join("v2/paper.pdf"), b"%PDF-1.4").unwrap();
    let manuscript = |latex: &str| -> Manuscript {
        serde_json::from_value(json!({
            "title": "T", "abstractText": "A", "markdown": "# T", "latex": latex,
            "bibliography": "", "evidenceIds": [], "limitations": [], "responseToReview": [],
            "files": ["v2/paper.tex", "v2/paper.pdf"]
        }))
        .unwrap()
    };
    let captured = match artifacts::capture_manuscript(&s, &scope, manuscript(latex)) {
        Ok(captured) => captured,
        Err(_) => panic!("a matching version-folder source must be accepted"),
    };
    assert!(captured.contains_key("attachment-1-paper.pdf"));
    match artifacts::capture_manuscript(&s, &scope, manuscript("\\documentclass{article}")) {
        Err(Rejection::Response(error)) => {
            assert!(error.contains("v2/paper.tex differs"), "{error}")
        }
        _ => panic!("a differing version-folder source must be refused"),
    }
}

#[tokio::test]
async fn an_adopted_action_folder_is_reclaimed_but_a_paper_folder_is_kept() {
    let _turn = crate::orchestration::tests::exclusive_turn_state().await;
    let temp = tempfile::tempdir().unwrap();
    let c = coordinator(&temp);
    // The paper's role is read-only here, as it is without computation.
    let (w, p, child, _) = author_turn(&c, crate::workbench::runtime_kind::API_NAMESPACE);
    let paper_session = child.scope.session_id.clone().unwrap();
    release_action_role(&p, &child).await;
    assert!(workspace::role_policy(&w, &paper_session)
        .unwrap()
        .is_some());
    assert!(workspace::runtime_root(&w, &paper_session)
        .unwrap()
        .is_some_and(|root| root.is_dir()));

    let (scope, _) = workspace::role(
        &w,
        &p.run.source_scope,
        &p.run.id,
        "action-9",
        false,
        p.run.deadline_at,
    )
    .unwrap();
    let action_session = scope.session_id.clone().unwrap();
    let folder = workspace::runtime_root(&w, &action_session)
        .unwrap()
        .unwrap();
    assert!(folder.is_dir());
    let mut action = child.clone();
    action.scope = scope;
    release_action_role(&p, &action).await;
    assert!(!folder.exists());
    assert!(workspace::role_policy(&w, &action_session).is_err());
}
