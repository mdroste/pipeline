//! Conversation turns against a stand-in Ollama, which refuses a prompt that
//! doesn't fit the way Ollama does when it is told not to cut it.
use super::tests::{connection, read_tool, scripted_turn};
use super::*;
use crate::connections::local_server::{tests::serve, LocalServer};
use tokio::sync::watch;

/// A refusal in Ollama's own words, for a prompt of so many tokens.
fn too_long(needed: usize, window: usize) -> (u16, &'static str, String) {
    let inner = json!({"error":{"code":400,"message":format!("request ({needed} tokens) exceeds the available context size ({window} tokens), try increasing it")}});
    (
        400,
        "application/json",
        json!({"error":inner.to_string()}).to_string(),
    )
}

fn says(message: Value) -> (u16, &'static str, String) {
    let last = json!({"message":{"role":"assistant","content":""},"done":true,"done_reason":"stop","prompt_eval_count":8000,"eval_count":9});
    (
        200,
        "application/x-ndjson",
        format!("{}\n{last}\n", json!({"message":message,"done":false})),
    )
}

/// The prompt's size as a tokenizer would roughly count it.
fn tokens(body: &Value) -> usize {
    body["messages"].to_string().len() / 4
}

fn ollama(url: &str) -> Connection {
    let local = LocalServer {
        ollama: true,
        thinks: Some(true),
        ..Default::default()
    };
    Connection {
        endpoint: local.chat_url(url),
        local,
        ..connection(Provider::Local)
    }
}

async fn run(conn: &Connection, turn: &Turn, prompt: &str) -> Result<(), String> {
    let (_cancel, receiver) = watch::channel(false);
    let events = super::super::turn_loop::RecordedEvents::default();
    Box::pin(drive::run(
        &wire::client().unwrap(),
        conn,
        &events,
        turn,
        "instructions",
        prompt,
        &[read_tool()],
        drive::turn_clock(),
        receiver,
    ))
    .await
}

fn answers(store: &Store, session: &str) -> Vec<String> {
    let items = store.conversation_snapshot(session).unwrap().items;
    items
        .iter()
        .filter_map(|item| item.payload["text"].as_str().map(str::to_owned))
        .collect()
}

#[tokio::test]
async fn a_long_conversation_is_shortened_and_still_answered() {
    const WINDOW: usize = 10_000;
    let (url, requests) = serve(|_, body| match tokens(body) {
        size if size > WINDOW => too_long(size, WINDOW),
        _ => says(json!({"role":"assistant","content":"Table 2."})),
    });
    let (store, session, turn) = scripted_turn("ollama-long");
    // The server reads less than it says, so what fits by its word does not.
    let mut connection = ollama(&url);
    connection.local.window = Some(40_000);
    let past: Vec<_> = (0..27)
        .map(|n| json!({"role":"user","text":format!("message {n} {}", "word ".repeat(300))}))
        .collect();
    let prompt = format!(
        "{}\n{}\nHistory truncated: false\n\nCurrent user message:\nWhich table?",
        crate::workbench::history::HEADER,
        json!(past)
    );
    run(&connection, &turn, &prompt).await.unwrap();
    assert_eq!(answers(&store, &session), ["Table 2."]);
    let requests = requests.lock().unwrap();
    assert_eq!(requests.len(), 2);
    for (path, body) in requests.iter() {
        assert_eq!(path, "/api/chat");
        assert_eq!(
            (&body["truncate"], &body["shift"]),
            (&json!(false), &json!(false))
        );
    }
    let sent = requests[1].1["messages"][1]["content"].as_str().unwrap();
    assert!(!sent.contains("message 0 ") && sent.contains("message 26 "));
    assert!(sent.contains("History truncated: true") && sent.ends_with("Which table?"));
    // What the server really read is saved with the turn.
    assert_eq!(turn.usage.lock().unwrap()[0]["prompt_tokens"], 8000);
}

#[tokio::test]
async fn a_message_that_cannot_be_shortened_fails_with_both_counts() {
    let (url, requests) = serve(|_, _| too_long(52_000, 32_768));
    let (_store, _session, turn) = scripted_turn("ollama-refused");
    let error = run(&ollama(&url), &turn, &"word ".repeat(40_000))
        .await
        .unwrap_err();
    assert!(error.contains("52000 of 32768 tokens"), "{error}");
    assert!(error.contains("Context size"), "{error}");
    assert_eq!(requests.lock().unwrap().len(), 1);
}

#[tokio::test]
async fn tools_and_their_results_go_through_ollamas_own_format() {
    let (url, requests) = serve(|_, body| {
        if body["messages"].as_array().unwrap().len() == 2 {
            return says(
                json!({"role":"assistant","content":"","thinking":"I need the file.","tool_calls":[
                {"id":"call_1","function":{"index":0,"name":"scripted_read","arguments":{"path":"a.tex"}}}]}),
            );
        }
        says(json!({"role":"assistant","content":"Done."}))
    });
    let (store, session, turn) = scripted_turn("ollama-tools");
    run(&ollama(&url), &turn, "question").await.unwrap();
    assert_eq!(answers(&store, &session), ["Done."]);
    let requests = requests.lock().unwrap();
    let messages = &requests[1].1["messages"];
    // The model's own thinking and call go back as Ollama wrote them.
    assert_eq!(messages[2]["thinking"], "I need the file.");
    assert_eq!(
        messages[2]["tool_calls"][0]["function"]["arguments"],
        json!({"path":"a.tex"})
    );
    assert_eq!(messages[3]["role"], "tool");
    assert_eq!(messages[3]["tool_name"], "scripted_read");
}

/// Another server that cuts a prompt says only how much of it it read.
#[tokio::test]
async fn an_answer_from_a_cut_prompt_is_not_accepted() {
    let (url, _) = serve(|_, body| {
        assert_eq!(body["stream_options"]["include_usage"], true);
        let delta = json!({"choices":[{"index":0,"delta":{"content":"A code review."},"finish_reason":"stop"}]});
        let usage = json!({"choices":[],"usage":{"prompt_tokens":704,"completion_tokens":9}});
        (
            200,
            "text/event-stream",
            format!("data: {delta}\n\ndata: {usage}\n\ndata: [DONE]\n\n"),
        )
    });
    let mut conn = connection(Provider::Local);
    conn.endpoint = format!("{url}/chat/completions");
    let (_store, _session, turn) = scripted_turn("cut-prompt");
    let error = run(&conn, &turn, &"The estimate is 0.41. ".repeat(3_000))
        .await
        .unwrap_err();
    assert!(error.contains("read only 704 tokens"), "{error}");
}

/// Two rounds of calls without IDs, indexes or types, as some servers stream
/// them. Each call needs an ID of its own, or the second looks like a repeat.
#[tokio::test]
async fn streamed_calls_that_leave_parts_out_still_run() {
    let (url, requests) = serve(|_, body| {
        let count = body["messages"].as_array().unwrap().len();
        let delta = if count < 6 {
            json!({"tool_calls":[{"function":{"name":"scripted_read","arguments":{"path":format!("{count}.tex")}}}]})
        } else {
            json!({"content":"Done."})
        };
        let event = json!({"choices":[{"index":0,"delta":delta,"finish_reason":"stop"}]});
        (
            200,
            "text/event-stream",
            format!("data: {event}\n\ndata: [DONE]\n\n"),
        )
    });
    let mut conn = connection(Provider::Local);
    conn.endpoint = format!("{url}/chat/completions");
    let (store, session, turn) = scripted_turn("incomplete-calls");
    run(&conn, &turn, "question").await.unwrap();
    assert_eq!(answers(&store, &session), ["Done."]);
    let requests = requests.lock().unwrap();
    let messages = requests[2].1["messages"].as_array().unwrap();
    let ids = [
        &messages[2]["tool_calls"][0]["id"],
        &messages[4]["tool_calls"][0]["id"],
    ];
    assert_ne!(ids[0], ids[1]);
    assert_eq!(&messages[3]["tool_call_id"], ids[0]);
    assert_eq!(messages[2]["tool_calls"][0]["type"], "function");
}
