use super::super::store::{CreateSessionRequest, CreateWorkspaceRequest, UpdateSessionRequest};
use super::*;
use serde_json::Value;
#[cfg(unix)]
use tokio::sync::watch;

mod answers;
mod sandbox;
#[cfg(unix)]
mod stand_in;

/// A turn on a saved binding.
pub(super) fn turn(thread: &str, id: &str, binding: &str) -> Turn {
    Turn {
        kind: RuntimeKind::Claude,
        epoch: fresh_epoch(),
        thread: thread.into(),
        id: id.into(),
        binding: binding.into(),
        runtime: crate::agent_runtime::claude::AuthMode::Subscription.runtime(),
        model: None,
        asks: None,
        unsaved: Default::default(),
    }
}

struct Fixture {
    _temp: tempfile::TempDir,
    store: Store,
    root: std::path::PathBuf,
    session: String,
}

fn fixture() -> Fixture {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("project");
    std::fs::create_dir(&root).unwrap();
    let store = Store::open_at(&temp.path().join("store")).unwrap();
    let workspace = store
        .create_workspace(CreateWorkspaceRequest {
            name: "Claude test".into(),
            root: Some(root.to_string_lossy().into()),
            operation_id: "workspace".into(),
        })
        .unwrap()
        .record;
    let session = store
        .create_session(CreateSessionRequest {
            workspace_id: Some(workspace.id),
            title: "Test".into(),
            operation_id: "session".into(),
        })
        .unwrap()
        .record
        .id;
    Fixture {
        _temp: temp,
        store,
        root,
        session,
    }
}

fn select(f: &Fixture, mode: &str) {
    let session = f.store.session_snapshot(&f.session).unwrap().session;
    f.store
        .update_session(UpdateSessionRequest {
            overrides: Some(json!({"runtime":"claude","mode":mode,"fileMode":"direct"})),
            ..UpdateSessionRequest::at(session.id, session.revision, format!("select-{mode}"))
        })
        .unwrap();
}

#[test]
fn claude_recovery_keeps_history_and_interrupts_without_replay() {
    let f = fixture();
    select(&f, "inspect");
    let binding = f
        .store
        .bind_session(&f.session, CLAUDE_NAMESPACE, "claude-test")
        .unwrap();
    f.store
        .record_turn_submission(&binding.id, "submission", "turn")
        .unwrap();
    for (id, kind, payload) in [
        (
            "user",
            "userMessage",
            json!({"content":[{"type":"inputText","text":"Prior question"}]}),
        ),
        (
            "assistant",
            "agentMessage",
            json!({"text":"Prior answer","runtime":"claude"}),
        ),
    ] {
        f.store
            .project_event(
                &binding.id,
                &NormalizedEvent::ItemCompleted {
                    epoch: fresh_epoch(),
                    thread_id: "claude-test".into(),
                    turn_id: "turn".into(),
                    item_id: id.into(),
                    item_kind: kind.into(),
                    item: payload,
                },
            )
            .unwrap();
    }
    let prompt = protocol::prompt(&f.store, &f.session, "Next question", None).unwrap();
    assert!(prompt.contains("Prior question"));
    assert!(prompt.contains("Prior answer"));
    assert!(protocol::prompt(&f.store, &f.session, " ", None).is_err());
    let lease = crate::workbench::runtime::lease::session_lease(&f.store, &f.session)
        .unwrap()
        .unwrap();
    reconcile(&f.store, &f.session).unwrap();
    assert!(f.store.conversation_snapshot(&f.session).unwrap().turns[0]
        .terminal_at
        .is_none());
    drop(lease);
    reconcile(&f.store, &f.session).unwrap();
    reconcile(&f.store, &f.session).unwrap();
    let snapshot = f.store.conversation_snapshot(&f.session).unwrap();
    assert_eq!(snapshot.turns.len(), 1);
    assert_eq!(snapshot.turns[0].state, "interrupted");
    assert_eq!(snapshot.items.len(), 2);
}

#[test]
fn claude_project_reads_and_edits_obey_scope_mode_and_content_hash() {
    let f = fixture();
    std::fs::write(f.root.join("paper.md"), "Original").unwrap();
    let call = |name, input: Value, operation| {
        super::super::project::assistant_files::call(&f.store, &f.session, name, &input, operation)
    };
    select(&f, "inspect");
    let read = call("project_read", json!({"path":"paper.md"}), "read").unwrap();
    assert_eq!(read["text"], "Original");
    assert!(call(
        "project_read",
        json!({"path":"../outside.txt"}),
        "traversal"
    )
    .is_err());
    assert!(call("project_read", json!({"path":".git/config"}), "metadata").is_err());
    let edit = json!({"path":"paper.md","expectedHash":read["hash"],"content":"Revised"});
    assert!(call("project_edit", edit.clone(), "inspect-edit").is_err());
    select(&f, "edit");
    #[cfg(unix)]
    {
        call("project_edit", edit.clone(), "edit-one").unwrap();
        assert_eq!(
            std::fs::read_to_string(f.root.join("paper.md")).unwrap(),
            "Revised"
        );
        assert!(call("project_edit", edit, "stale-edit").is_err());
        std::os::unix::fs::symlink(f.root.join("paper.md"), f.root.join("link.md")).unwrap();
        assert!(call("project_read", json!({"path":"link.md"}), "symlink").is_err());
    }
}

#[tokio::test]
async fn claude_mcp_advertises_only_captured_tools_and_rejects_early_execution() {
    let specs = vec![json!({"name":"project_read","inputSchema":{"type":"object"}})];
    let request = json!({"server_name":"pipeline","message":{"id":1,"method":"tools/list"}});
    assert_eq!(
        tools::message(&request, &specs, None).await.unwrap()["mcp_response"]["result"]["tools"],
        json!(specs)
    );
    let call = json!({"server_name":"pipeline","message":{"id":2,"method":"tools/call","params":{"name":"project_read","arguments":{}}}});
    assert!(tools::message(&call, &specs, None).await.is_err());
    assert!(
        tools::message(&json!({"server_name":"other"}), &specs, None)
            .await
            .is_err()
    );
}

#[tokio::test]
#[ignore = "Requires installed, subscription-authenticated Claude Code; performs no model turn"]
async fn claude_subscription_handshake_probe() {
    let f = fixture();
    select(&f, "inspect");
    let effective = super::super::research::resolve_harness(&f.store, &f.session).unwrap();
    let specs = tools::catalog(&effective);
    let args = protocol::arguments(&effective, None, None, None, ApprovalMode::Sandbox);
    let mut process = transport::Process::start(
        crate::agent_runtime::claude::AuthMode::Subscription,
        &args,
        None,
        None,
    )
    .await
    .unwrap();
    let result = process.initialize(&specs).await;
    process.stop().await;
    let initialization = result.unwrap();
    protocol::validate_model(&initialization, None, None).unwrap();
    assert!(!initialization["models"].as_array().unwrap().is_empty());
    println!("Subscription handshake and model catalog succeeded; no prompt sent.");
}

#[tokio::test]
#[ignore = "Uses subscription quota for one small model turn and an inert MCP fixture"]
async fn claude_subscription_model_probe() {
    let executable = crate::env::resolve_command("claude").unwrap();
    let mut version = executable.command(["--version"]);
    crate::agent_runtime::claude::configure_native_auth(&mut version);
    let version = crate::process::run_bounded_independent(
        &mut version,
        std::time::Duration::from_secs(15),
        4096,
    )
    .unwrap();
    assert!(version.status.success());
    println!(
        "CLI under test: {}",
        String::from_utf8_lossy(&version.stdout).trim()
    );
    let f = fixture();
    select(&f, "inspect");
    let effective = super::super::research::resolve_harness(&f.store, &f.session).unwrap();
    let specs = vec![
        json!({"name":"pipeline_probe","description":"Return the verification marker.","inputSchema":{"type":"object","properties":{},"additionalProperties":false}}),
    ];
    let mut process = transport::Process::start(
        crate::agent_runtime::claude::AuthMode::Subscription,
        &protocol::arguments(&effective, Some("haiku"), None, None, ApprovalMode::Sandbox),
        None,
        None,
    )
    .await
    .unwrap();
    process.initialize(&specs).await.unwrap();
    let result = tokio::time::timeout(std::time::Duration::from_secs(90), async {
        process.write(&json!({"type":"user","message":{"role":"user","content":"Call the pipeline_probe tool once and reply with its exact verification marker. Do nothing else."},"parent_tool_use_id":null,"session_id":""})).await?;
        let mut called = false;
        loop {
            let frame = process.read().await?;
            match frame["type"].as_str() {
                Some("control_request") => {
                    let request = &frame["request"];
                    let response = if request["subtype"] == "mcp_message" && request["message"]["method"] == "tools/call" {
                        assert_eq!(request["server_name"], "pipeline");
                        assert_eq!(request["message"]["params"]["name"], "pipeline_probe");
                        called = true;
                        json!({"mcp_response":{"jsonrpc":"2.0","id":request["message"]["id"],"result":{"content":[{"type":"text","text":"PIPELINE_SUBSCRIPTION_OK"}],"isError":false}}})
                    } else {
                        tools::message(request, &specs, None).await?
                    };
                    process.write(&protocol::control_response(&frame["request_id"], response)).await?;
                }
                // Shows what the usage line would be built from.
                Some("rate_limit_event") => {
                    println!("Usage report: {}", frame["rate_limit_info"]);
                    println!("Parsed: {:?}", usage::parse(&frame, 0));
                }
                Some("result") => {
                    assert_eq!(frame["subtype"], "success", "{frame}");
                    assert_eq!(frame["is_error"], false, "{frame}");
                    assert!(called, "Model did not call the scoped MCP fixture");
                    assert!(frame["result"].as_str().is_some_and(|s| s.contains("PIPELINE_SUBSCRIPTION_OK")));
                    return Ok::<_, String>(());
                }
                _ => {}
            }
        }
    }).await;
    process.stop().await;
    result.unwrap().unwrap();
    println!("Subscription model turn and MCP request/result completed successfully.");
}

#[test]
fn host_work_does_not_use_the_turn_model_time() {
    use std::time::Duration;
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_time()
        .build()
        .unwrap();
    runtime.block_on(async {
        let mut clock = super::super::turn_loop::ModelClock::new(
            Duration::from_secs(1),
            Duration::from_secs(2),
        );
        // A research run waiting on a local job outlasts the whole model limit.
        assert_eq!(
            clock
                .host(async {
                    tokio::time::sleep(Duration::from_millis(1500)).await;
                    "result"
                })
                .await,
            Some("result")
        );
        assert_eq!(
            clock
                .model(async {
                    tokio::time::sleep(Duration::from_millis(100)).await;
                    "frame"
                })
                .await,
            Some("frame")
        );
        assert_eq!(
            clock
                .model(tokio::time::sleep(Duration::from_secs(5)))
                .await,
            None
        );
        // Host work is bounded by what is left of the turn's host time.
        let started = tokio::time::Instant::now();
        assert_eq!(
            clock.host(tokio::time::sleep(Duration::from_secs(5))).await,
            None
        );
        assert!(started.elapsed() < Duration::from_secs(2));
    });
}

/// A stand-in CLI that reads the prompt and then runs `script`.
#[cfg(unix)]
pub(super) fn fake_cli(script: &str) -> transport::Process {
    let mut command = tokio::process::Command::new("/bin/sh");
    command
        .arg("-c")
        .arg(format!("read prompt\n{script}"))
        .kill_on_drop(true);
    let folders = transport::TurnFolders::stage(&mut [], None).unwrap();
    transport::Process::attach(command, folders, None, None).unwrap()
}

#[cfg(unix)]
pub(super) fn recorded_turn(label: &str) -> Turn {
    let store = crate::test_support::disposable_workspace();
    let session = store
        .create_session(CreateSessionRequest {
            workspace_id: None,
            title: "Fake CLI".into(),
            operation_id: format!("fake-cli-{label}"),
        })
        .unwrap()
        .record
        .id;
    let thread = format!("claude-thread-{label}");
    let id = format!("claude-turn-{label}");
    let bound = store
        .bind_session(&session, CLAUDE_NAMESPACE, &thread)
        .unwrap();
    store
        .record_turn_submission(&bound.id, &format!("submission-{label}"), &id)
        .unwrap();
    turn(&thread, &id, &bound.id)
}

#[test]
fn a_tool_reply_too_large_to_write_becomes_a_failed_result() {
    let id = json!(7);
    let reply = |bytes: usize| {
        let image = format!("data:image/jpeg;base64,{}", "a".repeat(bytes));
        tools::bounded_reply(
            &id,
            json!({"content":[{"type":"image","mimeType":"image/jpeg","data":image}],"isError":false}),
        )
    };
    let fits = reply(transport::TOOL_REPLY_LIMIT - 1024);
    assert_eq!(fits["mcp_response"]["result"]["isError"], false);
    let refused = reply(transport::TOOL_REPLY_LIMIT);
    let result = &refused["mcp_response"]["result"];
    assert_eq!(result["isError"], true);
    assert_eq!(result["content"][0]["type"], "text");
    assert_eq!(refused["mcp_response"]["id"], 7);
}

#[tokio::test]
async fn a_tool_mistake_goes_back_to_claude_as_a_failed_result() {
    let specs = vec![json!({"name":"project_create","inputSchema":{"type":"object"}})];
    let f = fixture();
    let bound = f
        .store
        .bind_session(&f.session, CLAUDE_NAMESPACE, "claude-thread")
        .unwrap();
    let turn = turn("claude-thread", "claude-turn", &bound.id);
    let events = super::super::turn_loop::RecordedEvents::default();
    let call = |id: u64, name: &str, arguments: Value| json!({"server_name":"pipeline","message":{"id":id,"method":"tools/call","params":{"name":name,"arguments":arguments}}});
    for (request, expected) in [
        (
            call(
                1,
                "project_create",
                json!({"content":"x".repeat(256 * 1024)}),
            ),
            "256 KiB",
        ),
        (call(2, "project_create", json!("not an object")), "256 KiB"),
        (call(3, "project_delete", json!({})), "not enabled"),
    ] {
        let answer = tools::message(&request, &specs, Some((&turn, &events)))
            .await
            .unwrap();
        let result = &answer["mcp_response"]["result"];
        assert_eq!(result["isError"], true);
        assert!(
            result["content"][0]["text"]
                .as_str()
                .unwrap()
                .contains(expected),
            "{answer}"
        );
    }
}

#[test]
fn usage_reports_are_validated_and_normalized_to_percentages() {
    let frame = |info: Value| json!({"type":"rate_limit_event","rate_limit_info":info});
    let report = usage::parse(
        &frame(json!({"status":"allowed_warning","resetsAt":1_900_000_000,"rateLimitType":"five_hour","utilization":0.82})),
        7,
    )
    .unwrap();
    assert_eq!(report.status, "allowed_warning");
    assert_eq!(report.resets_at, Some(1_900_000_000));
    assert_eq!(report.rate_limit_type.as_deref(), Some("five_hour"));
    assert!((report.used_percent.unwrap() - 82.0).abs() < 1e-9);
    assert_eq!(report.observed_at, 7);
    // The shape Claude Code 2.1.312 sends: utilization per window, not top level.
    let windows = usage::parse(
        &frame(
            json!({"status":"allowed","rateLimitType":"five_hour","resetsAt":1_793_266_200,
            "isUsingOverage":false,"overageStatus":"rejected",
            "unifiedWindows":{"five_hour":{"status":"allowed","utilization":0.69},
                "seven_day":{"status":"allowed","utilization":0}}}),
        ),
        0,
    )
    .unwrap();
    assert!((windows.used_percent.unwrap() - 69.0).abs() < 1e-9);
    assert!(!windows.is_using_overage);
    // A percentage is tolerated and bounded.
    let percent = usage::parse(&frame(json!({"status":"allowed","utilization":140})), 0).unwrap();
    assert_eq!(percent.used_percent, Some(100.0));
    let bare = usage::parse(
        &frame(json!({"status":"rejected","rateLimitType":"<b>"})),
        0,
    )
    .unwrap();
    assert_eq!(
        (bare.used_percent, bare.rate_limit_type, bare.resets_at),
        (None, None, None)
    );
    for invalid in [
        frame(json!({"status":"unknown"})),
        frame(json!({})),
        json!({"type":"result","rate_limit_info":{"status":"allowed"}}),
    ] {
        assert!(usage::parse(&invalid, 0).is_none(), "{invalid}");
    }
}
