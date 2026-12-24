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
