use super::*;
use crate::workbench::runtime::conversation_available;

/// A message queued to follow another is the researcher's own, so it keeps
/// the access they chose. Only an automation's turn gives it up.
#[test]
fn a_queued_message_keeps_the_saved_approvals_and_an_automation_does_not() {
    use super::super::codex_submission::codex_approval_mode;
    use super::super::submission::kept_approval_mode;
    use crate::workbench::capabilities::ApprovalMode;
    for saved in [ApprovalMode::Ask, ApprovalMode::Auto, ApprovalMode::Sandbox] {
        for origin in [TurnOrigin::Composer, TurnOrigin::FollowUp] {
            assert_eq!(kept_approval_mode(origin, Some(saved)), Some(saved));
            let automation = origin == TurnOrigin::Automation;
            assert_eq!(codex_approval_mode(Some(saved), automation, false), saved);
        }
        assert_eq!(
            kept_approval_mode(TurnOrigin::Automation, Some(saved)),
            None
        );
    }
    assert_eq!(TurnOrigin::of(false, true), TurnOrigin::FollowUp);
}
use crate::test_support::{disposable_workspace, exclusive_turn_state};
use crate::workbench::store::{CreateSessionRequest, Store};
use std::time::Duration;

fn conversation(store: &Store, title: &str, draft: &str) -> String {
    let created = store
        .create_session(CreateSessionRequest {
            workspace_id: None,
            title: title.into(),
            operation_id: format!("active-turn-{}", title.replace(' ', "-")),
        })
        .unwrap();
    store
        .update_session(UpdateSessionRequest {
            draft: Some(draft.into()),
            ..UpdateSessionRequest::at(
                created.record.id.clone(),
                created.record.revision,
                format!("active-turn-draft-{}", title.replace(' ', "-")),
            )
        })
        .unwrap();
    created.record.id
}

fn send(session_id: &str, submission: &str, text: &str) -> SendTurnRequest {
    SendTurnRequest {
        session_id: session_id.into(),
        text: text.into(),
        client_submission_id: submission.into(),
        model: None,
        effort: None,
        expected_primary: None,
        second: None,
        queued: None,
    }
}

fn task(session_id: &str, cursor: &str) -> crate::workbench::tasks::TaskBinding {
    crate::workbench::tasks::TaskBinding {
        session_id: session_id.into(),
        workspace_id: None,
        cursor: cursor.into(),
        harness_fingerprint: String::new(),
        connection_id: None,
        runtime_root: String::new(),
        root_identity: String::new(),
        permission_profile: None,
        preset_id: None,
        access: None,
        reach: None,
        follows: false,
    }
}

#[tokio::test]
async fn the_active_turn_query_reports_the_owner_through_the_database_gate() {
    let _turn = exclusive_turn_state().await;
    let store = disposable_workspace();
    let session = conversation(&store, "Tariff paper", "");
    assert_eq!(active_turns().await, vec![]);

    let permit = admit_turn(&session).unwrap();
    begin_turn_setup(session.clone(), TurnOrigin::Composer, permit);
    let setup = serde_json::to_value(active_turns().await).unwrap();
    assert_eq!(
        setup,
        json!([{
            "sessionId": session,
            "workspaceId": null,
            "title": "Tariff paper",
            "threadId": null,
            "turnId": null,
            "epoch": null,
            "setup": true,
            "runtime": "codex",
            "automated": false,
            "composer": true
        }])
    );

    // The query reads the conversation through the shared gate, so it waits
    // for whole-store work the same way every other store read does.
    let exclusive = DATABASE_GATE.write().await;
    let mut gated = Box::pin(active_turn(&session));
    assert!(
        tokio::time::timeout(Duration::from_millis(50), gated.as_mut())
            .await
            .is_err()
    );
    drop(exclusive);
    assert_eq!(gated.await.unwrap().title.as_deref(), Some("Tariff paper"));

    accept_local_turn(&session, 7, "api-thread", "api-turn");
    let accepted = active_turn(&session).await.unwrap();
    assert_eq!(accepted.thread_id.as_deref(), Some("api-thread"));
    assert_eq!(accepted.turn_id.as_deref(), Some("api-turn"));
    assert_eq!(accepted.epoch, Some(7));
    assert!(accepted.setup);

    finish_turn_setup(&session, false);
    assert!(!active_turn(&session).await.unwrap().setup);

    finish_local_turn(7, "api-thread", "api-turn");
    assert_eq!(active_turns().await, vec![]);
    assert!(admit_turn(&session).is_ok());
}

#[tokio::test]
async fn the_active_turn_names_a_runtime_and_automation_for_every_origin() {
    let _turn = exclusive_turn_state().await;
    let store = disposable_workspace();
    let session = conversation(&store, "Automated run", "");
    let record = store.session_snapshot(&session).unwrap().session;
    store
        .update_session(UpdateSessionRequest {
            overrides: Some(json!({"runtime": "claude"})),
            ..UpdateSessionRequest::at(session.clone(), record.revision, "active-turn-runtime")
        })
        .unwrap();
    for (origin, automated, composer) in [
        (TurnOrigin::Automation, true, false),
        (TurnOrigin::FollowUp, false, false),
        (TurnOrigin::Composer, false, true),
    ] {
        let permit = admit_turn(&session).unwrap();
        begin_turn_setup(session.clone(), origin, permit);
        let turn = active_turn(&session).await.unwrap();
        assert_eq!(turn.runtime, "claude");
        assert_eq!((turn.automated, turn.composer), (automated, composer));
        finish_turn_setup(&session, true);
        assert_eq!(active_turn(&session).await, None);
    }
}

#[tokio::test]
async fn an_idea_team_occupies_only_its_own_conversation() {
    let _turn = exclusive_turn_state().await;
    let store = disposable_workspace();
    let team = conversation(&store, "Idea team", "");
    let other = conversation(&store, "Another conversation", "");
    let permit = research_team_permit(team.clone(), None, None).unwrap();
    let turn = active_turn(&team).await.unwrap();
    assert_eq!(turn.session_id, team);
    assert!(turn.automated && !turn.composer && !turn.setup);
    assert_eq!(turn.turn_id, None);
    assert!(!super::super::turns::turn_in_setup(&team));
    assert!(research_team_permit(team.clone(), None, None).is_err());
    let refused = submit_turn(
        None,
        send(&team, "submission-during-team", "Question"),
        None,
        Default::default(),
    )
    .await
    .unwrap_err();
    assert_eq!(refused.code, "turn_busy");

    // Another conversation is admitted while the team runs: its send gets
    // as far as setup and stops only for want of a runtime.
    let elsewhere = Box::pin(submit_turn(
        None,
        send(&other, "submission-beside-team", "Question"),
        None,
        Default::default(),
    ))
    .await
    .unwrap_err();
    assert_eq!(elsewhere.code, "turn_not_sent");
    assert!(active_turn(&team).await.is_some());

    drop(permit);
    assert_eq!(active_turns().await, vec![]);
    assert!(admit_turn(&team).is_ok());
}

#[tokio::test]
async fn an_idle_files_session_admits_a_project_turn_and_a_running_command_names_itself() {
    let _turn = exclusive_turn_state().await;
    let store = disposable_workspace();
    let folder = tempfile::tempdir().unwrap();
    let ws = store
        .create_workspace(crate::workbench::store::CreateWorkspaceRequest {
            name: "Interpreter project".into(),
            root: Some(folder.path().to_string_lossy().into_owned()),
            operation_id: "interpreter-project".into(),
        })
        .unwrap()
        .record
        .id;
    let session = store
        .create_session(CreateSessionRequest {
            workspace_id: Some(ws.clone()),
            title: "Beside the interpreter".into(),
            operation_id: "interpreter-conversation".into(),
        })
        .unwrap()
        .record
        .id;
    let root = crate::workbench::project::root(&store, &ws).unwrap();
    let submit = |submission: &str| {
        Box::pin(submit_turn(
            None,
            send(&session, submission, "Question"),
            None,
            Default::default(),
        ))
    };
    {
        let _running = crate::workbench::research::console::open_test_session(&ws, &root, true);
        let refused = submit("submission-interpreter-running").await.unwrap_err();
        assert!(
            refused
                .message
                .starts_with("The Files interpreter session in this project is running a command."),
            "{refused:?}"
        );
    }
    let _idle = crate::workbench::research::console::open_test_session(&ws, &root, false);
    // Admitted: the send stops only for want of a runtime.
    let sent = submit("submission-interpreter-idle").await.unwrap_err();
    assert_eq!(sent.code, "turn_not_sent", "{sent:?}");
    assert!(sent.message.contains("desktop runtime"), "{sent:?}");
    assert_eq!(active_turns().await, vec![]);
}

#[tokio::test]
async fn a_message_waits_for_a_sync_pass_and_an_automation_does_not() {
    use super::super::{hold_turns, submission::admit_message, Busy, TurnScope};
    let _turn = exclusive_turn_state().await;
    let control = Default::default();
    let pass = hold_turns(TurnScope::App).unwrap();
    let wait = Duration::from_millis(60);
    let refused = admit_message("waiting", wait, &control).await;
    assert_eq!(
        serde_json::to_value(refused.err().unwrap()).unwrap()["code"],
        "turn_busy",
        "a pass that never ends still answers"
    );
    let (admitted, ()) = tokio::join!(
        admit_message("waiting", Duration::from_secs(5), &control),
        async {
            tokio::time::sleep(Duration::from_millis(60)).await;
            drop(pass);
        }
    );
    let admitted = admitted.unwrap();
    // The conversation's own turn is refused without waiting.
    let started = std::time::Instant::now();
    assert!(admit_message("waiting", Duration::from_secs(5), &control)
        .await
        .is_err());
    assert!(started.elapsed() < Duration::from_secs(1));
    drop(admitted);
    let _pass = hold_turns(TurnScope::App).unwrap();
    assert_eq!(admit_turn("waiting").err(), Some(Busy::Maintenance));
}

#[tokio::test]
async fn a_send_to_a_busy_conversation_is_refused_at_once_and_changes_nothing() {
    let _turn = exclusive_turn_state().await;
    let store = disposable_workspace();
    let busy = conversation(&store, "Busy", "Earlier draft");
    let before = store.conversation_snapshot(&busy).unwrap();

    let permit = admit_turn(&busy).unwrap();
    begin_turn_setup(busy.clone(), TurnOrigin::Composer, permit);
    let first = active_turn(&busy).await.unwrap();
    let refused = tokio::time::timeout(
        Duration::from_secs(2),
        Box::pin(submit_turn(
            None,
            send(&busy, "submission-refused", "Second question"),
            None,
            Default::default(),
        )),
    )
    .await
    .expect("a busy conversation must refuse the send, not make it wait")
    .unwrap_err();
    let refused = serde_json::to_value(refused).unwrap();
    assert_eq!(refused["code"], "turn_busy");
    assert_eq!(refused["retryable"], true);

    // An automation's send is still reported as its own kind of busy.
    let (_stop, stopped) = tokio::sync::watch::channel(false);
    let busy_task = Box::pin(submit_turn(
        None,
        send(&busy, "submission-task", "Scheduled question"),
        Some(task(&busy, "")),
        crate::workbench::runtime::control::Control(Some(stopped)),
    ))
    .await
    .unwrap_err();
    assert_eq!(
        serde_json::to_value(busy_task).unwrap()["code"],
        "task_busy"
    );

    let after = store.conversation_snapshot(&busy).unwrap();
    assert_eq!(after.session.draft, "Earlier draft");
    assert_eq!(after.session.revision, before.session.revision);
    assert!(after.turns.is_empty());
    assert_eq!(
        active_turn(&busy).await.unwrap(),
        first,
        "a refusal leaves the running turn's state alone"
    );

    finish_turn_setup(&busy, true);
    let unsent = serde_json::to_value(
        Box::pin(submit_turn(
            None,
            send(&busy, "submission-admitted", "Second question"),
            None,
            Default::default(),
        ))
        .await
        .unwrap_err(),
    )
    .unwrap();
    assert_eq!(
        unsent["code"], "turn_not_sent",
        "once free, the same send reaches setup and stops only for want of a runtime"
    );
    assert_eq!(
        store.session_snapshot(&busy).unwrap().session.draft,
        "Second question"
    );
    assert_eq!(active_turn(&busy).await, None);

    // A follow-up whose binding went stale is refused before anything is
    // written, so it is reported as definitely not sent.
    let stale = Box::pin(submit_turn(
        None,
        send(&busy, "submission-stale", "Scheduled question"),
        Some(task(&busy, "stale")),
        Default::default(),
    ))
    .await
    .unwrap_err();
    assert!(super::super::definitely_not_sent(&stale));
    assert_eq!(stale.code, "turn_not_sent");
    assert_eq!(active_turn(&busy).await, None);
}

/// Which turns have someone to ask is read from this origin, so it must be
/// what the send itself records.
#[tokio::test]
async fn a_queued_message_is_admitted_as_the_researchers_own_and_a_step_is_not() {
    let _turn = exclusive_turn_state().await;
    let store = disposable_workspace();
    let session = conversation(&store, "Queued origin", "");
    for (automated, expected) in [
        (false, TurnOrigin::FollowUp),
        (true, TurnOrigin::Automation),
    ] {
        let (_stop, stopped) = tokio::sync::watch::channel(false);
        let mut request = send(&session, &format!("submission-queued-{automated}"), "Next");
        request.queued = (!automated).then_some(super::super::QueuedTurn {
            connection: crate::connections::ConnectionId::Chatgpt,
            workspace_id: None,
        });
        let binding =
            automated.then(|| crate::workbench::tasks::binding(&store, &session).unwrap());
        let sending = tokio::spawn(Box::pin(submit_turn(
            None,
            request,
            binding,
            crate::workbench::runtime::control::Control(automated.then_some(stopped)),
        )));
        let mut origin = None;
        while origin.is_none() && !sending.is_finished() {
            origin = with_turn(&session, |state| {
                state.owner.as_ref().map(|owner| owner.origin)
            })
            .flatten();
            tokio::task::yield_now().await;
        }
        assert_eq!(origin, Some(expected));
        let unsent = sending.await.unwrap().unwrap_err();
        assert!(unsent.message.contains("desktop runtime"), "{unsent:?}");
    }
}

#[tokio::test]
async fn a_command_can_be_remembered_whenever_the_researcher_is_there_to_ask() {
    let _turn = exclusive_turn_state().await;
    for (origin, expected) in [
        (TurnOrigin::Composer, true),
        (TurnOrigin::FollowUp, true),
        (TurnOrigin::Automation, false),
    ] {
        let permit = admit_turn("remembered").unwrap();
        begin_turn_setup("remembered".into(), origin, permit);
        with_turn("remembered", |state| {
            state.epoch = Some(3);
            state.thread_id = Some("remembered-thread".into());
        });
        let request = NormalizedEvent::ServerRequest {
            epoch: 3,
            request_id: json!(5),
            method: "item/commandExecution/requestApproval".into(),
            params: json!({"threadId":"remembered-thread","turnId":"turn","itemId":"item",
                "command":"make tables","cwd":std::env::temp_dir()}),
        };
        let shown = serde_json::to_value(with_session(request)).unwrap();
        assert_eq!(shown["canRemember"], expected, "{origin:?}");
        finish_turn_setup("remembered", true);
    }
}

/// Sync brings a project's further folder without its place on this
/// computer. Nothing may run in another folder instead.
#[tokio::test]
async fn a_send_names_the_working_folder_that_is_not_on_this_computer() {
    let _turn = exclusive_turn_state().await;
    let store = disposable_workspace();
    let temp = tempfile::tempdir().unwrap();
    let (paper, code) = (temp.path().join("paper"), temp.path().join("code"));
    std::fs::create_dir(&paper).unwrap();
    std::fs::create_dir(&code).unwrap();
    let project = store
        .create_workspace(crate::workbench::store::CreateWorkspaceRequest {
            name: "Away".into(),
            root: Some(paper.to_string_lossy().into_owned()),
            operation_id: "away-project".into(),
        })
        .unwrap()
        .record
        .id;
    let folder = store
        .add_project_folder(crate::workbench::store::AddFolderRequest {
            workspace_id: project.clone(),
            root: code.to_string_lossy().into_owned(),
            name: Some("Code".into()),
            operation_id: "away-folder".into(),
        })
        .unwrap()
        .id;
    let session = store
        .create_session(CreateSessionRequest {
            workspace_id: Some(project),
            title: "Works in Code".into(),
            operation_id: "away-conversation".into(),
        })
        .unwrap()
        .record
        .id;
    crate::workbench::project::conversation_copy::work_in(&store, &session, Some(&folder)).unwrap();
    let refused = |label: &'static str| {
        Box::pin(submit_turn(
            None,
            send(&session, label, "Question"),
            None,
            Default::default(),
        ))
    };
    std::fs::remove_dir(&code).unwrap();
    let away = refused("submission-away").await.unwrap_err();
    assert_eq!(away.code, "turn_not_sent");
    assert!(away.message.contains("Code can't be found"), "{away:?}");
    store
        .connection()
        .unwrap()
        .execute(
            "UPDATE workspaces SET root=NULL,root_identity=NULL WHERE id=?1",
            [&folder],
        )
        .unwrap();
    let unset = refused("submission-unset").await.unwrap_err();
    assert_eq!(unset.code, "turn_not_sent");
    assert!(unset.message.contains("Code isn't set up"), "{unset:?}");
    assert!(store
        .session_snapshot(&session)
        .unwrap()
        .session
        .draft
        .is_empty());
    assert_eq!(active_turn(&session).await, None);
}

#[tokio::test]
async fn the_primary_connection_and_revision_are_checked_before_touching_the_draft() {
    let _turn = exclusive_turn_state().await;
    let store = disposable_workspace();
    let session = conversation(&store, "Saved choice", "Keep this");
    let before = store.session_snapshot(&session).unwrap().session;
    for (runtime, revision) in [("local", before.revision), ("codex", before.revision - 1)] {
        let request = serde_json::from_value(json!({
            "sessionId":session,"text":"Local only","clientSubmissionId":"submission-primary",
            "expectedPrimary":{"runtime":runtime,"revision":revision}
        }))
        .unwrap();
        let error = Box::pin(submit_turn(None, request, None, Default::default()))
            .await
            .unwrap_err();
        assert_eq!(error.code, "turn_not_sent");
        assert!(error.message.contains("changed"));
        let after = store.session_snapshot(&session).unwrap().session;
        assert_eq!(after.revision, before.revision);
        assert_eq!(after.draft, before.draft);
    }
}

#[tokio::test]
async fn a_generated_primary_response_leaves_the_addressed_draft_intact() {
    let _turn = exclusive_turn_state().await;
    let store = disposable_workspace();
    let session = conversation(&store, "Second opinion", "Keep this");
    let revision = store.session_snapshot(&session).unwrap().session.revision;
    let before = store
        .update_session(
            serde_json::from_value(json!({
                "sessionId":session,"expectedRevision":revision,"operationId":"address-draft",
                "draft":"Keep this","overrides":{"secondModel":{"runtime":"claude"},
                    "draftRecipient":{"to":"second","expected":{"runtime":"claude"}}}
            }))
            .unwrap(),
        )
        .unwrap()
        .record;
    let request: SendTurnRequest = serde_json::from_value(json!({
        "sessionId":session,"text":"Respond to Claude","clientSubmissionId":"submission-reply",
        "expectedPrimary":{"runtime":"codex","revision":before.revision,"generatedReply":true}
    }))
    .unwrap();
    assert!(request.keeps_draft());
    assert!(request.check_primary(&json!({"runtime":"local"})).is_err());
    assert!(request.check_primary(&json!({"model":"changed"})).is_err());
    let error = Box::pin(submit_turn(None, request, None, Default::default()))
        .await
        .unwrap_err();
    assert_eq!(error.code, "turn_not_sent");
    assert!(error.message.contains("desktop runtime"));
    let after = store.session_snapshot(&session).unwrap().session;
    assert_eq!(after.overrides, before.overrides);
    assert_eq!(after.draft, before.draft);
    assert!(super::super::clear_sent_draft(&store, &session, "Keep this", "reply").unwrap());
    let cleared = store.session_snapshot(&session).unwrap().session;
    assert!(cleared.draft.is_empty());
    assert!(cleared.overrides.get("draftRecipient").is_none());
    assert_eq!(
        cleared.overrides["secondModel"],
        before.overrides["secondModel"]
    );
}

#[tokio::test]
async fn a_claude_send_that_fails_in_setup_is_reported_as_not_sent() {
    let _turn = exclusive_turn_state().await;
    let store = disposable_workspace();
    let session = conversation(&store, "Claude setup", "Saved question");
    let record = store.session_snapshot(&session).unwrap().session;
    store
        .update_session(UpdateSessionRequest {
            overrides: Some(json!({"runtime": "claude"})),
            ..UpdateSessionRequest::at(session.clone(), record.revision, "claude-setup-runtime")
        })
        .unwrap();
    let failed = Box::pin(submit_turn(
        None,
        send(&session, "submission-claude-setup", "Saved question"),
        None,
        Default::default(),
    ))
    .await
    .unwrap_err();
    let failed = serde_json::to_value(failed).unwrap();
    assert_eq!(failed["code"], "turn_not_sent");
    // The conversation shows this refusal as it is.
    let message = failed["message"].as_str().unwrap();
    assert!(
        message.starts_with("Confirm the Claude plan notice"),
        "{message}"
    );
    assert_eq!(active_turn(&session).await, None);
}

#[test]
fn a_turn_belongs_to_the_automation_page_only_when_an_automation_sent_it() {
    assert_eq!(TurnOrigin::of(false, false), TurnOrigin::Composer);
    assert_eq!(TurnOrigin::of(false, true), TurnOrigin::FollowUp);
    assert_eq!(TurnOrigin::of(true, false), TurnOrigin::Automation);
    assert_eq!(TurnOrigin::of(true, true), TurnOrigin::Automation);
}

#[tokio::test]
async fn a_pending_request_names_the_conversation_running_its_thread() {
    let _turn = exclusive_turn_state().await;
    for (session, thread) in [("session-a", "thread-a"), ("session-b", "thread-b")] {
        let permit = admit_turn(session).unwrap();
        begin_turn_setup(session.into(), TurnOrigin::Automation, permit);
        with_turn(session, |state| state.thread_id = Some(thread.into()));
    }
    let request = |thread: &str| NormalizedEvent::ServerRequest {
        epoch: 3,
        request_id: json!(5),
        method: "item/fileChange/requestApproval".into(),
        params: json!({"threadId": thread, "turnId": "turn"}),
    };
    let session = |event: NormalizedEvent| serde_json::to_value(with_session(event)).unwrap();
    let named = session(request("thread-a"));
    assert_eq!(named["sessionId"], "session-a");
    assert_eq!(named["kind"], "serverRequest");
    assert_eq!(named["requestId"], 5);
    assert_eq!(named["params"]["threadId"], "thread-a");
    assert_eq!(session(request("thread-b"))["sessionId"], "session-b");
    assert_eq!(session(request("thread-c"))["sessionId"], Value::Null);
    for session in ["session-a", "session-b"] {
        finish_turn_setup(session, true);
    }
}

#[test]
fn a_pending_request_reaches_the_card_as_an_app_record() {
    let event = NormalizedEvent::ServerRequest {
        epoch: 3,
        request_id: json!(5),
        method: "item/fileChange/requestApproval".into(),
        params: json!({"threadId": "t", "turnId": "u", "grantRoot": "/output"}),
    };
    let pending = serde_json::to_value(with_session(event)).unwrap();
    assert_eq!(pending["kind"], "serverRequest");
    assert_eq!(pending["details"]["type"], "fileChange");
    assert_eq!(pending["details"]["grantRoot"], "/output");
    assert_eq!(pending["details"]["declineDecision"], "decline");
}

#[tokio::test]
async fn acknowledged_turn_keeps_its_conversation_on_bookkeeping_failure() {
    let _turns = crate::test_support::exclusive_turn_state().await;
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
