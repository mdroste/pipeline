use super::super::super::{files, put};
use super::*;

#[test]
fn asking_about_a_large_source_captures_metadata_without_reading_it() {
    let f = fixture();
    let file = fs::File::create(f.root.join("large.csv")).unwrap();
    file.set_len(MAX_FILE + 1024).unwrap();
    drop(file);
    let snapshot = capture_context(
        &f.store,
        &f.ws,
        SourceContextRequest {
            path: "large.csv".into(),
            checkpoint_id: None,
            expected_hash: None,
            selection: None,
        },
        "large-context",
    )
    .unwrap();
    assert_eq!(snapshot.body["text"], "");
    assert_eq!(snapshot.body["fileHash"], Value::Null);
    assert_eq!(snapshot.body["fileMetadata"]["sizeBytes"], MAX_FILE + 1024);
    assert_eq!(snapshot.body["producingRuns"], json!([]));
    assert!(snapshot.body["basis"]
        .as_str()
        .unwrap()
        .starts_with("metadata only"));
    let error = files::SafeRoot::open(&f.root)
        .unwrap()
        .read("large.csv")
        .unwrap_err();
    #[cfg(windows)]
    assert!(error.message.contains("capture limit"), "{}", error.message);
    assert!(!error.message.contains("changed while being read"));
    assert_ne!(error.code, "conflict");
}

#[test]
fn asking_about_a_data_file_captures_its_dictionary_and_no_rows() {
    let f = fixture();
    fs::write(
        f.root.join("survey.dta"),
        crate::workbench::data::stata_fixture(),
    )
    .unwrap();
    fs::write(
        f.root.join("panel.parquet"),
        crate::workbench::data::parquet_fixture(),
    )
    .unwrap();
    fs::write(f.root.join("notes.dta"), "plain text").unwrap();
    let ask = |path: &str| {
        capture_context(
            &f.store,
            &f.ws,
            SourceContextRequest {
                path: path.into(),
                checkpoint_id: None,
                expected_hash: None,
                selection: None,
            },
            path,
        )
        .unwrap()
    };
    let stata = ask("survey.dta");
    assert_eq!(
        stata.body["dataDictionary"],
        json!({"format":"stata","rows":4,"variables":7})
    );
    assert_eq!(stata.body["fileHash"], Value::Null);
    assert!(stata.body["basis"].as_str().unwrap().ends_with("no rows"));
    let text = stata.body["text"].as_str().unwrap();
    assert!(text.contains("Observations: 4\nVariables: 7\n"));
    assert!(text.contains("sexlbl: 1 = Male; 2 = Female; .a = Refused\n"));
    assert!(!stata.body.to_string().contains("1234.5"));
    let parquet = ask("panel.parquet");
    assert_eq!(parquet.body["dataDictionary"]["rows"], 3);
    assert!(!parquet.body.to_string().contains("SECRET"));
    // A file whose dictionary cannot be read is captured like any other file.
    let plain = ask("notes.dta");
    assert_eq!(plain.body["text"], "plain text");
    assert!(plain.body.get("dataDictionary").is_none());
}

#[test]
fn source_context_preserves_exact_bytes_and_refuses_changed_files() {
    let f = fixture();
    fs::write(f.root.join("main.tex"), "α beta").unwrap();
    let request = SourceContextRequest {
        path: "main.tex".into(),
        checkpoint_id: None,
        expected_hash: Some(hash("α beta".as_bytes())),
        selection: Some(SourcePassage {
            quote: "α".into(),
            start: 0,
            end: 2,
            line: 1,
            page: None,
            draft: false,
        }),
    };
    let snapshot = capture_context(&f.store, &f.ws, request.clone(), "context-one").unwrap();
    assert_eq!(snapshot.body["text"], "α");
    fs::write(f.root.join("main.tex"), "changed").unwrap();
    assert!(capture_context(&f.store, &f.ws, request, "context-two").is_err());
    let kept = crate::workbench::desk::record(&f.store, &f.ws, &snapshot.id).unwrap();
    assert_eq!(kept.body["text"], "α");
}

#[test]
fn unsaved_context_is_a_labeled_snapshot_without_writing_the_file() {
    let f = fixture();
    fs::write(f.root.join("main.tex"), "saved").unwrap();
    let snapshot = capture_context(
        &f.store,
        &f.ws,
        SourceContextRequest {
            path: "main.tex".into(),
            checkpoint_id: None,
            expected_hash: Some(hash(b"saved")),
            selection: Some(SourcePassage {
                quote: "unsaved edit".into(),
                start: 0,
                end: 12,
                line: 1,
                page: None,
                draft: true,
            }),
        },
        "draft-context",
    )
    .unwrap();
    assert_eq!(snapshot.body["basis"], "unsaved researcher selection");
    assert_eq!(
        fs::read_to_string(f.root.join("main.tex")).unwrap(),
        "saved"
    );
}

#[test]
fn response_evidence_is_bounded_and_finds_an_older_tasks_changes() {
    let f = fixture();
    fs::write(f.root.join("main.tex"), "before").unwrap();
    let task = tasks::create_task(
        &f.store,
        &f.ws,
        "Address comment".into(),
        None,
        vec![],
        vec![],
    )
    .unwrap();
    let cp = tasks::checkpoint(&f.store, &f.ws, &task.id, vec!["main.tex".into()], "copy").unwrap();
    let copy = tasks::session_task_root(&f.store, &f.ws, &cp.id).unwrap();
    fs::write(copy.join("main.tex"), "after").unwrap();
    tasks::capture_changes(&f.store, &f.ws, &cp.id).unwrap();
    let connection = f.store.connection().unwrap();
    // More than a page of newer checkpoints from other tasks (every editor save
    // adds one), plus a linked run with about 1 MiB of output.
    connection
        .execute(
            "UPDATE project_records SET updated_at='2000-01-01T00:00:00+00:00' WHERE id=?1",
            [&cp.id],
        )
        .unwrap();
    connection.execute("WITH RECURSIVE n(i) AS (VALUES(1) UNION ALL SELECT i+1 FROM n WHERE i<510) INSERT INTO project_records(id,workspace_id,kind,revision,body_json,updated_at) SELECT 'checkpoint_other'||i,?1,'checkpoint',1,'{\"taskId\":\"task_other\"}','2026-10-01T00:00:00+00:00' FROM n", [&f.ws]).unwrap();
    connection.execute("INSERT INTO research_executions(id,workspace_id,adapter,command_json,cwd,input_manifest_json,dependency_hash,outcome,output_manifest_json,validation_json,snapshot_consistency,created_at,stdout_text) VALUES('run_verbose',?1,'command','[\"Rscript\"]','root','{}','hash','completed','{}','{}','complete','2026-10-01',?2)", rusqlite::params![f.ws, "coefficient 0.42\n".repeat(64 * 1024)]).unwrap();
    drop(connection);
    let response = put(
        &f.store,
        &f.ws,
        "response_one",
        "response",
        0,
        &json!({"source":{"comment":{"text":"Show robustness"}},"flags":[],"decision":{
            "number":"1","category":"missing_robustness","severity":"major","disposition":"open",
            "intendedResponse":"","taskId":task.id,"manuscriptRevisionId":null,"applicationId":null,
            "executionId":"run_verbose","evidenceAnchorIds":[],"draft":"","rationale":"",
            "disputedPremise":"","counterargument":"","resolvingCheck":"","reportsAnalysisAdded":false}}),
    )
    .unwrap();
    let context = response_context(
        &f.store,
        &f.ws,
        &response.id,
        response.revision,
        "draft-reply",
    )
    .unwrap();
    assert!(serde_json::to_string(&context.body).unwrap().len() <= 240 * 1024);
    assert_eq!(context.body["changeCount"], 1);
    assert_eq!(context.body["changesTruncated"], false);
    let change = &context.body["changes"][0];
    assert_eq!(change["id"], json!(cp.id));
    assert_eq!(change["changedPaths"], json!(["main.tex"]));
    assert!(change.get("base").is_none() && change.get("instruction").is_none());
    let check = &context.body["check"];
    assert_eq!(check["outcome"], "completed");
    assert!(check["stdout"]
        .as_str()
        .unwrap()
        .ends_with("coefficient 0.42\n"));
    assert!(check["detailLookup"]["stdout"].is_object());
    assert!(!context.body["scope"]
        .as_str()
        .unwrap()
        .contains("leaves out"));
}
