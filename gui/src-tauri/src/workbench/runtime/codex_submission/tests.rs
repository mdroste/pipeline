use super::*;
use crate::workbench::runtime::codex::test_server::{codex_conversation, fake_app_server, methods};
use crate::workbench::runtime::{
    admit_turn, begin_turn_setup, conversation_available, finish_turn_setup, TurnOrigin,
};
use crate::workbench::store::DATABASE_GATE;
use serde_json::{json, Value};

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
    let store = crate::test_support::disposable_workspace();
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
    use crate::workbench::runtime::codex_submission::codex_approval_mode as mode;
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
    let store = crate::test_support::disposable_workspace();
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
    let store = crate::test_support::disposable_workspace();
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
    let store = crate::test_support::disposable_workspace();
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

#[tokio::test]
async fn stopping_during_the_harness_write_prevents_a_native_send() {
    let _turn = crate::test_support::exclusive_turn_state().await;
    let store = crate::test_support::disposable_workspace();
    let (session, binding) = codex_conversation(&store, "stop-before-send", None);
    let (supervisor, requests) = fake_app_server("/", |_| Ok(json!({"turn":{"id":"unexpected"}})));
    let supervisor = Arc::new(supervisor);
    let (stop, receiver) = tokio::sync::watch::channel(false);
    let control = crate::workbench::runtime::control::Control(Some(receiver));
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
    let send = crate::workbench::runtime::codex_submission::dispatch_codex_turn(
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
