use super::super::super::put;
use super::super::super::record;
use super::*;
use std::path::Path;

#[test]
fn every_profile_read_refreshes_inputs_without_rewriting_saved_settings() {
    let f = fixture();
    fs::write(f.root.join("main.tex"), "main").unwrap();
    let saved = save_build(&f.store, &f.ws, None, 0, serde_json::from_value(json!({"name":"Paper", "checkpointId":null, "directory":".", "rootDocument":"main.tex", "expectedPdf":"main.pdf", "engine":"latexmk", "timeoutSeconds":60, "inputs":["main.tex"], "advancedArgv":null, "automaticDependencies":true})).unwrap()).unwrap();
    let profile: research::ExecutionProfile =
        serde_json::from_value(saved.body["profile"].clone()).unwrap();
    fs::write(f.root.join("added.tex"), "new section").unwrap();
    let refreshed = research::get_execution_profile(&f.store, &profile.id).unwrap();
    assert!(refreshed.inputs.contains(&"added.tex".into()));
    assert_eq!(refreshed.revision, profile.revision);
    let saved_again = record(&f.store, &f.ws, &saved.id, "build").unwrap();
    assert_eq!(saved.body, saved_again.body);
}

#[test]
fn automatic_inputs_refresh_in_a_private_task_copy() {
    let f = fixture();
    fs::write(f.root.join("main.tex"), r"\input{intro}").unwrap();
    fs::write(f.root.join("intro.tex"), "intro").unwrap();
    let task = tasks::create_task(&f.store, &f.ws, "Edit".into(), None, vec![], vec![]).unwrap();
    let cp = tasks::checkpoint(
        &f.store,
        &f.ws,
        &task.id,
        vec!["main.tex".into(), "intro.tex".into()],
        "copy",
    )
    .unwrap();
    let saved = save_build(&f.store, &f.ws, None, 0, serde_json::from_value(json!({"name":"Paper", "checkpointId":cp.id, "directory":".", "rootDocument":"main.tex", "expectedPdf":"main.pdf", "engine":"latexmk", "timeoutSeconds":60, "inputs":["main.tex"], "advancedArgv":null, "automaticDependencies":true})).unwrap()).unwrap();
    let profile: research::ExecutionProfile =
        serde_json::from_value(saved.body["profile"].clone()).unwrap();
    // The copy lives in the research store, outside the project folder.
    assert!(!Path::new(&profile.cwd).starts_with(f.root.canonicalize().unwrap()));
    let copy = tasks::session_task_root(&f.store, &f.ws, &cp.id).unwrap();
    fs::write(copy.join("added.tex"), "new section").unwrap();
    let refreshed = research::get_execution_profile(&f.store, &profile.id).unwrap();
    assert!(refreshed.inputs.contains(&"intro.tex".into()));
    assert!(refreshed.inputs.contains(&"added.tex".into()));
    match research::preview_host_execution(&f.store, &profile.id) {
        Ok(preview) => {
            assert!(!preview.authorized);
            assert!(preview.inputs.to_string().contains("added.tex"));
        }
        // Machines without TeX cannot preview a latexmk command.
        Err(error) if error.message.starts_with("Execution program is missing") => {}
        Err(error) => panic!("{}", error.message),
    }
}

#[test]
fn build_receipts_never_push_out_saved_configurations() {
    let f = fixture();
    let seminar = paper(&f, "seminar.tex", "Seminar");
    let config: BuildConfig = serde_json::from_value(json!({
        "documentId":seminar.paper.id,"name":"Seminar", "checkpointId":null,
        "directory":".", "rootDocument":"seminar.tex", "expectedPdf":"seminar.pdf",
        "engine":"pdflatex", "timeoutSeconds":60, "inputs":["seminar.tex"], "advancedArgv":null
    }))
    .unwrap();
    let saved = save_build(&f.store, &f.ws, None, 0, config).unwrap();
    let profile_id = saved.body["profile"]["id"].as_str().unwrap().to_owned();
    let connection = f.store.connection().unwrap();
    connection
        .execute(
            "UPDATE project_records SET updated_at='2000-01-01T00:00:00+00:00' WHERE id=?1",
            [&saved.id],
        )
        .unwrap();
    connection.execute("WITH RECURSIVE n(i) AS (VALUES(1) UNION ALL SELECT i+1 FROM n WHERE i<510) INSERT INTO project_records(id,workspace_id,kind,revision,body_json,updated_at) SELECT 'build_old'||i,?1,'build',1,'{\"recordType\":\"receipt\",\"documentId\":null}','2026-10-01T00:00:00+00:00' FROM n", [&f.ws]).unwrap();
    connection.execute("INSERT INTO research_executions(id,workspace_id,profile_id,adapter,command_json,cwd,input_manifest_json,dependency_hash,outcome,output_manifest_json,validation_json,snapshot_consistency,created_at) VALUES('run_latest',?1,?2,'latex','[\"latexmk\"]','root','{}','hash','failed','{}','{}','complete','2026-10-02')", rusqlite::params![f.ws, profile_id]).unwrap();
    drop(connection);
    let listed = studio_records(&f.store, &f.ws, "build").unwrap();
    assert!(listed.iter().any(|r| r.id == saved.id));
    assert_eq!(listed.len(), 501);
    assert!(listed
        .windows(2)
        .all(|pair| pair[0].updated_at >= pair[1].updated_at));
    let receipt = inspect_build(&f.store, &f.ws, "run_latest").unwrap();
    assert_eq!(receipt["documentId"], json!(seminar.paper.id));
}

#[test]
fn native_document_build_profiles_keep_their_owner_and_declare_only_the_pdf() {
    let f = fixture();
    for (engine, path) in [("quarto", "report.qmd"), ("typst", "talk.typ")] {
        let owner = paper(&f, path, "Source");
        let pdf = format!("{engine}.pdf");
        let config = serde_json::from_value(json!({"documentId":owner.paper.id,"name":engine,
            "checkpointId":null, "directory":".", "rootDocument":path, "expectedPdf":pdf,
            "engine":engine, "timeoutSeconds":60, "inputs":[path], "advancedArgv":null}))
        .unwrap();
        let record = save_build(&f.store, &f.ws, None, 0, config).unwrap();
        assert_eq!(record.body["profile"]["adapter"], engine);
        assert_eq!(record.body["profile"]["outputs"], json!([pdf]));
        assert_eq!(record.body["config"]["documentId"], owner.paper.id);
    }
}

#[test]
fn passage_build_uses_pdf_bytes_and_recovers_historical_working_directory() {
    let f = fixture();
    let dir = f.root.join("paper");
    fs::create_dir(&dir).unwrap();
    let conn = f.store.connection().unwrap();
    conn.execute("INSERT INTO research_executions(id,workspace_id,adapter,command_json,cwd,input_manifest_json,dependency_hash,outcome,output_manifest_json,validation_json,snapshot_consistency,created_at) VALUES('run_legacy',?1,'quarto','[]',?2,'{}','hash','completed','{}','{}','complete','2026-10-02')",params![f.ws,dir.to_string_lossy()]).unwrap();
    let receipt = json!({"recordType":"receipt","executionId":"run_legacy","pdf":{"revision":{"id":"r","contentHash":"manifest","dependencyManifest":{"files":[{"contentHash":"bytes"}]}}}});
    put(&f.store, &f.ws, "build_legacy", "build", 0, &receipt).unwrap();
    assert!(passage_build(&f.store, &f.ws, None, Some("manifest"), None)
        .unwrap()
        .is_none());
    let found = passage_build(&f.store, &f.ws, None, Some("bytes"), None)
        .unwrap()
        .unwrap();
    assert_eq!(found["sourceScope"]["directory"], "paper");
    assert_eq!(
        found,
        passage_build(&f.store, &f.ws, Some("r"), None, None)
            .unwrap()
            .unwrap()
    );
    assert!(passage_build(&f.store, "other", Some("r"), None, None)
        .unwrap()
        .is_none());
}

/// Runs one build the way the Build sheet does and returns its receipt.
#[cfg(target_os = "macos")]
fn live_build(f: &Fixture, folder: &str, engine: &str) -> (research::ResearchExecution, Value) {
    let name = format!("{folder} {engine}");
    let config = serde_json::from_value(json!({"name":name, "checkpointId":null, "directory":folder, "rootDocument":"main.tex", "expectedPdf":"main.pdf", "engine":engine, "timeoutSeconds":120, "inputs":["main.tex"], "advancedArgv":null, "automaticDependencies":true})).unwrap();
    let saved = save_build(&f.store, &f.ws, None, 0, config).unwrap();
    let profile = saved.body["profile"]["id"].as_str().unwrap();
    let preview = research::preview_host_execution(&f.store, profile).unwrap();
    research::authorize_host_execution(&f.store, profile, &preview.fingerprint).unwrap();
    let run = research::run_execution(
        &f.store,
        research::RunExecutionRequest {
            plan_id: None,
            profile_id: profile.into(),
            session_id: None,
            test_only: true,
            operation_id: id("build").unwrap(),
        },
    )
    .unwrap();
    let receipt = inspect_build(&f.store, &f.ws, &run.id).unwrap();
    (run, receipt["diagnostics"].clone())
}

#[cfg(target_os = "macos")]
#[test]
#[ignore = "Runs local latexmk against disposable manuscripts"]
fn live_builds_say_what_stopped_them_and_settle_citations() {
    let f = fixture();
    let write = |path: &str, text: &str| {
        let path = f.root.join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    };
    let paper = |packages: &str, body: &str| {
        format!("\\documentclass{{article}}\n{packages}\n\\begin{{document}}\n{body}\n\\end{{document}}\n")
    };
    let cited = "\\section{One}\\label{one}See Section~\\ref{one} and \\cite{smith}.\n\\bibliographystyle{plain}\n\\bibliography{refs}";
    let entry = |journal: &str| {
        format!("@article{{smith, author={{Smith, A.}}, title={{A Paper}}, journal={{{journal}}}, year={{2020}}}}\n")
    };

    write("amp/main.tex", &paper("", cited));
    write("amp/refs.bib", &entry("Economics & Statistics"));
    for _ in 0..2 {
        // The second build finds nothing to do, and the reason is still there.
        let (run, messages) = live_build(&f, "amp", "latexmk");
        assert_eq!(run.outcome, "failed");
        assert_eq!(messages[0]["severity"], "error", "{messages}");
        let first = messages[0]["message"].as_str().unwrap();
        assert!(first.starts_with("main.bbl, line 6: Misplaced alignment tab"));
        assert!(first.contains("Economics &"), "{first}");
    }

    write("font/main.tex", &paper("\\usepackage{fontspec}", cited));
    write("font/refs.bib", &entry("Economics"));
    let (run, messages) = live_build(&f, "font", "latexmk");
    assert_eq!(run.outcome, "failed");
    let first = messages[0]["message"].as_str().unwrap();
    assert!(first.starts_with("fontspec.sty, line "), "{first}");
    assert!(first.contains("\"xelatex\" or \"lualatex\""), "{first}");
    let (run, messages) = live_build(&f, "font", "xelatex");
    assert_eq!(run.outcome, "completed", "{messages}");
    assert_eq!(messages, json!([]));

    write(
        "eps/main.tex",
        &paper("\\usepackage{graphicx}", "\\includegraphics{plot.eps}"),
    );
    write(
        "eps/plot.eps",
        "%!PS-Adobe-3.0 EPSF-3.0\n%%BoundingBox: 0 0 100 100\nnewpath 10 10 moveto 90 90 lineto stroke\nshowpage\n%%EOF\n",
    );
    let (run, messages) = live_build(&f, "eps", "pdflatex");
    assert_eq!(run.outcome, "completed", "{messages}");
}
