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
fn openai_and_local_stream_text_tools_and_final_usage() {
    for provider in [Provider::OpenAi, Provider::Local] {
        let (reply, text) = assemble(
            provider,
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
    assert_eq!(reply.message["content"][0]["signature"], "signed");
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
    assert_eq!(reply.message["parts"][2]["thoughtSignature"], "two");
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
        Provider::OpenAi,
        &[
            json!({"choices":[{"index":0,"delta":{"refusal":"Cannot help with that request."},"finish_reason":"stop"}]}),
        ],
        true,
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
    let mut stream = streaming::Stream::new(Provider::OpenAi);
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
    let reply = wire::parse(Provider::OpenAi, stream.finish().unwrap()).unwrap();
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
