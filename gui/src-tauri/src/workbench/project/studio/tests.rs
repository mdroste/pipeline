use super::super::decode;
use super::super::{record, records, search_task_page};
use super::*;
#[cfg(target_os = "macos")]
use std::path::Path;
use std::path::PathBuf;
#[cfg(unix)]
use std::time::Duration;
mod context;
mod file_operations;
mod ignored_paths;
#[cfg(unix)]
mod job_queue;
#[cfg(unix)]
mod no_hard_links;
mod reports_and_citations;
mod scoped_ids;
mod text_imports;
mod zotero_import;
#[cfg(unix)]
static JOB_TEST_GATE: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
#[test]
fn bibtex_preserves_nested_fields_and_duplicate_keys() {
    let text =
        "@article{a, title={A {nested} title}, year=2020, custom={x,y}}\n@book{a,title=\"Second\"}";
    let entries = parse_bibtex(text).unwrap();
    assert_eq!(entries.len(), 2);
    assert_eq!(entries[0].fields["custom"], "x,y");
    assert!(entries[1].warnings[0].contains("Duplicate"));
    assert_eq!(&text[entries[0].start..entries[0].end], entries[0].raw);
    assert!(parse_bibtex("@article{x,title={unterminated}").is_err());
}
struct Fixture {
    _temp: tempfile::TempDir,
    store: Store,
    ws: String,
    root: PathBuf,
}
fn fixture() -> Fixture {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("project");
    fs::create_dir(&root).unwrap();
    let store = Store::open_at(&temp.path().join("store")).unwrap();
    let ws = store
        .create_workspace(crate::workbench::store::CreateWorkspaceRequest {
            name: "Studio".into(),
            root: Some(root.to_string_lossy().into_owned()),
            operation_id: "create".into(),
        })
        .unwrap()
        .record
        .id;
    Fixture {
        _temp: temp,
        store,
        ws,
        root,
    }
}
fn act(f: &Fixture, action: StudioAction) -> Value {
    studio_mutate(
        &f.store,
        StudioMutation {
            workspace_id: f.ws.clone(),
            operation_id: id("test").unwrap(),
            action,
        },
    )
    .unwrap()
}
fn open_tasks(f: &Fixture) -> Vec<ProjectRecord> {
    search_task_page(&f.store, &f.ws, None, "", "open")
        .unwrap()
        .records
}
fn paper(f: &Fixture, name: &str, text: &str) -> research::PaperWithRevision {
    fs::write(f.root.join(name), text).unwrap();
    research::import_paper(
        &f.store,
        research::ImportPaperRequest {
            workspace_id: f.ws.clone(),
            paper_id: None,
            title: name.into(),
            role: "other".into(),
            document_type: None,
            path: f.root.join(name).to_string_lossy().into_owned(),
            operation_id: id("paper").unwrap(),
        },
    )
    .unwrap()
}
#[cfg(unix)]
fn profile(
    f: &Fixture,
    command: &str,
    inputs: Vec<String>,
    outputs: Vec<String>,
) -> research::ExecutionProfile {
    let p = research::save_execution_profile(
        &f.store,
        research::SaveExecutionProfileRequest {
            profile_id: None,
            workspace_id: f.ws.clone(),
            name: "fixture".into(),
            adapter: "command".into(),
            argv: vec!["/bin/sh".into(), "-c".into(), command.into()],
            cwd: f.root.to_string_lossy().into_owned(),
            environment: json!({}),
            inputs,
            timeout_seconds: 10,
            outputs,
            expected_revision: None,
            operation_id: id("profile").unwrap(),
        },
    )
    .unwrap();
    let preview = research::preview_host_execution(&f.store, &p.id).unwrap();
    research::authorize_host_execution(&f.store, &p.id, &preview.fingerprint).unwrap();
    p
}
#[cfg(unix)]
fn exported_result(f: &Fixture, estimate: f64, units: &str) -> research::ResearchExecution {
    let payload = json!({"schema":"research-results-v1","results":[{"resultId":"coefficient","estimand":"slope","specificationId":"main","sampleId":"sample","estimate":estimate,"standardError":0.1,"confidenceInterval":[estimate-0.2,estimate+0.2],"n":100,"units":units,"transformation":null,"uncertaintyMethod":"OLS","sourceExecutionId":"forged-host-execution","artifactLocator":"forged.json"}]});
    fs::write(f.root.join("input.json"), payload.to_string()).unwrap();
    let p = profile(
        f,
        "cp input.json results.json",
        vec!["input.json".into()],
        vec!["results.json".into()],
    );
    let e = research::run_execution(
        &f.store,
        research::RunExecutionRequest {
            plan_id: None,
            profile_id: p.id,
            session_id: None,
            test_only: true,
            operation_id: id("execute").unwrap(),
        },
    )
    .unwrap();
    assert_eq!(e.outcome, "completed");
    e
}
#[cfg(unix)]
#[test]
fn editor_saves_are_conflict_aware_reversible_and_task_scoped() {
    let f = fixture();
    fs::write(f.root.join("main.tex"), "original").unwrap();
    let opened = editor_file(&f.store, &f.ws, None, "main.tex").unwrap();
    fs::write(f.root.join("main.tex"), "external edit").unwrap();
    assert!(save_text(
        &f.store,
        &f.ws,
        None,
        "main.tex",
        &opened.hash,
        "draft",
        tasks::Author::Researcher
    )
    .is_err());
    assert_eq!(
        fs::read_to_string(f.root.join("main.tex")).unwrap(),
        "external edit"
    );
    let opened = editor_file(&f.store, &f.ws, None, "main.tex").unwrap();
    let saved = act(
        &f,
        StudioAction::SaveText {
            checkpoint_id: None,
            path: "main.tex".into(),
            expected_hash: opened.hash,
            content: "accepted editor text".into(),
        },
    );
    assert_eq!(
        fs::read_to_string(f.root.join("main.tex")).unwrap(),
        "accepted editor text"
    );
    let app = saved["application"]["id"].as_str().unwrap();
    // A plain save leaves neither an open task nor a copy directory behind.
    assert!(open_tasks(&f).is_empty());
    let copies = fs::read_dir(f.store.root_path().join("project-copies").join(&f.ws))
        .map(|entries| {
            entries
                .flatten()
                .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
                .count()
        })
        .unwrap_or(0);
    assert_eq!(copies, 0);
    tasks::undo(&f.store, &f.ws, app).unwrap();
    assert_eq!(
        fs::read_to_string(f.root.join("main.tex")).unwrap(),
        "external edit"
    );
    assert!(editor_file(&f.store, &f.ws, None, "../secret.tex").is_err());
}
#[test]
fn build_config_is_inert_and_retains_declared_root() {
    let f = fixture();
    fs::create_dir(f.root.join("paper")).unwrap();
    fs::write(f.root.join("paper/main.tex"), "\\documentclass{article}").unwrap();
    let config = BuildConfig {
        document_id: None,
        name: "Paper".into(),
        checkpoint_id: None,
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
    let saved = save_build(&f.store, &f.ws, None, 0, config.clone()).unwrap();
    let p: research::ExecutionProfile =
        serde_json::from_value(saved.body["profile"].clone()).unwrap();
    assert!(p.argv.contains(&"-shell-restricted".to_string()));
    assert_eq!(
        p.cwd,
        f.root
            .join("paper")
            .canonicalize()
            .unwrap()
            .to_string_lossy()
    );
    assert!(research::list_executions(&f.store, &f.ws)
        .unwrap()
        .is_empty());
    assert!(!research::preview_host_execution(&f.store, &p.id)
        .map(|p| p.authorized)
        .unwrap_or(false));
    let mut invalid = config;
    invalid.advanced_argv = Some(vec![
        "pdflatex".into(),
        "--shell-escape".into(),
        "main.tex".into(),
    ]);
    assert!(save_build(&f.store, &f.ws, None, 0, invalid).is_err());
    let d=parse_diagnostics("./section.tex:12: Undefined control sequence\nLaTeX Warning: Citation `x' undefined\nOutput written on main.pdf");
    assert_eq!(d.len(), 2);
    assert_eq!(d[0].line, Some(12));
    assert_eq!(d[1].severity, "warning");
}
#[test]
fn report_import_is_idempotent_and_preserves_corrected_decisions() {
    let f = fixture();
    let p = paper(
        &f,
        "report.md",
        "The appendix lacks a derivation.\n\nAdd a robustness analysis.",
    );
    let revision = p.revision.unwrap().id;
    let mut comments = preview_report(&f.store, &f.ws, &revision).unwrap().comments;
    comments[0].number = "R1.2".into();
    let imported = import_report(&f.store, &f.ws, &revision, comments.clone()).unwrap();
    let id = imported[0]["id"].as_str().unwrap();
    let old = record(&f.store, &f.ws, id, "response").unwrap();
    let mut body: ResponseRecord = decode(&old).unwrap();
    body.decision.disposition = "rejected".into();
    body.decision.rationale = "Derivation is present in Appendix B".into();
    body.decision.counterargument = "See equation B.4".into();
    body.decision.draft = "The derivation is already in Appendix B.".into();
    save_response(&f.store, &f.ws, id, old.revision, body.decision).unwrap();
    import_report(&f.store, &f.ws, &revision, comments).unwrap();
    assert_eq!(records(&f.store, &f.ws, "response").unwrap().len(), 2);
    assert_eq!(
        record(&f.store, &f.ws, id, "response").unwrap().body["decision"]["disposition"],
        "rejected"
    );
    assert_eq!(studio_history(&f.store, &f.ws, id).unwrap().len(), 1);
    let letter = export_responses(&f.store, &f.ws, &[id.into()], "latex").unwrap();
    assert!(letter["text"].as_str().unwrap().contains("Comment R1.2"));
    assert!(letter["text"].as_str().unwrap().contains("rejected"));
}
#[test]
fn workflow_occurrences_retain_source_versions_without_closing_by_agreement() {
    let f = fixture();
    let finding = crate::models::Finding {
        id: "issue-1".into(),
        title: "Appendix".into(),
        body: "Missing derivation".into(),
        ..Default::default()
    };
    let mut package = FindingPackage {
        version: 1,
        run_id: "run-1".into(),
        source_step_id: "final".into(),
        findings: vec![finding],
    };
    let imported = import_findings(&f.store, &f.ws, package.clone(), &["issue-1".into()]).unwrap();
    let id = imported[0]["id"].as_str().unwrap();
    let old = record(&f.store, &f.ws, id, "response").unwrap();
    let mut d: ResponseRecord = decode(&old).unwrap();
    d.decision.disposition = "deferred".into();
    d.decision.rationale = "Needs a separate experiment".into();
    save_response(&f.store, &f.ws, id, old.revision, d.decision).unwrap();
    package.findings[0].body = "All reviewers agree".into();
    import_findings(&f.store, &f.ws, package, &["issue-1".into()]).unwrap();
    let updated = record(&f.store, &f.ws, id, "response").unwrap();
    assert_eq!(updated.body["decision"]["disposition"], "deferred");
    assert_eq!(studio_history(&f.store, &f.ws, id).unwrap().len(), 2);
    assert_eq!(records(&f.store, &f.ws, "response").unwrap().len(), 1);
}
#[test]
fn added_analysis_statements_are_flagged_and_tex_export_escapes_source() {
    let f = fixture();
    let p = paper(&f, "report.md", "Check 10% & x_y.");
    let revision = p.revision.unwrap().id;
    let comments = preview_report(&f.store, &f.ws, &revision).unwrap().comments;
    let imported = import_report(&f.store, &f.ws, &revision, comments).unwrap();
    let object_id = imported[0]["id"].as_str().unwrap();
    let old = record(&f.store, &f.ws, object_id, "response").unwrap();
    let mut d: ResponseRecord = decode(&old).unwrap();
    d.decision.draft = "We added a robustness analysis.".into();
    let r = save_response(&f.store, &f.ws, object_id, old.revision, d.decision).unwrap();
    assert_eq!(r.body["flags"].as_array().unwrap().len(), 3);
    let letter = export_responses(&f.store, &f.ws, &[object_id.into()], "latex").unwrap();
    assert_eq!(letter["draft"], true);
    assert!(letter["text"].as_str().unwrap().contains("10\\% \\& x\\_y"));
}
#[cfg(unix)]
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn durable_job_does_not_hold_database_workers_and_cancels_descendants() {
    let _gate = JOB_TEST_GATE.lock().await;
    let f = fixture();
    let p = profile(
        &f,
        "printf 'started\\n'; sleep 5; printf 'finished\\n'",
        vec![],
        vec![],
    );
    let request = research::RunExecutionRequest {
        plan_id: None,
        profile_id: p.id,
        session_id: None,
        test_only: true,
        operation_id: id("job").unwrap(),
    };
    let queued = research::jobs::queue(&f.store, request.clone(), "detached", None).unwrap();
    assert_eq!(queued.outcome, "queued");
    let duplicate = research::jobs::queue(&f.store, request.clone(), "detached", None).unwrap();
    assert_eq!(duplicate.id, queued.id);
    let mut conflict = request;
    conflict.test_only = false;
    assert!(research::jobs::queue(&f.store, conflict, "detached", None).is_err());
    research::jobs::launch_pending();
    for _ in 0..120 {
        if research::jobs::log_page(&f.store, &f.ws, &queued.id, "stdout", 0)
            .unwrap()
            .text
            .contains("started")
        {
            break;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    for _ in 0..6 {
        let store = f.store.clone();
        let ws = f.ws.clone();
        tokio::time::timeout(
            Duration::from_secs(1),
            crate::workbench::store::run_store_owned(store, move |store| store.workspace(&ws)),
        )
        .await
        .unwrap()
        .unwrap();
    }
    let log = research::jobs::log_page(&f.store, &f.ws, &queued.id, "stdout", 0).unwrap();
    assert!(log.text.contains("started"));
    research::cancel_execution(
        &f.store,
        research::CancelExecutionRequest {
            execution_id: queued.id.clone(),
        },
    )
    .unwrap();
    for _ in 0..100 {
        if !research::jobs::execution_active(&queued.id) {
            break;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    assert_eq!(
        execution(&f.store, &f.ws, &queued.id).unwrap().outcome,
        "interrupted"
    );
    assert!(!research::jobs::execution_active(&queued.id));
    let jobs = research::jobs::list_jobs(&f.store, &f.ws).unwrap();
    assert_eq!(jobs[0].state, "cancelled");
}
#[cfg(unix)]
#[test]
fn abandoned_job_retains_unknown_outcome_and_finalization_is_recoverable() {
    let f = fixture();
    let e = exported_result(&f, 1., "units");
    f.store.connection().unwrap().execute("INSERT INTO execution_jobs(execution_id,operation_id,request_hash,owner,process_instance,created_at,finalization_json) VALUES(?1,'operation','hash','detached','previous-instance','now',?2)",params![e.id,json!({"outcome":e.outcome,"endedAt":e.ended_at,"exitStatus":e.exit_status,"stdout":e.stdout,"stderr":e.stderr,"outputs":e.output_manifest,"validation":e.validation}).to_string()]).unwrap();
    f.store
        .connection()
        .unwrap()
        .execute(
            "UPDATE research_executions SET outcome='running' WHERE id=?1",
            [&e.id],
        )
        .unwrap();
    let jobs = research::jobs::list_jobs(&f.store, &f.ws).unwrap();
    assert_eq!(jobs[0].state, "unknown");
    assert!(jobs[0].can_reconcile);
    let restored = research::jobs::reconcile_job(&f.store, &f.ws, &e.id).unwrap();
    assert_eq!(restored.outcome, "completed");
    assert_eq!(restored.output_manifest, e.output_manifest);
}
#[cfg(unix)]
#[test]
fn failed_build_cannot_adopt_an_older_pdf_as_success() {
    let f = fixture();
    fs::write(f.root.join("old.pdf"), b"%PDF-1.4 old").unwrap();
    let p = profile(&f, "exit 1", vec![], vec!["old.pdf".into()]);
    let e = research::run_execution(
        &f.store,
        research::RunExecutionRequest {
            plan_id: None,
            profile_id: p.id,
            session_id: None,
            test_only: true,
            operation_id: id("failed").unwrap(),
        },
    )
    .unwrap();
    f.store
        .connection()
        .unwrap()
        .execute(
            "UPDATE research_executions SET adapter='latex' WHERE id=?1",
            [&e.id],
        )
        .unwrap();
    let receipt = inspect_build(&f.store, &f.ws, &e.id).unwrap();
    assert_eq!(receipt["outcome"], "failed");
    assert!(receipt["pdf"].is_null());
    assert!(receipt["mappingArtifactId"].is_null());
}
#[cfg(unix)]
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn changed_queued_inputs_do_not_launch_and_a_second_job_waits_its_turn() {
    let _gate = JOB_TEST_GATE.lock().await;
    let f = fixture();
    fs::write(f.root.join("script.sh"), "printf 'launched' > marker").unwrap();
    let p = profile(&f, "sh script.sh", vec!["script.sh".into()], vec![]);
    let q = research::jobs::queue(
        &f.store,
        research::RunExecutionRequest {
            plan_id: None,
            profile_id: p.id.clone(),
            session_id: None,
            test_only: true,
            operation_id: id("job").unwrap(),
        },
        "detached",
        None,
    )
    .unwrap();
    let waiting = research::jobs::queue(
        &f.store,
        research::RunExecutionRequest {
            plan_id: None,
            profile_id: p.id,
            session_id: None,
            test_only: true,
            operation_id: id("other").unwrap(),
        },
        "detached",
        None,
    )
    .unwrap();
    fs::write(f.root.join("script.sh"), "printf 'CHANGED' > marker").unwrap();
    research::jobs::launch_pending();
    for _ in 0..100 {
        if !research::jobs::workspace_active(&f.ws) {
            break;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    assert!(!f.root.join("marker").exists());
    for id in [&q.id, &waiting.id] {
        let finished = execution(&f.store, &f.ws, id).unwrap();
        assert_eq!(finished.outcome, "failed");
        assert_eq!(finished.validation["processStarted"], false);
    }
}
#[cfg(target_os = "macos")]
#[test]
#[ignore = "Runs local latexmk and SyncTeX against a disposable multi-file manuscript"]
fn live_studio_build_and_synctex() {
    let f = fixture();
    let main="\\documentclass{article}\n\\begin{document}\n\\input{section}\nA citation: \\cite{example}.\n\\bibliographystyle{plain}\n\\bibliography{references}\n\\appendix\n\\section{Appendix}\nA retained appendix.\n\\end{document}\n";
    fs::write(f.root.join("main.tex"), main).unwrap();
    fs::write(
        f.root.join("section.tex"),
        "\\section{Result}\nThe coefficient is 0.13.\n\\input{table}\n",
    )
    .unwrap();
    fs::write(
        f.root.join("table.tex"),
        "\\begin{tabular}{lr}Estimate & 0.13\\\\\\end{tabular}\n",
    )
    .unwrap();
    fs::write(
        f.root.join("references.bib"),
        "@article{example,title={Example},author={Author, A.},journal={Journal},year={2020}}\n",
    )
    .unwrap();
    let config = BuildConfig {
        document_id: None,
        name: "Multi-file paper".into(),
        checkpoint_id: None,
        directory: ".".into(),
        root_document: "main.tex".into(),
        expected_pdf: "main.pdf".into(),
        engine: "latexmk".into(),
        automatic_dependencies: true,
        executable: None,
        timeout_seconds: 60,
        inputs: vec!["main.tex".into()],
        advanced_argv: None,
    };
    let record = save_build(&f.store, &f.ws, None, 0, config).unwrap();
    let profile: research::ExecutionProfile =
        serde_json::from_value(record.body["profile"].clone()).unwrap();
    let preview = research::preview_host_execution(&f.store, &profile.id).unwrap();
    research::authorize_host_execution(&f.store, &profile.id, &preview.fingerprint).unwrap();
    let e = research::run_execution(
        &f.store,
        research::RunExecutionRequest {
            plan_id: None,
            profile_id: profile.id,
            session_id: None,
            test_only: true,
            operation_id: id("build").unwrap(),
        },
    )
    .unwrap();
    assert_eq!(e.outcome, "completed", "{e:?}");
    let receipt = inspect_build(&f.store, &f.ws, &e.id).unwrap();
    assert!(receipt["pdf"]["revision"]["id"].is_string());
    assert!(receipt["mappingArtifactId"].is_string());
    let map = synchronize(
        &f.store,
        SyncRequest {
            workspace_id: f.ws.clone(),
            execution_id: e.id.clone(),
            source_path: Some("section.tex".into()),
            line: Some(2),
            page: None,
            x: None,
            y: None,
        },
    )
    .unwrap();
    assert!(map["result"].as_str().unwrap().contains("Page:1"), "{map}");
    assert_eq!(map["candidates"][0]["page"], 1, "{map}");
    let inspected = inspect_pages(&f.store, &f.ws, &e.id, vec![1], "Fixture page check").unwrap();
    assert_eq!(inspected["inspectedPages"], json!([1]));
    assert!(inspect_pages(&f.store, &f.ws, &e.id, vec![999], "Invalid page").is_err());
    assert_eq!(
        e.input_manifest["snapshots"]["artifacts"]
            .as_array()
            .unwrap()
            .len(),
        4
    );
    let path = Path::new("/private/tmp/pipeline-pi04-09-qualification");
    fs::create_dir_all(path).unwrap();
    fs::write(
        path.join("latex-synctex.json"),
        serde_json::to_vec_pretty(&json!({"execution":e,"receipt":receipt,"sync":map})).unwrap(),
    )
    .unwrap();
}

mod tex_build;

#[test]
fn build_configuration_belongs_to_one_document() {
    let f = fixture();
    let seminar = paper(&f, "seminar.tex", "Seminar");
    let conference = paper(&f, "conference.tex", "Conference");
    let mut config: BuildConfig = serde_json::from_value(json!({
        "documentId":seminar.paper.id,"name":"Seminar", "checkpointId":null,
        "directory":".", "rootDocument":"seminar.tex", "expectedPdf":"seminar.pdf",
        "engine":"pdflatex", "timeoutSeconds":60, "inputs":["seminar.tex"], "advancedArgv":null
    }))
    .unwrap();
    let saved = save_build(&f.store, &f.ws, None, 0, config.clone()).unwrap();
    assert_eq!(saved.body["config"]["documentId"], seminar.paper.id);
    config.document_id = Some(conference.paper.id.clone());
    assert!(save_build(
        &f.store,
        &f.ws,
        Some(&saved.id),
        saved.revision,
        config.clone()
    )
    .is_err());
    config.root_document = "conference.tex".into();
    config.expected_pdf = "conference.pdf".into();
    config.inputs = vec!["conference.tex".into()];
    let separate = save_build(&f.store, &f.ws, None, 0, config).unwrap();
    assert_ne!(saved.id, separate.id);
    assert_eq!(separate.body["config"]["documentId"], conference.paper.id);
}

#[test]
fn shared_studio_contract_fixture_matches_native_actions_and_unchanged_save() {
    let fixture: serde_json::Value = serde_json::from_str(include_str!(
        "../../../../../tests/fixtures/workbench/studio-contracts-v1.json"
    ))
    .unwrap();
    for key in ["saveText", "saveBuild", "saveResponse"] {
        let action: super::StudioAction = serde_json::from_value(fixture[key].clone()).unwrap();
        assert_eq!(serde_json::to_value(action).unwrap(), fixture[key]);
    }
    let f = crate::workbench::project::test_support::fixture();
    std::fs::write(f.root.join("main.tex"), "Draft\n").unwrap();
    let action: super::StudioAction = serde_json::from_value(fixture["saveText"].clone()).unwrap();
    let result = super::studio_mutate(
        &f.store,
        super::StudioMutation {
            workspace_id: f.ws,
            operation_id: "fixture-save".into(),
            action,
        },
    )
    .unwrap();
    assert_eq!(result, fixture["unchanged"]);
}

#[test]
fn manuscript_profile_ownership_is_visible_when_listing_and_launching() {
    let f = fixture();
    fs::create_dir(f.root.join("paper")).unwrap();
    for (engine, ext) in [("quarto", "qmd"), ("quarto", "Rmd"), ("typst", "typ")] {
        let name = format!("main.{ext}");
        fs::write(f.root.join("paper").join(&name), "Paper").unwrap();
        let saved = save_build(
            &f.store,
            &f.ws,
            None,
            0,
            BuildConfig {
                document_id: None,
                name: format!("Paper {ext}"),
                checkpoint_id: None,
                directory: "paper".into(),
                root_document: name.clone(),
                expected_pdf: "main.pdf".into(),
                engine: engine.into(),
                automatic_dependencies: false,
                executable: None,
                timeout_seconds: 120,
                inputs: vec![name],
                advanced_argv: None,
            },
        )
        .unwrap();
        let id = saved.body["profile"]["id"].as_str().unwrap();
        assert!(
            research::get_execution_profile(&f.store, id)
                .unwrap()
                .is_build
        );
        assert!(research::list_execution_profiles(&f.store, &f.ws)
            .unwrap()
            .iter()
            .any(|p| p.id == id && p.is_build));
    }
}
