//! A stand-in App Server and saved ChatGPT conversations, for the tests of
//! sending, reconciling and stopping.
use crate::agent_runtime::events::NormalizedEvent;
use crate::workbench::store::{SessionBinding, Store};
use serde_json::{json, Value};
use std::sync::{Arc, Mutex as StdMutex};

/// A connected App Server that answers each request from `answer`: `Ok` as a
/// result, `Err` as a protocol error. The list collects every request.
pub(crate) fn fake_app_server(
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

pub(crate) fn methods(requests: &StdMutex<Vec<Value>>) -> Vec<String> {
    requests
        .lock()
        .unwrap()
        .iter()
        .map(|request| request["method"].as_str().unwrap().to_string())
        .collect()
}

/// A conversation whose Codex thread saw one message and holds `turn` open.
pub(crate) fn codex_conversation(
    store: &Store,
    label: &str,
    turn: Option<&str>,
) -> (String, SessionBinding) {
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

pub(crate) fn turn_state(store: &Store, session: &str, turn: &str) -> (String, bool) {
    let snapshot = store.conversation_snapshot(session).unwrap();
    let record = snapshot
        .turns
        .iter()
        .find(|record| record.provider_turn_id.as_deref() == Some(turn))
        .unwrap();
    (record.state.clone(), record.terminal_at.is_some())
}
