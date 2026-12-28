use super::*;

#[test]
fn all_papers_and_all_completed_runs_go_beyond_the_lists_the_app_shows() {
    let (temp, store, ws, _root) = fixture();
    let count = |sql: &str| {
        store.connection().unwrap().execute(sql, [&ws]).unwrap();
    };
    count("WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i+1 FROM n WHERE i<500) INSERT INTO research_executions(id,workspace_id,adapter,command_json,cwd,input_manifest_json,dependency_hash,outcome,output_manifest_json,validation_json,snapshot_consistency,created_at) SELECT 'run'||i,?1,'command','[]','/x','{}','h',CASE WHEN i%2 THEN 'completed' ELSE 'failed' END,'{}','{}','complete','2026-12-01' FROM n");
    count("WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i+1 FROM n WHERE i<510) INSERT INTO papers(id,workspace_id,title,role,document_type,created_at,updated_at) SELECT 'paper'||i,?1,'Paper','other','other','2026-12-01','2026-12-01' FROM n");
    let all = ExchangeSelection {
        all_papers: true,
        all_completed_runs: true,
        ..Default::default()
    };
    let path = temp.path().join("all.pwex");
    export_to(&store, &ws, &path, all);
    let package = inspect_exchange(&store, &path.to_string_lossy()).unwrap();
    assert_eq!(package.counts["execution"], 250);
    assert_eq!(package.counts["paper"], 510);
    // An earlier version refuses a package whose selection has a new field.
    let mut archive = zip::ZipArchive::new(fs::File::open(&path).unwrap()).unwrap();
    let manifest: Value =
        serde_json::from_reader(archive.by_name("manifest.json").unwrap()).unwrap();
    assert_eq!(
        manifest["selection"]["executionIds"]
            .as_array()
            .unwrap()
            .len(),
        250
    );
    assert!(manifest["selection"].get("allPapers").is_none());
}

#[test]
fn portable_receipts_omit_private_launch_details_even_through_evidence() {
    let (temp, store, ws, root) = fixture();
    decided_package(&temp, &store, &ws, &root);
    let db = store.connection().unwrap();
    db.execute(r#"UPDATE research_executions SET
        command_json='["private-argument"]',cwd='/private-cwd',
        input_manifest_json='{"files":[{"path":"private-input","contentHash":"input-hash"}],"capture":{"folder":"private-folder"}}',
        output_manifest_json='{"artifacts":[{"path":"private-output","contentHash":"output-hash"}]}',
        validation_json='{"authorizedLaunch":{"argv":["private-nested"]},"observedDependencies":{"paths":["private-dependency"]}}',
        stdout_text='result text' WHERE id='execution_sent'"#, []).unwrap();
    db.execute(r#"INSERT INTO structured_results VALUES ('result','execution_sent','slope','{"resultId":"slope","estimate":0.23,"artifactLocator":"private-locator","sourceExecutionId":"execution_sent"}','t')"#, []).unwrap();
    let path = temp.path().join("portable.pwex");
    for selection in [
        ExchangeSelection {
            include_ledger: true,
            ..Default::default()
        },
        ExchangeSelection {
            all_completed_runs: true,
            ..Default::default()
        },
    ] {
        let preview = preview_exchange(&store, &ws, &selection).unwrap();
        assert!(preview.limitations.iter().any(|s| s.contains("Check logs")));
        assert!(!serde_json::to_string(&preview)
            .unwrap()
            .contains("private-"));
        export_to(&store, &ws, &path, selection);
        let mut zip = zip::ZipArchive::new(File::open(&path).unwrap()).unwrap();
        for index in 0..zip.len() {
            let mut file = zip.by_index(index).unwrap();
            let mut contents = String::new();
            file.read_to_string(&mut contents).unwrap();
            assert!(!contents.contains("private-"), "{}", file.name().unwrap());
            assert!(!contents.contains(root.to_string_lossy().as_ref()));
        }
        inspect_exchange(&store, &path.to_string_lossy()).unwrap();
    }
    let imported = import_new(&store, &path, "import-portable").workspace_id;
    let id: String = db
        .query_row(
            "SELECT id FROM research_executions WHERE workspace_id=?1",
            [&imported],
            |r| r.get(0),
        )
        .unwrap();
    let run = research::get_execution(&store, &id).unwrap();
    assert!(run.command.is_empty() && run.cwd.is_empty());
    assert_eq!(run.stdout.as_deref(), Some("result text"));
    assert_eq!(run.input_manifest["files"][0]["contentHash"], "input-hash");
    assert_eq!(
        run.output_manifest["artifacts"][0]["contentHash"],
        "output-hash"
    );
    assert_eq!(
        import_into(&store, &path, &imported, "import-again").conflicts,
        0
    );
}

#[test]
fn package_limits_include_escaped_records_and_readme_before_replacing_a_file() {
    use super::super::limits::LIMITS;
    let (temp, store, ws, _) = fixture();
    store.connection().unwrap().execute(r#"INSERT INTO research_executions(id,workspace_id,adapter,command_json,cwd,input_manifest_json,dependency_hash,outcome,output_manifest_json,validation_json,snapshot_consistency,created_at,stdout_text)
        VALUES ('run',?1,'command','[]','/x','{}','h','completed','{}','{}','complete','t',?2)"#, params![ws, "\n\"\\\t".repeat(600)]).unwrap();
    let path = temp.path().join("bounded.pwex");
    let request = ExportExchangeRequest {
        workspace_id: ws.clone(),
        path: path.to_string_lossy().into_owned(),
        selection: ExchangeSelection {
            all_completed_runs: true,
            ..Default::default()
        },
    };
    preview_exchange(&store, &ws, &request.selection).unwrap();
    export_exchange(&store, request.clone()).unwrap();
    let mut zip = zip::ZipArchive::new(File::open(&path).unwrap()).unwrap();
    assert_eq!(zip.len(), 3);
    let object = zip.by_name("objects/execution/run.json").unwrap().size();
    let records = object + zip.by_name("manifest.json").unwrap().size();
    let expanded = records + zip.by_name("README.md").unwrap().size();
    drop(zip);
    let exact = super::super::limits::Limits {
        entry: object,
        entries: 3,
        expanded,
        records,
    };
    let export = |limits| super::super::export::export_with_limits(&store, request.clone(), limits);
    export(exact).unwrap();
    inspect_exchange(&store, &request.path).unwrap();
    preview_import(
        &store,
        &request.path,
        &ExchangeTarget::NewWorkspace {
            name: "Copy".into(),
            root: import_folder(&path),
        },
    )
    .unwrap();
    let previous = fs::read(&path).unwrap();
    for limits in [
        super::super::limits::Limits {
            entries: 2,
            ..LIMITS
        },
        super::super::limits::Limits {
            entry: object - 1,
            ..LIMITS
        },
        super::super::limits::Limits {
            records: records - 1,
            ..LIMITS
        },
        super::super::limits::Limits {
            expanded: expanded - 1,
            ..LIMITS
        },
    ] {
        assert!(export(limits).is_err());
        assert_eq!(fs::read(&path).unwrap(), previous);
    }
}
