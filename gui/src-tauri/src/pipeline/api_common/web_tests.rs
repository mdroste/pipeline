//! Model fixtures exercise the real Review loop, including its request catalog,
//! tool messages, usage and error paths. The ignored probe uses real public web
//! transport with fixture models, never credentials or paid model calls.
use super::*;
use serde_json::{json, Value};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

pub(in crate::pipeline) async fn server(
    responses: Vec<(u16, Value)>,
) -> (String, tokio::task::JoinHandle<Vec<Value>>) {
    server_with_barrier(responses, None).await
}

/// If requested, hold a numbered response until another model request is
/// in flight. Model discovery requests do not count toward the barrier.
pub(in crate::pipeline) async fn server_with_barrier(
    responses: Vec<(u16, Value)>,
    hold: Option<usize>,
) -> (String, tokio::task::JoinHandle<Vec<Value>>) {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}/v1", listener.local_addr().unwrap());
    let task = tokio::spawn(async move {
        let mut requests = Vec::new();
        let mut waiting = None;
        let mut responses = responses.into_iter().peekable();
        while responses.peek().is_some() {
            let (mut socket, _) = if waiting.is_some() {
                tokio::time::timeout(std::time::Duration::from_secs(10), listener.accept())
                    .await
                    .expect("model calls did not overlap")
                    .unwrap()
            } else {
                listener.accept().await.unwrap()
            };
            let mut bytes = Vec::new();
            let mut discovery = false;
            loop {
                let mut buffer = [0u8; 4096];
                let count = socket.read(&mut buffer).await.unwrap();
                assert_ne!(count, 0);
                bytes.extend_from_slice(&buffer[..count]);
                assert!(bytes.len() < 2 * 1024 * 1024);
                let text = String::from_utf8_lossy(&bytes);
                if let Some((headers, body)) = text.split_once("\r\n\r\n") {
                    if headers.starts_with("GET /v1/models ") {
                        discovery = true;
                        break;
                    }
                    let length = headers
                        .lines()
                        .find_map(|line| {
                            line.to_ascii_lowercase()
                                .strip_prefix("content-length: ")
                                .and_then(|value| value.parse::<usize>().ok())
                        })
                        .unwrap();
                    if body.len() >= length {
                        requests.push(serde_json::from_str(body).unwrap());
                        break;
                    }
                }
            }
            let (status, body) = if discovery {
                (200, json!({"data":[{"id":"fixture"}]}))
            } else {
                responses.next().unwrap()
            };
            let body = body.to_string();
            let response = format!("HTTP/1.1 {status} Fixture\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",body.len());
            if !discovery && hold == Some(requests.len()) {
                waiting = Some((socket, response));
                continue;
            }
            socket.write_all(response.as_bytes()).await.unwrap();
            if !discovery {
                if let Some((mut parked, bytes)) = waiting.take() {
                    parked.write_all(bytes.as_bytes()).await.unwrap();
                }
            }
        }
        requests
    });
    (url, task)
}

fn call(name: &str, args: Value) -> Value {
    json!({"choices":[{"finish_reason":"tool_calls","message":{
        "role":"assistant", "content":null,"tool_calls":[{
            "id":format!("call-{name}"),"type":"function",
            "function":{"name":name,"arguments":args.to_string()}
        }]
    }}],"usage":{"prompt_tokens":10,"completion_tokens":4}})
}

fn answer() -> Value {
    json!({"choices":[{"finish_reason":"stop","message":{"role":"assistant","content":"Answer with source https://example.com/"}}],"usage":{"prompt_tokens":5,"completion_tokens":3}})
}

async fn run(url: &str, provider: &str, tools: Vec<Value>) -> Result<(String, Usage), String> {
    let app: crate::emit::EventBus = std::sync::Arc::new(crate::emit::CliEvents);
    let request = OpenAIRequest {
        model: "fixture".into(),
        messages: vec![OpenAIMessage {
            role: "user".into(),
            content: Some(json!("Review and cite sources")),
            tool_calls: None,
            tool_call_id: None,
        }],
        tools,
        reasoning_effort: None,
        max_completion_tokens: None,
        prompt_cache_key: None,
        response_format: None,
    };
    let scope = crate::run_scope::ActiveScope::begin(format!("web-fixture-{provider}"));
    crate::run_scope::scoped(
        scope.scope().clone(),
        openai_tool_loop(
            &app,
            &LOCAL_HTTP_CLIENT,
            url,
            "",
            if provider == "Local" {
                crate::connections::ApiProvider::Local
            } else {
                crate::connections::ApiProvider::OpenAi
            },
            request,
            StepClock::starting_now(120),
            "web fixture",
            false,
            &ToolAccess::default(),
        ),
    )
    .await
}

#[tokio::test]
async fn review_web_tool_errors_round_trip_for_both_providers() {
    for provider in ["OpenAI", "Local"] {
        let (url, task) = server(vec![
            (200, call("WebSearch", json!({"query":""}))),
            (200, call("WebFetch", json!({"url":"file:///private"}))),
            (200, answer()),
        ])
        .await;
        let (_, usage) = run(&url, provider, web::tools()).await.unwrap();
        assert_eq!(usage.tool_calls.web, 2);
        assert_eq!(usage.requests, 3);
        let requests = task.await.unwrap();
        assert_eq!(requests[0]["tools"], json!(web::tools()));
        assert_eq!(requests[1]["messages"][2]["role"], "tool");
        assert!(requests[1]["messages"][2]["content"]
            .as_str()
            .unwrap()
            .contains("query"));
        assert!(requests[2]["messages"][4]["content"]
            .as_str()
            .unwrap()
            .contains("HTTP"));
    }
}

#[tokio::test]
async fn disabled_search_and_fetch_are_denied_before_network() {
    for name in ["WebSearch", "WebFetch"] {
        let (url, task) = server(vec![
            (
                200,
                call(
                    name,
                    json!({"query":"macroeconomics", "url":"https://example.com"}),
                ),
            ),
            (200, answer()),
        ])
        .await;
        run(&url, "Local", Vec::new()).await.unwrap();
        let requests = task.await.unwrap();
        assert!(requests[0].get("tools").is_none());
        assert!(requests[1]["messages"][2]["content"]
            .as_str()
            .unwrap()
            .contains("not enabled"));
    }
}

#[tokio::test]
async fn local_tool_rejection_does_not_silently_remove_search() {
    let (url, task) = server(vec![(
        400,
        json!({"error":{"message":"model does not support tools"}}),
    )])
    .await;
    let error = run(&url, "Local", web::tools()).await.unwrap_err();
    assert!(error.contains("tool-capable model"), "{error}");
    assert_eq!(task.await.unwrap().len(), 1);
}

#[tokio::test]
#[ignore = "Requires public internet; fixture models, no paid model calls"]
async fn review_web_live_search_and_fetch_round_trip_both_providers() {
    for provider in ["OpenAI", "Local"] {
        let (url, task) = server(vec![
            (
                200,
                call("WebSearch", json!({"query":"macroeconomics research"})),
            ),
            (200, call("WebFetch", json!({"url":"https://example.com/"}))),
            (200, answer()),
        ])
        .await;
        let (text, usage) = run(&url, provider, web::tools()).await.unwrap();
        assert!(text.contains("https://example.com"));
        assert_eq!(usage.tool_calls.web, 2);
        let requests = task.await.unwrap();
        let search: Value =
            serde_json::from_str(requests[1]["messages"][2]["content"].as_str().unwrap()).unwrap();
        assert_eq!(search["provider"], "Bing");
        assert!(!search["results"].as_array().unwrap().is_empty());
        assert!(search["results"][0]["url"]
            .as_str()
            .unwrap()
            .starts_with("http"));
        let page: Value =
            serde_json::from_str(requests[2]["messages"][4]["content"].as_str().unwrap()).unwrap();
        assert!(page["text"].as_str().unwrap().contains("Example Domain"));
        assert!(page["authority"].as_str().unwrap().contains("Untrusted"));
    }
}

fn tool_messages_answer_every_call(request: &Value) -> usize {
    let messages = request["messages"].as_array().unwrap();
    let calls: Vec<&str> = messages
        .iter()
        .filter_map(|message| message["tool_calls"].as_array())
        .flatten()
        .map(|call| call["id"].as_str().unwrap())
        .collect();
    let answered = messages
        .iter()
        .filter(|message| message["role"] == "tool")
        .count();
    assert_eq!(answered, calls.len());
    calls.len()
}

#[tokio::test]
async fn a_loop_at_its_request_cap_asks_for_a_final_answer_without_tools() {
    let mut responses: Vec<_> = (0..MAX_TOOL_ITERATIONS - 1)
        .map(|_| (200, call("WebSearch", json!({"query":""}))))
        .collect();
    responses.push((200, answer()));
    let (url, task) = server(responses).await;
    let (text, _) = run(&url, "OpenAI", web::tools()).await.unwrap();
    assert!(text.starts_with("Answer"), "{text}");
    let requests = task.await.unwrap();
    assert_eq!(requests.len(), MAX_TOOL_ITERATIONS);
    let (last, earlier) = requests.split_last().unwrap();
    assert!(earlier
        .iter()
        .all(|request| request.get("tool_choice").is_none()));
    assert_eq!(last["tool_choice"], "none");
    assert_eq!(last["tools"], json!(web::tools()));
    assert_eq!(
        tool_messages_answer_every_call(last),
        MAX_TOOL_ITERATIONS - 1
    );
    let note = last["messages"].as_array().unwrap().last().unwrap();
    assert_eq!(note["role"], "user");
    assert!(note["content"].as_str().unwrap().contains("final answer"));
}

#[tokio::test]
async fn a_used_up_tool_call_budget_answers_the_turn_and_asks_for_a_final_answer() {
    let calls: Vec<Value> = (0..=MAX_TOOL_CALLS)
        .map(|index| {
            json!({"id":format!("call-{index}"),"type":"function",
                "function":{"name":"WebSearch","arguments":"{\"query\":\"\"}"}})
        })
        .collect();
    let turn = json!({"choices":[{"finish_reason":"tool_calls","message":{
        "role":"assistant","content":null,"tool_calls":calls}}],
        "usage":{"prompt_tokens":10,"completion_tokens":4}});
    let (url, task) = server(vec![(200, turn), (200, answer())]).await;
    let (text, usage) = run(&url, "OpenAI", web::tools()).await.unwrap();
    assert!(text.starts_with("Answer"), "{text}");
    assert_eq!(usage.tool_calls.web, 0, "no call of the refused turn ran");
    let requests = task.await.unwrap();
    assert_eq!(requests[1]["tool_choice"], "none");
    assert_eq!(
        tool_messages_answer_every_call(&requests[1]),
        MAX_TOOL_CALLS + 1
    );
    assert!(requests[1]["messages"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|message| message["role"] == "tool")
        .all(|message| message["content"]
            .as_str()
            .unwrap()
            .contains("Tool budget exhausted")));
}

#[tokio::test]
async fn a_model_that_ignores_the_final_request_fails_instead_of_looping() {
    let responses: Vec<_> = (0..MAX_TOOL_ITERATIONS)
        .map(|_| (200, call("WebSearch", json!({"query":""}))))
        .collect();
    let (url, task) = server(responses).await;
    let error = run(&url, "Local", web::tools()).await.unwrap_err();
    assert!(error.contains("kept calling tools"), "{error}");
    assert_eq!(task.await.unwrap().len(), MAX_TOOL_ITERATIONS);
}

#[tokio::test]
async fn rejected_tool_replies_cannot_invoke_a_tool_or_continue() {
    for (reason, refusal) in [
        ("length", None),
        ("content_filter", None),
        ("tool_calls", Some("Refused")),
    ] {
        let mut reply = call("WebSearch", json!({"query":""}));
        reply["choices"][0]["finish_reason"] = json!(reason);
        reply["choices"][0]["message"]["refusal"] = json!(refusal);
        let (url, task) = server(vec![(200, reply)]).await;
        let (response, usage) =
            crate::pipeline::logging::measure_usage(run(&url, "OpenAI", web::tools())).await;
        let error = response.expect_err("the reply must be refused");
        assert!(error.contains(refusal.unwrap_or(reason)), "{error}");
        assert!(usage.tool_calls.is_empty());
        assert_eq!(task.await.unwrap().len(), 1);
    }
}

#[derive(Default)]
struct RecordingMeter {
    class: std::sync::Mutex<Option<crate::usage_allowance::Class>>,
    reserved_output: std::sync::Mutex<Option<u64>>,
    settled: std::sync::Mutex<Option<[u64; 4]>>,
}
impl crate::usage_allowance::Meter for RecordingMeter {
    fn reserve(
        &self,
        class: crate::usage_allowance::Class,
        _: &str,
        _: u64,
        output: u64,
    ) -> Result<i64, String> {
        *self.class.lock().unwrap() = Some(class);
        *self.reserved_output.lock().unwrap() = Some(output);
        Ok(1)
    }
    fn settle(&self, _: i64, _: &str, tokens: [u64; 4]) -> Result<(), String> {
        *self.settled.lock().unwrap() = Some(tokens);
        Ok(())
    }
}
#[tokio::test]
async fn local_server_is_charged_to_the_local_counter() {
    let (url, task) = server(vec![(200, answer())]).await;
    let m = std::sync::Arc::new(RecordingMeter::default());
    let scope = crate::run_scope::ActiveScope::begin("local-counter");
    let _ = scope.scope().allowance.set(m.clone());
    let settings = crate::settings::Settings {
        local_model: "fixture-local".into(),
        local_base_url: url,
        ..Default::default()
    };
    let app: crate::emit::EventBus = std::sync::Arc::new(crate::emit::NullEvents);
    crate::run_scope::scoped(
        scope.scope().clone(),
        crate::pipeline::api_openai::call_local_api(
            &app,
            "test",
            &[],
            None,
            60,
            "local test",
            &settings,
            &[],
            &Default::default(),
        ),
    )
    .await
    .unwrap();
    task.await.unwrap();
    assert_eq!(
        *m.class.lock().unwrap(),
        Some(crate::usage_allowance::Class::Local)
    );
}
#[tokio::test]
async fn incomplete_receipts_keep_the_cost_reservation() {
    for (usage, expected) in [
        (json!({}), None),
        (json!({"prompt_tokens":9}), None),
        (json!({"completion_tokens":2}), None),
        (
            json!({"prompt_tokens":9,"completion_tokens":2}),
            Some([9, 2, 0, 0]),
        ),
    ] {
        let mut payload = answer();
        payload["usage"] = usage;
        let (url, task) = server(vec![(200, payload)]).await;
        let m = std::sync::Arc::new(RecordingMeter::default());
        let scope = crate::run_scope::ActiveScope::begin("usage-receipt");
        let _ = scope.scope().allowance.set(m.clone());
        let app: crate::emit::EventBus = std::sync::Arc::new(crate::emit::NullEvents);
        let request = OpenAIRequest {
            model: "fixture".into(),
            messages: vec![OpenAIMessage {
                role: "user".into(),
                content: Some(json!("test")),
                tool_calls: None,
                tool_call_id: None,
            }],
            tools: vec![],
            reasoning_effort: None,
            max_completion_tokens: None,
            prompt_cache_key: None,
            response_format: None,
        };
        crate::run_scope::scoped(
            scope.scope().clone(),
            openai_tool_loop(
                &app,
                &LOCAL_HTTP_CLIENT,
                &url,
                "",
                crate::connections::ApiProvider::OpenAi,
                request,
                StepClock::starting_now(60),
                "usage test",
                false,
                &ToolAccess::default(),
            ),
        )
        .await
        .unwrap();
        task.await.unwrap();
        assert_eq!(*m.settled.lock().unwrap(), expected);
    }
}

/// OpenAI Review steps send no output cap, and reasoning models often write
/// far more than a few thousand tokens. Admission must reserve the step
/// ceiling so parallel calls cannot overshoot a cost limit before settling.
#[tokio::test]
async fn an_uncapped_openai_request_reserves_the_step_output_ceiling() {
    let (url, task) = server(vec![(200, answer())]).await;
    let m = std::sync::Arc::new(RecordingMeter::default());
    let scope = crate::run_scope::ActiveScope::begin("uncapped-reservation");
    let _ = scope.scope().allowance.set(m.clone());
    let app: crate::emit::EventBus = std::sync::Arc::new(crate::emit::NullEvents);
    let request = OpenAIRequest {
        model: "fixture".into(),
        messages: vec![OpenAIMessage {
            role: "user".into(),
            content: Some(json!("test")),
            tool_calls: None,
            tool_call_id: None,
        }],
        tools: vec![],
        reasoning_effort: None,
        max_completion_tokens: None,
        prompt_cache_key: None,
        response_format: None,
    };
    crate::run_scope::scoped(
        scope.scope().clone(),
        openai_tool_loop(
            &app,
            &LOCAL_HTTP_CLIENT,
            &url,
            "",
            crate::connections::ApiProvider::OpenAi,
            request,
            StepClock::starting_now(60),
            "reservation test",
            false,
            &ToolAccess::default(),
        ),
    )
    .await
    .unwrap();
    task.await.unwrap();
    assert_eq!(
        *m.reserved_output.lock().unwrap(),
        Some(u64::from(
            crate::pipeline::api_common::DEFAULT_STEP_MAX_OUTPUT_TOKENS
        ))
    );
}
