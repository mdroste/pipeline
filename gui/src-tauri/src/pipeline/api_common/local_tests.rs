//! What a step on a local or custom server does when the server refuses its
//! tools or its required format. The refusals are the servers' own words.
use super::web_tests::server;
use super::*;
use crate::connections::local_server::{tests::serve, LocalServer};
use serde_json::{json, Value};

const LLAMA_FORMAT_REFUSAL: &str = "Cannot use response_format or json_schema with tools.";
const OLLAMA_TOOL_REFUSAL: &str = "registry.ollama.ai/library/gemma3:latest does not support tools";

fn refusal(message: &str) -> (u16, Value) {
    (
        400,
        json!({"error":{"code":400,"message":message,"type":"invalid_request_error"}}),
    )
}

fn answer(text: &str) -> (u16, Value) {
    (
        200,
        json!({"choices":[{"finish_reason":"stop","message":{"role":"assistant","content":text}}],"usage":{"prompt_tokens":5,"completion_tokens":3}}),
    )
}

fn read(path: &std::path::Path) -> (u16, Value) {
    let arguments = json!({"file_path":path}).to_string();
    (
        200,
        json!({"choices":[{"finish_reason":"tool_calls","message":{"role":"assistant","content":null,"tool_calls":[
            {"id":"call-1","type":"function","function":{"name":"Read","arguments":arguments}}
        ]}}],"usage":{"prompt_tokens":10,"completion_tokens":4}}),
    )
}

/// The format every written step has, and one answer in it.
fn schema() -> Value {
    crate::output::text_artifact_schema()
}
const FORMATTED: &str = r#"{"content":"48,213 students"}"#;

fn tool(name: &str) -> Value {
    json!({"type":"function","function":{"name":name,"description":"","parameters":{"type":"object"}}})
}

/// A folder holding a paper, and one step that may use `tools`, answered by
/// `replies`. Returns the step's result and every request it sent.
async fn step(
    tools: &[&str],
    replies: impl FnOnce(&std::path::Path) -> Vec<(u16, Value)>,
) -> (Result<(String, Usage), String>, Vec<Value>) {
    let (folder, paper) = paper();
    let (url, task) = server(replies(&paper)).await;
    let result = ask(tools, &url, &Default::default(), folder.path()).await;
    let requests = tokio::time::timeout(std::time::Duration::from_secs(10), task)
        .await
        .expect("the step sent fewer requests than the server expected")
        .unwrap();
    (result, requests)
}

fn paper() -> (tempfile::TempDir, std::path::PathBuf) {
    let folder = tempfile::tempdir().unwrap();
    let paper = folder.path().canonicalize().unwrap().join("document.md");
    std::fs::write(&paper, "We study 48,213 students.").unwrap();
    (folder, paper)
}

/// Sends the step through the review loop to whatever answers at `url`.
async fn ask(
    tools: &[&str],
    url: &str,
    server: &LocalServer,
    folder: &std::path::Path,
) -> Result<(String, Usage), String> {
    let root = folder.canonicalize().unwrap();
    let request = OpenAIRequest {
        model: "fixture".into(),
        messages: vec![OpenAIMessage {
            role: "user".into(),
            content: Some(json!("How many students? The input is at document.md")),
            tool_calls: None,
            tool_call_id: None,
            ..Default::default()
        }],
        tools: tools.iter().map(|name| tool(name)).collect(),
        reasoning_effort: None,
        max_completion_tokens: None,
        response_format: Some(
            json!({"type":"json_schema","json_schema":{"name":"pipeline_artifact","strict":true,"schema":crate::pipeline::structured::provider_schema(&schema()).unwrap()}}),
        ),
    };
    let app: crate::emit::EventBus = std::sync::Arc::new(crate::emit::NullEvents);
    let access = ToolAccess::new(&[root.to_str().unwrap()], None);
    let schema = schema();
    let scope = crate::run_scope::ActiveScope::begin("local-refusals");
    crate::run_scope::scoped(
        scope.scope().clone(),
        openai_tool_loop(
            LoopContext {
                app: &app,
                client: &LOCAL_HTTP_CLIENT,
                api_key: "",
                clock: StepClock::starting_now(60),
                label: "local fixture",
                access: &access,
                accept_output_cap: false,
            },
            url,
            server,
            request,
            Some(&schema),
        ),
    )
    .await
}

/// llama.cpp refuses a request that has both, so none may be sent.
fn asks_for_format_while_tools_are_on(request: &Value) -> bool {
    request.get("tools").is_some()
        && request.get("response_format").is_some()
        && request["tool_choice"] != "none"
}

#[tokio::test]
async fn a_step_reads_its_paper_before_it_is_held_to_a_format() {
    let (result, requests) = step(&["Read"], |paper| {
        vec![
            read(paper),
            answer("The paper studies 48,213 students."),
            answer(FORMATTED),
        ]
    })
    .await;
    let (text, usage) = result.unwrap();
    assert_eq!(text, FORMATTED);
    assert_eq!(usage.requests, 3);
    assert!(!requests.iter().any(asks_for_format_while_tools_are_on));
    // The model saw the paper, then was asked for its own answer in the format.
    let last = &requests[2];
    assert_eq!(last["tool_choice"], "none");
    assert_eq!(last["response_format"]["type"], "json_schema");
    let messages = last["messages"].as_array().unwrap();
    assert!(messages[2]["content"].to_string().contains("48,213"));
    assert_eq!(messages[3]["content"], "The paper studies 48,213 students.");
    assert!(messages[4]["content"]
        .as_str()
        .unwrap()
        .contains("response schema in your task"));
    // The schema was in the task from the start, after everything else there.
    let task = requests[0]["messages"][0]["content"].as_str().unwrap();
    assert!(task.starts_with("How many students?"));
    assert!(
        task.contains("RESPONSE SCHEMA") && task.ends_with('}'),
        "{task}"
    );
}

#[tokio::test]
async fn an_answer_already_in_the_format_needs_no_second_request() {
    let (result, requests) = step(&["Read"], |paper| vec![read(paper), answer(FORMATTED)]).await;
    assert_eq!(result.unwrap().0, FORMATTED);
    assert_eq!(requests.len(), 2);
}

#[tokio::test]
async fn a_step_that_cannot_open_its_files_stops_instead_of_answering() {
    for message in [OLLAMA_TOOL_REFUSAL, LLAMA_FORMAT_REFUSAL] {
        for tools in [&["Read"][..], &["ReadDocumentAsset", "Write"]] {
            let (result, requests) = step(tools, |_| vec![refusal(message)]).await;
            let error = result.unwrap_err();
            assert!(
                error.contains("did not let this model open files"),
                "{error}"
            );
            assert!(error.contains(message), "{error}");
            assert!(
                crate::pipeline::provider_error::is_non_retryable_error(&error),
                "{error}"
            );
            assert_eq!(requests.len(), 1);
        }
    }
}

#[tokio::test]
async fn other_refusals_are_reported_as_themselves() {
    let long = "request (34352 tokens) exceeds the available context size (32768 tokens), try increasing it";
    let (result, _) = step(&["Read"], |_| vec![refusal(long)]).await;
    let error = result.unwrap_err();
    assert!(error.contains("(34352 of 32768 tokens)"), "{error}");
    assert!(crate::pipeline::provider_error::is_non_retryable_error(
        &error
    ));
    let (result, _) = step(&["Read"], |_| vec![refusal("model is still loading")]).await;
    let error = result.unwrap_err();
    assert!(error.contains("model is still loading"), "{error}");
    assert!(!error.contains("open files"), "{error}");
}

#[tokio::test]
async fn a_step_that_only_saves_files_continues_without_tools() {
    let (result, requests) = step(&["Write"], |_| {
        vec![refusal(OLLAMA_TOOL_REFUSAL), answer(FORMATTED)]
    })
    .await;
    assert!(result.is_ok());
    assert!(requests[1].get("tools").is_none());
    assert_eq!(requests[1]["response_format"]["type"], "json_schema");
}

/// A server that refuses both even with tools turned off still gets the
/// answer's format, because by then the paper has been read.
#[tokio::test]
async fn a_refused_final_request_drops_its_tool_list_and_keeps_the_answer() {
    let (result, requests) = step(&["Read"], |paper| {
        vec![
            read(paper),
            answer("48,213 students."),
            refusal(LLAMA_FORMAT_REFUSAL),
            answer(FORMATTED),
        ]
    })
    .await;
    assert_eq!(result.unwrap().0, FORMATTED);
    let last = &requests[3];
    assert!(last.get("tools").is_none() && last.get("tool_choice").is_none());
    assert!(last["messages"].to_string().contains("We study 48,213"));
}

fn ollama() -> LocalServer {
    LocalServer {
        ollama: true,
        thinks: Some(true),
        ..Default::default()
    }
}

#[tokio::test]
async fn a_step_on_ollama_reads_its_paper_and_keeps_its_format() {
    let (folder, paper) = paper();
    let (url, requests) = serve(move |_, body| {
        let last = body["messages"].as_array().unwrap().last().unwrap();
        let message = match last["role"].as_str().unwrap() {
            "tool" => json!({"role":"assistant","content":"The paper studies 48,213 students."}),
            _ if body.get("format").is_some() => json!({"role":"assistant","content":FORMATTED}),
            _ => json!({"role":"assistant","content":"","tool_calls":[
                {"id":"call_1","function":{"index":0,"name":"Read","arguments":{"file_path":paper}}}]}),
        };
        (
            200,
            "application/json",
            json!({"message":message,"done":true,"done_reason":"stop","prompt_eval_count":900,"eval_count":7}).to_string(),
        )
    });
    let (text, usage) = ask(&["Read"], &url, &ollama(), folder.path())
        .await
        .unwrap();
    assert_eq!(text, FORMATTED);
    assert_eq!((usage.requests, usage.input_tokens), (3, 2_700));
    let requests = requests.lock().unwrap();
    assert!(requests.iter().all(|(path, body)| path == "/api/chat"
        && body["truncate"] == false
        && body["stream"] == false));
    assert!(requests[1].1["messages"]
        .to_string()
        .contains("We study 48,213"));
    // Ollama can't turn tools off, so the last request doesn't list them.
    assert!(requests[2].1.get("tools").is_none());
}

#[tokio::test]
async fn a_paper_too_long_for_ollama_stops_the_step_with_both_counts() {
    let (folder, _) = paper();
    let (url, requests) = serve(|_, _| {
        let inner = json!({"error":{"code":400,"message":"request (20982 tokens) exceeds the available context size (8192 tokens), try increasing it"}});
        (
            400,
            "application/json",
            json!({"error":inner.to_string()}).to_string(),
        )
    });
    let error = ask(&["Read"], &url, &ollama(), folder.path())
        .await
        .unwrap_err();
    assert!(error.contains("20982 of 8192 tokens"), "{error}");
    assert!(crate::pipeline::provider_error::is_non_retryable_error(
        &error
    ));
    assert_eq!(requests.lock().unwrap().len(), 1);
}

/// What happened to a real review: 704 tokens read of a 21,000-token paper.
#[tokio::test]
async fn an_answer_written_from_part_of_the_paper_fails_the_step() {
    let (folder, paper) = paper();
    std::fs::write(&paper, "The estimate is 0.41 (0.02).\n".repeat(2_000)).unwrap();
    let (url, _) = serve(move |_, body| {
        let mut reply = match body["messages"].as_array().unwrap().len() {
            1 => read(&paper).1,
            _ => answer(FORMATTED).1,
        };
        reply["usage"] = json!({"prompt_tokens":704,"completion_tokens":9});
        (200, "application/json", reply.to_string())
    });
    let error = ask(&["Read"], &url, &Default::default(), folder.path())
        .await
        .unwrap_err();
    assert!(error.contains("read only 704 tokens"), "{error}");
}

#[tokio::test]
async fn text_over_a_reported_limit_is_never_sent() {
    let (folder, _) = paper();
    let (url, requests) = serve(|_, _| (500, "text/plain", String::new()));
    let small = LocalServer {
        window: Some(10),
        ..Default::default()
    };
    let error = ask(&["Read"], &url, &small, folder.path())
        .await
        .unwrap_err();
    assert!(error.contains("of 10 tokens"), "{error}");
    assert!(requests.lock().unwrap().is_empty());
}

/// Some servers leave out a call's ID and type and send its arguments as JSON.
#[tokio::test]
async fn an_incomplete_tool_call_still_reads_the_paper_and_thinking_goes_back() {
    let (folder, paper) = paper();
    let (url, requests) = serve(move |_, body| {
        let reply = match body["messages"].as_array().unwrap().len() {
            1 => json!({"choices":[{"finish_reason":"tool_calls","message":{
                "role":"assistant","content":null,"reasoning_content":"I should open it.",
                "tool_calls":[{"function":{"name":"Read","arguments":{"file_path":paper}}}]}}]}),
            _ => answer(FORMATTED).1,
        };
        (200, "application/json", reply.to_string())
    });
    let (text, _) = ask(&["Read"], &url, &Default::default(), folder.path())
        .await
        .unwrap();
    assert_eq!(text, FORMATTED);
    let requests = requests.lock().unwrap();
    let messages = &requests[1].1["messages"];
    assert_eq!(messages[1]["reasoning_content"], "I should open it.");
    let call = &messages[1]["tool_calls"][0];
    assert_eq!(call["type"], "function");
    assert!(call["function"]["arguments"].is_string());
    assert!(!call["id"].as_str().unwrap().is_empty());
    assert_eq!(messages[2]["tool_call_id"], call["id"]);
    assert!(messages[2]["content"].to_string().contains("48,213"));
}
