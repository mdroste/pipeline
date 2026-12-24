//! A project with a folder and one conversation, for the tests of follow-ups
//! and of the activity list.
use super::research;
use super::store::{CreateSessionRequest, CreateWorkspaceRequest, Store};
use serde_json::json;
use std::fs;

pub(super) struct Fixture {
    _temp: tempfile::TempDir,
    pub store: Store,
    pub ws: String,
    pub root: std::path::PathBuf,
    pub session: String,
}

pub(super) fn fixture(rooted: bool) -> Fixture {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("project");
    fs::create_dir(&root).unwrap();
    let store = Store::open_at(&temp.path().join("store")).unwrap();
    let request = CreateWorkspaceRequest {
        name: "Research".into(),
        root: rooted.then(|| root.to_string_lossy().into_owned()),
        operation_id: "workspace".into(),
    };
    let ws = if rooted {
        store.create_workspace(request)
    } else {
        // Exercise saved projects from before folders became required.
        store.create_legacy_workspace(request)
    }
    .unwrap()
    .record
    .id;
    let session = store
        .create_session(CreateSessionRequest {
            workspace_id: Some(ws.clone()),
            title: "Research conversation".into(),
            operation_id: "session".into(),
        })
        .unwrap()
        .record
        .id;
    Fixture {
        _temp: temp,
        store,
        ws,
        root,
        session,
    }
}

fn python() -> String {
    std::env::var("PIPELINE_PROGRAM_PYTHON").unwrap_or_else(|_| "/usr/bin/python3".into())
}

pub(super) fn profile(f: &Fixture, script: &str, timeout: u64) -> research::ExecutionProfile {
    fs::write(f.root.join("analysis.py"), script).unwrap();
    research::save_execution_profile(
        &f.store,
        research::SaveExecutionProfileRequest {
            profile_id: None,
            workspace_id: f.ws.clone(),
            name: "Fixture calculation".into(),
            adapter: "command".into(),
            argv: vec![python(), "analysis.py".into()],
            cwd: f.root.to_string_lossy().into_owned(),
            environment: json!({}),
            inputs: vec!["analysis.py".into()],
            timeout_seconds: timeout,
            outputs: vec!["results.json".into()],
            expected_revision: None,
            operation_id: "profile".into(),
        },
    )
    .unwrap()
}
