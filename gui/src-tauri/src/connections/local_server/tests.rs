use super::*;
use std::io::{BufRead, Read, Write};
use std::sync::Arc;

pub(crate) type Requests = Arc<Mutex<Vec<(String, Value)>>>;

/// A server that answers each path as `answer` says: a status, a content type
/// and a body. Returns its `/v1` address and every request it got.
pub(crate) fn serve(
    answer: impl Fn(&str, &Value) -> (u16, &'static str, String) + Send + 'static,
) -> (String, Requests) {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/v1", listener.local_addr().unwrap());
    let requests = Requests::default();
    let seen = requests.clone();
    std::thread::spawn(move || {
        for stream in listener.incoming().map_while(Result::ok) {
            let mut reader = std::io::BufReader::new(stream);
            let mut first = String::new();
            if reader.read_line(&mut first).unwrap_or(0) == 0 {
                continue;
            }
            let mut length = 0;
            loop {
                let mut line = String::new();
                if reader.read_line(&mut line).unwrap_or(0) == 0 || line == "\r\n" {
                    break;
                }
                if let Some(value) = line.to_ascii_lowercase().strip_prefix("content-length:") {
                    length = value.trim().parse().unwrap();
                }
            }
            let mut bytes = vec![0; length];
            reader.read_exact(&mut bytes).unwrap();
            let path = first.split_whitespace().nth(1).unwrap().to_owned();
            let body = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
            let (status, kind, text) = answer(&path, &body);
            seen.lock().unwrap().push((path, body));
            let _ = write!(
                reader.into_inner(),
                "HTTP/1.1 {status} Fixture\r\nContent-Type: {kind}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{text}",
                text.len()
            );
        }
    });
    (url, requests)
}

/// What Ollama 0.31.1 says about itself and one thinking model.
pub(crate) fn ollama_facts(path: &str, window: u64) -> Option<(u16, &'static str, String)> {
    let answer = match path {
        "/api/version" => json!({"version":"0.31.1"}),
        "/api/show" => {
            json!({"capabilities":["completion","vision","tools","thinking"],"parameters":"temperature 1\ntop_p 0.95","model_info":{"qwen35moe.context_length":262144}})
        }
        "/api/ps" => {
            json!({"models":[{"name":"qwen3.6:latest","context_length":window,"size":23849347316u64}]})
        }
        _ => return None,
    };
    Some((200, "application/json", answer.to_string()))
}

fn settings(url: &str, tokens: u32) -> Settings {
    Settings {
        local_base_url: url.into(),
        local_context_tokens: tokens,
        ..Default::default()
    }
}

fn missing() -> (u16, &'static str, String) {
    (404, "text/plain", "404 page not found".into())
}

#[tokio::test]
async fn ollama_is_recognized_with_the_window_it_is_running() {
    let (url, _) = serve(|path, _| ollama_facts(path, 32_768).unwrap_or_else(missing));
    let server = LocalServer::inspect(&settings(&url, 0), "qwen3.6").await;
    assert_eq!(
        server,
        LocalServer {
            ollama: true,
            window: Some(32_768),
            requested_window: None,
            thinks: Some(true),
            tools: Some(true),
            ..Default::default()
        }
    );
    assert!(server.chat_url(&url).ends_with("/api/chat"));
    assert!(!server.chat_url(&url).contains("/v1"));
    // A chosen size is asked for and is the limit.
    let server = LocalServer::inspect(&settings(&url, 65_536), "qwen3.6").await;
    assert_eq!(server.window, Some(65_536));
    assert_eq!(server.requested_window, Some(65_536));
}

#[tokio::test]
async fn other_servers_report_their_own_limit_and_keep_the_common_route() {
    let vllm = json!({"data":[{"id":"m","max_model_len":40_960},{"id":"other"}]});
    let llama = json!({"data":[{"id":"m","meta":{"n_ctx":8_192,"n_ctx_train":262_144}}]});
    for (list, window) in [(vllm, 40_960), (llama, 8_192)] {
        let (url, _) = serve(move |path, _| match path {
            "/v1/models" => (200, "application/json", list.to_string()),
            _ => missing(),
        });
        // The server's own limit wins over the setting, which can't change it.
        let server = LocalServer::inspect(&settings(&url, 100_000), "m").await;
        assert_eq!((server.ollama, server.window), (false, Some(window)));
        assert_eq!(server.chat_url(&url), format!("{url}/chat/completions"));
    }
    let studio = json!({"models":[{"key":"m","max_context_length":131_072,"loaded_instances":[
        {"config":{"context_length":16_384}},{"config":{"context_length":4_096}}
    ]}]});
    let (url, _) = serve(move |path, _| match path {
        "/api/v1/models" => (200, "application/json", studio.to_string()),
        // LM Studio answers an address it doesn't know with a 200.
        _ => (
            200,
            "application/json",
            json!({"error":"Unexpected endpoint or method."}).to_string(),
        ),
    });
    let server = LocalServer::inspect(&settings(&url, 0), "m").await;
    assert_eq!((server.ollama, server.window), (false, Some(4_096)));
    assert_eq!(server.wanted, None);
    // A chosen size is for LM Studio to load, and only for a model it lists.
    let server = LocalServer::inspect(&settings(&url, 32_768), "m").await;
    let wanted = server.wanted.unwrap();
    assert_eq!((wanted.model.as_str(), wanted.window), ("m", 32_768));
    assert!(!wanted.root.ends_with("/v1"));
    let server = LocalServer::inspect(&settings(&url, 32_768), "other").await;
    assert_eq!(server.wanted, None);
}

#[tokio::test]
async fn a_limit_nobody_reports_is_unknown_unless_the_researcher_sets_it() {
    let (url, _) = serve(|_, _| missing());
    let server = LocalServer::inspect(&settings(&url, 0), "m").await;
    assert_eq!(server, LocalServer::default());
    let server = LocalServer::inspect(&settings(&url, 16_384), "m").await;
    assert_eq!(server.window, Some(16_384));
    assert_eq!(server.requested_window, None);
}

#[test]
fn a_model_file_can_set_its_own_window() {
    let about = json!({"parameters":"temperature                    1\nnum_ctx                        65536"});
    assert_eq!(parameter_window(&about), Some(65_536));
    assert_eq!(parameter_window(&json!({"parameters":"top_p 1"})), None);
    assert_eq!(
        root(" http://localhost:11434/v1/ "),
        "http://localhost:11434"
    );
    assert_eq!(root("http://localhost:11434"), "http://localhost:11434");
}
