//! A model passes only what it shows it can do.
use super::*;
use crate::local_models::server::tests::serve;

/// A server whose model does well, or answers everything with chatter.
async fn checked(good: bool) -> Checked {
    let (url, _) = serve(move |path, body| {
        if path != "/v1/chat/completions" {
            return (404, "text/plain", String::new());
        }
        let asked = body["messages"].to_string();
        let message = if !good {
            json!({"content":"I can help with that!"})
        } else if asked.contains("Observations: 21,907") {
            json!({"content":"The sample size is 21,907."})
        } else if body["tools"].is_array() {
            json!({"tool_calls":[{"id":"c1","type":"function","function":{"name":"read_table","arguments":"{\"number\":3}"}}]})
        } else if body["response_format"].is_object() {
            json!({"content":"{\"severity\":\"major\",\"note\":\"The sample sizes differ.\"}"})
        } else {
            json!({"content":"It covers 48,213 students."})
        };
        let finish = if message["tool_calls"].is_array() {
            "tool_calls"
        } else {
            "stop"
        };
        let mut message = message;
        message["role"] = json!("assistant");
        let tokens = asked.len() / 3;
        let answer = json!({"choices":[{"finish_reason":finish,"message":message}],
            "usage":{"prompt_tokens":tokens,"completion_tokens":9}});
        (200, "application/json", answer.to_string())
    });
    let settings = Settings {
        local_base_url: url,
        ..Default::default()
    };
    run(&settings, "m").await.unwrap()
}

#[tokio::test]
async fn a_model_passes_only_what_it_shows_it_can_do() {
    let good = checked(true).await;
    assert!(
        good.finds && good.uses_tools && good.keeps_format,
        "{good:?}"
    );
    let poor = checked(false).await;
    assert!(!poor.finds && !poor.uses_tools && !poor.keeps_format);
}
