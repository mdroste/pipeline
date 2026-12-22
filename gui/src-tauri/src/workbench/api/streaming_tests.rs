use super::*;

fn assemble(provider: Provider, events: &[Value], done: bool) -> (wire::Reply, String) {
    let mut bytes = events
        .iter()
        .map(|v| format!("data: {v}\r\n\r\n"))
        .collect::<String>();
    if done {
        bytes.push_str("data: [DONE]\r\n\r\n");
    }
    let mut stream = streaming::Stream::new(provider);
    let mut text = String::new();
    // Every UTF-8 and CRLF boundary is split, including JSON argument fragments.
    for byte in bytes.as_bytes() {
        stream
            .push(&[*byte], &mut |delta| text.push_str(delta))
            .unwrap();
    }
    (
        wire::parse(provider, stream.finish().unwrap()).unwrap(),
        text,
    )
}

#[test]
fn a_local_stream_gives_text_tools_and_final_usage() {
    {
        let (reply, text) = assemble(
            Provider::Local,
            &[
                json!({"choices":[{"index":0,"delta":{"content":"Café ","tool_calls":[{"index":0,"id":"call","type":"function","function":{"name":"project_read","arguments":"{\"pa"}}]}}]}),
                json!({"choices":[{"index":0,"delta":{"content":"paper","tool_calls":[{"index":0,"function":{"arguments":"th\":\"paper.tex\"}"}}]},"finish_reason":"tool_calls"}]}),
                json!({"choices":[],"usage":{"total_tokens":12}}),
            ],
            true,
        );
        assert_eq!(text, "Café paper");
        assert_eq!(reply.text, text);
        assert_eq!(reply.calls[0].arguments, json!({"path":"paper.tex"}));
        assert_eq!(reply.usage["total_tokens"], 12);
    }
}

/// The events of one OpenAI reply that thinks, notes its progress, and calls a
/// tool.
fn openai_events() -> Vec<Value> {
    let thinking = |sealed: &str| json!({"type":"reasoning","id":"rs","summary":[],"encrypted_content":sealed});
    let note = |id: &str, text: &str| json!({"type":"message","id":id,"role":"assistant","phase":"commentary","content":[{"type":"output_text","text":text}]});
    let call = json!({"type":"function_call","id":"fc","call_id":"call","name":"project_read","arguments":"{\"path\":\"paper.tex\"}"});
    vec![
        json!({"type":"response.created","response":{"status":"in_progress","output":[]}}),
        json!({"type":"response.output_item.added","output_index":0,"item":thinking("partial")}),
        json!({"type":"response.reasoning_summary_text.delta","output_index":0,"delta":"private"}),
        json!({"type":"response.output_item.done","output_index":0,"item":thinking("sealed")}),
        json!({"type":"response.output_text.delta","output_index":1,"delta":"Café "}),
        json!({"type":"response.output_text.delta","output_index":1,"delta":"paper"}),
        json!({"type":"response.output_item.done","output_index":1,"item":note("one","Café paper")}),
        json!({"type":"response.output_text.delta","output_index":2,"delta":"Reading it."}),
        json!({"type":"response.output_item.done","output_index":2,"item":note("two","Reading it.")}),
        json!({"type":"response.function_call_arguments.delta","output_index":3,"delta":"{\"pa"}),
        json!({"type":"response.output_item.done","output_index":3,"item":call}),
        json!({"type":"response.completed","response":{"status":"completed","output":[],
            "usage":{"input_tokens":12,"output_tokens":5}}}),
    ]
}

#[test]
fn an_openai_stream_keeps_its_finished_items_and_separates_its_messages() {
    let events = openai_events();
    let (reply, text) = assemble(Provider::OpenAi, &events, false);
    assert_eq!(text, "Café paper\n\nReading it.");
    assert_eq!(reply.text, text);
    assert_eq!(reply.calls[0].id, "call");
    assert_eq!(reply.calls[0].arguments, json!({"path":"paper.tex"}));
    assert_eq!(reply.usage["input_tokens"], 12);
    // The finished thinking goes back, not the partial one that came first.
    let finished: Vec<_> = events
        .iter()
        .filter(|event| event["type"] == "response.output_item.done")
        .map(|event| event["item"].clone())
        .collect();
    assert_eq!(reply.history, finished);
    assert_eq!(reply.history[0]["encrypted_content"], "sealed");
}

#[test]
fn an_openai_stream_without_its_last_event_or_reported_as_failed_is_refused() {
    let events = openai_events();
    let feed = |events: &[Value]| {
        let mut stream = streaming::Stream::new(Provider::OpenAi);
        for event in events {
            stream.push(format!("data: {event}\n\n").as_bytes(), &mut |_| {})?;
        }
        stream.finish()
    };
    assert!(feed(&events).is_ok());
    assert!(feed(&events[..events.len() - 1])
        .unwrap_err()
        .contains("ended before completion"));
    for failed in [
        json!({"type":"response.failed","response":{"status":"failed","error":{"message":"secret"}}}),
        json!({"type":"error","code":"server_error","message":"secret"}),
    ] {
        let error = feed(&[events[4].clone(), failed]).unwrap_err();
        assert!(error.contains("streaming error"), "{error}");
        assert!(!error.contains("secret"), "{error}");
    }
}

#[test]
fn anthropic_stream_retains_thinking_signatures_and_partial_tool_json() {
    let (reply, text) = assemble(
        Provider::Anthropic,
        &[
            json!({"type":"message_start","message":{"usage":{"input_tokens":10}}}),
            json!({"type":"content_block_start","index":0,"content_block":{"type":"thinking","thinking":"","signature":""}}),
            json!({"type":"content_block_delta","index":0,"delta":{"type":"thinking_delta","thinking":"private"}}),
            json!({"type":"content_block_delta","index":0,"delta":{"type":"signature_delta","signature":"signed"}}),
            json!({"type":"content_block_start","index":1,"content_block":{"type":"text","text":""}}),
            json!({"type":"content_block_delta","index":1,"delta":{"type":"text_delta","text":"Reading"}}),
            json!({"type":"content_block_start","index":2,"content_block":{"type":"tool_use","id":"call","name":"project_read","input":{}}}),
            json!({"type":"content_block_delta","index":2,"delta":{"type":"input_json_delta","partial_json":"{\"path\":"}}),
            json!({"type":"content_block_delta","index":2,"delta":{"type":"input_json_delta","partial_json":"\"paper.tex\"}"}}),
            json!({"type":"message_delta","delta":{"stop_reason":"tool_use"},"usage":{"output_tokens":20}}),
            json!({"type":"message_stop"}),
        ],
        false,
    );
    assert_eq!(text, "Reading");
    assert_eq!(reply.text, text);
    assert_eq!(reply.history[0]["content"][0]["signature"], "signed");
    assert_eq!(reply.calls[0].arguments["path"], "paper.tex");
    assert_eq!(reply.usage, json!({"input_tokens":10,"output_tokens":20}));
}

#[test]
fn a_tool_without_arguments_keeps_its_empty_input_on_every_stream() {
    let (reply, _) = assemble(
        Provider::Anthropic,
        &[
            json!({"type":"message_start","message":{"usage":{}}}),
            json!({"type":"content_block_start","index":0,"content_block":{"type":"tool_use","id":"call","name":"project_files","input":{}}}),
            json!({"type":"content_block_delta","index":0,"delta":{"type":"input_json_delta","partial_json":""}}),
            json!({"type":"content_block_stop","index":0}),
            json!({"type":"message_delta","delta":{"stop_reason":"tool_use"},"usage":{}}),
            json!({"type":"message_stop"}),
        ],
        false,
    );
    assert_eq!(reply.calls[0].name, "project_files");
    assert_eq!(reply.calls[0].arguments, json!({}));
    for arguments in ["", "  "] {
        let (reply, _) = assemble(
            Provider::Local,
            &[
                json!({"choices":[{"index":0,"delta":{"tool_calls":[{"index":0,"id":"call","type":"function","function":{"name":"project_files","arguments":arguments}}]},"finish_reason":"tool_calls"}]}),
            ],
            true,
        );
        assert_eq!(reply.calls[0].arguments, json!({}));
    }
}

#[test]
fn a_reply_cut_off_inside_tool_arguments_keeps_its_text_and_loses_its_call() {
    let (reply, text) = assemble(
        Provider::Anthropic,
        &[
            json!({"type":"content_block_start","index":0,"content_block":{"type":"text","text":""}}),
            json!({"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"Partial"}}),
            json!({"type":"content_block_start","index":1,"content_block":{"type":"tool_use","id":"call","name":"project_read","input":{}}}),
            json!({"type":"content_block_delta","index":1,"delta":{"type":"input_json_delta","partial_json":"{\"pa"}}),
            json!({"type":"message_delta","delta":{"stop_reason":"max_tokens"},"usage":{}}),
            json!({"type":"message_stop"}),
        ],
        false,
    );
    assert_eq!(text, "Partial");
    assert_eq!(reply.text, "Partial");
    assert!(reply.truncated);
    assert!(reply.calls.is_empty());
}

#[test]
fn gemini_stream_preserves_each_signed_part_without_showing_thoughts() {
    let (reply, text) = assemble(
        Provider::Google,
        &[
            json!({"candidates":[{"content":{"parts":[{"thought":true,"text":"private","thoughtSignature":"one"}]}}]}),
            json!({"candidates":[{"content":{"parts":[{"text":"Reading"},{"functionCall":{"name":"project_read","args":{"path":"paper.tex"}},"thoughtSignature":"two"}]},"finishReason":"STOP"}],"usageMetadata":{"totalTokenCount":9}}),
        ],
        false,
    );
    assert_eq!(text, "Reading");
    assert_eq!(reply.text, text);
    assert_eq!(reply.history[0]["parts"][2]["thoughtSignature"], "two");
    assert_eq!(reply.calls.len(), 1);
}

#[test]
fn incomplete_or_failed_streams_never_yield_executable_calls() {
    for provider in [
        Provider::OpenAi,
        Provider::Anthropic,
        Provider::Google,
        Provider::Local,
    ] {
        let mut stream = streaming::Stream::new(provider);
        assert!(stream
            .push(
                b"data: {\"error\":{\"message\":\"secret\"}}\n\n",
                &mut |_| {}
            )
            .unwrap_err()
            .find("secret")
            .is_none());
        let mut stream = streaming::Stream::new(provider);
        stream.push(b"data: {", &mut |_| {}).unwrap();
        assert!(stream.finish().is_err());
    }
    let mut stream = streaming::Stream::new(Provider::Local);
    stream
        .push(
            b"data: {\"choices\":[{\"delta\":{\"content\":\"partial\"}}]}\n\n",
            &mut |_| {},
        )
        .unwrap();
    assert!(stream.finish().is_err());
    let mut stream = streaming::Stream::new(Provider::Local);
    assert!(stream
        .push(
            b"data: {\"choices\":[{\"delta\":{\"tool_calls\":[{\"index\":999999}]}}]}\n\n",
            &mut |_| {}
        )
        .is_err());
}

#[test]
fn streamed_refusal_is_a_visible_terminal_response() {
    let (reply, text) = assemble(
        Provider::Local,
        &[
            json!({"choices":[{"index":0,"delta":{"refusal":"Cannot help with that request."},"finish_reason":"stop"}]}),
        ],
        true,
    );
    assert_eq!(reply.text, text);
    assert_eq!(text, "Cannot help with that request.");
    let item =
        json!({"type":"message","role":"assistant","content":[{"type":"refusal","refusal":text}]});
    let (reply, text) = assemble(
        Provider::OpenAi,
        &[
            json!({"type":"response.refusal.delta","output_index":0,"delta":"Cannot help with that request."}),
            json!({"type":"response.completed","response":{"status":"completed","output":[item]}}),
        ],
        false,
    );
    assert_eq!(reply.text, text);
    assert_eq!(text, "Cannot help with that request.");
}

#[test]
fn a_long_stream_of_small_deltas_is_limited_by_its_reply_not_its_framing() {
    // Each event's envelope is far larger than its one-character delta, so the
    // wire passes 8 MiB while the reply stays a few KB.
    let pad = "x".repeat(1_000);
    let event = format!(
        "data: {}\n\n",
        json!({"id":pad,"choices":[{"index":0,"delta":{"content":"a"}}]})
    );
    let mut stream = streaming::Stream::new(Provider::Local);
    let mut wire = 0;
    let mut text = String::new();
    while wire <= 9 * 1024 * 1024 {
        stream
            .push(event.as_bytes(), &mut |delta| text.push_str(delta))
            .unwrap();
        wire += event.len();
    }
    let stop = json!({"choices":[{"index":0,"delta":{},"finish_reason":"stop"}]});
    let end = format!("data: {stop}\n\ndata: [DONE]\n\n");
    stream.push(end.as_bytes(), &mut |_| {}).unwrap();
    let reply = wire::parse(Provider::Local, stream.finish().unwrap()).unwrap();
    assert_eq!(reply.text.len(), text.len());
    assert!(text.len() > 8_000);
}

#[test]
fn a_streamed_reply_or_event_past_its_cap_is_refused() {
    let chunk = "a".repeat(1024 * 1024);
    let event = format!(
        "data: {}\n\n",
        json!({"choices":[{"index":0,"delta":{"content":chunk}}]})
    );
    let mut stream = streaming::Stream::new(Provider::Local);
    let failed = (0..5).find_map(|_| stream.push(event.as_bytes(), &mut |_| {}).err());
    assert_eq!(failed.as_deref(), Some("The model reply exceeded 4 MB"));
    let mut stream = streaming::Stream::new(Provider::Local);
    let line = format!("data: {}", "a".repeat(9 * 1024 * 1024));
    assert_eq!(
        stream.push(line.as_bytes(), &mut |_| {}).unwrap_err(),
        "A model stream event exceeded 8 MB"
    );
}

/// One paid conversation turn over the stream, with a tool result that holds an
/// image. The review step's live check describes the settings.
#[tokio::test]
#[ignore = "Calls OpenAI with OPENAI_API_KEY, or the server you name"]
async fn live_conversation_reads_a_tool_result_and_its_image() {
    let (endpoint, key, model) = crate::pipeline::api_openai::tests::live_target();
    let mut conn = super::tests::connection(Provider::OpenAi);
    (conn.endpoint, conn.key, conn.model) = (endpoint, key, model);
    conn.effort = Some("low".into());
    let instructions = "You check papers. Use page_view to see a page.";
    let specs = [
        json!({"name":"page_view","description":"Returns a page's text and its image.",
        "inputSchema":{"type":"object","properties":{"page":{"type":"integer"}},"required":["page"],"additionalProperties":false}}),
    ];
    // A plain red square.
    let image = "iVBORw0KGgoAAAANSUhEUgAAAEAAAABACAIAAAAlC+aJAAAAT0lEQVR42u3PQQkAAAgEsAtx/ZMZxgi+hcEKLNO+FgEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQGBywKqxUDxqh7TUQAAAABJRU5ErkJggg==";
    let client = wire::client().unwrap();
    let mut messages = wire::initial(
        Provider::OpenAi,
        instructions,
        "View page 7. Then say its reference code and the color that fills its image.",
    );
    let mut called = 0;
    for _ in 0..4 {
        wire::make_room(&conn, instructions, &mut messages, &specs);
        let mut body = wire::body(&conn, instructions, &messages, &specs);
        let mut streamed = String::new();
        let value = drive::model_call(
            &client,
            &conn,
            &mut body,
            &mut 0,
            Some(&mut |text| streamed.push_str(text)),
        )
        .await
        .unwrap();
        let reply = wire::parse(Provider::OpenAi, value).unwrap();
        println!("reply: {:?} usage: {}", reply.text, reply.usage);
        assert_eq!(reply.text, streamed);
        assert!(reply.usage["input_tokens"].as_u64().unwrap() > 0);
        if reply.calls.is_empty() {
            assert!(called > 0, "answered without the tool");
            assert!(reply.text.contains("QX-4173"), "{}", reply.text);
            assert!(reply.text.to_lowercase().contains("red"), "{}", reply.text);
            return;
        }
        called += reply.calls.len();
        assert_eq!(reply.calls[0].name, "page_view");
        assert_eq!(reply.calls[0].arguments["page"], 7);
        let result = json!({"success":true,"contentItems":[
            {"type":"inputText","text":"Reference code: QX-4173"},
            {"type":"inputImage","imageUrl":format!("data:image/png;base64,{image}")}]});
        messages.extend(reply.history);
        messages.extend(wire::tool_results(
            Provider::OpenAi,
            reply
                .calls
                .iter()
                .map(|call| (call, result.clone()))
                .collect(),
        ));
    }
    panic!("no answer after four replies");
}
