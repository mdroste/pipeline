use super::*;
use tokio::io::AsyncBufReadExt as _;

fn runtime() -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .unwrap()
}

async fn read_json<R: tokio::io::AsyncBufRead + Unpin>(reader: &mut R) -> Value {
    let mut line = String::new();
    reader.read_line(&mut line).await.unwrap();
    serde_json::from_str(&line).unwrap()
}

async fn write_json<W: AsyncWrite + Unpin>(writer: &mut W, value: Value) {
    writer
        .write_all(format!("{value}\n").as_bytes())
        .await
        .unwrap();
    writer.flush().await.unwrap();
}

#[test]
fn correlates_reversed_replies_while_streaming_requests_and_notifications() {
    runtime().block_on(async {
        let (client_io, server_io) = tokio::io::duplex(64 * 1024);
        let (client_reader, client_writer) = tokio::io::split(client_io);
        let (server_reader, mut server_writer) = tokio::io::split(server_io);
        let mut server_reader = BufReader::new(server_reader);
        let server = tokio::spawn(async move {
            let initialize = read_json(&mut server_reader).await;
            write_json(
                &mut server_writer,
                json!({
                    "id": initialize["id"],
                    "result": {
                        "userAgent": "codex_cli_rs/0.147.0",
                        "platformFamily": "unix",
                        "platformOs": "macos",
                        "codexHome": "/tmp/workbench/codex"
                    }
                }),
            )
            .await;
            let initialized = read_json(&mut server_reader).await;
            assert_eq!(initialized["method"], "initialized");
            let first = read_json(&mut server_reader).await;
            let second = read_json(&mut server_reader).await;
            write_json(
                &mut server_writer,
                json!({"id":"approval-1","method":"item/commandExecution/requestApproval","params":{"threadId":"thread-1"}}),
            )
            .await;
            write_json(
                &mut server_writer,
                json!({"method":"turn/started","params":{"threadId":"thread-1","turn":{"id":"turn-1","status":"inProgress","items":[],"error":null}}}),
            )
            .await;
            write_json(
                &mut server_writer,
                json!({"method":"future/event","params":{"value":1}}),
            )
            .await;
            write_json(
                &mut server_writer,
                json!({"id": second["id"], "result":{"method":second["method"]}}),
            )
            .await;
            write_json(
                &mut server_writer,
                json!({"id": first["id"], "result":{"method":first["method"]}}),
            )
            .await;
            let approval = read_json(&mut server_reader).await;
            assert_eq!(approval["id"], "approval-1");
            assert_eq!(approval["result"]["decision"], "decline");
        });

        let client = AppServerClient::from_io(41, client_reader, client_writer);
        let mut events = client.subscribe();
        let initialized = client.initialize().await.unwrap();
        assert_eq!(initialized.user_agent, "codex_cli_rs/0.147.0");

        let one_client = client.clone();
        let one = tokio::spawn(async move {
            one_client
                .request("thread/read", json!({"threadId":"thread-1"}), Duration::from_secs(1))
                .await
        });
        let two_client = client.clone();
        let two = tokio::spawn(async move {
            two_client
                .request("thread/resume", json!({"threadId":"thread-1"}), Duration::from_secs(1))
                .await
        });

        let mut saw_turn = false;
        let mut saw_unknown = false;
        let mut server_request = None;
        for _ in 0..4 {
            match tokio::time::timeout(Duration::from_secs(1), events.recv())
                .await
                .unwrap()
                .unwrap()
            {
                NormalizedEvent::TurnStarted { turn_id, .. } if turn_id == "turn-1" => {
                    saw_turn = true
                }
                NormalizedEvent::UnknownNotification { method, .. }
                    if method == "future/event" =>
                {
                    saw_unknown = true
                }
                NormalizedEvent::ServerRequest { request_id, .. } => {
                    server_request = Some(request_id)
                }
                _ => {}
            }
        }
        assert!(saw_turn && saw_unknown);
        client
            .respond_to_server_request(
                server_request.unwrap(),
                Ok(json!({"decision":"decline"})),
            )
            .await
            .unwrap();
        let methods = [
            one.await.unwrap().unwrap()["method"].as_str().unwrap().to_string(),
            two.await.unwrap().unwrap()["method"].as_str().unwrap().to_string(),
        ];
        assert!(methods.contains(&"thread/read".to_string()));
        assert!(methods.contains(&"thread/resume".to_string()));
        server.await.unwrap();
    });
}

#[test]
fn deadlines_remove_pending_requests_and_malformed_frames_close_the_epoch() {
    runtime().block_on(async {
        let (client_io, server_io) = tokio::io::duplex(4096);
        let (client_reader, client_writer) = tokio::io::split(client_io);
        let (server_reader, mut server_writer) = tokio::io::split(server_io);
        let mut server_reader = BufReader::new(server_reader);
        tokio::spawn(async move {
            let _request = read_json(&mut server_reader).await;
            tokio::time::sleep(Duration::from_millis(75)).await;
            server_writer.write_all(b"not-json\n").await.unwrap();
        });
        let client = AppServerClient::from_io(3, client_reader, client_writer);
        let error = client
            .request("thread/read", json!({}), Duration::from_millis(20))
            .await
            .unwrap_err();
        assert_eq!(error.code, "app_server_timeout");
        assert_eq!(client.pending_count(), 0);
        let closed = tokio::time::timeout(Duration::from_secs(1), client.wait_closed())
            .await
            .unwrap();
        assert!(!closed.retryable);
        assert!(closed.message.contains("invalid JSON"));
    });
}

#[test]
fn oversized_input_frame_fails_closed_without_unbounded_allocation() {
    runtime().block_on(async {
        let (client_io, mut server_io) = tokio::io::duplex(4096);
        let (client_reader, client_writer) = tokio::io::split(client_io);
        let client = AppServerClient::from_io_with_limit(5, client_reader, client_writer, 128);
        tokio::spawn(async move {
            server_io.write_all(&vec![b'x'; 1024]).await.unwrap();
            server_io.write_all(b"\n").await.unwrap();
        });
        let closed = tokio::time::timeout(Duration::from_secs(1), client.wait_closed())
            .await
            .unwrap();
        assert!(closed.message.contains("exceeded 128 bytes"));
    });
}

#[test]
fn registered_request_sinks_keep_server_requests_that_lag_would_drop() {
    runtime().block_on(async {
        let (client_io, mut server_io) = tokio::io::duplex(1024 * 1024);
        let (client_reader, client_writer) = tokio::io::split(client_io);
        let client = AppServerClient::from_io(13, client_reader, client_writer);
        let mut events = client.subscribe();
        let mut sink = client.server_request_sink("thread-1");
        write_json(
            &mut server_io,
            json!({"id":"tool-1","method":"item/tool/call","params":{"threadId":"thread-1","turnId":"turn-1","callId":"call-1","tool":"Read","arguments":{}}}),
        )
        .await;
        for index in 0..(EVENT_QUEUE_CAPACITY + 40) {
            write_json(
                &mut server_io,
                json!({"method":"simulator/progress","params":{"index":index}}),
            )
            .await;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
        assert!(matches!(
            events.recv().await,
            Err(broadcast::error::RecvError::Lagged(_))
        ));
        match sink.recv().await.unwrap() {
            NormalizedEvent::ServerRequest { request_id, .. } => {
                assert_eq!(request_id, json!("tool-1"))
            }
            other => panic!("unexpected {other:?}"),
        }
        // Another thread's request still reaches broadcast subscribers, and
        // dropping the sink returns the thread to broadcast delivery.
        drop(sink);
        write_json(
            &mut server_io,
            json!({"id":"tool-2","method":"item/tool/call","params":{"threadId":"thread-1","turnId":"turn-1","callId":"call-2","tool":"Read","arguments":{}}}),
        )
        .await;
        loop {
            match events.recv().await {
                Ok(NormalizedEvent::ServerRequest { request_id, .. }) => {
                    assert_eq!(request_id, json!("tool-2"));
                    break;
                }
                Ok(_) | Err(broadcast::error::RecvError::Lagged(_)) => continue,
                Err(error) => panic!("{error}"),
            }
        }
    });
}

#[test]
fn a_connection_sink_keeps_requests_that_no_thread_sink_takes() {
    runtime().block_on(async {
        let (client_io, mut server_io) = tokio::io::duplex(1024 * 1024);
        let (client_reader, client_writer) = tokio::io::split(client_io);
        let client = AppServerClient::from_io(14, client_reader, client_writer);
        let mut events = client.subscribe();
        let mut connection = client.connection_request_sink();
        let mut thread = client.server_request_sink("thread-1");
        for (id, params) in [
            ("thread-request", json!({"threadId":"thread-1"})),
            ("other-thread", json!({"threadId":"thread-2"})),
            ("no-thread", json!({})),
        ] {
            write_json(
                &mut server_io,
                json!({"id":id,"method":"item/permissions/requestApproval","params":params}),
            )
            .await;
        }
        for index in 0..(EVENT_QUEUE_CAPACITY + 40) {
            write_json(
                &mut server_io,
                json!({"method":"simulator/progress","params":{"index":index}}),
            )
            .await;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
        assert!(matches!(
            events.recv().await,
            Err(broadcast::error::RecvError::Lagged(_))
        ));
        let wait = Duration::from_secs(5);
        let id = |event: Result<Option<NormalizedEvent>, _>| match event {
            Ok(Some(NormalizedEvent::ServerRequest { request_id, .. })) => request_id,
            other => panic!("unexpected {other:?}"),
        };
        let first = tokio::time::timeout(wait, thread.recv()).await;
        assert_eq!(id(first), json!("thread-request"));
        let second = tokio::time::timeout(wait, connection.recv()).await;
        assert_eq!(id(second), json!("other-thread"));
        let third = tokio::time::timeout(wait, connection.recv()).await;
        assert_eq!(id(third), json!("no-thread"));
    });
}

#[test]
fn slow_event_consumers_receive_an_explicit_lag_signal() {
    runtime().block_on(async {
        let (client_io, mut server_io) = tokio::io::duplex(1024 * 1024);
        let (client_reader, client_writer) = tokio::io::split(client_io);
        let client = AppServerClient::from_io(12, client_reader, client_writer);
        let mut events = client.subscribe();
        for index in 0..(EVENT_QUEUE_CAPACITY + 40) {
            write_json(
                &mut server_io,
                json!({"method":"simulator/progress","params":{"index":index}}),
            )
            .await;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
        let error = events.recv().await.unwrap_err();
        assert!(matches!(error, broadcast::error::RecvError::Lagged(skipped) if skipped > 0));
    });
}
