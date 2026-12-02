use super::*;
use crate::workbench::store::{CreateWorkspaceRequest, Store};
use serde_json::json;

#[test]
fn unstarted_executions_do_not_adopt_or_attribute_existing_outputs() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("project");
    std::fs::create_dir(&root).unwrap();
    std::fs::write(root.join("result.txt"), "from an earlier run").unwrap();
    let store = Store::open_at(&temp.path().join("store")).unwrap();
    let ws = store
        .create_workspace(CreateWorkspaceRequest {
            name: "Unstarted".into(),
            root: Some(root.to_string_lossy().into_owned()),
            operation_id: "create".into(),
        })
        .unwrap()
        .record
        .id;
    let profile = save_execution_profile(
        &store,
        SaveExecutionProfileRequest {
            profile_id: None,
            workspace_id: ws.clone(),
            name: "Never launched".into(),
            adapter: "command".into(),
            argv: vec![std::env::current_exe()
                .unwrap()
                .to_string_lossy()
                .into_owned()],
            cwd: root.to_string_lossy().into_owned(),
            environment: json!({}),
            inputs: vec![],
            outputs: vec!["result.txt".into()],
            timeout_seconds: 5,
            expected_revision: None,
            operation_id: "profile".into(),
        },
    )
    .unwrap();
    let preview = preview_host_execution(&store, &profile.id).unwrap();
    authorize_host_execution(&store, &profile.id, &preview.fingerprint).unwrap();
    for outcome in ["interrupted", "failed"] {
        let PreparedOrExisting::Prepared(prepared, guard) = prepare_execution(
            &store,
            RunExecutionRequest {
                plan_id: None,
                profile_id: profile.id.clone(),
                session_id: None,
                test_only: true,
                operation_id: outcome.into(),
            },
            None,
        )
        .unwrap() else {
            panic!("new receipt expected")
        };
        drop(guard);
        let output = if outcome == "interrupted" {
            cancel_execution(
                &store,
                CancelExecutionRequest {
                    execution_id: prepared.execution_id.clone(),
                },
            )
            .unwrap();
            wait_execution(&prepared)
        } else {
            // The same finalization path is used after a spawn failure.
            ExecutionOutput {
                outcome: outcome.into(),
                status: None,
                stdout: vec![],
                stderr: b"spawn failed".to_vec(),
                stdout_truncated: false,
                stderr_truncated: false,
                wrapper_completed_after_stop: true,
                process_started: false,
            }
        };
        let receipt = finalize_execution(&store, *prepared, output).unwrap();
        assert_eq!(receipt.outcome, outcome);
        assert_eq!(receipt.validation["processStarted"], false);
        assert_eq!(receipt.output_manifest["artifacts"], json!([]));
        let count: i64 = store
            .connection()
            .unwrap()
            .query_row(
                "SELECT count(*) FROM artifacts WHERE origin='research_execution'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(count, 0);
        // Legacy malformed receipts must not show up as producing evidence either.
        store.connection().unwrap().execute("UPDATE research_executions SET output_manifest_json=?2 WHERE id=?1",
            rusqlite::params![receipt.id, json!({"artifacts":[{"path":"result.txt","contentHash":crate::workbench::desk::hash(b"from an earlier run")}]}).to_string()]).unwrap();
        let context = crate::workbench::project::capture_context(
            &store,
            &ws,
            crate::workbench::project::SourceContextRequest {
                path: "result.txt".into(),
                checkpoint_id: None,
                expected_hash: None,
                selection: None,
            },
            &format!("context-{outcome}"),
        )
        .unwrap();
        assert_eq!(context.body["producingRuns"], json!([]));
    }
}
