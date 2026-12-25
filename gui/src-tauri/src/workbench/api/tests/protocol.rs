//! Each provider's format: answers, tool calls, refusals and errors.
use super::*;

#[test]
fn every_api_projects_one_structured_final_answer_after_tool_commentary() {
    let answer = r#"{"summary":"The calibrated result"}"#;
    for provider in [
        Provider::OpenAi,
        Provider::Local,
        Provider::Anthropic,
        Provider::Google,
    ] {
        let temp = tempfile::tempdir().unwrap();
        let store = Store::open_at(temp.path()).unwrap();
        let session = store
            .create_session(super::super::super::store::CreateSessionRequest {
                workspace_id: None,
                title: "API answer".into(),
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
        let (progress, final_reply) = match provider {
            Provider::Anthropic => (
                json!({"stop_reason":"tool_use","content":[{"type":"text","text":"Checking the source"},{"type":"tool_use","id":"call","name":"project_read","input":{"path":"paper.tex"}}]}),
                json!({"stop_reason":"end_turn","content":[{"type":"text","text":answer}]}),
            ),
            Provider::Google => (
                json!({"candidates":[{"finishReason":"STOP","content":{"parts":[{"text":"Checking the source"},{"functionCall":{"name":"project_read","args":{"path":"paper.tex"}}}]}}]}),
                json!({"candidates":[{"finishReason":"STOP","content":{"parts":[{"text":answer}]}}]}),
            ),
            Provider::OpenAi => (
                json!({"status":"completed","output":[
                    {"type":"message","role":"assistant","phase":"commentary","content":[{"type":"output_text","text":"Checking the source"}]},
                    {"type":"function_call","call_id":"call","name":"project_read","arguments":"{\"path\":\"paper.tex\"}"}]}),
                json!({"status":"completed","output":[
                    {"type":"message","role":"assistant","phase":"final_answer","content":[{"type":"output_text","text":answer}]}]}),
            ),
            Provider::Local => (
                json!({"choices":[{"finish_reason":"tool_calls","message":{"role":"assistant","content":"Checking the source","tool_calls":[{"id":"call","type":"function","function":{"name":"project_read","arguments":"{\"path\":\"paper.tex\"}"}}]}}]}),
                json!({"choices":[{"finish_reason":"stop","message":{"role":"assistant","content":answer}}]}),
            ),
        };
        for (round, response) in [progress, final_reply].into_iter().enumerate() {
            let reply = wire::parse(provider, response).unwrap();
            let event = turn.reply_event(round, &reply, false);
            store.project_event(&bound.id, &event).unwrap();
            store.project_event(&bound.id, &event).unwrap(); // reconnect replay
        }
        let outcome = super::super::super::tasks::outcome(&store, &session, "submission")
            .unwrap()
            .unwrap();
        assert!(outcome["text"]
            .as_str()
            .unwrap()
            .contains("Checking the source"));
        assert_eq!(outcome["finalText"], answer);
        assert_eq!(
            serde_json::from_str::<Value>(outcome["finalText"].as_str().unwrap()).unwrap()
                ["summary"],
            "The calibrated result"
        );
        assert_eq!(
            store.conversation_snapshot(&session).unwrap().items.len(),
            2
        );
    }
}

#[test]
fn all_protocols_preserve_tool_calls_and_feed_results_back() {
    let fixtures = [
        (
            Provider::OpenAi,
            json!({"status":"completed","output":[
                {"type":"reasoning","id":"rs","summary":[],"encrypted_content":"opaque-thinking"},
                {"type":"function_call","id":"fc","call_id":"call-1","name":"project_read","arguments":"{\"path\":\"paper.tex\"}"}],
                "usage":{"input_tokens":17,"output_tokens":3}}),
        ),
        (
            Provider::Local,
            json!({"choices":[{"finish_reason":"tool_calls","message":{"role":"assistant","content":"Reading","tool_calls":[{"id":"call-1","type":"function","function":{"name":"project_read","arguments":"{\"path\":\"paper.tex\"}"}}]}}]}),
        ),
        (
            Provider::Anthropic,
            json!({"stop_reason":"tool_use","content":[{"type":"text","text":"Reading"},{"type":"tool_use","id":"call-1","name":"project_read","input":{"path":"paper.tex"}}],"usage":{"input_tokens":17}}),
        ),
        (
            Provider::Google,
            json!({"candidates":[{"finishReason":"STOP","content":{"role":"model","parts":[{"thought":true,"text":"private"},{"text":"Reading"},{"functionCall":{"name":"project_read","args":{"path":"paper.tex"}},"thoughtSignature":"opaque-signature"}]}}],"usageMetadata":{"totalTokenCount":17}}),
        ),
    ];
    for (provider, response) in fixtures {
        let reply = wire::parse(provider, response).unwrap();
        assert!(!reply.text.contains("private"));
        assert_eq!(reply.calls.len(), 1);
        assert_eq!(reply.calls[0].arguments["path"], "paper.tex");
        let result =
            json!({"success":true,"contentItems":[{"type":"inputText","text":"paper contents"}]});
        let mut messages = wire::initial(provider, "instructions", "question");
        messages.extend(reply.history.clone());
        messages.extend(wire::tool_results(
            provider,
            vec![(&reply.calls[0], result)],
        ));
        let body = wire::body(&connection(provider), "instructions", &messages, &[]);
        assert!(body.to_string().contains("paper contents"));
        if provider == Provider::Google {
            assert!(body.to_string().contains("opaque-signature"));
        }
        if provider == Provider::Anthropic {
            assert_eq!(body["messages"][2]["content"][0]["tool_use_id"], "call-1");
        }
        if provider == Provider::Local {
            assert_eq!(body["messages"][3]["tool_call_id"], "call-1");
        }
        if provider == Provider::OpenAi {
            assert_eq!(body["store"], false);
            assert_eq!(body["input"][0]["role"], "developer");
            assert_eq!(body["input"][2]["encrypted_content"], "opaque-thinking");
            assert_eq!(body["input"][3]["type"], "function_call");
            assert_eq!(body["input"][4]["type"], "function_call_output");
            assert_eq!(body["input"][4]["call_id"], "call-1");
        }
    }
}

#[test]
fn incomplete_empty_and_malformed_responses_fail_before_tools() {
    for response in [
        json!({}),
        json!({"choices":[{"finish_reason":"stop","message":{"role":"assistant","content":""}}]}),
        json!({"choices":[{"finish_reason":"tool_calls","message":{"role":"assistant","tool_calls":[{"id":"1","type":"function","function":{"name":"project_read","arguments":"[]"}}]}}]}),
    ] {
        assert!(wire::parse(Provider::Local, response).is_err());
    }
    for response in [
        json!({}),
        json!({"status":"completed","output":[]}),
        json!({"status":"completed","output":[{"type":"function_call","call_id":"1","name":"project_read","arguments":"[]"}]}),
        json!({"status":"completed","output":[{"type":"function_call","call_id":"1","name":"project_read","arguments":"{"}]}),
        json!({"status":"failed","error":{"code":"server_error","message":"secret"},"output":[]}),
    ] {
        let error = wire::parse(Provider::OpenAi, response).err().unwrap();
        assert!(!error.contains("secret"), "{error}");
    }
}

#[test]
fn refusals_and_content_blocks_stay_errors_and_are_not_called_length_stops() {
    for (provider, response) in [
        (
            Provider::OpenAi,
            json!({"status":"incomplete","incomplete_details":{"reason":"content_filter"},"output":[{"type":"message","content":[{"type":"output_text","text":"partial"}]}]}),
        ),
        (
            Provider::Local,
            json!({"choices":[{"finish_reason":"content_filter","message":{"role":"assistant","content":"partial"}}]}),
        ),
        (
            Provider::Google,
            json!({"candidates":[{"finishReason":"SAFETY","content":{"parts":[{"text":"partial"}]}}]}),
        ),
        (
            Provider::Anthropic,
            json!({"stop_reason":"refusal","content":[{"type":"text","text":"partial"}]}),
        ),
    ] {
        let error = wire::parse(provider, response).err().unwrap();
        assert!(error.contains("blocked"), "{error}");
        assert!(!error.contains("length limit"), "{error}");
    }
}
