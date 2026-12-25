use super::*;
use crate::agent_runtime::events::NormalizedEvent;
use crate::workbench::runtime::codex::{
    close_abandoned_turns, refuse_unsupported_request, stop_codex, BridgeEvents,
};
use crate::workbench::runtime::submission::open_thread;
use crate::workbench::store::SessionBinding;
use crate::workbench::store::{
    CreateSessionRequest, DeleteSessionRequest, MoveSessionRequest, Store, UpdateSessionRequest,
};

#[tokio::test]
async fn storage_maintenance_and_native_setup_exclude_each_other() {
    let _turns = crate::orchestration::tests::exclusive_turn_state().await;
    let setup = admit_turn("storage-setup").unwrap();
    assert!(storage_turn_hold().is_err());
    drop(setup);
    let maintenance = storage_turn_hold().unwrap();
    // Maintenance touches every project, so no conversation may start.
    assert_eq!(admit_turn("storage-setup").err(), Some(Busy::Maintenance));
    assert_eq!(
        admit_turn("storage-elsewhere").err(),
        Some(Busy::Maintenance)
    );
    drop(maintenance);
    assert!(admit_turn("storage-setup").is_ok());
}

#[tokio::test]
async fn quitting_sends_the_last_changes_even_after_a_response_was_cut_off() {
    let _turns = crate::orchestration::tests::exclusive_turn_state().await;
    let store = crate::orchestration::tests::disposable_workspace();
    let dropbox = tempfile::tempdir().unwrap();
    let sent = || {
        std::fs::read_dir(dropbox.path().join("Pipeline Sync/revisions"))
            .map(|files| files.count())
            .unwrap_or_default()
    };
    // Without sync, quitting does nothing.
    sync_before_exit().await;
    assert_eq!(sent(), 0);
    let mut request = crate::workbench::sync::ConfigureRequest {
        folder: Some(dropbox.path().to_string_lossy().into_owned()),
        device_name: "Office".into(),
        enabled: false,
        join_existing: false,
    };
    crate::workbench::sync::configure(&store, request).unwrap();
    store
        .create_session(CreateSessionRequest {
            workspace_id: None,
            title: "Written just before quitting".into(),
            operation_id: "quit-sync-session".into(),
        })
        .unwrap();
    sync_before_exit().await;
    assert_eq!(sent(), 0, "sync is paused");
    request = crate::workbench::sync::ConfigureRequest {
        folder: None,
        device_name: "Office".into(),
        enabled: true,
        join_existing: false,
    };
    crate::workbench::sync::configure(&store, request).unwrap();
    let cut_off = admit_turn("quit-sync-turn").unwrap();
    sync_before_exit().await;
    drop(cut_off);
    assert!(sent() > 0);
    // Other tests share this store.
    store
        .connection()
        .unwrap()
        .execute_batch("DELETE FROM sync_config; DELETE FROM sync_versions; DELETE FROM sync_applied; DELETE FROM sync_devices;")
        .unwrap();
}

#[test]
fn database_worker_pool_is_deliberately_bounded() {
    assert_eq!(DATABASE_WORKER_LIMIT, 4);
}

#[test]
fn authentication_urls_must_be_bounded_https_urls() {
    assert!(is_safe_auth_url("https://auth.openai.com/authorize?x=1"));
    assert!(!is_safe_auth_url("http://auth.openai.com/authorize"));
    assert!(!is_safe_auth_url("file:///tmp/credential"));
    assert!(!is_safe_auth_url("https://"));
    assert!(!is_safe_auth_url("https://user@auth.openai.com/login"));
    assert!(!is_safe_auth_url("https://auth.openai.com/\nheader"));
}

#[test]
fn interactive_server_responses_are_method_scoped() {
    assert!(validate_server_response(
        "item/commandExecution/requestApproval",
        &json!({"decision":"accept"}),
    )
    .is_ok());
    assert!(validate_server_response(
        "item/tool/requestUserInput",
        &json!({"answers":{"choice":{"answers":["A"]}}}),
    )
    .is_ok());
    assert!(
        validate_server_response("item/fileChange/requestApproval", &json!({"answers":{}}),)
            .is_err()
    );
    assert!(validate_server_response("future/request", &json!({})).is_err());

    let pending = super::super::codex::NormalizedEvent::ServerRequest {
        epoch: 7,
        request_id: json!("approval-1"),
        method: "item/fileChange/requestApproval".to_string(),
        params: json!({"threadId":"thread-1","turnId":"turn-1"}),
    };
    assert!(validate_pending_request(&pending, 7, "item/fileChange/requestApproval").is_ok());
    assert!(
        validate_pending_request(&pending, 7, "item/commandExecution/requestApproval").is_err()
    );
    assert!(validate_pending_request(&pending, 8, "item/fileChange/requestApproval").is_err());
}

#[test]
fn transcript_export_text_accepts_string_and_content_parts() {
    assert_eq!(
        transcript_text(&json!({"text":"hello"})).as_deref(),
        Some("hello")
    );
    assert_eq!(
        transcript_text(
            &json!({"content":[{"type":"text","text":"one"},{"type":"text","text":"two"}]})
        )
        .as_deref(),
        Some("one\ntwo")
    );
}

#[test]
fn approval_card_epoch_is_claimed_once_even_when_ids_are_reused() {
    let pending = crate::agent_runtime::events::NormalizedEvent::ServerRequest {
        epoch: 8,
        request_id: json!(42),
        method: "item/fileChange/requestApproval".into(),
        params: json!({"threadId":"new-thread","turnId":"new-turn"}),
    };
    // Each conversation has its own connection, so a request is filed under both.
    let key = crate::workbench::runtime::codex::requests::pending_key(8, &json!(42));
    let mut registry = HashMap::from([(key, pending)]);
    let mut response = ResolveServerRequest {
        epoch: 7,
        request_id: json!(42),
        method: "item/fileChange/requestApproval".into(),
        result: Some(json!({"decision":"accept"})),
        decline_message: None,
    };
    assert!(
        crate::workbench::runtime::codex::claim_pending_request(&mut registry, &response, 8)
            .is_err()
    );
    assert_eq!(registry.len(), 1);
    response.epoch = 8;
    assert!(
        crate::workbench::runtime::codex::claim_pending_request(&mut registry, &response, 8)
            .is_ok()
    );
    assert!(
        crate::workbench::runtime::codex::claim_pending_request(&mut registry, &response, 8)
            .is_err()
    );
}

#[tokio::test]
async fn acknowledged_turn_keeps_its_conversation_on_bookkeeping_failure() {
    let _turns = crate::orchestration::tests::exclusive_turn_state().await;
    let session = "bookkeeping-session";
    let admission = admit_turn(session).unwrap();
    begin_turn_setup(session.into(), TurnOrigin::Composer, admission);
    with_turn(session, |state| {
        state.epoch = Some(8);
        state.thread_id = Some("bookkeeping-thread".into());
        state.turn_id = Some("bookkeeping-turn".into());
    });
    let resetup = |completed: &str| {
        with_turn(session, |state| {
            state.setup_in_progress = true;
            state.completion_during_setup =
                Some(("bookkeeping-thread".into(), completed.to_owned()));
        });
    };
    finish_turn_setup(session, true);
    assert!(!conversation_available(session));
    resetup("stale-turn");
    finish_turn_setup(session, true);
    assert!(!conversation_available(session));
    resetup("bookkeeping-turn");
    finish_turn_setup(session, true);
    assert!(conversation_available(session));
}

#[test]
fn lag_recovery_requires_the_exact_terminal_turn() {
    let recent = json!({"data":[
        {"id":"current","status":"inProgress","items":[],"itemsView":"notLoaded"},
        {"id":"old","status":"completed","items":[],"itemsView":"notLoaded"}
    ]});
    assert!(crate::workbench::runtime::codex::recovered_terminal(&recent, "current").is_none());
    assert!(crate::workbench::runtime::codex::recovered_terminal(&recent, "missing").is_none());
    assert!(crate::workbench::runtime::codex::recovered_terminal(&json!({}), "current").is_none());
    let complete = json!({"data":[{"id":"current","status":"interrupted","items":[]}]});
    assert_eq!(
        crate::workbench::runtime::codex::recovered_terminal(&complete, "current").unwrap()
            ["status"],
        "interrupted"
    );
}

#[test]
fn automated_selection_inherits_saved_model_and_effort_for_every_provider() {
    for runtime in [
        "codex",
        "claude",
        "openai-api",
        "anthropic-api",
        "google-api",
        "local",
    ] {
        let saved = json!({"runtime":runtime,"model":"chosen-model","effort":"high"});
        let mut request = SendTurnRequest {
            session_id: "session".into(),
            text: "prompt".into(),
            client_submission_id: "submission".into(),
            model: None,
            effort: None,
            expected_primary: None,
            second: None,
            queued: None,
        };
        request.inherit_selection(&saved);
        assert_eq!(request.model.as_deref(), Some("chosen-model"));
        assert_eq!(request.effort.as_deref(), Some("high"));
        request.model = Some("automation-model".into());
        request.effort = None;
        request.inherit_selection(&saved);
        assert_eq!(request.model.as_deref(), Some("automation-model"));
        assert!(request.effort.is_none());
        request.model = None;
        request.effort = Some("low".into());
        request.inherit_selection(&saved);
        assert_eq!(request.effort.as_deref(), Some("low"));
    }
}

#[tokio::test]
async fn cancelled_store_wait_keeps_gate_until_worker_finishes() {
    let temp = tempfile::tempdir().unwrap();
    let store = Store::open_at(temp.path()).unwrap();
    let (started_tx, started_rx) = tokio::sync::oneshot::channel();
    let (release_tx, release_rx) = std::sync::mpsc::channel();
    let (finished_tx, finished_rx) = tokio::sync::oneshot::channel();
    let task = tokio::spawn(run_store_owned(store, move |_| {
        let _ = started_tx.send(());
        release_rx
            .recv_timeout(std::time::Duration::from_secs(10))
            .unwrap();
        let _ = finished_tx.send(());
        Ok(())
    }));
    started_rx.await.unwrap();
    task.abort();
    let _ = task.await;
    assert!(DATABASE_GATE.try_write().is_err());
    release_tx.send(()).unwrap();
    finished_rx.await.unwrap();
    // Other tests share the gate, so this one waits for theirs too.
    let _gate = tokio::time::timeout(std::time::Duration::from_secs(60), DATABASE_GATE.write())
        .await
        .unwrap();
}

#[test]
fn new_conversations_copy_a_chosen_default_only() {
    let settings = crate::settings::Settings {
        preferred_provider: "claude".into(),
        default_model: "opus".into(),
        default_effort: "high".into(),
        ..Default::default()
    };
    assert_eq!(default_session_overrides(&settings).unwrap(), None);

    let chosen = crate::settings::Settings {
        default_model_chosen: true,
        ..settings
    };
    assert_eq!(
        default_session_overrides(&chosen).unwrap(),
        Some(json!({"runtime":"claude","model":"opus","effort":"high"}))
    );

    let api = crate::settings::Settings {
        claude_access_mode: "api".into(),
        ..chosen.clone()
    };
    assert_eq!(
        default_session_overrides(&api).unwrap().unwrap()["runtime"],
        "anthropic-api"
    );

    // The conversation picker sets a thinking level only for a chosen model.
    let automatic = crate::settings::Settings {
        default_model: String::new(),
        ..chosen
    };
    assert_eq!(
        default_session_overrides(&automatic).unwrap(),
        Some(json!({"runtime":"claude"}))
    );
}

/// A connected App Server that answers each request from `answer`: `Ok` as a
/// result, `Err` as a protocol error. The list collects every request.
fn fake_app_server(
    root: &str,
    answer: impl Fn(&Value) -> Result<Value, Value> + Send + 'static,
) -> (
    crate::workbench::codex::AppServerSupervisor,
    Arc<StdMutex<Vec<Value>>>,
) {
    use tokio::io::{AsyncBufReadExt as _, AsyncWriteExt as _};
    let (client_io, server_io) = tokio::io::duplex(1024 * 1024);
    let (client_reader, client_writer) = tokio::io::split(client_io);
    let (server_reader, mut server_writer) = tokio::io::split(server_io);
    let requests = Arc::new(StdMutex::new(Vec::new()));
    let seen = requests.clone();
    tokio::spawn(async move {
        let mut reader = tokio::io::BufReader::new(server_reader);
        let mut line = String::new();
        while reader.read_line(&mut line).await.unwrap_or(0) > 0 {
            let request: Value = serde_json::from_str(&line).unwrap();
            line.clear();
            let reply = match answer(&request) {
                Ok(result) => json!({"id":request["id"],"result":result}),
                Err(error) => json!({"id":request["id"],"error":error}),
            };
            seen.lock().unwrap().push(request);
            let frame = format!("{reply}\n");
            if server_writer.write_all(frame.as_bytes()).await.is_err() {
                return;
            }
        }
    });
    let initialize = crate::workbench::codex::InitializeResult {
        user_agent: "codex_cli_rs/0.147.0".to_string(),
        platform_family: "unix".to_string(),
        platform_os: "macos".to_string(),
        codex_home: root.to_string(),
    };
    let client = crate::workbench::codex::AppServerClient::from_io(8, client_reader, client_writer);
    (
        crate::workbench::codex::AppServerSupervisor::from_test_client(8, client, initialize),
        requests,
    )
}

fn methods(requests: &StdMutex<Vec<Value>>) -> Vec<String> {
    requests
        .lock()
        .unwrap()
        .iter()
        .map(|request| request["method"].as_str().unwrap().to_string())
        .collect()
}

/// A conversation whose Codex thread saw one message and holds `turn` open.
fn codex_conversation(store: &Store, label: &str, turn: Option<&str>) -> (String, SessionBinding) {
    let session = store
        .create_session(crate::workbench::store::CreateSessionRequest {
            workspace_id: None,
            title: "Saved thread".into(),
            operation_id: format!("codex-conversation-{label}"),
        })
        .unwrap()
        .record
        .id;
    let thread = format!("thread-{label}");
    let binding = store
        .bind_session(&session, "codex-plan-epoch-1", &thread)
        .unwrap();
    store
        .project_codex_event(
            &binding.id,
            &NormalizedEvent::ItemCompleted {
                epoch: 1,
                thread_id: thread,
                turn_id: format!("turn-{label}-first"),
                item_id: format!("item-{label}"),
                item_kind: "userMessage".into(),
                item: json!({"text":"The calibration is 0.95"}),
            },
        )
        .unwrap();
    if let Some(turn) = turn {
        store
            .record_turn_submission(&binding.id, &format!("submission-{label}"), turn)
            .unwrap();
    }
    (session, binding)
}

fn send_request(session: &str) -> SendTurnRequest {
    SendTurnRequest {
        session_id: session.into(),
        text: "Next question".into(),
        client_submission_id: "submission-next".into(),
        model: None,
        effort: None,
        expected_primary: None,
        second: None,
        queued: None,
    }
}

/// Echoes the requested folder and profile, as a healthy `thread/start` does.
fn started_thread(request: &Value) -> Value {
    let params = &request["params"];
    json!({
        "thread":{"id":"thread-successor","sessionId":"provider-session"},
        "model":"gpt-test","modelProvider":params["modelProvider"],
        "activePermissionProfile":{"id":params["permissions"]},
        "approvalPolicy":params["approvalPolicy"],"approvalsReviewer":"user",
        "cwd":params["cwd"],
        "instructionSources":[],
        "runtimeWorkspaceRoots":params["runtimeWorkspaceRoots"]
    })
}

#[tokio::test]
async fn a_changed_approval_policy_starts_a_new_codex_thread_with_history() {
    let store = crate::orchestration::tests::disposable_workspace();
    let (session, binding) = codex_conversation(&store, "approval-mode", None);
    let prepared = crate::workbench::research::prepare_turn(&store, &session).unwrap();
    store
        .set_binding_harness(&binding.id, &prepared.effective.fingerprint, &[])
        .unwrap();
    let binding = store.active_binding(&session).unwrap().unwrap();
    let root = store
        .runtime_root(&session)
        .unwrap()
        .to_string_lossy()
        .into_owned();
    let fingerprint = crate::workbench::capabilities::ApprovalMode::Sandbox
        .codex_fingerprint(&prepared.effective.fingerprint);
    let history =
        crate::workbench::history::codex_context(&store, &session, Some(&binding), &fingerprint)
            .unwrap();
    assert!(history.is_some());
    let (supervisor, requests) = fake_app_server(&root, |request| Ok(started_thread(request)));
    let connection = open_thread(
        &supervisor,
        &send_request(&session),
        Some(binding),
        history,
        &prepared,
        root,
        crate::workbench::capabilities::ApprovalMode::Sandbox,
    )
    .await
    .unwrap();
    assert_eq!(connection.approval_policy.as_deref(), Some("never"));
    assert_eq!(methods(&requests), ["thread/start"]);
    let requests = requests.lock().unwrap();
    assert!(requests[0]["params"]["developerInstructions"]
        .as_str()
        .unwrap()
        .contains("Conversation history"));
}

/// An automation's ChatGPT turn keeps the conversation's approval mode, so a
/// Sandbox only conversation continues its own thread, but Auto never reaches
/// an automation.
#[tokio::test]
async fn an_automated_turn_continues_a_sandbox_conversation_s_own_thread() {
    use crate::workbench::capabilities::ApprovalMode;
    use crate::workbench::runtime::submission::codex_approval_mode as mode;
    for (saved, automated) in [
        (None, ApprovalMode::Ask),
        (Some(ApprovalMode::Ask), ApprovalMode::Ask),
        (Some(ApprovalMode::Sandbox), ApprovalMode::Sandbox),
        (Some(ApprovalMode::Auto), ApprovalMode::Sandbox),
    ] {
        assert_eq!(mode(saved, true, false), automated);
        assert_eq!(mode(saved, false, false), saved.unwrap_or_default());
        assert_eq!(mode(saved, true, true), ApprovalMode::Sandbox);
    }
    let store = crate::orchestration::tests::disposable_workspace();
    let (session, binding) = codex_conversation(&store, "automated-sandbox", None);
    let prepared = crate::workbench::research::prepare_turn(&store, &session).unwrap();
    let harness = &prepared.effective.fingerprint;
    // The researcher's last message ran under Sandbox only.
    let composer = mode(Some(ApprovalMode::Sandbox), false, false).codex_fingerprint(harness);
    store
        .set_binding_harness(&binding.id, &composer, &[])
        .unwrap();
    let binding = store.active_binding(&session).unwrap().unwrap();
    let root = store.runtime_root(&session).unwrap();
    let root = root.to_string_lossy().into_owned();
    let automated = mode(Some(ApprovalMode::Sandbox), true, false);
    let fingerprint = automated.codex_fingerprint(harness);
    let history =
        crate::workbench::history::codex_context(&store, &session, Some(&binding), &fingerprint)
            .unwrap();
    assert!(history.is_none());
    let (supervisor, requests) = fake_app_server(&root, |request| Ok(started_thread(request)));
    let request = send_request(&session);
    let connection = open_thread(
        &supervisor,
        &request,
        Some(binding),
        history,
        &prepared,
        root,
        automated,
    )
    .await
    .unwrap();
    assert_eq!(connection.approval_policy.as_deref(), Some("never"));
    assert_eq!(methods(&requests), ["thread/resume"]);
}

#[tokio::test]
async fn a_thread_codex_holds_no_history_for_moves_to_one_seeded_successor() {
    let store = crate::orchestration::tests::disposable_workspace();
    let (session, binding) = codex_conversation(&store, "no-rollout", None);
    let prepared = crate::workbench::research::prepare_turn(&store, &session).unwrap();
    store
        .set_binding_harness(&binding.id, &prepared.effective.fingerprint, &[])
        .unwrap();
    let binding = store.active_binding(&session).unwrap().unwrap();
    let root = store.runtime_root(&session).unwrap();
    let root = root.to_string_lossy().into_owned();
    assert!(crate::workbench::history::codex_context(
        &store,
        &session,
        Some(&binding),
        &prepared.effective.fingerprint
    )
    .unwrap()
    .is_none());

    let (supervisor, requests) =
        fake_app_server(&root, |request| match request["method"].as_str() {
            Some("thread/resume") => Err(
                json!({"code":-32600,"message":"no rollout found for thread id thread-no-rollout"}),
            ),
            _ => Ok(started_thread(request)),
        });
    let connection = open_thread(
        &supervisor,
        &send_request(&session),
        Some(binding),
        None,
        &prepared,
        root,
        Default::default(),
    )
    .await
    .unwrap();

    assert_eq!(connection.thread_id, "thread-successor");
    assert_eq!(methods(&requests), ["thread/resume", "thread/start"]);
    let requests = requests.lock().unwrap();
    assert!(requests[1]["params"]["developerInstructions"]
        .as_str()
        .unwrap()
        .contains("The calibration is 0.95"));
}

#[tokio::test]
async fn a_resume_that_fails_for_any_other_reason_never_starts_a_successor() {
    let store = crate::orchestration::tests::disposable_workspace();
    let (session, binding) = codex_conversation(&store, "resume-busy", None);
    let prepared = crate::workbench::research::prepare_turn(&store, &session).unwrap();
    let root = store.runtime_root(&session).unwrap();
    let root = root.to_string_lossy().into_owned();
    let (supervisor, requests) = fake_app_server(&root, |_| {
        Err(json!({"code":-32603,"message":"The server is overloaded"}))
    });
    let error = open_thread(
        &supervisor,
        &send_request(&session),
        Some(binding),
        None,
        &prepared,
        root,
        Default::default(),
    )
    .await
    .unwrap_err();
    assert!(error.message.contains("overloaded"));
    assert_eq!(methods(&requests), ["thread/resume"]);
}

fn turn_state(store: &Store, session: &str, turn: &str) -> (String, bool) {
    let snapshot = store.conversation_snapshot(session).unwrap();
    let record = snapshot
        .turns
        .iter()
        .find(|record| record.provider_turn_id.as_deref() == Some(turn))
        .unwrap();
    (record.state.clone(), record.terminal_at.is_some())
}

#[tokio::test]
async fn stopping_during_the_harness_write_prevents_a_native_send() {
    let _turn = crate::orchestration::tests::exclusive_turn_state().await;
    let store = crate::orchestration::tests::disposable_workspace();
    let (session, binding) = codex_conversation(&store, "stop-before-send", None);
    let (supervisor, requests) = fake_app_server("/", |_| Ok(json!({"turn":{"id":"unexpected"}})));
    let supervisor = Arc::new(supervisor);
    let (stop, receiver) = tokio::sync::watch::channel(false);
    let control = crate::workbench::submission::Control(Some(receiver));
    let mut dispatched = None;
    let request = crate::workbench::codex::StartTurnRequest {
        workbench_binding_id: binding.id,
        thread_id: binding.provider_thread_id,
        text: "Scheduled question".into(),
        client_user_message_id: "task-cancelled".into(),
        model: None,
        effort: None,
    };
    begin_turn_setup(
        session.clone(),
        TurnOrigin::Automation,
        admit_turn(&session).unwrap(),
    );
    let gate = DATABASE_GATE.write().await;
    let send = crate::workbench::runtime::submission::dispatch_codex_turn(
        &supervisor,
        &session,
        &control,
        request,
        "a".repeat(64),
        vec![],
        &mut dispatched,
    );
    tokio::pin!(send);
    // No selected model means validation finishes on the first poll. The
    // harness write waits at the store gate, after that first Stop check.
    tokio::select! {
        biased;
        _ = &mut send => panic!("the store gate is closed"),
        _ = std::future::ready(()) => {}
    }
    stop.send(true).unwrap();
    drop(gate);
    let result = send.await;
    finish_turn_setup(&session, result.is_err());
    assert_eq!(result.unwrap_err().code, "turn_not_sent");
    assert!(conversation_available(&session));
    assert!(methods(&requests).is_empty());
}

#[tokio::test]
async fn an_open_turn_nothing_owns_closes_under_any_harness_or_selected_connection() {
    let _turn = crate::orchestration::tests::exclusive_turn_state().await;
    let store = crate::orchestration::tests::disposable_workspace();

    // No harness in common and no reachable thread, as after an update.
    let (session, binding) = codex_conversation(&store, "stale", Some("turn-stale"));
    store
        .set_binding_harness(&binding.id, &"a".repeat(64), &[])
        .unwrap();
    close_abandoned_turns(None, binding).await.unwrap();
    assert_eq!(
        turn_state(&store, &session, "turn-stale"),
        ("interrupted".to_string(), true)
    );
    let snapshot = store.conversation_snapshot(&session).unwrap();
    assert!(snapshot.turns.iter().all(|turn| turn.terminal_at.is_some()));

    // Reachable history that no longer lists the turn.
    let (session, binding) = codex_conversation(&store, "absent", Some("turn-absent"));
    let (supervisor, requests) = fake_app_server("/", |_| Ok(json!({"data":[],"nextCursor":null})));
    close_abandoned_turns(Some(&supervisor), binding)
        .await
        .unwrap();
    assert_eq!(methods(&requests), ["thread/turns/list"]);
    assert_eq!(
        turn_state(&store, &session, "turn-absent"),
        ("interrupted".to_string(), true)
    );

    // Reachable history that recorded a real ending keeps that ending.
    let (session, binding) = codex_conversation(&store, "ended", Some("turn-ended"));
    let (supervisor, _) = fake_app_server("/", |_| {
        Ok(json!({"data":[{"id":"turn-ended","status":"completed","items":[]}],"nextCursor":null}))
    });
    close_abandoned_turns(Some(&supervisor), binding)
        .await
        .unwrap();
    assert_eq!(
        turn_state(&store, &session, "turn-ended"),
        ("completed".to_string(), true)
    );
}

#[tokio::test]
async fn an_open_turn_with_a_live_owner_is_left_running() {
    let _turn = crate::orchestration::tests::exclusive_turn_state().await;
    let store = crate::orchestration::tests::disposable_workspace();
    let (session, binding) = codex_conversation(&store, "owned", Some("turn-owned"));
    let thread = binding.provider_thread_id.clone();
    crate::workbench::runtime::turns::run_test_turn(&session, 11, &thread, "turn-owned");
    close_abandoned_turns(None, binding.clone()).await.unwrap();
    assert!(!turn_state(&store, &session, "turn-owned").1);
    finish_local_turn(11, &thread, "turn-owned");
    close_abandoned_turns(None, binding).await.unwrap();
    assert!(turn_state(&store, &session, "turn-owned").1);
}

fn draft_fixture(draft: &str) -> (tempfile::TempDir, Store, String) {
    let temp = tempfile::tempdir().unwrap();
    let store = Store::open_at(&temp.path().join("store")).unwrap();
    let session = store
        .create_session(CreateSessionRequest {
            workspace_id: None,
            title: "Draft".into(),
            operation_id: "draft-session".into(),
        })
        .unwrap()
        .record
        .id;
    set_draft(&store, &session, draft, "draft-first");
    (temp, store, session)
}

fn set_draft(store: &Store, session: &str, draft: &str, operation: &str) {
    let revision = store.session_snapshot(session).unwrap().session.revision;
    store
        .update_session(UpdateSessionRequest {
            session_id: session.to_string(),
            expected_revision: revision,
            operation_id: operation.into(),
            title: None,
            draft: Some(draft.into()),
            overrides: None,
            archived: None,
            preset_id: None,
            paper_id: None,
            clear_paper: None,
        })
        .unwrap();
}

#[test]
fn a_sent_message_is_cleared_but_a_newer_draft_survives_the_acknowledgement() {
    let (_temp, store, session) = draft_fixture("Sent message");
    assert!(clear_sent_draft(&store, &session, "Sent message\n", "one").unwrap());
    assert_eq!(store.session_snapshot(&session).unwrap().session.draft, "");

    let (_temp, store, session) = draft_fixture("Sent message");
    set_draft(&store, &session, "Typed while sending", "draft-newer");
    assert!(!clear_sent_draft(&store, &session, "Sent message", "two").unwrap());
    assert_eq!(
        store.session_snapshot(&session).unwrap().session.draft,
        "Typed while sending"
    );
}

#[test]
fn a_revision_conflict_on_the_acknowledgement_gets_one_more_attempt() {
    let (_temp, store, session) = draft_fixture("Sent message");
    let mut attempts = 0;
    let cleared = clear_sent_draft_with(&store, &session, "Sent message", "one", |request| {
        attempts += 1;
        if attempts == 1 {
            let title_write = store.session_snapshot(&session).unwrap().session.revision;
            store
                .update_session(UpdateSessionRequest {
                    session_id: session.clone(),
                    expected_revision: title_write,
                    operation_id: "title-write".into(),
                    title: Some("A new title".into()),
                    draft: None,
                    overrides: None,
                    archived: None,
                    preset_id: None,
                    paper_id: None,
                    clear_paper: None,
                })
                .unwrap();
        }
        store.update_session(request).map(|_| ())
    })
    .unwrap();
    assert!(cleared);
    assert_eq!(attempts, 2);
    assert_eq!(store.session_snapshot(&session).unwrap().session.draft, "");

    let (_temp, store, session) = draft_fixture("Sent message");
    let mut attempts = 0;
    let repeated = clear_sent_draft_with(&store, &session, "Sent message", "two", |_| {
        attempts += 1;
        Err(WorkbenchError::conflict("Another write came first"))
    });
    assert_eq!(repeated.unwrap_err().code, "storage_conflict");
    assert_eq!(attempts, 2);
}

#[tokio::test]
async fn a_running_response_refuses_delete_and_move_in_conversation_terms() {
    let _turn = crate::orchestration::tests::exclusive_turn_state().await;
    crate::workbench::runtime::turns::run_test_turn(
        "busy-conversation",
        31,
        "busy-thread",
        "busy-turn",
    );
    let delete = workbench_delete_session(DeleteSessionRequest {
        session_id: "busy-conversation".into(),
        operation_id: "delete-refused".into(),
    })
    .await
    .unwrap_err();
    let moved = workbench_move_session(MoveSessionRequest {
        session_id: "busy-conversation".into(),
        expected_revision: 1,
        workspace_id: None,
        operation_id: "move-refused".into(),
    })
    .await
    .unwrap_err();
    for error in [delete, moved] {
        assert_eq!(error.code, "storage_conflict");
        assert!(error.message.contains("response is still running"));
        assert!(!error.message.contains("private storage"));
    }
    // Another conversation is not held up: it gets past the turn check and is
    // refused only because it does not exist.
    let elsewhere = workbench_delete_session(DeleteSessionRequest {
        session_id: "idle-conversation".into(),
        operation_id: "delete-elsewhere".into(),
    })
    .await
    .err()
    .map(|error| error.message);
    assert!(!elsewhere
        .unwrap_or_default()
        .contains("response is still running"));
    finish_local_turn(31, "busy-thread", "busy-turn");
    assert!(conversation_available("busy-conversation"));
}

fn bridge_client(
    epoch: u64,
) -> (
    crate::workbench::codex::AppServerClient,
    tokio::io::DuplexStream,
) {
    let (client_io, server_io) = tokio::io::duplex(1024 * 1024);
    let (reader, writer) = tokio::io::split(client_io);
    (
        crate::workbench::codex::AppServerClient::from_io(epoch, reader, writer),
        server_io,
    )
}

fn bridge_source(client: &crate::workbench::codex::AppServerClient) -> BridgeEvents {
    BridgeEvents::new(client.subscribe(), client.connection_request_sink())
}

#[tokio::test]
async fn the_event_bridge_ends_with_its_connection() {
    let (client, _server) = bridge_client(21);
    let mut source = bridge_source(&client);
    let held = client.clone();
    let bridge = tokio::spawn(async move {
        let _connection = held;
        let mut closed = 0;
        while let Some(received) = source.next().await {
            if matches!(received, Ok(NormalizedEvent::ConnectionClosed { .. })) {
                closed += 1;
            }
        }
        closed
    });
    client.fail("The connection ended", true);
    let closed = tokio::time::timeout(std::time::Duration::from_secs(5), bridge)
        .await
        .expect("the bridge must finish after its connection closes")
        .unwrap();
    assert_eq!(closed, 1);
}

#[tokio::test]
async fn an_approval_inside_a_lagged_stretch_still_reaches_the_bridge() {
    use tokio::io::AsyncWriteExt as _;
    let (client, mut server) = bridge_client(22);
    let mut source = bridge_source(&client);
    let approval = json!({"id":"approval-1","method":"item/commandExecution/requestApproval","params":{"threadId":"thread-1","turnId":"turn-1"}});
    server
        .write_all(format!("{approval}\n").as_bytes())
        .await
        .unwrap();
    for index in 0..4200 {
        let frame = json!({"method":"simulator/progress","params":{"index":index}});
        server
            .write_all(format!("{frame}\n").as_bytes())
            .await
            .unwrap();
    }
    tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    match source.next().await {
        Some(Ok(NormalizedEvent::ServerRequest { request_id, .. })) => {
            assert_eq!(request_id, json!("approval-1"))
        }
        other => panic!("expected the approval first, got {other:?}"),
    }
    assert!(matches!(
        source.next().await,
        Some(Err(tokio::sync::broadcast::error::RecvError::Lagged(_)))
    ));
}

async fn write_frames(server: &mut tokio::io::DuplexStream, frames: &[Value]) {
    use tokio::io::AsyncWriteExt as _;
    for frame in frames {
        server
            .write_all(format!("{frame}\n").as_bytes())
            .await
            .unwrap();
    }
}

fn file_change_started() -> Value {
    json!({"method":"item/started","params":{"threadId":"thread-1","turnId":"turn-1","item":{"id":"change-1","type":"fileChange","status":"inProgress","changes":[]}}})
}

fn file_change_approval() -> Value {
    json!({"id":"approval-1","method":"item/fileChange/requestApproval","params":{"threadId":"thread-1","turnId":"turn-1","itemId":"change-1"}})
}

#[tokio::test]
async fn an_approval_arrives_after_the_item_it_asks_about() {
    let (client, mut server) = bridge_client(23);
    let mut source = bridge_source(&client);
    let resolved = json!({"method":"serverRequest/resolved","params":{"threadId":"thread-1","requestId":"approval-1"}});
    write_frames(
        &mut server,
        &[file_change_started(), file_change_approval(), resolved],
    )
    .await;
    // All three are queued before the bridge reads any of them.
    tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    assert!(matches!(
        source.next().await,
        Some(Ok(NormalizedEvent::ItemStarted { .. }))
    ));
    assert!(matches!(
        source.next().await,
        Some(Ok(NormalizedEvent::ServerRequest { .. }))
    ));
    assert!(matches!(
        source.next().await,
        Some(Ok(NormalizedEvent::ServerRequestResolved { .. }))
    ));
}

#[tokio::test]
async fn an_approval_behind_a_lagged_stretch_comes_after_the_lag() {
    let (client, mut server) = bridge_client(24);
    let mut source = bridge_source(&client);
    let flood = (0..4200)
        .map(|index| json!({"method":"simulator/progress","params":{"index":index}}))
        .collect::<Vec<_>>();
    write_frames(&mut server, &flood).await;
    write_frames(&mut server, &[file_change_approval()]).await;
    tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    assert!(matches!(
        source.next().await,
        Some(Err(tokio::sync::broadcast::error::RecvError::Lagged(_)))
    ));
    let mut events = 0;
    loop {
        match tokio::time::timeout(std::time::Duration::from_secs(5), source.next())
            .await
            .unwrap()
        {
            Some(Ok(NormalizedEvent::ServerRequest { .. })) => break,
            Some(Ok(_)) => events += 1,
            other => panic!("expected the approval, got {other:?}"),
        }
    }
    assert_eq!(
        events, 4096,
        "the request waits for everything still queued"
    );
}

#[tokio::test]
async fn a_request_is_not_held_for_events_sent_after_it() {
    let (client, mut server) = bridge_client(25);
    let mut source = bridge_source(&client);
    write_frames(&mut server, &[file_change_approval()]).await;
    tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    write_frames(&mut server, &[file_change_started()]).await;
    tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    assert!(matches!(
        source.next().await,
        Some(Ok(NormalizedEvent::ServerRequest { .. }))
    ));
    assert!(matches!(
        source.next().await,
        Some(Ok(NormalizedEvent::ItemStarted { .. }))
    ));
}

#[tokio::test]
async fn a_request_no_screen_can_answer_is_refused_at_once() {
    let (supervisor, requests) = fake_app_server("/fixture", |_| Ok(json!({})));
    let request = |method: &str| NormalizedEvent::ServerRequest {
        epoch: 8,
        request_id: json!(method),
        method: method.into(),
        params: json!({"threadId":"thread-1","turnId":"turn-1"}),
    };
    for method in [
        "mcpServer/elicitation/request",
        "attestation/generate",
        "currentTime/read",
        "applyPatchApproval",
        "execCommandApproval",
    ] {
        assert!(refuse_unsupported_request(&supervisor, &request(method)).await);
    }
    for method in [
        "item/commandExecution/requestApproval",
        "item/fileChange/requestApproval",
        "item/tool/requestUserInput",
        "item/permissions/requestApproval",
    ] {
        assert!(!refuse_unsupported_request(&supervisor, &request(method)).await);
    }
    let refused = tokio::time::timeout(std::time::Duration::from_secs(5), async {
        loop {
            let seen = requests.lock().unwrap().clone();
            if seen.len() == 5 {
                return seen;
            }
            tokio::time::sleep(std::time::Duration::from_millis(5)).await;
        }
    })
    .await
    .unwrap();
    for frame in refused {
        assert!(frame["result"].is_null());
        let method = frame["id"].as_str().unwrap();
        assert!(frame["error"]["message"].as_str().unwrap().contains(method));
    }
}

#[tokio::test]
async fn exit_interrupts_the_running_turn_and_stops_app_server() {
    let _turn = crate::orchestration::tests::exclusive_turn_state().await;
    let (supervisor, requests) = fake_app_server("/fixture", |request| {
        if request["method"] == "turn/interrupt" {
            complete_active_turn(8, "thread-exit", "turn-exit");
        }
        Ok(json!({}))
    });
    let supervisor = Arc::new(supervisor);
    crate::workbench::runtime::turns::run_test_turn("session-exit", 8, "thread-exit", "turn-exit");
    let manager = crate::workbench::codex::SupervisorManager::default();
    manager.install(supervisor.clone()).await;
    stop_codex(&manager).await;
    assert_eq!(methods(&requests), ["turn/interrupt"]);
    assert!(!supervisor.status().connected);
    assert!(manager.current().await.is_none());
    assert!(!turn_has_live_owner("thread-exit", "turn-exit"));
}
