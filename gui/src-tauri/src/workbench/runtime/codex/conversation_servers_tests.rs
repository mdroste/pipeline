//! ChatGPT conversations each run on their own App Server: stopping, closing or
//! retiring one connection leaves every other conversation's turn alone.

use super::super::interrupt_runtime_turn;
use super::*;
use crate::agent_runtime::events::NormalizedEvent;
use crate::test_support::{disposable_workspace, exclusive_turn_state};
use crate::workbench::codex::{AppServerClient, AppServerSupervisor, SupervisorManager};
use crate::workbench::runtime::turns::run_test_turn;
use std::sync::Mutex as StdMutex;
use std::time::Duration;

type Requests = Arc<StdMutex<Vec<Value>>>;

/// A connected App Server that answers every request with `{}` after `seen`
/// has looked at it, and keeps what it was asked.
fn recording_server(
    epoch: u64,
    seen: impl Fn(&Value) + Send + 'static,
) -> (Arc<AppServerSupervisor>, Requests) {
    answering_server(epoch, move |request| {
        seen(request);
        ("result", json!({}))
    })
}

fn answering_server(
    epoch: u64,
    answer: impl Fn(&Value) -> (&'static str, Value) + Send + 'static,
) -> (Arc<AppServerSupervisor>, Requests) {
    use tokio::io::{AsyncBufReadExt as _, AsyncWriteExt as _};
    let (client_io, server_io) = tokio::io::duplex(1024 * 1024);
    let (client_reader, client_writer) = tokio::io::split(client_io);
    let (server_reader, mut server_writer) = tokio::io::split(server_io);
    let requests = Arc::new(StdMutex::new(Vec::new()));
    let kept = requests.clone();
    tokio::spawn(async move {
        let mut reader = tokio::io::BufReader::new(server_reader);
        let mut line = String::new();
        while reader.read_line(&mut line).await.unwrap_or(0) > 0 {
            let request: Value = serde_json::from_str(&line).unwrap();
            line.clear();
            let (kind, value) = answer(&request);
            let reply = format!("{}\n", json!({"id": request["id"], kind: value}));
            kept.lock().unwrap().push(request);
            if server_writer.write_all(reply.as_bytes()).await.is_err() {
                return;
            }
        }
    });
    let initialize = crate::workbench::codex::InitializeResult {
        user_agent: "codex_cli_rs/0.147.0".to_string(),
        platform_family: "unix".to_string(),
        platform_os: "macos".to_string(),
        codex_home: "/fixture".to_string(),
    };
    let client = AppServerClient::from_io(epoch, client_reader, client_writer);
    let supervisor = AppServerSupervisor::from_test_client(epoch, client, initialize);
    (Arc::new(supervisor), requests)
}

fn interrupted_threads(requests: &Requests) -> Vec<String> {
    requests
        .lock()
        .unwrap()
        .iter()
        .filter(|request| request["method"] == "turn/interrupt")
        .map(|request| request["params"]["threadId"].as_str().unwrap().to_owned())
        .collect()
}

#[tokio::test]
async fn exit_stops_each_conversations_turn_on_its_own_connection() {
    let _gate = exclusive_turn_state().await;
    let manager = SupervisorManager::default();
    let mut recorded = Vec::new();
    for (session, epoch) in [("exit-first", 801), ("exit-second", 802)] {
        let thread = format!("{session}-thread");
        let turn = format!("{session}-turn");
        let (ending_thread, ending_turn) = (thread.clone(), turn.clone());
        let (server, requests) = recording_server(epoch, move |request| {
            if request["method"] == "turn/interrupt" {
                complete_active_turn(epoch, &ending_thread, &ending_turn);
            }
        });
        manager.install_for(session, server.clone());
        run_test_turn(session, epoch, &thread, &turn);
        recorded.push((server, requests, thread, turn));
    }
    stop_codex(&manager).await;
    for (server, requests, thread, turn) in recorded {
        assert_eq!(
            interrupted_threads(&requests),
            std::slice::from_ref(&thread)
        );
        assert!(!server.status().connected);
        assert!(!turn_has_live_owner(&thread, &turn));
    }
    assert!(manager.all().await.is_empty());
    for session in ["exit-first", "exit-second"] {
        assert!(crate::workbench::runtime::conversation_available(session));
    }
}

#[tokio::test]
async fn stop_reaches_only_the_conversation_it_names() {
    let _gate = exclusive_turn_state().await;
    disposable_workspace();
    let manager = crate::workbench::codex::supervisor_manager();
    let (first, first_requests) = recording_server(811, |_| {});
    let (second, second_requests) = recording_server(812, |_| {});
    manager.install_for("stop-first", first.clone());
    manager.install_for("stop-second", second.clone());
    run_test_turn("stop-first", 811, "stop-first-thread", "stop-first-turn");
    run_test_turn("stop-second", 812, "stop-second-thread", "stop-second-turn");

    interrupt_runtime_turn("stop-first-thread".into(), "stop-first-turn".into())
        .await
        .unwrap();
    assert_eq!(interrupted_threads(&first_requests), ["stop-first-thread"]);
    assert!(interrupted_threads(&second_requests).is_empty());
    assert!(second.status().connected);

    // A turn that is not running has no connection to stop it on.
    let gone = interrupt_runtime_turn("stop-third-thread".into(), "stop-third-turn".into())
        .await
        .unwrap_err();
    assert!(gone.message.contains("no longer running"));

    for (session, epoch) in [("stop-first", 811), ("stop-second", 812)] {
        finish_local_turn_for(session, epoch);
    }
    first.shutdown().await;
    second.shutdown().await;
    manager.take_idle(Duration::from_secs(300), |_, _| false);
}

fn finish_local_turn_for(session: &str, epoch: u64) {
    crate::workbench::runtime::finish_local_turn(
        epoch,
        &format!("{session}-thread"),
        &format!("{session}-turn"),
    );
}

#[tokio::test]
async fn an_unused_server_is_stopped_but_never_one_with_work() {
    let _gate = exclusive_turn_state().await;
    let manager = SupervisorManager::default();
    let mut servers = Vec::new();
    for (session, epoch) in [
        ("idle-running", 821),
        ("idle-asking", 822),
        ("idle-quiet", 823),
    ] {
        let (server, _) = recording_server(epoch, |_| {});
        manager.install_for(session, server.clone());
        manager.age_for(session, Duration::from_secs(600));
        servers.push(server);
    }
    run_test_turn(
        "idle-running",
        821,
        "idle-running-thread",
        "idle-running-turn",
    );
    let question = NormalizedEvent::ServerRequest {
        epoch: 822,
        request_id: json!(7),
        method: "item/fileChange/requestApproval".into(),
        params: json!({"threadId": "idle-asking-thread", "turnId": "idle-asking-turn"}),
    };
    record_pending(&json!(7), &question);

    assert_eq!(
        stop_idle_app_servers(&manager, Duration::from_secs(300)).await,
        1
    );
    assert!(manager.existing_for("idle-running").is_some());
    assert!(manager.existing_for("idle-asking").is_some());
    assert!(manager.existing_for("idle-quiet").is_none());
    assert!(!servers[2].status().connected);

    clear_pending(822);
    finish_local_turn_for("idle-running", 821);
    manager.shutdown().await;
}

#[tokio::test]
async fn a_closed_connection_ends_only_its_own_conversations_turn() {
    let _gate = exclusive_turn_state().await;
    run_test_turn(
        "closing-first",
        831,
        "closing-first-thread",
        "closing-first-turn",
    );
    run_test_turn(
        "closing-second",
        832,
        "closing-second-thread",
        "closing-second-turn",
    );
    stop_connection_tools(831).await;
    close_active_connection(831);
    assert!(crate::workbench::runtime::conversation_available(
        "closing-first"
    ));
    assert!(turn_has_live_owner(
        "closing-second-thread",
        "closing-second-turn"
    ));
    finish_local_turn_for("closing-second", 832);
}

/// How often App Server was told to count and stop counting a wait.
fn holds(requests: &Requests, thread: &str) -> (usize, usize) {
    let requests = requests.lock().unwrap();
    let count = |method: &str| {
        requests
            .iter()
            .filter(|r| r["method"] == method && r["params"]["threadId"] == thread)
            .count()
    };
    (
        count("thread/increment_elicitation"),
        count("thread/decrement_elicitation"),
    )
}

async fn holds_become(requests: &Requests, thread: &str, expected: (usize, usize)) {
    for _ in 0..500 {
        if holds(requests, thread) == expected {
            return;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("{:?}, not {expected:?}", holds(requests, thread));
}

#[tokio::test]
async fn app_server_holds_the_turn_exactly_while_a_file_change_waits() {
    use crate::workbench::conversation_tools::file_changes::tests::{conversation, finished};
    use crate::workbench::turn_loop::RecordedEvents;
    let _gate = exclusive_turn_state().await;
    let f = conversation("held", "codex", "ask", "direct");
    let (server, requests) = recording_server(841, |_| {});
    let events = |supervisor: &Arc<AppServerSupervisor>| {
        Arc::new(turn_events::CodexTurn {
            events: RecordedEvents::default(),
            supervisor: supervisor.clone(),
        })
    };
    for (n, end) in ["accept", "decline", "stop", "ended call", "dropped"]
        .into_iter()
        .enumerate()
    {
        let call = f.edit_as(events(&server), end, &format!("Version {n}\n"));
        let (id, _) = f.asked(1).await.remove(0);
        holds_become(&requests, &f.thread, (n + 1, n)).await;
        match end {
            "stop" => crate::workbench::host_requests::withdraw_turn(&f.thread, "turn"),
            "ended call" => {
                let ended = json!({"threadId":f.thread,"turnId":"turn","item":{
                    "type":"dynamicToolCall","id":end,"tool":"project_edit","status":"failed"}});
                let event = crate::agent_runtime::codex::wire::normalize_notification(
                    f.epoch,
                    "item/completed".into(),
                    ended,
                )
                .unwrap();
                turn_events::observe_ended_call(&event);
            }
            "dropped" => call.abort(),
            answer => assert!(f.answer(&id, answer)),
        }
        if end != "dropped" {
            assert_eq!(finished(call).await.0, end == "accept", "{end}");
        }
        holds_become(&requests, &f.thread, (n + 1, n + 1)).await;
        assert!(!f.answer(&id, "accept"), "{end}");
    }
    assert_eq!(f.notes(), "Version 0\n");

    // A server without the methods refuses the first, is not sent the second,
    // and the request still waits for its answer.
    let (older, refused) = answering_server(842, |_| {
        (
            "error",
            json!({"code": -32601, "message": "unknown method"}),
        )
    });
    let call = f.edit_as(events(&older), "older", "Older\n");
    let (id, _) = f.asked(1).await.remove(0);
    holds_become(&refused, &f.thread, (1, 0)).await;
    assert!(f.answer(&id, "accept"));
    assert!(finished(call).await.0);
    assert_eq!(f.notes(), "Older\n");
    assert_eq!(holds(&refused, &f.thread), (1, 0));

    // A connection lost while it waits takes its count with it.
    let call = f.edit_as(events(&server), "lost", "Lost\n");
    let (id, _) = f.asked(1).await.remove(0);
    server.shutdown().await;
    stop_connection_tools(f.epoch).await;
    assert!(!finished(call).await.0);
    assert!(!f.answer(&id, "accept"));
    assert_eq!(f.notes(), "Older\n");
    older.shutdown().await;
}
