use super::*;

fn thinking_model(window: Option<u64>) -> LocalServer {
    LocalServer {
        ollama: true,
        window,
        requested_window: window,
        thinks: Some(true),
        ..Default::default()
    }
}

fn format() -> Value {
    json!({"type":"json_schema","json_schema":{"name":"a","strict":true,"schema":{"type":"object"}}})
}

#[test]
fn a_request_never_lets_ollama_cut_text() {
    let chat = json!({"model":"qwen3.6","messages":[{"role":"user","content":"Hi"}]});
    let body = request(&chat, &thinking_model(None), true);
    assert_eq!(body["truncate"], false);
    assert_eq!(body["shift"], false);
    assert_eq!(body["stream"], true);
    // Nothing is asked of a model or window the researcher left alone.
    for absent in ["options", "think", "format", "tools"] {
        assert!(body.get(absent).is_none(), "{absent}");
    }
    let mut limited = chat.clone();
    limited["max_completion_tokens"] = json!(900);
    let body = request(&limited, &thinking_model(Some(65_536)), false);
    assert_eq!(body["options"], json!({"num_ctx":65_536,"num_predict":900}));
}

#[test]
fn messages_keep_their_text_tools_and_images() {
    let chat = json!({"model":"m","messages":[
        {"role":"system","content":"Be brief."},
        {"role":"user","content":[{"type":"text","text":"PAPER"},{"type":"text","text":"TASK"}]},
        {"role":"assistant","content":null,"reasoning":"I should read.","tool_calls":[
            {"id":"call_1","type":"function","function":{"name":"Read","arguments":"{\"path\":\"a.md\"}"}}]},
        {"role":"tool","tool_call_id":"call_1","content":"text of a.md"},
        {"role":"user","content":[{"type":"image_url","image_url":{"url":"data:image/png;base64,QUJD"}}]}
    ]});
    let sent = request(&chat, &thinking_model(None), false);
    assert_eq!(
        sent["messages"],
        json!([
            {"role":"system","content":"Be brief."},
            {"role":"user","content":"PAPER"},
            {"role":"user","content":"TASK"},
            {"role":"assistant","content":"","thinking":"I should read.","tool_calls":[
                {"id":"call_1","function":{"name":"Read","arguments":{"path":"a.md"}}}]},
            {"role":"tool","content":"text of a.md","tool_call_id":"call_1","tool_name":"Read"},
            {"role":"user","content":"","images":["QUJD"]}
        ])
    );
}

#[test]
fn tools_turned_off_are_left_out_and_a_format_gets_its_thinking() {
    let mut chat =
        json!({"model":"m","messages":[],"tools":[{"type":"function"}],"reasoning_effort":"none"});
    let body = request(&chat, &thinking_model(None), false);
    assert!(body["tools"].is_array());
    assert_eq!(body["think"], false);
    chat["tool_choice"] = json!("none");
    chat["response_format"] = format();
    let body = request(&chat, &thinking_model(None), false);
    assert!(body.get("tools").is_none());
    assert_eq!(body["format"], json!({"type":"object"}));
    // Ollama ignores a format when a model that can think doesn't.
    assert_eq!(body["think"], true);
    let plain = LocalServer {
        thinks: Some(false),
        ..thinking_model(None)
    };
    assert!(request(&chat, &plain, false).get("think").is_none());
    for (level, sent) in [("minimal", "low"), ("medium", "medium"), ("xhigh", "high")] {
        let chat = json!({"model":"m","messages":[],"reasoning_effort":level});
        assert_eq!(request(&chat, &thinking_model(None), false)["think"], sent);
    }
}

#[test]
fn a_streamed_reply_is_the_same_however_it_arrives() {
    let lines = [
        json!({"message":{"role":"assistant","content":"","thinking":"Look it up."},"done":false}),
        json!({"message":{"role":"assistant","content":"Reading 日本"},"done":false}),
        json!({"message":{"role":"assistant","content":"語."},"done":false}),
        json!({"message":{"role":"assistant","content":"","tool_calls":[
            {"id":"call_1","function":{"index":0,"name":"Read","arguments":{"path":"a.md"}}},
            {"function":{"index":1,"name":"Read","arguments":{}}}]},"done":false}),
        json!({"message":{"role":"assistant","content":""},"done":true,"done_reason":"stop","prompt_eval_count":17,"eval_count":9}),
    ];
    let bytes = lines.map(|line| format!("{line}\n")).concat().into_bytes();
    for size in [1, 7, bytes.len()] {
        let mut stream = Stream::default();
        let mut shown = String::new();
        for chunk in bytes.chunks(size) {
            stream
                .push(chunk, &mut |text| shown.push_str(text))
                .unwrap();
        }
        let reply = stream.finish().unwrap();
        assert_eq!(shown, "Reading 日本語.");
        let choice = &reply["choices"][0];
        assert_eq!(choice["finish_reason"], "tool_calls");
        assert_eq!(choice["message"]["content"], "Reading 日本語.");
        assert_eq!(choice["message"]["reasoning"], "Look it up.");
        assert_eq!(
            choice["message"]["tool_calls"][0]["function"]["arguments"],
            r#"{"path":"a.md"}"#
        );
        let made = choice["message"]["tool_calls"][1]["id"].as_str().unwrap();
        assert!(made.starts_with("pipeline-call-"), "{made}");
        assert_eq!(
            reply["usage"],
            json!({"prompt_tokens":17,"completion_tokens":9})
        );
    }
}

#[test]
fn unfinished_failed_and_cut_off_replies_are_told_apart() {
    let part = br#"{"message":{"role":"assistant","content":"Half"},"done":false}"#;
    assert!(reply(part).unwrap_err().contains("ended before completion"));
    let failed = b"{\"error\":\"the model failed\"}\n";
    assert!(reply(failed).unwrap_err().contains("streaming error"));
    let cut =
        br#"{"message":{"role":"assistant","content":"Half"},"done":true,"done_reason":"length"}"#;
    let cut = reply(cut).unwrap();
    assert_eq!(cut["choices"][0]["finish_reason"], "length");
    assert!(cut.get("usage").is_none());
}

#[test]
fn an_error_is_given_in_its_own_words() {
    let nested = br#"{"error":"{\"error\":{\"code\":400,\"message\":\"request (17173 tokens) exceeds the available context size (8192 tokens), try increasing it\"}}"}"#;
    let plain = br#"{"error":"\"gemma3\" does not support thinking"}"#;
    for (bytes, words) in [
        (&nested[..], "request (17173 tokens) exceeds the available context size (8192 tokens), try increasing it"),
        (plain, "\"gemma3\" does not support thinking"),
    ] {
        let error: Value = serde_json::from_slice(&super::error(bytes)).unwrap();
        assert_eq!(error["error"]["message"], words);
    }
    assert_eq!(super::error(b"not json"), b"not json");
}
