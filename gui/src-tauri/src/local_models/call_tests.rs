//! A model found on this computer, from its saved name to its answer, in a
//! conversation and in a review.

use super::lm_studio::tests::studio;
use crate::connections::ApiProvider;
use crate::local_models::app_routes::{tests::ADDRESSES, LocalApp};
use crate::pipeline::{call::OwnedRequest, context_cache::PreparedContext};
use crate::settings::Settings;
use serde_json::Value;
use std::collections::HashMap;
use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// Another server is typed in, and its key must stay there.
fn settings(window: u32) -> Settings {
    Settings {
        local_base_url: "https://lab.example/v1".into(),
        local_api_key: "secret".into(),
        local_model: "lmstudio::a".into(),
        local_context_tokens: window,
        ..Default::default()
    }
}

/// The requests that load a model or ask it something, in order.
fn work(requests: &std::sync::Mutex<Vec<(String, Value)>>) -> Vec<(String, Value)> {
    let all = requests.lock().unwrap();
    all.iter()
        .filter(|(path, _)| path.ends_with("/load") || path.ends_with("/chat/completions"))
        .cloned()
        .collect()
}

fn loaded_then_asked(work: &[(String, Value)]) {
    let paths: Vec<&str> = work.iter().map(|(path, _)| path.as_str()).collect();
    assert_eq!(paths, ["/api/v1/models/load", "/v1/chat/completions"]);
    assert_eq!(work[0].1["context_length"], 32_768);
    // LM Studio gets the name it knows, not the one Pipeline saves.
    assert_eq!(work[1].1["model"], "a");
}

#[tokio::test]
async fn a_conversation_loads_the_model_and_then_asks_it() {
    let (root, requests) = studio(&[]);
    let apps = HashMap::from([(LocalApp::LmStudio, format!("{root}/v1"))]);
    ADDRESSES
        .scope(apps, async {
            let connection = crate::model_catalog::api_connection(
                ApiProvider::Local,
                None,
                None,
                &settings(32_768),
            )
            .await
            .unwrap();
            assert_eq!(connection.key, "");
            assert_eq!(connection.endpoint, format!("{root}/v1/chat/completions"));
            // Choosing a model loads nothing. Sending a message does.
            assert!(work(&requests).is_empty());
            let limit = Duration::from_secs(20);
            let asked = "How many students?";
            let reply = crate::workbench::api::side_call(&connection, "", asked, limit).await;
            assert_eq!(reply.unwrap(), "48,213 students");
            loaded_then_asked(&work(&requests));
        })
        .await;
}

#[tokio::test]
async fn a_review_step_loads_the_model_and_then_asks_it() {
    let (root, requests) = studio(&[]);
    let apps = HashMap::from([(LocalApp::LmStudio, format!("{root}/v1"))]);
    let app: crate::emit::EventBus = std::sync::Arc::new(crate::emit::NullEvents);
    let settings = settings(32_768);
    let overrides = crate::pipeline::request::LlmOverrides::default();
    let step = crate::pipeline::api_local::call_local_api(
        crate::pipeline::request::ProviderCall {
            app: &app,
            prompt: "How many students?",
            allowed_tools: &[],
            system_prompt: None,
            output_format: "text",
            timeout_secs: 20,
            label: "Step",
            cwd: None,
            read_dirs: &[],
            overrides: &overrides,
        },
        &settings,
    );
    let reply = ADDRESSES.scope(apps, step).await;
    assert_eq!(reply.unwrap(), "48,213 students");
    loaded_then_asked(&work(&requests));
}

/// Without a chosen size LM Studio loads the model its own way.
#[tokio::test]
async fn nothing_is_loaded_for_lm_studio_unless_a_size_is_chosen() {
    let (root, requests) = studio(&[]);
    let apps = HashMap::from([(LocalApp::LmStudio, format!("{root}/v1"))]);
    ADDRESSES
        .scope(apps, async {
            let connection =
                crate::model_catalog::api_connection(ApiProvider::Local, None, None, &settings(0))
                    .await
                    .unwrap();
            let limit = Duration::from_secs(20);
            crate::workbench::api::side_call(&connection, "", "Hi", limit)
                .await
                .unwrap();
            assert_eq!(work(&requests).len(), 1);
        })
        .await;
}

/// A server on this computer that takes a moment over each request and counts
/// how many it is given at once.
fn slow_server(owned_by: &'static str) -> (String, Arc<AtomicUsize>, Arc<Mutex<Vec<Value>>>) {
    use std::io::{BufRead as _, Read as _, Write as _};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/v1", listener.local_addr().unwrap());
    let (now, most) = (Arc::new(AtomicUsize::new(0)), Arc::new(AtomicUsize::new(0)));
    let bodies = Arc::new(Mutex::new(Vec::new()));
    let (peak, seen) = (most.clone(), bodies.clone());
    std::thread::spawn(move || {
        for stream in listener.incoming().map_while(Result::ok) {
            let (now, most, bodies) = (now.clone(), peak.clone(), seen.clone());
            std::thread::spawn(move || {
                let mut reader = std::io::BufReader::new(stream);
                let (mut head, mut length) = (String::new(), 0);
                while reader.read_line(&mut head).unwrap_or(0) > 2 {
                    let line = head.lines().last().unwrap_or_default().to_ascii_lowercase();
                    if let Some(value) = line.strip_prefix("content-length:") {
                        length = value.trim().parse().unwrap();
                    }
                    if head.ends_with("\r\n\r\n") {
                        break;
                    }
                }
                let mut body = vec![0; length];
                reader.read_exact(&mut body).unwrap();
                let answer = if head.contains("/chat/completions") {
                    most.fetch_max(now.fetch_add(1, SeqCst) + 1, SeqCst);
                    std::thread::sleep(Duration::from_millis(150));
                    now.fetch_sub(1, SeqCst);
                    bodies
                        .lock()
                        .unwrap()
                        .push(serde_json::from_slice(&body).unwrap());
                    serde_json::json!({
                        "choices":[{"finish_reason":"stop","message":{"role":"assistant","content":"Done."}}],
                        "usage":{"prompt_tokens":900,"completion_tokens":40},
                        "timings":{"prompt_n":900,"prompt_ms":1800.0,"predicted_n":40,"predicted_ms":1000.0}
                    })
                } else if head.starts_with("GET /v1/models") {
                    serde_json::json!({"data":[{"id":"m","owned_by":owned_by}]})
                } else {
                    serde_json::json!({})
                };
                let text = answer.to_string();
                let _ = write!(
                    reader.into_inner(),
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{text}",
                    text.len()
                );
            });
        }
    });
    (url, most, bodies)
}

/// Four reviewers of one paper, started together.
async fn four_reviewers(url: &str) {
    let settings = Arc::new(Settings {
        preferred_provider: "local".into(),
        local_base_url: url.into(),
        local_model: "m".into(),
        ..Default::default()
    });
    let paper = "The sample has 48,213 students. ".repeat(80);
    let paper = PreparedContext::new(&paper, &Value::Null).unwrap();
    let paper = Arc::new(paper);
    let app: crate::emit::EventBus = Arc::new(crate::emit::NullEvents);
    let mut calls = tokio::task::JoinSet::new();
    for reviewer in 0..4 {
        // Less time than the four need together: waiting must not count.
        let mut request =
            OwnedRequest::new(&app, format!("r{reviewer}"), "Step", "Check the data.", 60);
        request.settings = settings.clone();
        request.system_prompt = Some(format!("You are reviewer {reviewer}."));
        request.shared_context = Some(paper.clone());
        request.agent = Some("local".into());
        request.command_model = Some("m".into());
        request.model_resolved = true;
        calls.spawn(crate::pipeline::call::execute_owned(request));
    }
    while let Some(result) = calls.join_next().await {
        assert_eq!(result.unwrap().output.unwrap(), "Done.");
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn reviewers_take_turns_and_begin_with_the_same_paper() {
    let (url, most, bodies) = slow_server("llamacpp");
    four_reviewers(&url).await;
    assert_eq!(most.load(SeqCst), 1);
    let bodies = bodies.lock().unwrap();
    assert_eq!(bodies.len(), 4);
    let mut tasks = std::collections::BTreeSet::new();
    for body in bodies.iter() {
        for shared in 0..3 {
            assert_eq!(body["messages"][shared], bodies[0]["messages"][shared]);
        }
        tasks.insert(body["messages"][3]["content"].as_str().unwrap().to_owned());
    }
    assert_eq!(tasks.len(), 4);
    // The replies said how fast the model is.
    let name = crate::local_models::app_routes::measured_as(
        &Settings {
            local_base_url: url,
            ..Default::default()
        },
        "m",
    );
    let speed = super::speed::of(&name).unwrap();
    assert_eq!((speed.read, speed.write), (500.0, 40.0));
    assert!(super::speed::usual_steps(&name).is_some());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_server_built_for_many_calls_gets_them_together() {
    let (url, most, _) = slow_server("vllm");
    four_reviewers(&url).await;
    assert!(most.load(SeqCst) > 1);
}

/// A real Ollama at `PIPELINE_TEST_OLLAMA` with a small model in it, such as
/// one of a billion parameters. Run it by hand: it loads the model.
#[tokio::test]
#[ignore]
async fn a_real_ollama_lists_a_model_that_answers() {
    let address = std::env::var("PIPELINE_TEST_OLLAMA").expect("Ollama's /v1 address");
    let apps = HashMap::from([(LocalApp::Ollama, address)]);
    ADDRESSES
        .scope(apps, async {
            let sources = super::list("https://lab.example/v1", "").await;
            let ollama = sources.iter().find(|source| source.id == "ollama").unwrap();
            println!("{ollama:#?}");
            assert_eq!(ollama.state, super::State::Running);
            let small = ollama.models.iter().find(|model| {
                model.id.starts_with("ollama::") && model.bytes.is_some_and(|b| b < 1_000_000_000)
            });
            let mut settings = settings(4_096);
            settings.local_model = small.expect("a model under 1 GB").id.clone();
            let connection =
                crate::model_catalog::api_connection(ApiProvider::Local, None, None, &settings)
                    .await
                    .unwrap();
            assert!(connection.endpoint.ends_with("/api/chat"));
            let limit = Duration::from_secs(120);
            let asked = "Reply with the single word yes.";
            let reply = crate::workbench::api::side_call(&connection, "", asked, limit).await;
            println!("{reply:?}");
            assert!(!reply.unwrap().trim().is_empty());
        })
        .await;
}
