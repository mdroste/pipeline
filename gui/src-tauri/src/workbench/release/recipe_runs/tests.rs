//! What a guided task checks before it starts and records when it ends.
use super::*;
use crate::workbench::store::{CreateSessionRequest, CreateWorkspaceRequest, UpdateSessionRequest};

const LITERATURE: &str = "literature_precedent_review";

fn store() -> (tempfile::TempDir, Store, String, String) {
    let temp = tempfile::tempdir().unwrap();
    let store = Store::open_at(temp.path()).unwrap();
    let workspace = store
        .create_legacy_workspace(CreateWorkspaceRequest {
            name: "Research".into(),
            root: None,
            operation_id: "create_workspace".into(),
        })
        .unwrap()
        .record
        .id;
    let session = conversation(&store, &workspace, "create_session");
    (temp, store, workspace, session)
}
fn conversation(store: &Store, workspace: &str, operation: &str) -> String {
    store
        .create_session(CreateSessionRequest {
            workspace_id: Some(workspace.into()),
            title: "Audit".into(),
            operation_id: operation.into(),
        })
        .unwrap()
        .record
        .id
}
fn document(store: &Store, workspace: &str, id: &str, revision: Option<&str>) {
    store
        .connection()
        .unwrap()
        .execute(
            "INSERT INTO papers(id,workspace_id,title,role,document_type,current_revision_id,created_at,updated_at) VALUES(?1,?2,?1,'other','other',?3,'t','t')",
            params![id, workspace, revision],
        )
        .unwrap();
}
fn completed_run(
    store: &Store,
    workspace: &str,
    session: &str,
    id: &str,
    outcome: &str,
    created: &str,
    manifest: &str,
) {
    store
        .connection()
        .unwrap()
        .execute(
            "INSERT INTO research_executions(id,workspace_id,session_id,adapter,command_json,cwd,input_manifest_json,dependency_hash,outcome,output_manifest_json,validation_json,snapshot_consistency,created_at) VALUES(?1,?2,?3,'command','[]','/','{}','h',?4,?5,'{}','complete',?6)",
            params![id, workspace, session, outcome, manifest, created],
        )
        .unwrap();
}
fn start(store: &Store, session: &str, recipe: &str) -> RecipeRun {
    start_recipe(
        store,
        StartRecipeRequest {
            session_id: session.into(),
            recipe_id: recipe.into(),
            operation_id: "start".into(),
        },
    )
    .unwrap()
}
fn complete(store: &Store, run: &RecipeRun) -> RecipeRun {
    let checks: Vec<_> = run
        .recipe
        .expected_checks
        .iter()
        .map(|name| json!({"name": name, "status": "recorded"}))
        .collect();
    // An older page also sends the runs it knows of, which are not used.
    let request = serde_json::from_value(json!({
        "recipeRunId": run.id,
        "artifacts": [{"executionId": "unknown", "outputManifest": {}}],
        "checks": checks,
        "unresolvedIssues": [],
        "missingEvidence": [],
    }))
    .unwrap();
    complete_recipe(store, request).unwrap()
}
fn recorded(run: &RecipeRun) -> Vec<&str> {
    run.artifacts
        .iter()
        .map(|artifact| artifact["executionId"].as_str().unwrap())
        .collect()
}

#[test]
fn another_document_in_the_project_is_the_primary_source() {
    let (_temp, store, workspace, session) = store();
    document(&store, &workspace, "paper", Some("r1"));
    store
        .update_session(UpdateSessionRequest {
            paper_id: Some("paper".into()),
            ..UpdateSessionRequest::at(session.clone(), 1, "attach")
        })
        .unwrap();
    let source = || {
        check_recipe_inputs(&store, &session, LITERATURE)
            .unwrap()
            .into_iter()
            .find(|check| check.input == "primary_source")
            .unwrap()
    };
    assert!(!source().available, "the paper is not its own source");
    assert!(source().detail.contains("Add document"));
    document(&store, &workspace, "unread", None);
    document(&store, &workspace, "archived", Some("r2"));
    let archive = "UPDATE papers SET archived=1 WHERE id='archived'";
    store.connection().unwrap().execute(archive, []).unwrap();
    assert!(!source().available);
    document(&store, &workspace, "article", Some("r3"));
    assert!(source().available);

    let completed = complete(&store, &start(&store, &session, LITERATURE));
    assert_eq!(completed.status, "completed");
    assert!(completed.missing_evidence.is_empty());
}

#[test]
fn a_source_from_an_earlier_version_still_counts() {
    let (_temp, store, workspace, session) = store();
    let connection = store.connection().unwrap();
    connection
        .execute("INSERT INTO sources(id,workspace_id,title,identifiers_json,created_at,updated_at) VALUES('s',?1,'Article','{}','t','t')", [&workspace])
        .unwrap();
    connection
        .execute("INSERT INTO source_versions(id,source_id,access_state,acquired_via,created_at) VALUES('v','s','full','file','t')", [])
        .unwrap();
    let checks = check_recipe_inputs(&store, &session, LITERATURE).unwrap();
    assert!(checks
        .iter()
        .any(|check| check.input == "primary_source" && check.available));
}

#[test]
fn completion_records_the_runs_made_since_the_task_started() {
    let (_temp, store, workspace, session) = store();
    let other = conversation(&store, &workspace, "other_session");
    let add = |session: &str, id: &str, outcome: &str, created: &str| {
        completed_run(&store, &workspace, session, id, outcome, created, "{}");
    };
    let later = "2999-01-01T00:00:00.000Z";
    add(&session, "before", "completed", "2020-01-01T00:00:00.000Z");
    let run = start(&store, &session, "theory_audit_recipe");
    add(&session, "same-moment", "completed", &run.started_at);
    add(&session, "after", "completed", later);
    add(&session, "failed", "failed", later);
    add(&other, "elsewhere", "completed", later);
    assert_eq!(
        recorded(&complete(&store, &run)),
        ["after", "same-moment"],
        "newest first"
    );
}

#[test]
fn many_runs_and_long_manifests_do_not_stop_completion() {
    let (_temp, store, workspace, session) = store();
    let run = start(&store, &session, "theory_audit_recipe");
    let manifest = json!({"files": "x".repeat(200 * 1024)}).to_string();
    for index in 0..150 {
        completed_run(
            &store,
            &workspace,
            &session,
            &format!("run-{index:03}"),
            "completed",
            &format!("2999-01-01T00:00:00.{index:03}Z"),
            if index >= 140 { &manifest } else { "{}" },
        );
    }
    let completed = complete(&store, &run);
    assert_eq!(recorded(&completed).len(), 150);
    let manifests = |found: bool| {
        completed
            .artifacts
            .iter()
            .filter(|artifact| artifact["outputManifest"].is_object() == found)
            .count()
    };
    assert_eq!((manifests(true), manifests(false)), (143, 7));
    assert!(completed.artifacts[0]["outputManifest"]["files"].is_string());
}
