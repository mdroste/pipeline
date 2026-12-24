//! Ask before changes for a Pipeline tool that Claude Code calls.
use super::super::conversation_tools::file_changes::tests::{conversation, Conversation};
use super::super::turn_loop::ModelClock;
use super::tests::fake_cli;
use super::*;
use crate::orchestration::tests::exclusive_turn_state;
use sha2::{Digest, Sha256};
use std::time::Duration;

/// A stand-in Claude Code that asks for one edit and then runs `after`.
fn edits(f: &Conversation, after: &str) -> String {
    let arguments = json!({
        "path": "notes.md",
        "expectedHash": format!("{:x}", Sha256::digest(f.notes())),
        "content": "Changed by Claude\n",
    });
    let request = json!({"type":"control_request","request_id":"r1","request":{
        "subtype":"mcp_message","server_name":"pipeline",
        "message":{"id":1,"method":"tools/call","params":{"name":"project_edit","arguments":arguments}}}});
    format!("printf '%s\\n' '{}'\n{after}", request)
}

/// Drives a turn with `model` of model time until it ends.
fn drive(
    f: &Conversation,
    script: &str,
    model: Duration,
    cancel: watch::Receiver<bool>,
) -> tokio::task::JoinHandle<Result<(), String>> {
    let mut process = fake_cli(script);
    let effective = crate::workbench::research::resolve_harness(&f.store, &f.session).unwrap();
    let specs = tools::catalog(&effective);
    let turn = Turn {
        auth_mode: crate::agent_runtime::claude::AuthMode::Subscription,
        epoch: f.epoch,
        thread: f.thread.clone(),
        id: "turn".into(),
        binding: f.store.active_binding(&f.session).unwrap().unwrap().id,
        model: None,
        approval_root: None,
        unsaved: Default::default(),
    };
    let events = f.events.clone();
    tokio::spawn(async move {
        let prompt = protocol::Prompt {
            text: "Edit the notes".into(),
            user_text: "Edit the notes".into(),
        };
        let clock = ModelClock::new(model, Duration::from_secs(60));
        let result = transport::drive(
            &mut process,
            events.as_ref(),
            &turn,
            &prompt,
            specs,
            clock,
            cancel,
        )
        .await;
        process.stop().await;
        result
    })
}

const REPLIED: &str = r#"read reply
case "$reply" in *'"isError":false'*) said=saved ;; *declined*) said=declined ;; *) said=other ;; esac
printf '{"type":"assistant","message":{"content":[{"type":"text","text":"%s"}]}}\n' "$said"
printf '{"type":"result","is_error":false,"subtype":"success","result":"%s"}\n' "$said"
"#;

#[tokio::test]
async fn a_claude_edit_waits_for_the_researcher_without_using_model_time() {
    let _turns = exclusive_turn_state().await;
    for (decision, notes) in [
        ("accept", "Changed by Claude\n"),
        ("decline", "One\nTwo\nThree\n"),
    ] {
        let f = conversation(&format!("claude-{decision}"), "claude", "ask", "direct");
        let (_stop, cancel) = watch::channel(false);
        let turn = drive(&f, &edits(&f, REPLIED), Duration::from_secs(3), cancel);
        let (id, card) = f.asked(1).await.remove(0);
        assert_eq!(card["details"]["changes"][0]["path"], "notes.md");
        // Longer than the turn's whole model time.
        tokio::time::sleep(Duration::from_millis(3500)).await;
        assert_eq!(f.notes(), "One\nTwo\nThree\n");
        assert!(f.answer(&id, decision));
        turn.await.unwrap().unwrap();
        assert_eq!(f.notes(), notes);
        let said = format!("{:?}", f.events.events.lock().unwrap());
        let expected = if decision == "accept" {
            "saved"
        } else {
            "declined"
        };
        assert!(said.contains(&format!("\"{expected}\"")), "{said}");
    }
}

#[tokio::test]
async fn stop_or_a_lost_claude_process_withdraws_the_waiting_edit() {
    let _turns = exclusive_turn_state().await;
    for (label, after, expected) in [
        ("claude-stop", "read reply\n", "interrupted"),
        ("claude-exit", "sleep 1\n", "closed its output"),
    ] {
        let f = conversation(label, "claude", "ask", "direct");
        let (stop, cancel) = watch::channel(false);
        let turn = drive(&f, &edits(&f, after), Duration::from_secs(30), cancel);
        let (id, _) = f.asked(1).await.remove(0);
        if label == "claude-stop" {
            stop.send(true).unwrap();
        }
        let error = tokio::time::timeout(Duration::from_secs(20), turn)
            .await
            .expect("the turn ended")
            .unwrap()
            .unwrap_err();
        assert!(error.contains(expected), "{label}: {error}");
        assert!(f.pending().is_empty(), "{label}");
        assert!(!f.answer(&id, "accept"), "{label}");
        assert_eq!(f.notes(), "One\nTwo\nThree\n", "{label}");
    }
}

#[tokio::test]
async fn an_edit_claude_stopped_waiting_for_is_withdrawn_and_the_turn_goes_on() {
    let _turns = exclusive_turn_state().await;
    let f = conversation("claude-gave-up", "claude", "ask", "direct");
    let (_stop, cancel) = watch::channel(false);
    // What Claude Code 2.1.354 writes when its own limit for a call passes.
    let after = r#"sleep 1
printf '%s\n' '{"type":"control_request","request_id":"r2","request":{"subtype":"mcp_message","server_name":"pipeline","message":{"jsonrpc":"2.0","method":"notifications/cancelled","params":{"requestId":1,"reason":"AbortError"}}}}'
printf '%s\n' '{"type":"assistant","message":{"content":[{"type":"text","text":"The edit was not made."}]}}'
printf '%s\n' '{"type":"result","is_error":false,"subtype":"success","result":"The edit was not made."}'
read reply
read reply
"#;
    let turn = drive(&f, &edits(&f, after), Duration::from_secs(30), cancel);
    let (id, _) = f.asked(1).await.remove(0);
    f.asked(0).await;
    assert!(!f.answer(&id, "accept"));
    tokio::time::timeout(Duration::from_secs(20), turn)
        .await
        .expect("the turn ended")
        .unwrap()
        .unwrap();
    assert_eq!(f.notes(), "One\nTwo\nThree\n");
    let said = format!("{:?}", f.events.events.lock().unwrap());
    assert!(said.contains("The edit was not made."), "{said}");
}

#[tokio::test]
async fn work_in_progress_finishes_when_claude_exits() {
    let _turns = exclusive_turn_state().await;
    let f = conversation("claude-exit-working", "claude", "sandbox", "direct");
    let (_stop, cancel) = watch::channel(false);
    let script = format!("sleep 1\n{}", edits(&f, ""));
    let turn = drive(&f, &script, Duration::from_secs(30), cancel);
    while f.events.events.lock().unwrap().is_empty() {
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    // The tool can't reach the store until Claude has been gone for a while.
    let store = crate::workbench::runtime::DATABASE_GATE.write().await;
    tokio::time::sleep(Duration::from_millis(2500)).await;
    assert_eq!(f.notes(), "One\nTwo\nThree\n");
    assert!(!turn.is_finished());
    drop(store);
    let error = tokio::time::timeout(Duration::from_secs(20), turn)
        .await
        .expect("the turn ended")
        .unwrap()
        .unwrap_err();
    assert!(error.contains("closed its output"), "{error}");
    assert_eq!(f.notes(), "Changed by Claude\n");
    let recorded: String = f
        .store
        .connection()
        .unwrap()
        .query_row(
            "SELECT state FROM conversation_tool_receipts WHERE session_id=?1",
            [&f.session],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(recorded, "completed");
}

#[test]
fn claude_sets_no_limit_of_its_own_on_a_tool() {
    let mut command = tokio::process::Command::new("claude");
    command.env("MCP_TOOL_TIMEOUT", "15000");
    transport::let_tools_wait(&mut command);
    let set: std::collections::HashMap<_, _> = command
        .as_std()
        .get_envs()
        .map(|(key, value)| (key.to_str().unwrap(), value.and_then(|v| v.to_str())))
        .collect();
    assert_eq!(set["MCP_TOOL_TIMEOUT"], None);
    assert_eq!(set["CLAUDE_CODE_SDK_MCP_TOOL_IDLE_TIMEOUT"], Some("0"));
}

/// Two commands wait and Claude cancels the second before its card appears. No
/// card may stay for it, and the turn goes on.
#[tokio::test]
async fn a_command_claude_canceled_leaves_no_card() {
    let _turns = exclusive_turn_state().await;
    let f = conversation("canceled-command", "claude", "ask", "direct");
    let (_stop, cancel) = watch::channel(false);
    let ask = |id: &str, command: &str| {
        json!({"type":"control_request","request_id":id,"request":{"subtype":"can_use_tool","tool_name":"Bash","input":{"command":command}}}).to_string()
    };
    let script = format!(
        r#"printf '%s\n' '{}'
printf '%s\n' '{}'
printf '%s\n' '{{"type":"control_cancel_request","request_id":"second"}}'
read reply
read reply
printf '%s\n' '{{"type":"result","is_error":false,"subtype":"success","result":"done"}}'
sleep 5
"#,
        ask("first", "pwd"),
        ask("second", "ls")
    );
    let mut process = fake_cli(&script);
    let turn = Turn {
        auth_mode: crate::agent_runtime::claude::AuthMode::Subscription,
        epoch: f.epoch,
        thread: f.thread.clone(),
        id: "turn".into(),
        binding: f.store.active_binding(&f.session).unwrap().unwrap().id,
        model: None,
        approval_root: Some(std::env::temp_dir().to_string_lossy().into_owned()),
        unsaved: Default::default(),
    };
    let events = f.events.clone();
    let running = tokio::spawn(async move {
        let prompt = protocol::Prompt {
            text: "x".into(),
            user_text: "x".into(),
        };
        let clock = ModelClock::new(Duration::from_secs(30), Duration::from_secs(60));
        let result = transport::drive(
            &mut process,
            events.as_ref(),
            &turn,
            &prompt,
            vec![],
            clock,
            cancel,
        )
        .await;
        process.stop().await;
        result
    });
    let (id, _) = f.asked(1).await.remove(0);
    crate::workbench::host_requests::resolve(
        f.epoch,
        approval::METHOD,
        &id,
        Some(&json!({"decision":"decline"})),
    )
    .unwrap();
    tokio::time::timeout(Duration::from_secs(10), running)
        .await
        .expect("the turn waited on a canceled command")
        .unwrap()
        .unwrap();
    assert!(f.pending().is_empty());
}
