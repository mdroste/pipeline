use super::*;
use crate::workbench::store::{CreateSessionRequest, Store};
use tokio::io::{AsyncBufReadExt as _, AsyncWriteExt as _, BufReader};

fn runtime() -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .unwrap()
}

/// Serves `history` (newest first) in pages of at most `max_page` turns,
/// with items only for `itemsView: full`. The task returns every request.
fn serve(
    history: Vec<Value>,
    max_page: usize,
) -> (AppServerClient, tokio::task::JoinHandle<Vec<Value>>) {
    serve_limited(history, max_page, None)
}

/// `serve`, with the client reading frames of at most `frame_limit` bytes.
fn serve_limited(
    history: Vec<Value>,
    max_page: usize,
    frame_limit: Option<usize>,
) -> (AppServerClient, tokio::task::JoinHandle<Vec<Value>>) {
    let (client_io, server_io) = tokio::io::duplex(64 * 1024);
    let (client_reader, client_writer) = tokio::io::split(client_io);
    let (server_reader, mut server_writer) = tokio::io::split(server_io);
    let server = tokio::spawn(async move {
        let mut reader = BufReader::new(server_reader);
        let mut requests = Vec::new();
        let mut line = String::new();
        while reader.read_line(&mut line).await.unwrap() > 0 {
            let request: Value = serde_json::from_str(&line).unwrap();
            line.clear();
            let params = &request["params"];
            let start = params["cursor"]
                .as_str()
                .map_or(0, |cursor| cursor.parse::<usize>().unwrap());
            let limit = params["limit"].as_u64().unwrap() as usize;
            let end = history.len().min(start + limit.min(max_page));
            let full = params["itemsView"] == "full";
            let data: Vec<Value> = history[start..end]
                .iter()
                .map(|turn| {
                    let mut turn = turn.clone();
                    if !full {
                        turn["items"] = json!([]);
                        turn["itemsView"] = json!("notLoaded");
                    }
                    turn
                })
                .collect();
            let next = (end < history.len()).then(|| end.to_string());
            let result = json!({"data":data,"nextCursor":next});
            requests.push(request.clone());
            server_writer
                .write_all(format!("{}\n", json!({"id":request["id"],"result":result})).as_bytes())
                .await
                .unwrap();
        }
        requests
    });
    let client = match frame_limit {
        Some(limit) => AppServerClient::from_io_with_limit(3, client_reader, client_writer, limit),
        None => AppServerClient::from_io(3, client_reader, client_writer),
    };
    (client, server)
}

fn turn(id: &str, status: &str) -> Value {
    json!({"id":id,"status":status,"itemsView":"full","items":[{"id":format!("{id}-item"),"type":"agentMessage","text":"Result"}]})
}

fn states(projected: &[(&str, bool)]) -> HashMap<String, bool> {
    projected
        .iter()
        .map(|(id, terminal)| (id.to_string(), *terminal))
        .collect()
}

fn ids(turns: &[Value]) -> Vec<Value> {
    turns.iter().map(|turn| turn["id"].clone()).collect()
}

#[test]
fn reconciliation_stops_at_the_first_turn_the_store_already_holds() {
    runtime().block_on(async {
        let history = vec![
            turn("turn-3", "completed"),
            turn("turn-2", "completed"),
            turn("turn-1", "completed"),
        ];
        let (client, server) = serve(history, 100);
        let projected = states(&[("turn-1", true), ("turn-2", true), ("turn-3", false)]);
        let located = unreconciled(&client, "thread-1", &projected).await.unwrap();
        let pending = fetch_full(&client, "thread-1", &located).await.unwrap();
        client.close_writer().await.unwrap();
        let requests = server.await.unwrap();

        assert_eq!(ids(&pending), [json!("turn-3")]);
        assert_eq!(pending[0]["items"][0]["text"], "Result");
        // One item-free status page, then item detail for the one turn.
        assert_eq!(requests.len(), 2);
        for request in &requests {
            assert_eq!(request["method"], "thread/turns/list");
            assert_eq!(request["params"]["threadId"], "thread-1");
            assert_eq!(request["params"]["sortDirection"], "desc");
            assert!(request["params"]["cursor"].is_null());
        }
        assert_eq!(requests[0]["params"]["itemsView"], "notLoaded");
        assert_eq!(requests[0]["params"]["limit"], STATUS_PAGE_TURNS);
        assert_eq!(requests[1]["params"]["itemsView"], "full");
        assert_eq!(requests[1]["params"]["limit"], 1);
    });
}

#[test]
fn reconciliation_continues_past_reconciled_turns_to_reach_open_ones() {
    runtime().block_on(async {
        let history = vec![
            turn("turn-4", "inProgress"),
            turn("turn-3", "completed"),
            turn("turn-2", "completed"),
            turn("turn-1", "interrupted"),
            turn("turn-0", "completed"),
        ];
        let (client, server) = serve(history, 100);
        let projected = states(&[
            ("turn-4", false),
            ("turn-2", true),
            ("turn-1", false),
            ("turn-0", true),
        ]);
        let located = unreconciled(&client, "thread-1", &projected).await.unwrap();
        let pending = fetch_full(&client, "thread-1", &located).await.unwrap();
        client.close_writer().await.unwrap();
        let requests = server.await.unwrap();

        assert_eq!(
            ids(&pending),
            [json!("turn-4"), json!("turn-3"), json!("turn-1")]
        );
        assert!(pending
            .iter()
            .all(|turn| turn["items"][0]["text"] == "Result"));
        // The status page, two adjacent turns, then a skip over turn-2.
        let shape: Vec<_> = requests
            .iter()
            .map(|request| {
                let params = &request["params"];
                (
                    params["itemsView"].as_str().unwrap().to_string(),
                    params["limit"].as_u64().unwrap(),
                    params["cursor"].clone(),
                )
            })
            .collect();
        assert_eq!(
            shape,
            [
                (
                    "notLoaded".to_string(),
                    STATUS_PAGE_TURNS as u64,
                    Value::Null
                ),
                ("full".to_string(), 1, Value::Null),
                ("full".to_string(), 1, json!("1")),
                ("notLoaded".to_string(), 1, json!("2")),
                ("full".to_string(), 1, json!("3")),
            ]
        );
    });
}

#[test]
fn an_open_turn_missing_from_history_forces_only_one_full_walk() {
    runtime().block_on(async {
        let history: Vec<_> = (0..7)
            .rev()
            .map(|index| turn(&format!("turn-{index}"), "completed"))
            .collect();
        // The server caps its pages below the requested size.
        let (client, server) = serve(history, 3);
        let mut projected: Vec<(String, bool)> = (0..7)
            .map(|index| (format!("turn-{index}"), true))
            .collect();
        projected.push(("turn-lost".to_string(), false));
        let projected: HashMap<_, _> = projected.into_iter().collect();
        let thread = "thread-missing-open-turn";
        let first = unreconciled(&client, thread, &projected).await.unwrap();
        let second = unreconciled(&client, thread, &projected).await.unwrap();
        client.close_writer().await.unwrap();
        let requests = server.await.unwrap();

        assert!(first.is_empty() && second.is_empty());
        // Three pages for the whole history, then one for the next walk.
        assert_eq!(requests.len(), 4);
        assert!(requests[3]["params"]["cursor"].is_null());
        assert!(absent_turns()
            .lock()
            .unwrap()
            .contains(&(thread.to_string(), "turn-lost".to_string())));
    });
}

#[test]
fn a_turn_too_large_to_read_back_still_gets_its_status() {
    runtime().block_on(async {
        let mut large = turn("turn-3", "completed");
        large["items"][0]["text"] = json!("x".repeat(8192));
        let history = vec![
            large,
            turn("turn-2", "completed"),
            turn("turn-1", "completed"),
        ];
        let (client, server) = serve_limited(history, 100, Some(2048));
        let projected = states(&[("turn-1", true), ("turn-2", false), ("turn-3", false)]);
        let thread = "thread-oversized-turn";
        let located = unreconciled(&client, thread, &projected).await.unwrap();
        let pending = fetch_full(&client, thread, &located).await.unwrap();
        // A later pass reads the oversized turn without items straight away.
        let again = fetch_full(&client, thread, &located[..1]).await.unwrap();
        assert!(!client.is_closed());
        client.close_writer().await.unwrap();
        let requests = server.await.unwrap();

        assert_eq!(ids(&pending), [json!("turn-3"), json!("turn-2")]);
        assert_eq!(pending[0]["status"], "completed");
        assert_eq!(pending[0]["items"], json!([]));
        assert_eq!(pending[1]["items"][0]["text"], "Result");
        assert_eq!(ids(&again), [json!("turn-3")]);
        let views: Vec<_> = requests
            .iter()
            .map(|request| request["params"]["itemsView"].as_str().unwrap().to_string())
            .collect();
        assert_eq!(
            views,
            ["notLoaded", "full", "notLoaded", "full", "notLoaded"]
        );
    });
}

fn item(id: &str, text: &str) -> Value {
    json!({"id":id,"type":"agentMessage","text":text})
}

fn command(id: &str, status: &str) -> Value {
    json!({"id":id,"type":"commandExecution","command":"stata -b do analysis.do","status":status})
}

fn stored_items(store: &Store, session_id: &str) -> HashMap<String, (Value, bool)> {
    store
        .transcript_page(session_id, None)
        .unwrap()
        .items
        .into_iter()
        .map(|item| (item.provider_item_id, (item.payload, item.is_final)))
        .collect()
}

#[test]
fn reconciliation_restores_finished_items_missing_from_an_open_turn() {
    let temporary = tempfile::tempdir().unwrap();
    let store = Store::open_at(&temporary.path().join("workbench-store")).unwrap();
    let session = store
        .create_session(CreateSessionRequest {
            workspace_id: None,
            title: "Wage regressions".to_string(),
            operation_id: "session-create".to_string(),
        })
        .unwrap()
        .record;
    let binding = store
        .bind_session(&session.id, "codex-0-147-0-epoch-5", "thread-1")
        .unwrap();
    let live = |event: NormalizedEvent| {
        store.project_event(&binding.id, &event).unwrap();
    };
    let completed = |item: Value| NormalizedEvent::ItemCompleted {
        epoch: 5,
        thread_id: "thread-1".to_string(),
        turn_id: "turn-1".to_string(),
        item_id: item["id"].as_str().unwrap().to_string(),
        item_kind: item["type"].as_str().unwrap().to_string(),
        item,
    };
    // Live events reached the store for the turn and its first item only.
    live(NormalizedEvent::TurnStarted {
        epoch: 5,
        thread_id: "thread-1".to_string(),
        turn_id: "turn-1".to_string(),
        turn: json!({"id":"turn-1","status":"inProgress","items":[]}),
    });
    live(completed(item("item-a", "Loading the panel.")));

    let native = json!({"id":"turn-1","status":"inProgress","itemsView":"full","items":[
        item("item-a", "Native copy"),
        item("item-b", "The coefficient is stable."),
        command("item-c", "inProgress")
    ]});
    project_turns(&store, &binding.id, "thread-1", 5, &[native]).unwrap();

    let items = stored_items(&store, &session.id);
    assert_eq!(items.len(), 2);
    // The live copy is kept: the same operation id skips the replay.
    assert_eq!(items["item-a"].0["text"], "Loading the panel.");
    assert_eq!(items["item-b"].0["text"], "The coefficient is stable.");
    assert!(items["item-b"].1);
    assert!(!store.projected_turn_states(&binding.id).unwrap()["turn-1"]);

    // The running command's own completion still lands.
    live(completed(command("item-c", "completed")));
    assert_eq!(
        stored_items(&store, &session.id)["item-c"].0["status"],
        "completed"
    );

    // After the turn ends without items, a repair restores a lost item.
    live(NormalizedEvent::TurnCompleted {
        epoch: 5,
        thread_id: "thread-1".to_string(),
        turn_id: "turn-1".to_string(),
        status: "completed".to_string(),
        turn: json!({"id":"turn-1","status":"completed","items":[]}),
    });
    let ended = json!({"id":"turn-1","status":"completed","items":[
        item("item-a", "Native copy"),
        item("item-b", "The coefficient is stable."),
        command("item-c", "completed"),
        item("item-d", "Robustness checks agree.")
    ]});
    project_items(&store, &binding.id, "thread-1", 5, "turn-1", &ended).unwrap();
    let items = stored_items(&store, &session.id);
    assert_eq!(items.len(), 4);
    assert_eq!(items["item-d"].0["text"], "Robustness checks agree.");
    assert!(store.projected_turn_states(&binding.id).unwrap()["turn-1"]);
}

#[test]
fn reconciliation_projects_oldest_first_and_does_not_prefetch_full_history() {
    runtime().block_on(async {
        let history = vec![
            turn("third", "completed"),
            turn("second", "completed"),
            turn("first", "completed"),
        ];
        let (client, server) = serve(history, 100);
        let located = unreconciled(&client, "streamed", &HashMap::new())
            .await
            .unwrap();
        let mut order = Vec::new();
        let result = replay(&client, "streamed", &located, |turn| {
            order.push(turn["id"].clone());
            let stop = order.len() == 2;
            async move {
                if stop {
                    Err(RequestError::unavailable("stop"))
                } else {
                    Ok(())
                }
            }
        })
        .await;
        assert!(result.is_err());
        assert_eq!(order, [json!("first"), json!("second")]);
        client.close_writer().await.unwrap();
        let requests = server.await.unwrap();
        assert_eq!(
            requests
                .iter()
                .filter(|r| r["params"]["itemsView"] == "full")
                .count(),
            2
        );
    });
}
