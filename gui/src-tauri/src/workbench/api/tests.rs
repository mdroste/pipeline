use super::*;
use std::sync::atomic::Ordering;
use tokio::sync::watch;

mod http;
mod length;
mod protocol;
mod tools;

/// A turn with no saved conversation behind it.
pub(super) fn turn(thread: &str) -> Turn {
    turn_on(Provider::Local, thread, &format!("{thread}-turn"), "")
}

/// A turn on a saved binding.
pub(super) fn turn_on(provider: Provider, thread: &str, id: &str, binding: &str) -> Turn {
    Turn {
        local: LocalTurn {
            kind: RuntimeKind::Api,
            epoch: next_epoch(),
            thread: thread.into(),
            id: id.into(),
            binding: binding.into(),
            runtime: provider.runtime(),
            model: None,
            asks: None,
            unsaved: Default::default(),
        },
        conversation: thread.into(),
        unasked: None,
        usage: Default::default(),
        inbox: Default::default(),
    }
}

pub(super) fn connection(provider: Provider) -> Connection {
    Connection {
        provider,
        endpoint: "http://127.0.0.1:1/v1/chat/completions".into(),
        key: "test-key".into(),
        model: "test-model".into(),
        effort: None,
        thinking: None,
        local: Default::default(),
    }
}

/// Serves one scripted reply per connection and returns each request's body.
pub(super) async fn scripted_server(
    replies: Vec<(&'static str, String)>,
) -> (String, tokio::task::JoinHandle<Vec<Value>>) {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let endpoint = format!(
        "http://{}/v1/chat/completions",
        listener.local_addr().unwrap()
    );
    let task = tokio::spawn(async move {
        let mut requests = Vec::new();
        for (status, reply) in replies {
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut bytes = Vec::new();
            let mut buffer = [0u8; 4096];
            let body = loop {
                let n = socket.read(&mut buffer).await.unwrap();
                bytes.extend_from_slice(&buffer[..n]);
                let text = String::from_utf8_lossy(&bytes);
                if let Some((headers, body)) = text.split_once("\r\n\r\n") {
                    let length = headers.lines().find_map(|line| {
                        line.to_ascii_lowercase()
                            .strip_prefix("content-length: ")?
                            .parse::<usize>()
                            .ok()
                    });
                    if body.len() >= length.unwrap_or(0) {
                        break body.to_owned();
                    }
                }
                assert!(n > 0, "the client closed the connection early");
            };
            requests.push(serde_json::from_str(&body).unwrap());
            if status == "drop" {
                drop(socket);
                // A second connection here would duplicate the accepted request.
                assert!(tokio::time::timeout(
                    std::time::Duration::from_millis(500),
                    listener.accept()
                )
                .await
                .is_err());
                break;
            }
            let kind = if status.starts_with("200") {
                "text/event-stream"
            } else {
                "application/json"
            };
            socket.write_all(format!("HTTP/1.1 {status}\r\nContent-Type: {kind}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{reply}",reply.len()).as_bytes()).await.unwrap();
        }
        requests
    });
    (endpoint, task)
}

fn sse(events: &[Value]) -> String {
    events.iter().map(|v| format!("data: {v}\n\n")).collect()
}

async fn server(status: &str, response: String) -> (String, tokio::task::JoinHandle<String>) {
    server_with_type(status, response, "application/json").await
}

async fn server_with_type(
    status: &str,
    response: String,
    content_type: &str,
) -> (String, tokio::task::JoinHandle<String>) {
    let content_type = content_type.to_owned();
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let endpoint = format!(
        "http://{}/v1/chat/completions",
        listener.local_addr().unwrap()
    );
    let status = status.to_owned();
    let task = tokio::spawn(async move {
        let (mut socket, _) = listener.accept().await.unwrap();
        let mut bytes = Vec::new();
        let mut buffer = [0u8; 4096];
        loop {
            let n = socket.read(&mut buffer).await.unwrap();
            if n == 0 {
                break;
            }
            bytes.extend_from_slice(&buffer[..n]);
            let text = String::from_utf8_lossy(&bytes);
            if let Some((headers, body)) = text.split_once("\r\n\r\n") {
                let len = headers
                    .lines()
                    .find_map(|l| {
                        l.to_ascii_lowercase()
                            .strip_prefix("content-length: ")
                            .and_then(|s| s.parse::<usize>().ok())
                    })
                    .unwrap_or(0);
                if body.len() >= len {
                    break;
                }
            }
        }
        let _=socket.write_all(format!("HTTP/1.1 {status}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{response}",response.len()).as_bytes()).await;
        String::from_utf8(bytes).unwrap()
    });
    (endpoint, task)
}

/// Answers one streamed request, writing each chunk after `pause`, and holds
/// the connection for `linger` before it ends the reply.
pub(super) async fn trickling_server(
    chunks: Vec<String>,
    pause: std::time::Duration,
    linger: std::time::Duration,
) -> String {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let endpoint = format!(
        "http://{}/v1/chat/completions",
        listener.local_addr().unwrap()
    );
    tokio::spawn(async move {
        let (mut socket, _) = listener.accept().await.unwrap();
        let mut bytes = Vec::new();
        let mut buffer = [0u8; 4096];
        while !String::from_utf8_lossy(&bytes).contains("test-model") {
            let n = socket.read(&mut buffer).await.unwrap();
            assert!(n > 0, "the client closed the connection early");
            bytes.extend_from_slice(&buffer[..n]);
        }
        let head =
            "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: close\r\n\r\n";
        socket.write_all(head.as_bytes()).await.unwrap();
        for chunk in chunks {
            tokio::time::sleep(pause).await;
            socket.write_all(chunk.as_bytes()).await.unwrap();
        }
        tokio::time::sleep(linger).await;
    });
    endpoint
}

#[test]
fn recovery_interrupts_api_turn_without_replay_and_preserves_history() {
    use super::super::store::CreateSessionRequest;
    let temp = tempfile::tempdir().unwrap();
    let store = Store::open_at(temp.path()).unwrap();
    let session = store
        .create_session(CreateSessionRequest {
            workspace_id: None,
            title: "Test".into(),
            operation_id: "create".into(),
        })
        .unwrap()
        .record
        .id;
    let binding = store
        .bind_session(&session, API_NAMESPACE, "api-test")
        .unwrap();
    store
        .record_turn_submission(&binding.id, "submission", "api-turn-test")
        .unwrap();
    store
        .project_event(
            &binding.id,
            &NormalizedEvent::ItemCompleted {
                epoch: next_epoch(),
                thread_id: "api-test".into(),
                turn_id: "api-turn-test".into(),
                item_id: "user".into(),
                item_kind: "userMessage".into(),
                item: json!({"text":"Prior question"}),
            },
        )
        .unwrap();
    let lease = crate::workbench::runtime::lease::session_lease(&store, &session)
        .unwrap()
        .unwrap();
    assert!(reconcile(&store, &session).unwrap());
    assert!(store.conversation_snapshot(&session).unwrap().turns[0]
        .terminal_at
        .is_none());
    drop(lease);
    assert!(reconcile(&store, &session).unwrap());
    let snapshot = store.conversation_snapshot(&session).unwrap();
    assert_eq!(snapshot.turns[0].state, "interrupted");
    assert!(super::super::history::recent_context(&store, &session)
        .unwrap()
        .contains("Prior question"));
    assert!(reconcile(&store, &session).unwrap());
    assert_eq!(
        store.conversation_snapshot(&session).unwrap().turns.len(),
        1
    );
}

/// One streamed reply with `calls` as (name, arguments), or text when empty.
fn scripted_reply(calls: &[(&str, &str)]) -> String {
    let tool_calls: Vec<Value> = calls
        .iter()
        .enumerate()
        .map(|(index, (name, arguments))| {
            json!({"index":index,"id":format!("call-{name}-{index}"),"type":"function","function":{"name":name,"arguments":arguments}})
        })
        .collect();
    let (delta, finish) = if calls.is_empty() {
        (json!({"content":"Finished"}), "stop")
    } else {
        (json!({"tool_calls":tool_calls}), "tool_calls")
    };
    format!(
        "{}data: [DONE]\n\n",
        sse(&[
            json!({"choices":[{"index":0,"delta":delta}]}),
            json!({"choices":[{"index":0,"delta":{},"finish_reason":finish}]}),
        ])
    )
}

/// A saved conversation with a recorded API turn, on the store turns write to.
pub(super) fn scripted_turn(label: &str) -> (Store, String, Turn) {
    let store = crate::test_support::disposable_workspace();
    let session = store
        .create_session(super::super::store::CreateSessionRequest {
            workspace_id: None,
            title: "Scripted turn".into(),
            operation_id: format!("scripted-turn-{label}"),
        })
        .unwrap()
        .record
        .id;
    let thread = format!("api-thread-{label}");
    let id = format!("api-turn-{label}");
    let bound = store
        .bind_session(&session, API_NAMESPACE, &thread)
        .unwrap();
    store
        .record_turn_submission(&bound.id, &format!("submission-{label}"), &id)
        .unwrap();
    let turn = turn_on(Provider::Local, &thread, &id, &bound.id);
    (store, session, turn)
}

/// Runs through the host's research tools, which turn this test's unbound
/// caller away, so reaching that refusal shows a call passed its checks.
pub(super) fn read_tool() -> Value {
    json!({"name":"scripted_read","description":"Read a file","inputSchema":{
        "type":"object",
        "properties":{"path":{"type":"string"}},
        "required":["path"],
        "additionalProperties":false
    }})
}

#[test]
fn switching_api_providers_invalidates_the_automation_harness() {
    use super::super::store::{CreateSessionRequest, UpdateSessionRequest};
    let temp = tempfile::tempdir().unwrap();
    let store = Store::open_at(temp.path()).unwrap();
    let session = store
        .create_session(CreateSessionRequest {
            workspace_id: None,
            title: "Test".into(),
            operation_id: "create".into(),
        })
        .unwrap()
        .record
        .id;
    let mut fingerprints = std::collections::HashSet::new();
    for runtime in ["openai-api", "anthropic-api", "google-api", "local"] {
        let current = store.session_snapshot(&session).unwrap().session;
        store
            .update_session(UpdateSessionRequest {
                overrides: Some(json!({"runtime":runtime})),
                ..UpdateSessionRequest::at(
                    session.clone(),
                    current.revision,
                    format!("select-{runtime}"),
                )
            })
            .unwrap();
        let harness = super::super::research::resolve_harness(&store, &session).unwrap();
        assert!(!harness
            .developer_instructions
            .contains("Preserve Codex base instructions"));
        assert!(fingerprints.insert(harness.fingerprint));
    }
}

#[tokio::test]
async fn quick_call_only_repeats_a_definite_parameter_refusal() {
    for (status, body, refused) in [
        ("500 Internal Server Error", "{}", false),
        ("400 Bad Request", "{}", false),
        (
            "400 Bad Request",
            r#"{"error":{"message":"Unknown field"}}"#,
            false,
        ),
        (
            "400 Bad Request",
            r#"{"error":{"param":"reasoning_effort","code":"unsupported_value"}}"#,
            true,
        ),
    ] {
        let mut replies = vec![(status, body.to_owned())];
        if refused {
            replies.push(("503 Unavailable", "{}".to_owned()));
        }
        let (endpoint, server) = scripted_server(replies).await;
        let mut conn = connection(Provider::Local);
        conn.endpoint = endpoint;
        let error = drive::quick_call(
            &conn,
            "Title",
            "Describe",
            std::time::Duration::from_secs(5),
        )
        .await
        .unwrap_err();
        let code = if refused { "503" } else { &status[..3] };
        assert!(error.contains(code), "{error}");
        assert_eq!(server.await.unwrap().len(), if refused { 2 } else { 1 });
    }
}

#[tokio::test]
async fn quick_call_does_not_resubmit_after_a_lost_reply() {
    let (endpoint, server) = scripted_server(vec![("drop", String::new())]).await;
    let mut conn = connection(Provider::Local);
    conn.endpoint = endpoint;
    assert!(drive::quick_call(
        &conn,
        "Title",
        "Describe",
        std::time::Duration::from_secs(5)
    )
    .await
    .is_err());
    assert_eq!(server.await.unwrap().len(), 1);
}
