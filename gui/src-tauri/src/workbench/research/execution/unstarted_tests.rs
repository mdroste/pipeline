use super::*;
use crate::workbench::store::{CreateWorkspaceRequest, Store};
use serde_json::json;

// The command is fingerprinted but never run. Keep it independent of the
// test runner, which another build can replace between preview and start.
fn unstarted_command(dir: &std::path::Path) -> String {
    let path = dir.join(format!("unstarted{}", std::env::consts::EXE_SUFFIX));
    std::fs::write(&path, b"unstarted test command").unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o700)).unwrap();
    }
    path.to_string_lossy().into_owned()
}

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
            argv: vec![unstarted_command(temp.path())],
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
                refused_before_launch: false,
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
            rusqlite::params![receipt.id, json!({"artifacts":[{"path":"result.txt","contentHash":crate::sha256::hex(b"from an earlier run")}]}).to_string()]).unwrap();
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

#[test]
fn queued_run_records_the_authorized_inputs_and_refuses_later_changes() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("project");
    std::fs::create_dir(&root).unwrap();
    std::fs::write(root.join("data.csv"), "a,b\n1,2\n").unwrap();
    let store = Store::open_at(&temp.path().join("store")).unwrap();
    let ws = store
        .create_workspace(CreateWorkspaceRequest {
            name: "Authorized inputs".into(),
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
            workspace_id: ws,
            name: "Reads data".into(),
            adapter: "command".into(),
            argv: vec![unstarted_command(temp.path())],
            cwd: root.to_string_lossy().into_owned(),
            environment: json!({}),
            inputs: vec!["data.csv".into()],
            outputs: vec![],
            timeout_seconds: 5,
            expected_revision: None,
            operation_id: "profile".into(),
        },
    )
    .unwrap();
    let preview = preview_host_execution(&store, &profile.id).unwrap();
    authorize_host_execution(&store, &profile.id, &preview.fingerprint).unwrap();
    let PreparedOrExisting::Prepared(prepared, guard) = prepare_execution(
        &store,
        RunExecutionRequest {
            plan_id: None,
            profile_id: profile.id.clone(),
            session_id: None,
            test_only: true,
            operation_id: "run".into(),
        },
        None,
    )
    .unwrap() else {
        panic!("new receipt expected")
    };
    drop(guard);
    // The receipt's input identity is the one the authorization covers.
    assert_eq!(prepared.manifest["files"], preview.inputs["files"]);
    assert_eq!(prepared.authorization.fingerprint, preview.fingerprint);
    std::fs::write(root.join("data.csv"), "a,b\n1,3\n").unwrap();
    let output = wait_execution(&prepared);
    assert!(!output.process_started);
    assert_eq!(output.outcome, "failed");
    assert!(String::from_utf8_lossy(&output.stderr).contains("changed while the command waited"));
}

/// A stored, authorized test-only run of a profile that never launches.
fn prepared_test_run(
    temp: &tempfile::TempDir,
    operation: &str,
) -> (Store, String, Box<PreparedExecution>) {
    let root = temp.path().join("project");
    std::fs::create_dir_all(&root).unwrap();
    let store = Store::open_at(&temp.path().join("store")).unwrap();
    let ws = store
        .create_workspace(CreateWorkspaceRequest {
            name: "Test status".into(),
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
            name: "Tested".into(),
            adapter: "command".into(),
            argv: vec![unstarted_command(temp.path())],
            cwd: root.to_string_lossy().into_owned(),
            environment: json!({}),
            inputs: vec![],
            outputs: vec![],
            timeout_seconds: 5,
            expected_revision: None,
            operation_id: "profile".into(),
        },
    )
    .unwrap();
    let preview = preview_host_execution(&store, &profile.id).unwrap();
    authorize_host_execution(&store, &profile.id, &preview.fingerprint).unwrap();
    let PreparedOrExisting::Prepared(prepared, guard) = prepare_execution(
        &store,
        RunExecutionRequest {
            plan_id: None,
            profile_id: profile.id.clone(),
            session_id: None,
            test_only: true,
            operation_id: operation.into(),
        },
        None,
    )
    .unwrap() else {
        panic!("new receipt expected")
    };
    drop(guard);
    store.connection().unwrap().execute(
        "INSERT INTO execution_jobs(execution_id,operation_id,request_hash,owner,process_instance,created_at) VALUES(?1,?2,'hash','detached',?3,'now')",
        rusqlite::params![prepared.execution_id, operation, crate::workbench::research::jobs::process_instance()],
    ).unwrap();
    (store, ws, prepared)
}

fn test_status(store: &Store, profile_id: &str) -> Option<String> {
    get_execution_profile(store, profile_id)
        .unwrap()
        .test_status
}

#[test]
fn a_test_stopped_before_it_launched_keeps_the_last_test_result() {
    let temp = tempfile::tempdir().unwrap();
    let (store, _, prepared) = prepared_test_run(&temp, "stopped");
    let profile_id = prepared.profile.id.clone();
    store
        .connection()
        .unwrap()
        .execute(
            "UPDATE execution_profiles SET test_status='passed' WHERE id=?1",
            [&profile_id],
        )
        .unwrap();
    let id = prepared.execution_id.clone();
    cancel_execution(
        &store,
        CancelExecutionRequest {
            execution_id: id.clone(),
        },
    )
    .unwrap();
    let output = wait_execution(&prepared);
    cancelled_executions().lock().unwrap().remove(&id);
    assert!(output.refused_before_launch);
    let receipt = finalize_execution(&store, *prepared, output).unwrap();
    assert_eq!(receipt.outcome, "interrupted");
    assert_eq!(receipt.validation["refusedBeforeLaunch"], true);
    assert_eq!(test_status(&store, &profile_id).as_deref(), Some("passed"));
}

#[test]
fn a_test_whose_command_could_not_start_still_fails_the_profile() {
    let temp = tempfile::tempdir().unwrap();
    let (store, _, prepared) = prepared_test_run(&temp, "spawn-failed");
    let profile_id = prepared.profile.id.clone();
    let output = ExecutionOutput {
        outcome: "failed".into(),
        status: None,
        stdout: vec![],
        stderr: b"Failed to start research execution".to_vec(),
        stdout_truncated: false,
        stderr_truncated: false,
        wrapper_completed_after_stop: false,
        process_started: false,
        refused_before_launch: false,
    };
    finalize_execution(&store, *prepared, output).unwrap();
    assert_eq!(test_status(&store, &profile_id).as_deref(), Some("failed"));
}

#[test]
fn an_unknown_process_outcome_offers_no_reconcile_that_changes_nothing() {
    let temp = tempfile::tempdir().unwrap();
    let (store, ws, prepared) = prepared_test_run(&temp, "unknown");
    let id = prepared.execution_id.clone();
    start_execution(&store, &id).unwrap();
    let output = ExecutionOutput {
        outcome: "outcome_unknown".into(),
        status: None,
        stdout: b"partial".to_vec(),
        stderr: vec![],
        stdout_truncated: false,
        stderr_truncated: false,
        wrapper_completed_after_stop: false,
        process_started: true,
        refused_before_launch: false,
    };
    let receipt = finalize_execution(&store, *prepared, output).unwrap();
    assert_eq!(receipt.outcome, "outcome_unknown");
    let journal: Option<String> = store
        .connection()
        .unwrap()
        .query_row(
            "SELECT finalization_json FROM execution_jobs WHERE execution_id=?1",
            [&id],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(journal, None);
    let jobs = crate::workbench::research::jobs::list_jobs(&store, &ws).unwrap();
    let job = jobs.iter().find(|j| j.execution.id == id).unwrap();
    assert_eq!(job.state, "unknown");
    assert!(!job.can_reconcile);
}

#[test]
fn stopping_a_job_of_another_open_pipeline_is_refused_and_records_nothing() {
    let temp = tempfile::tempdir().unwrap();
    let (store, ws, prepared) = prepared_test_run(&temp, "elsewhere");
    let id = prepared.execution_id.clone();
    let other = "instance_stop_elsewhere";
    store
        .connection()
        .unwrap()
        .execute(
            "UPDATE execution_jobs SET process_instance=?2 WHERE execution_id=?1",
            rusqlite::params![id, other],
        )
        .unwrap();
    // The lock another open Pipeline holds on its own file.
    let path = crate::workbench::research::jobs::instance_lock_path(&store, other).unwrap();
    let held = std::fs::File::create(&path).unwrap();
    held.try_lock().unwrap();
    let refused = cancel_execution(
        &store,
        CancelExecutionRequest {
            execution_id: id.clone(),
        },
    )
    .unwrap_err();
    assert!(refused.message.contains("another Pipeline window"));
    assert!(!cancelled_executions().lock().unwrap().contains(&id));
    let requested: bool = store
        .connection()
        .unwrap()
        .query_row(
            "SELECT cancel_requested FROM execution_jobs WHERE execution_id=?1",
            [&id],
            |r| r.get(0),
        )
        .unwrap();
    assert!(
        !requested,
        "no stop was recorded for the other window's job"
    );
    let jobs = crate::workbench::research::jobs::list_jobs(&store, &ws).unwrap();
    let job = jobs.iter().find(|j| j.execution.id == id).unwrap();
    assert_eq!(job.state, "queued");
    drop(held);
}

// A normal exit that fails Pipeline's own checks has an empty error stream,
// so the receipt carries the reason. The output is supplied, not run.
#[test]
fn a_normal_exit_that_fails_checks_records_why() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("project");
    std::fs::create_dir(&root).unwrap();
    let store = Store::open_at(&temp.path().join("store")).unwrap();
    let ws = store
        .create_workspace(CreateWorkspaceRequest {
            name: "Failure reasons".into(),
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
            workspace_id: ws,
            name: "Table".into(),
            adapter: "command".into(),
            argv: vec![unstarted_command(temp.path())],
            cwd: root.to_string_lossy().into_owned(),
            environment: json!({}),
            inputs: vec![],
            outputs: vec!["results/t1.tex".into()],
            timeout_seconds: 5,
            expected_revision: None,
            operation_id: "profile".into(),
        },
    )
    .unwrap();
    let preview = preview_host_execution(&store, &profile.id).unwrap();
    authorize_host_execution(&store, &profile.id, &preview.fingerprint).unwrap();
    let run = |operation: &str, exit: i32| {
        let PreparedOrExisting::Prepared(prepared, guard) = prepare_execution(
            &store,
            RunExecutionRequest {
                plan_id: None,
                profile_id: profile.id.clone(),
                session_id: None,
                test_only: true,
                operation_id: operation.into(),
            },
            None,
        )
        .unwrap() else {
            panic!("new receipt expected")
        };
        drop(guard);
        let output = ExecutionOutput {
            outcome: if exit == 0 { "completed" } else { "failed" }.into(),
            status: Some(exit),
            stdout: vec![],
            stderr: vec![],
            stdout_truncated: false,
            stderr_truncated: false,
            wrapper_completed_after_stop: true,
            process_started: true,
            refused_before_launch: false,
        };
        finalize_execution(&store, *prepared, output).unwrap()
    };
    let receipt = run("exit-zero", 0);
    assert_eq!(receipt.outcome, "failed");
    assert_eq!(receipt.exit_status, Some(0));
    assert_eq!(
        receipt.validation["failureReasons"],
        json!(["The command did not write results/t1.tex."])
    );
    // A command that failed by itself explains itself in its own output.
    let receipt = run("exit-one", 1);
    assert_eq!(receipt.outcome, "failed");
    assert_eq!(receipt.validation["failureReasons"], json!([]));
}

// Declared inputs can be many gigabytes. Reviewing and authorizing hash them
// once each; queueing reuses the authorization's hashes, and finalizing
// re-reads them only before its database phase. The output is supplied.
#[test]
fn authorizing_and_running_hash_inputs_only_where_needed() {
    // The profile holds the folder's canonical path; count by file name.
    let passes = |path: &std::path::Path| {
        super::file_identity::HASH_PASSES.with(|p| {
            p.borrow()
                .iter()
                .filter(|(hashed, _)| hashed.file_name() == path.file_name())
                .map(|(_, count)| count)
                .sum::<usize>()
        })
    };
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("project");
    std::fs::create_dir(&root).unwrap();
    let data = root.join("data.csv");
    std::fs::write(&data, "x,y\n1,2\n").unwrap();
    let store = Store::open_at(&temp.path().join("store")).unwrap();
    let ws = store
        .create_workspace(CreateWorkspaceRequest {
            name: "Hash passes".into(),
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
            workspace_id: ws,
            name: "Estimate".into(),
            adapter: "command".into(),
            argv: vec![unstarted_command(temp.path())],
            cwd: root.to_string_lossy().into_owned(),
            environment: json!({}),
            inputs: vec!["data.csv".into()],
            outputs: vec!["out.txt".into()],
            timeout_seconds: 5,
            expected_revision: None,
            operation_id: "profile".into(),
        },
    )
    .unwrap();
    let preview = preview_host_execution(&store, &profile.id).unwrap();
    assert_eq!(passes(&data), 1);
    let authorized = authorize_host_execution(&store, &profile.id, &preview.fingerprint).unwrap();
    assert!(authorized.authorized);
    assert_eq!(authorized.fingerprint, preview.fingerprint);
    assert_eq!(passes(&data), 2, "authorizing hashes the inputs once");
    let prepare = |operation: &str| {
        let PreparedOrExisting::Prepared(prepared, guard) = prepare_execution(
            &store,
            RunExecutionRequest {
                plan_id: None,
                profile_id: profile.id.clone(),
                session_id: None,
                test_only: true,
                operation_id: operation.into(),
            },
            None,
        )
        .unwrap() else {
            panic!("new receipt expected")
        };
        drop(guard);
        prepared
    };
    let prepared = prepare("run");
    // Only the snapshot this small input gets; a large input gets none.
    assert_eq!(
        passes(&data),
        3,
        "queueing reuses the authorization's hashes"
    );
    std::fs::write(root.join("out.txt"), "estimate 1.0\n").unwrap();
    let output = ExecutionOutput {
        outcome: "completed".into(),
        status: Some(0),
        stdout: vec![],
        stderr: vec![],
        stdout_truncated: false,
        stderr_truncated: false,
        wrapper_completed_after_stop: true,
        process_started: true,
        refused_before_launch: false,
    };
    let observed = observe_execution(&prepared, &output);
    assert_eq!(passes(&data), 4, "finalizing re-checks inputs once");
    let staged = stage_outputs(&store, &prepared, &output);
    let receipt = record_execution(&store, *prepared, output, observed, staged).unwrap();
    assert_eq!(passes(&data), 4, "the database phase reads no input");
    assert_eq!(receipt.outcome, "completed", "{}", receipt.validation);
    assert_eq!(receipt.output_manifest["artifacts"][0]["path"], "out.txt");

    // The hashes are used once: the next queue previews again.
    prepare("again");
    assert_eq!(passes(&data), 6, "a later run previews and snapshots again");

    // A change after authorizing still stops the run before launch.
    let authorized = authorize_host_execution(&store, &profile.id, &preview.fingerprint).unwrap();
    assert!(authorized.authorized);
    std::fs::write(&data, "x,y\n1,3\n").unwrap();
    // Reject at snapshot time, even if the original file returns before launch.
    let result = prepare_execution(
        &store,
        RunExecutionRequest {
            plan_id: None,
            profile_id: profile.id.clone(),
            session_id: None,
            test_only: true,
            operation_id: "changed".into(),
        },
        None,
    );
    assert!(result
        .err()
        .unwrap()
        .message
        .contains("Input files changed"));
}

#[test]
fn an_assistant_names_a_command_by_its_script_or_learns_which_there_are() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("project");
    std::fs::create_dir_all(root.join("analysis")).unwrap();
    std::fs::write(root.join("analysis/main.py"), "print(1)").unwrap();
    std::fs::write(root.join("clean.py"), "print(2)").unwrap();
    let store = Store::open_at(&temp.path().join("store")).unwrap();
    let ws = store
        .create_workspace(CreateWorkspaceRequest {
            name: "Named".into(),
            root: Some(root.to_string_lossy().into_owned()),
            operation_id: "create".into(),
        })
        .unwrap()
        .record
        .id;
    let save = |name: &str, script: &str| {
        save_execution_profile(
            &store,
            SaveExecutionProfileRequest {
                profile_id: None,
                workspace_id: ws.clone(),
                name: name.into(),
                adapter: "python".into(),
                argv: vec!["python3".into(), script.into()],
                cwd: root.to_string_lossy().into_owned(),
                environment: json!({}),
                inputs: vec![],
                outputs: vec![],
                timeout_seconds: 5,
                expected_revision: None,
                operation_id: format!("profile-{}", name.len()),
            },
        )
        .unwrap()
        .id
    };
    let find = |wanted: &str| tested_command(&store, &ws, wanted);
    assert!(find("main.py")
        .unwrap_err()
        .message
        .contains("no tested commands"));
    let main = save("Main results", "analysis/main.py");
    save("Clean", "clean.py");
    let untested = find("analysis/main.py").unwrap_err().message;
    assert!(
        untested.contains("Main results has not passed its test"),
        "{untested}"
    );
    let passed = |id: &str| {
        let c = store.connection().unwrap();
        c.execute(
            "UPDATE execution_profiles SET test_status='passed' WHERE id=?1",
            [id],
        )
        .unwrap();
    };
    passed(&main);
    for wanted in [
        "analysis/main.py",
        "./analysis/main.py",
        "analysis\\main.py",
        "main results",
        main.as_str(),
    ] {
        assert_eq!(find(wanted).unwrap().id, main, "{wanted}");
    }
    let listed = find("tables.py").unwrap_err().message;
    assert!(listed.contains("Main results, script analysis/main.py") && listed.contains(&main));
    assert!(
        !listed.contains("Clean"),
        "only tested commands are offered"
    );
    let again = save("Main results, quick", "analysis/main.py");
    passed(&again);
    let several = find("analysis/main.py").unwrap_err().message;
    assert!(
        several.contains(&main) && several.contains(&again),
        "{several}"
    );
}
