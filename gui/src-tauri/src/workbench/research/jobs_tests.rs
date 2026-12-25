//! Waiting for a place to run, and the log pages a running job is read through.
use super::Store;
use super::*;

async fn stop_after_a_moment(id: &str) {
    tokio::time::sleep(Duration::from_millis(50)).await;
    cancelled_executions().lock().unwrap().insert(id.into());
}

#[tokio::test]
async fn a_stopped_job_stops_waiting_for_a_place_to_run() {
    let id = "execution_stopped_while_full";
    let full = Semaphore::new(0);
    let (slot, ()) = tokio::time::timeout(Duration::from_secs(10), async {
        tokio::join!(wait_for_slot(id, &full), stop_after_a_moment(id))
    })
    .await
    .expect("a stopped job does not wait for a slot");
    assert!(slot.is_none());
    cancelled_executions().lock().unwrap().remove(id);
}

#[tokio::test]
async fn a_job_that_was_not_stopped_takes_a_free_place() {
    let open = Semaphore::new(1);
    assert!(wait_for_slot("execution_not_stopped", &open)
        .await
        .is_some());
    assert_eq!(open.available_permits(), 1);
}

#[test]
fn a_page_never_ends_inside_a_character() {
    let cases: [(&str, usize); 5] = [("ab", 2), ("aé", 3), ("a€", 4), ("a😀", 5), ("€€", 6)];
    for (text, whole) in cases {
        let bytes = text.as_bytes();
        assert_eq!(page_end(bytes, 0, whole), whole, "{text}");
        for limit in 1..whole {
            let end = page_end(bytes, 0, limit);
            assert!(text.is_char_boundary(end), "{text} at {limit}");
            assert!(limit - end < 4);
        }
    }
}

#[test]
fn output_that_is_not_text_is_paged_where_it_falls() {
    assert_eq!(page_end(&[b'a', 0xFF], 0, 2), 2);
    assert_eq!(page_end(&[0x80, 0x80, 0x80, 0x80], 0, 4), 4);
    assert_eq!(page_end(&[0xC0, 0xAF], 0, 2), 2);
}

#[test]
fn a_turn_owned_job_prepared_after_its_turn_stopped_never_runs() {
    use crate::workbench::store::{CreateSessionRequest, CreateWorkspaceRequest};
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("project");
    fs::create_dir(&root).unwrap();
    let store = Store::open_at(&temp.path().join("store")).unwrap();
    let ws = store
        .create_workspace(CreateWorkspaceRequest {
            name: "Stopped turn".into(),
            root: Some(root.to_string_lossy().into_owned()),
            operation_id: "create".into(),
        })
        .unwrap()
        .record
        .id;
    let session = store
        .create_session(CreateSessionRequest {
            workspace_id: Some(ws.clone()),
            title: "Conversation".into(),
            operation_id: "session".into(),
        })
        .unwrap()
        .record
        .id;
    store
        .connection()
        .unwrap()
        .execute(
            "INSERT INTO session_bindings(id,session_id,runtime_namespace,provider_thread_id,incarnation,created_at) VALUES('binding-stopped',?1,'test','thread-stopped',1,'t')",
            [&session],
        )
        .unwrap();
    let profile = save_execution_profile(
        &store,
        SaveExecutionProfileRequest {
            profile_id: None,
            workspace_id: ws,
            name: "Never launched".into(),
            adapter: "command".into(),
            argv: vec![std::env::current_exe()
                .unwrap()
                .to_string_lossy()
                .into_owned()],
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
    // Stop arrives while the tool call is still preparing: there is no
    // receipt yet for the cancellation to find.
    assert_eq!(
        cancel_executions_for_provider_turn(&store, "thread-stopped", "turn-stopped").unwrap(),
        0
    );
    let error = queue(
        &store,
        RunExecutionRequest {
            plan_id: None,
            profile_id: profile.id,
            session_id: Some(session),
            test_only: true,
            operation_id: "stopped-turn-run".into(),
        },
        "turn",
        Some(("binding-stopped", "turn-stopped", "call")),
    )
    .unwrap_err();
    assert!(error.message.contains("stopped"));
    let (id, outcome, cancel_requested): (String, String, bool) = store
        .connection()
        .unwrap()
        .query_row(
            "SELECT e.id,e.outcome,j.cancel_requested FROM research_executions e JOIN execution_jobs j ON j.execution_id=e.id WHERE j.operation_id='stopped-turn-run'",
            [],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .unwrap();
    assert_eq!(outcome, "interrupted");
    assert!(cancel_requested);
    assert!(!active().lock().unwrap().contains_key(&id));
    assert!(!pending()
        .lock()
        .unwrap()
        .iter()
        .any(|p| p.execution_id == id));
}

#[test]
fn a_receipt_whose_job_fails_to_be_listed_is_closed_rather_than_left_queued() {
    use crate::workbench::store::CreateWorkspaceRequest;
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("project");
    fs::create_dir(&root).unwrap();
    let store = Store::open_at(&temp.path().join("store")).unwrap();
    let ws = store
        .create_workspace(CreateWorkspaceRequest {
            name: "Busy database".into(),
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
            outputs: vec![],
            timeout_seconds: 5,
            expected_revision: None,
            operation_id: "profile".into(),
        },
    )
    .unwrap();
    let preview = preview_host_execution(&store, &profile.id).unwrap();
    authorize_host_execution(&store, &profile.id, &preview.fingerprint).unwrap();
    let request = RunExecutionRequest {
        plan_id: None,
        profile_id: profile.id,
        session_id: None,
        test_only: true,
        operation_id: "busy-run".into(),
    };
    let queued = |store: &Store| -> i64 {
        store
            .connection()
            .unwrap()
            .query_row(
                "SELECT COUNT(*) FROM research_executions WHERE outcome='queued'",
                [],
                |r| r.get(0),
            )
            .unwrap()
    };

    // The job row is written with the receipt: refusing it leaves neither.
    store
        .connection()
        .unwrap()
        .execute_batch("CREATE TRIGGER refuse_job BEFORE INSERT ON execution_jobs BEGIN SELECT RAISE(ABORT,'refused'); END;")
        .unwrap();
    assert!(queue(&store, request.clone(), "detached", None).is_err());
    assert_eq!(queued(&store), 0);
    store
        .connection()
        .unwrap()
        .execute_batch("DROP TRIGGER refuse_job;")
        .unwrap();

    // A step after the commit fails: the receipt is closed, and the same
    // operation returns that terminal receipt instead of a queued one.
    FAIL_AFTER_PREPARE.with(|fail| fail.set(true));
    assert!(queue(&store, request.clone(), "detached", None).is_err());
    assert_eq!(queued(&store), 0);
    assert!(!workspace_active(&ws));
    let receipt = queue(&store, request, "detached", None).unwrap();
    assert_eq!(receipt.outcome, "failed");
    assert_eq!(receipt.validation["processStarted"], false);
    assert!(!workspace_active(&ws));
}
