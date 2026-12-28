//! The event bridge: approvals reach it in order, unanswerable requests are
//! refused, and it ends with its connection.
use super::test_server::{fake_app_server, methods};
use super::*;
use crate::agent_runtime::events::NormalizedEvent;
use serde_json::json;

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
    let events = client.subscribe();
    BridgeEvents::after_subscription(events, !client.is_closed(), || {
        client.connection_request_sink()
    })
    .unwrap()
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
async fn a_late_subscriber_starts_no_reader_and_leaves_a_replacement_alone() {
    let _gate = crate::test_support::exclusive_turn_state().await;
    let (old, new) = (851, 852);
    let (client, _server) = bridge_client(old);
    client.fail("Closed before subscription", true);
    let _replacement = Bridge::register(new).unwrap();
    let request = NormalizedEvent::ServerRequest {
        epoch: new,
        request_id: json!(1),
        method: "item/fileChange/requestApproval".into(),
        params: json!({"threadId":"thread-1","turnId":"turn-1"}),
    };
    record_pending(&json!(1), &request);
    let bridge = Bridge::register(old).unwrap();
    assert!(Bridge::register(old).is_none());
    let events = client.subscribe();
    let source = BridgeEvents::after_subscription(events, !client.is_closed(), || {
        panic!("a closed connection cannot ask for approvals")
    });
    assert!(source.is_none());
    drop(bridge);
    assert!(!bridge_live(old) && !has_pending(old));
    assert!(bridge_live(new) && has_pending(new));
    clear_pending(new);
}

#[tokio::test]
async fn a_close_during_registration_stays_behind_queued_events() {
    let (client, mut server) = bridge_client(26);
    let events = client.subscribe();
    write_frames(
        &mut server,
        &[file_change_started(), file_change_approval()],
    )
    .await;
    drop(server);
    tokio::time::timeout(std::time::Duration::from_secs(1), client.wait_closed())
        .await
        .unwrap();
    let mut source = BridgeEvents::after_subscription(events, !client.is_closed(), || {
        client.connection_request_sink()
    })
    .unwrap();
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
        Some(Ok(NormalizedEvent::ConnectionClosed { .. }))
    ));
    assert!(source.next().await.is_none());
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
    let _turn = crate::test_support::exclusive_turn_state().await;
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
