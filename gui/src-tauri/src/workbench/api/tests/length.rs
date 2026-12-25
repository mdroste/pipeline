//! Replies cut off by a length limit, and limits a server refuses.
use super::*;

fn length_stop_stream(provider: Provider) -> String {
    match provider {
        Provider::Anthropic => sse(&[
            json!({"type":"message_start","message":{"usage":{"input_tokens":4}}}),
            json!({"type":"content_block_start","index":0,"content_block":{"type":"text","text":""}}),
            json!({"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"The long draft"}}),
            json!({"type":"content_block_start","index":1,"content_block":{"type":"tool_use","id":"call","name":"project_read","input":{}}}),
            json!({"type":"content_block_delta","index":1,"delta":{"type":"input_json_delta","partial_json":"{\"pa"}}),
            json!({"type":"message_delta","delta":{"stop_reason":"max_tokens"},"usage":{"output_tokens":8}}),
            json!({"type":"message_stop"}),
        ]),
        Provider::Google => sse(&[
            json!({"candidates":[{"content":{"parts":[{"text":"The long draft"},{"functionCall":{"name":"project_read","args":{}}}]},"finishReason":"MAX_TOKENS"}]}),
        ]),
        Provider::OpenAi => sse(&[
            json!({"type":"response.output_text.delta","output_index":0,"delta":"The long draft"}),
            json!({"type":"response.output_item.done","output_index":0,"item":{"type":"message","status":"incomplete","content":[{"type":"output_text","text":"The long draft"}]}}),
            json!({"type":"response.output_item.done","output_index":1,"item":{"type":"function_call","status":"incomplete","call_id":"call","name":"project_read","arguments":"{\"pa"}}),
            json!({"type":"response.incomplete","response":{"status":"incomplete","incomplete_details":{"reason":"max_output_tokens"},"output":[]}}),
        ]),
        Provider::Local => format!(
            "{}data: [DONE]\n\n",
            sse(&[
                json!({"choices":[{"index":0,"delta":{"content":"The long draft","tool_calls":[{"index":0,"id":"call","type":"function","function":{"name":"project_read","arguments":"{\"pa"}}]}}]}),
                json!({"choices":[{"index":0,"delta":{},"finish_reason":"length"}]}),
            ])
        ),
    }
}

#[tokio::test]
async fn a_length_stop_saves_the_partial_reply_and_never_runs_its_tool_calls() {
    for provider in [
        Provider::OpenAi,
        Provider::Local,
        Provider::Anthropic,
        Provider::Google,
    ] {
        let (endpoint, server) =
            scripted_server(vec![("200 OK", length_stop_stream(provider))]).await;
        let mut conn = connection(provider);
        conn.endpoint = endpoint.replace(
            "/v1/chat/completions",
            "/v1beta/models/test:generateContent",
        );
        let mut streamed = String::new();
        let mut body = wire::body(&conn, "instructions", &[], &[]);
        let value = drive::model_call(
            &wire::client().unwrap(),
            &conn,
            &mut body,
            &mut 0,
            Some(&mut |text| streamed.push_str(text)),
        )
        .await
        .unwrap();
        server.await.unwrap();
        let reply = wire::parse(provider, value).unwrap();
        assert_eq!(reply.text, streamed);
        assert!(reply.calls.is_empty());

        let temp = tempfile::tempdir().unwrap();
        let store = Store::open_at(temp.path()).unwrap();
        let session = store
            .create_session(super::super::super::store::CreateSessionRequest {
                workspace_id: None,
                title: "Long draft".into(),
                operation_id: "create".into(),
            })
            .unwrap()
            .record
            .id;
        let bound = store
            .bind_session(&session, API_NAMESPACE, "api-thread")
            .unwrap();
        store
            .record_turn_submission(&bound.id, "submission", "api-turn")
            .unwrap();
        let turn = turn_on(provider, "api-thread", "api-turn", &bound.id);
        store
            .project_event(&bound.id, &turn.reply_event(0, &reply, false))
            .unwrap();
        let error = drive::has_tool_calls(&reply).unwrap_err();
        assert!(error.contains("This reply reached the model's length limit"));

        let items = store.conversation_snapshot(&session).unwrap().items;
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].payload["text"], "The long draft");
        assert_eq!(items[0].payload["phase"], "incomplete");
        assert!(items[0].is_final);
        assert!(
            super::super::super::history::recent_context(&store, &session)
                .unwrap()
                .contains("The long draft")
        );
        let outcome = super::super::super::tasks::outcome(&store, &session, "submission")
            .unwrap()
            .unwrap();
        assert!(outcome["finalText"].is_null());
    }
}

#[test]
fn a_length_stop_without_text_still_names_the_limit() {
    for (provider, response) in [
        (
            Provider::Google,
            json!({"candidates":[{"finishReason":"MAX_TOKENS","content":{"role":"model"}}]}),
        ),
        (
            Provider::OpenAi,
            json!({"status":"incomplete","incomplete_details":{"reason":"max_output_tokens"},"output":[{"type":"reasoning","summary":[]}]}),
        ),
        (
            Provider::Local,
            json!({"choices":[{"finish_reason":"length","message":{"role":"assistant","content":null}}]}),
        ),
        (
            Provider::Anthropic,
            json!({"stop_reason":"max_tokens","content":[]}),
        ),
    ] {
        let reply = wire::parse(provider, response).ok().unwrap();
        assert!(reply.text.is_empty());
        assert!(drive::has_tool_calls(&reply)
            .unwrap_err()
            .contains("length limit"));
    }
}

#[tokio::test]
async fn a_refused_reply_ceiling_steps_down_and_stays_down_for_the_turn() {
    let refusal = r#"{"error":{"message":"max_tokens: 32000 > 16384, which is the maximum allowed number of output tokens for test-model"}}"#;
    let done = sse(&[
        json!({"type":"content_block_start","index":0,"content_block":{"type":"text","text":"Answer"}}),
        json!({"type":"message_delta","delta":{"stop_reason":"end_turn"},"usage":{}}),
        json!({"type":"message_stop"}),
    ]);
    let (endpoint, server) = scripted_server(vec![
        ("400 Bad Request", refusal.into()),
        ("200 OK", done.clone()),
        ("200 OK", done),
    ])
    .await;
    let mut conn = connection(Provider::Anthropic);
    conn.endpoint = endpoint;
    let client = wire::client().unwrap();
    let mut ceiling = 0;
    let mut text = String::new();
    for _ in 0..2 {
        let mut body = wire::body(&conn, "instructions", &[], &[]);
        drive::model_call(
            &client,
            &conn,
            &mut body,
            &mut ceiling,
            Some(&mut |delta| text.push_str(delta)),
        )
        .await
        .unwrap();
    }
    assert_eq!(text, "AnswerAnswer");
    let sent: Vec<_> = server
        .await
        .unwrap()
        .iter()
        .map(|request| request["max_tokens"].as_u64().unwrap())
        .collect();
    assert_eq!(sent, [32_000, 16_384, 16_384]);
}

#[tokio::test]
async fn an_unrelated_400_is_not_resent_and_does_not_echo_its_body() {
    let (endpoint, server) = scripted_server(vec![(
        "400 Bad Request",
        r#"{"error":{"message":"secret max_tokens must be positive"}}"#.into(),
    )])
    .await;
    let mut conn = connection(Provider::Anthropic);
    conn.endpoint = endpoint;
    let mut body = wire::body(&conn, "instructions", &[], &[]);
    let error = drive::model_call(&wire::client().unwrap(), &conn, &mut body, &mut 0, None)
        .await
        .unwrap_err();
    assert!(error.contains("HTTP 400"));
    assert!(!error.contains("secret"));
    assert_eq!(server.await.unwrap().len(), 1);
}

#[tokio::test]
async fn every_ceiling_refused_ends_with_a_plain_message() {
    let refusal = r#"{"error":{"message":"maxOutputTokens is out of range"}}"#;
    let (endpoint, server) = scripted_server(vec![
        ("400 Bad Request", refusal.into());
        wire::OUTPUT_LIMITS.len()
    ])
    .await;
    let mut conn = connection(Provider::Google);
    conn.endpoint = endpoint;
    let mut body = wire::body(&conn, "instructions", &[], &[]);
    let error = drive::model_call(&wire::client().unwrap(), &conn, &mut body, &mut 0, None)
        .await
        .unwrap_err();
    assert_eq!(error, wire::OUTPUT_LIMIT_REFUSED);
    let sent: Vec<_> = server
        .await
        .unwrap()
        .iter()
        .map(|request| {
            request["generationConfig"]["maxOutputTokens"]
                .as_u64()
                .unwrap() as u32
        })
        .collect();
    assert_eq!(sent, wire::OUTPUT_LIMITS);
}
