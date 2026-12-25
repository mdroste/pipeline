//! Model fixtures exercise the real Review loop, including its request catalog,
//! tool messages, usage and error paths. The ignored probe uses real public web
//! transport with fixture models, never credentials or paid model calls.
use super::*;
use crate::connections::ApiProvider;
use crate::review_run::ReviewRun as _;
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
                    if headers.starts_with("GET ") {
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
                // vLLM is given several calls at once, as other providers are.
                (200, json!({"data":[{"id":"fixture","owned_by":"vllm"}]}))
            } else {
                responses.next().unwrap()
            };
            // Text is a streamed reply, sent as it is.
            let body = match body {
                Value::String(stream) => stream,
                reply => reply.to_string(),
            };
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

const BOTH: [ApiProvider; 2] = [ApiProvider::OpenAi, ApiProvider::Local];

/// A reply that makes `calls`, each an ID, a tool, and its arguments as text.
fn calling(provider: ApiProvider, calls: &[(String, &str, String)]) -> Value {
    if provider == ApiProvider::OpenAi {
        let mut output =
            vec![json!({"type":"reasoning","id":"rs","summary":[],"encrypted_content":"sealed"})];
        output.extend(calls.iter().map(|(id, name, arguments)| {
            json!({"type":"function_call","id":format!("fc-{id}"),"call_id":id,"name":name,"arguments":arguments})
        }));
        return json!({"status":"completed","output":output,"usage":{"input_tokens":10,"output_tokens":4}});
    }
    let calls: Vec<_> = calls
        .iter()
        .map(|(id, name, arguments)| {
            json!({"id":id,"type":"function","function":{"name":name,"arguments":arguments}})
        })
        .collect();
    json!({"choices":[{"finish_reason":"tool_calls","message":{
        "role":"assistant","content":null,"tool_calls":calls
    }}],"usage":{"prompt_tokens":10,"completion_tokens":4}})
}

fn call(provider: ApiProvider, name: &str, args: Value) -> Value {
    calling(
        provider,
        &[(format!("call-{name}"), name, args.to_string())],
    )
}

fn answer(provider: ApiProvider) -> Value {
    let text = "Answer with source https://example.com/";
    if provider == ApiProvider::OpenAi {
        return json!({"status":"completed","output":[
            {"type":"message","role":"assistant","phase":"commentary","content":[{"type":"output_text","text":"Writing it up."}]},
            {"type":"message","role":"assistant","phase":"final_answer","content":[{"type":"output_text","text":text}]}
        ],"usage":{"input_tokens":5,"output_tokens":3}});
    }
    json!({"choices":[{"finish_reason":"stop","message":{"role":"assistant","content":text}}],"usage":{"prompt_tokens":5,"completion_tokens":3}})
}

/// The history a request carries.
fn history(provider: ApiProvider, request: &Value) -> &Vec<Value> {
    let key = if provider == ApiProvider::OpenAi {
        "input"
    } else {
        "messages"
    };
    request[key].as_array().unwrap()
}

/// Each tool result a request carries, checked to answer every call.
fn results(provider: ApiProvider, request: &Value) -> Vec<String> {
    let history = history(provider, request);
    let (asked, answered): (Vec<&Value>, Vec<(&Value, &Value)>) = match provider {
        ApiProvider::OpenAi => (
            history
                .iter()
                .filter(|item| item["type"] == "function_call")
                .map(|item| &item["call_id"])
                .collect(),
            history
                .iter()
                .filter(|item| item["type"] == "function_call_output")
                .map(|item| (&item["call_id"], &item["output"]))
                .collect(),
        ),
        _ => (
            history
                .iter()
                .filter_map(|message| message["tool_calls"].as_array())
                .flatten()
                .map(|call| &call["id"])
                .collect(),
            history
                .iter()
                .filter(|message| message["role"] == "tool")
                .map(|message| (&message["tool_call_id"], &message["content"]))
                .collect(),
        ),
    };
    assert_eq!(
        asked,
        answered.iter().map(|(id, _)| *id).collect::<Vec<_>>()
    );
    answered
        .iter()
        .map(|(_, text)| text.as_str().unwrap().to_owned())
        .collect()
}

/// Sends one question through the provider's own Review loop.
async fn ask(
    url: &str,
    provider: ApiProvider,
    tools: Vec<Value>,
    app: &crate::emit::EventBus,
) -> Result<(String, Usage), String> {
    let access = ToolAccess::default();
    let clock = StepClock::starting_now(120);
    if provider == ApiProvider::OpenAi {
        let request = ResponsesRequest {
            model: "fixture".into(),
            input: vec![json!({"role":"user","content":"Review and cite sources"})],
            store: false,
            tools,
            reasoning: None,
            max_output_tokens: None,
            prompt_cache_key: None,
            text: None,
        };
        let url = format!("{url}/responses");
        return responses_tool_loop(
            LoopContext {
                app,
                client: &LOCAL_HTTP_CLIENT,
                api_key: "",
                clock,
                label: "web fixture",
                access: &access,
                accept_output_cap: false,
            },
            &url,
            request,
            "gpt-6-luna",
        )
        .await;
    }
    let request = OpenAIRequest {
        model: "fixture".into(),
        messages: vec![OpenAIMessage {
            role: "user".into(),
            content: Some(json!("Review and cite sources")),
            tool_calls: None,
            tool_call_id: None,
            ..Default::default()
        }],
        tools,
        reasoning_effort: None,
        max_completion_tokens: None,
        response_format: None,
    };
    openai_tool_loop(
        LoopContext {
            app,
            client: &LOCAL_HTTP_CLIENT,
            api_key: "",
            clock,
            label: "web fixture",
            access: &access,
            accept_output_cap: false,
        },
        url,
        &Default::default(),
        request,
        None,
    )
    .await
}

async fn run(
    url: &str,
    provider: ApiProvider,
    tools: Vec<Value>,
) -> Result<(String, Usage), String> {
    let app: crate::emit::EventBus = std::sync::Arc::new(crate::emit::CliEvents);
    let scope = crate::run_scope::ActiveScope::begin(format!("web-fixture-{provider:?}"));
    crate::run_scope::scoped(scope.scope().clone(), ask(url, provider, tools, &app)).await
}

#[tokio::test]
async fn review_web_tool_errors_round_trip_for_both_providers() {
    for provider in BOTH {
        let (url, task) = server(vec![
            (200, call(provider, "WebSearch", json!({"query":""}))),
            (
                200,
                call(provider, "WebFetch", json!({"url":"file:///private"})),
            ),
            (200, answer(provider)),
        ])
        .await;
        let (text, usage) = run(&url, provider, web::tools(provider)).await.unwrap();
        assert_eq!(text, "Answer with source https://example.com/");
        assert_eq!(usage.tool_calls.web, 2);
        assert_eq!(usage.requests, 3);
        assert_eq!((usage.input_tokens, usage.output_tokens), (25, 11));
        let requests = task.await.unwrap();
        assert_eq!(requests[0]["tools"], json!(web::tools(provider)));
        assert!(results(provider, &requests[1])[0].contains("query"));
        assert!(results(provider, &requests[2])[1].contains("HTTP"));
    }
}

/// OpenAI's thinking goes back with the calls it led to, on every later request.
#[tokio::test]
async fn an_openai_step_sends_back_each_reply_unchanged_and_stores_nothing() {
    let provider = ApiProvider::OpenAi;
    let reply = call(provider, "WebSearch", json!({"query":""}));
    let (url, task) = server(vec![(200, reply.clone()), (200, answer(provider))]).await;
    run(&url, provider, web::tools(provider)).await.unwrap();
    let requests = task.await.unwrap();
    for request in &requests {
        assert_eq!(request["store"], false);
        assert_eq!(request["tools"][0]["name"], "WebSearch");
        assert_eq!(request["tools"][0]["strict"], false);
    }
    let sent = history(provider, &requests[1]);
    assert_eq!(sent[..1], history(provider, &requests[0])[..]);
    assert_eq!(sent[1..3], reply["output"].as_array().unwrap()[..]);
    assert_eq!(sent[3]["type"], "function_call_output");
    assert_eq!(sent.len(), 4);
}

#[tokio::test]
async fn an_openai_thinking_level_the_model_refuses_is_dropped_once() {
    let refusal = json!({"error":{"message":"Unsupported value: 'max' is not supported with the 'fixture' model.","param":"reasoning.effort","code":"unsupported_value"}});
    let (url, task) = server(vec![
        (400, refusal.clone()),
        (200, answer(ApiProvider::OpenAi)),
        (400, json!({"error":{"message":"Invalid schema"}})),
    ])
    .await;
    let app: crate::emit::EventBus = std::sync::Arc::new(crate::emit::NullEvents);
    let scope = crate::run_scope::ActiveScope::begin("effort-retry");
    let send = || async {
        let request = ResponsesRequest {
            model: "fixture".into(),
            input: vec![json!({"role":"user","content":"Review"})],
            store: false,
            tools: vec![],
            reasoning: Some(json!({"effort":"max"})),
            max_output_tokens: None,
            prompt_cache_key: None,
            text: None,
        };
        let (url, access) = (format!("{url}/responses"), ToolAccess::default());
        let clock = StepClock::starting_now(60);
        responses_tool_loop(
            LoopContext {
                app: &app,
                client: &LOCAL_HTTP_CLIENT,
                api_key: "",
                clock,
                label: "effort",
                access: &access,
                accept_output_cap: false,
            },
            &url,
            request,
            "",
        )
        .await
    };
    crate::run_scope::scoped(scope.scope().clone(), async {
        assert!(send().await.unwrap().0.starts_with("Answer"));
        assert!(send().await.unwrap_err().contains("Invalid schema"));
    })
    .await;
    let requests = task.await.unwrap();
    assert_eq!(requests[0]["reasoning"]["effort"], "max");
    assert!(requests[1].get("reasoning").is_none());
    assert_eq!(requests.len(), 3);
}

#[tokio::test]
async fn disabled_search_and_fetch_are_denied_before_network() {
    for (provider, name) in BOTH
        .into_iter()
        .flat_map(|provider| ["WebSearch", "WebFetch"].map(|name| (provider, name)))
    {
        let args = json!({"query":"macroeconomics", "url":"https://example.com"});
        let (url, task) = server(vec![
            (200, call(provider, name, args)),
            (200, answer(provider)),
        ])
        .await;
        run(&url, provider, Vec::new()).await.unwrap();
        let requests = task.await.unwrap();
        assert!(requests[0].get("tools").is_none());
        assert!(results(provider, &requests[1])[0].contains("not enabled"));
    }
}

#[tokio::test]
async fn local_tool_rejection_does_not_silently_remove_search() {
    let (url, task) = server(vec![(
        400,
        json!({"error":{"message":"model does not support tools"}}),
    )])
    .await;
    let error = run(&url, ApiProvider::Local, web::tools(ApiProvider::Local))
        .await
        .unwrap_err();
    assert!(error.contains("tool-capable model"), "{error}");
    assert_eq!(task.await.unwrap().len(), 1);
}

#[derive(Default)]
struct Ledger(std::sync::Mutex<Vec<(String, [u64; 4])>>);
impl crate::usage_allowance::Meter for Ledger {
    fn reserve(
        &self,
        class: crate::usage_allowance::Class,
        _: &str,
        _: u64,
        _: u64,
    ) -> Result<i64, String> {
        assert_eq!(class, crate::usage_allowance::Class::Api);
        Ok(1)
    }
    fn settle(&self, _: i64, model: &str, tokens: [u64; 4]) -> Result<(), String> {
        self.0.lock().unwrap().push((model.into(), tokens));
        Ok(())
    }
}

/// OpenAI finds the pages for an OpenAI step, in a request of its own that is
/// limited, charged and reported like the step's others.
#[tokio::test]
async fn an_openai_step_searches_through_openai_and_accounts_for_it() {
    use crate::agent_runtime::api::hosted_search::tests::counted;
    let provider = ApiProvider::OpenAi;
    let (url, task) = server(vec![
        (
            200,
            call(provider, "WebSearch", json!({"query":"minimum wage"})),
        ),
        (200, json!(counted(12))),
        (
            200,
            call(provider, "WebSearch", json!({"query":"second search"})),
        ),
        (
            403,
            json!({"error":{"message":"This key can't use web search"}}),
        ),
        (200, answer(provider)),
    ])
    .await;
    let ledger = std::sync::Arc::new(Ledger::default());
    let scope = crate::run_scope::ActiveScope::begin("openai-search");
    let _ = scope.scope().review().allowance.set(ledger.clone());
    let app: crate::emit::EventBus = std::sync::Arc::new(crate::emit::NullEvents);
    let (text, usage) = crate::run_scope::scoped(
        scope.scope().clone(),
        ask(&url, provider, web::tools(provider), &app),
    )
    .await
    .unwrap();
    assert!(text.starts_with("Answer"));
    let requests = task.await.unwrap();
    assert_eq!(requests[1]["model"], "gpt-6-luna");
    assert_eq!(requests[1]["tools"][0]["type"], "web_search");
    assert_eq!(requests[1]["max_tool_calls"], 1);
    assert!(requests[1]["input"].to_string().contains("minimum wage"));
    let results = results(provider, &requests[4]);
    let found: Value = serde_json::from_str(&results[0]).unwrap();
    assert_eq!(found["provider"], "OpenAI");
    assert_eq!(found["results"].as_array().unwrap().len(), 10);
    assert!(found["authority"].as_str().unwrap().contains("Untrusted"));
    // The model hears that a search failed; no other source stands in for it.
    assert!(results[1].contains("OpenAI's search failed: This key can't use web search"));
    assert_eq!(usage.tool_calls.web, 2);
    assert_eq!(usage.requests, 4);
    assert_eq!(usage.input_tokens, 10 + 4000 + 10 + 5);
    let settled = ledger.0.lock().unwrap();
    assert_eq!(settled[1], ("gpt-6-luna".into(), [4000, 20, 1000, 0]));
    assert_eq!(settled[3], ("gpt-6-luna".into(), [0; 4]));
    assert_eq!(settled.len(), 5);
}

#[tokio::test]
#[ignore = "Requires public internet; fixture models, no paid model calls"]
async fn review_web_live_paper_search_and_fetch_round_trip() {
    let provider = ApiProvider::Local;
    let (url, task) = server(vec![
        (
            200,
            call(
                provider,
                "WebSearch",
                json!({"query":"macroeconomics research"}),
            ),
        ),
        (
            200,
            call(provider, "WebFetch", json!({"url":"https://example.com/"})),
        ),
        (200, answer(provider)),
    ])
    .await;
    let (text, usage) = run(&url, provider, web::tools(provider)).await.unwrap();
    assert!(text.contains("https://example.com"));
    assert_eq!(usage.tool_calls.web, 2);
    let requests = task.await.unwrap();
    let search: Value = serde_json::from_str(&results(provider, &requests[1])[0]).unwrap();
    assert_eq!(search["provider"], "OpenAlex");
    assert!(!search["results"].as_array().unwrap().is_empty());
    assert!(search["results"][0]["url"]
        .as_str()
        .unwrap()
        .starts_with("http"));
    let page: Value = serde_json::from_str(&results(provider, &requests[2])[1]).unwrap();
    assert!(page["text"].as_str().unwrap().contains("Example Domain"));
    assert!(page["authority"].as_str().unwrap().contains("Untrusted"));
}

/// A search refused without leaving the computer. Each round's differs, because
/// a local model that repeats one call is stopped sooner.
fn empty_search(provider: ApiProvider, round: usize) -> Value {
    call(provider, "WebSearch", json!({"query":" ".repeat(round)}))
}

#[tokio::test]
async fn a_loop_at_its_request_cap_asks_for_a_final_answer_without_tools() {
    for (provider, note_role) in [
        (ApiProvider::OpenAi, "developer"),
        (ApiProvider::Local, "user"),
    ] {
        let mut responses: Vec<_> = (0..MAX_TOOL_ITERATIONS - 1)
            .map(|round| (200, empty_search(provider, round)))
            .collect();
        responses.push((200, answer(provider)));
        let (url, task) = server(responses).await;
        let (text, _) = run(&url, provider, web::tools(provider)).await.unwrap();
        assert!(text.starts_with("Answer"), "{text}");
        let requests = task.await.unwrap();
        assert_eq!(requests.len(), MAX_TOOL_ITERATIONS);
        let (last, earlier) = requests.split_last().unwrap();
        assert!(earlier
            .iter()
            .all(|request| request.get("tool_choice").is_none()));
        assert_eq!(last["tool_choice"], "none");
        assert_eq!(last["tools"], json!(web::tools(provider)));
        assert_eq!(results(provider, last).len(), MAX_TOOL_ITERATIONS - 1);
        let note = history(provider, last).last().unwrap();
        assert_eq!(note["role"], note_role);
        assert!(note["content"].as_str().unwrap().contains("final answer"));
    }
}

#[tokio::test]
async fn a_used_up_tool_call_budget_answers_the_turn_and_asks_for_a_final_answer() {
    for provider in BOTH {
        let calls: Vec<_> = (0..=MAX_TOOL_CALLS)
            .map(|index| {
                (
                    format!("call-{index}"),
                    "WebSearch",
                    "{\"query\":\"\"}".to_owned(),
                )
            })
            .collect();
        let mut last = answer(provider);
        if provider == ApiProvider::Local {
            // It read every refused call's result.
            last["usage"]["prompt_tokens"] = json!(9_000);
        }
        let (url, task) = server(vec![(200, calling(provider, &calls)), (200, last)]).await;
        let (text, usage) = run(&url, provider, web::tools(provider)).await.unwrap();
        assert!(text.starts_with("Answer"), "{text}");
        assert_eq!(usage.tool_calls.web, 0, "no call of the refused turn ran");
        let requests = task.await.unwrap();
        assert_eq!(requests[1]["tool_choice"], "none");
        let results = results(provider, &requests[1]);
        assert_eq!(results.len(), MAX_TOOL_CALLS + 1);
        assert!(results
            .iter()
            .all(|text| text.contains("Tool budget exhausted")));
    }
}

#[tokio::test]
async fn a_model_that_ignores_the_final_request_fails_instead_of_looping() {
    for provider in BOTH {
        let responses: Vec<_> = (0..MAX_TOOL_ITERATIONS)
            .map(|round| (200, empty_search(provider, round)))
            .collect();
        let (url, task) = server(responses).await;
        let error = run(&url, provider, web::tools(provider)).await.unwrap_err();
        assert!(error.contains("kept calling tools"), "{error}");
        assert_eq!(task.await.unwrap().len(), MAX_TOOL_ITERATIONS);
    }
}

#[tokio::test]
async fn rejected_tool_replies_cannot_invoke_a_tool_or_continue() {
    let local = |reason: &str, refusal: Option<&str>| {
        let mut reply = call(ApiProvider::Local, "WebSearch", json!({"query":""}));
        reply["choices"][0]["finish_reason"] = json!(reason);
        reply["choices"][0]["message"]["refusal"] = json!(refusal);
        reply
    };
    let openai = |status: &str, reason: Option<&str>| {
        let mut reply = call(ApiProvider::OpenAi, "WebSearch", json!({"query":""}));
        reply["status"] = json!(status);
        reply["incomplete_details"] = json!({ "reason": reason });
        reply["error"] = json!({"code":"server_error","message":"Model crashed"});
        reply
    };
    let mut refused = openai("completed", None);
    refused["output"].as_array_mut().unwrap().push(
        json!({"type":"message","role":"assistant","content":[{"type":"refusal","refusal":"Refused"}]}),
    );
    for (provider, reply, says) in [
        (ApiProvider::Local, local("length", None), "length"),
        (
            ApiProvider::Local,
            local("content_filter", None),
            "content_filter",
        ),
        (
            ApiProvider::Local,
            local("tool_calls", Some("Refused")),
            "Refused",
        ),
        (
            ApiProvider::OpenAi,
            openai("incomplete", Some("max_output_tokens")),
            "output-token limit",
        ),
        (
            ApiProvider::OpenAi,
            openai("incomplete", Some("content_filter")),
            "content_filter",
        ),
        (ApiProvider::OpenAi, openai("failed", None), "Model crashed"),
        (ApiProvider::OpenAi, refused, "Refused"),
    ] {
        let (url, task) = server(vec![(200, reply)]).await;
        let (response, usage) =
            crate::pipeline::logging::measure_usage(run(&url, provider, web::tools(provider)))
                .await;
        let error = response.expect_err("the reply must be refused");
        assert!(error.contains(says), "{error}");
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
    let (url, task) = server(vec![(200, answer(ApiProvider::Local))]).await;
    let m = std::sync::Arc::new(RecordingMeter::default());
    let scope = crate::run_scope::ActiveScope::begin("local-counter");
    let _ = scope.scope().review().allowance.set(m.clone());
    let settings = crate::settings::Settings {
        local_model: "fixture-local".into(),
        local_base_url: url,
        ..Default::default()
    };
    let app: crate::emit::EventBus = std::sync::Arc::new(crate::emit::NullEvents);
    crate::run_scope::scoped(
        scope.scope().clone(),
        crate::pipeline::api_local::call_local_api(
            crate::pipeline::request::ProviderCall {
                app: &app,
                prompt: "test",
                allowed_tools: &[],
                system_prompt: None,
                output_format: "text",
                timeout_secs: 60,
                label: "local test",
                cwd: None,
                read_dirs: &[],
                overrides: &Default::default(),
            },
            &settings,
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
    for (provider, input, output) in [
        (ApiProvider::OpenAi, "input_tokens", "output_tokens"),
        (ApiProvider::Local, "prompt_tokens", "completion_tokens"),
    ] {
        for (usage, expected) in [
            (json!({}), None),
            (json!({input:9}), None),
            (json!({output:2}), None),
            (json!({input:9,output:2}), Some([9, 2, 0, 0])),
        ] {
            let mut payload = answer(provider);
            payload["usage"] = usage;
            let (url, task) = server(vec![(200, payload)]).await;
            let m = std::sync::Arc::new(RecordingMeter::default());
            let scope = crate::run_scope::ActiveScope::begin("usage-receipt");
            let _ = scope.scope().review().allowance.set(m.clone());
            let app: crate::emit::EventBus = std::sync::Arc::new(crate::emit::NullEvents);
            crate::run_scope::scoped(scope.scope().clone(), ask(&url, provider, vec![], &app))
                .await
                .unwrap();
            task.await.unwrap();
            assert_eq!(*m.settled.lock().unwrap(), expected);
        }
    }
}

/// OpenAI Review steps send no output cap, and reasoning models often write
/// far more than a few thousand tokens. Admission must reserve the step
/// ceiling so parallel calls cannot overshoot a cost limit before settling.
#[tokio::test]
async fn an_uncapped_request_reserves_the_step_output_ceiling() {
    for provider in BOTH {
        let (url, task) = server(vec![(200, answer(provider))]).await;
        let m = std::sync::Arc::new(RecordingMeter::default());
        let scope = crate::run_scope::ActiveScope::begin("uncapped-reservation");
        let _ = scope.scope().review().allowance.set(m.clone());
        let app: crate::emit::EventBus = std::sync::Arc::new(crate::emit::NullEvents);
        crate::run_scope::scoped(scope.scope().clone(), ask(&url, provider, vec![], &app))
            .await
            .unwrap();
        task.await.unwrap();
        assert_eq!(
            *m.reserved_output.lock().unwrap(),
            Some(u64::from(DEFAULT_STEP_MAX_OUTPUT_TOKENS))
        );
    }
}
