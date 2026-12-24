//! What a local or custom server is, and how much text its model reads at once.
//!
//! Every answer comes from the server. One it doesn't give stays unknown, and
//! an unknown limit never blocks a request. Only Ollama is told apart, because
//! its OpenAI-compatible route cuts a long prompt without saying so and its own
//! route doesn't. This module sends no prompts and decides no retries.

use crate::agent_runtime::api::http::custom_endpoint_client;
use crate::settings::Settings;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant};

/// A question to a server that is there answers in milliseconds. One that
/// isn't must not hold up the request that will report it.
const PROBE_LIMIT: Duration = Duration::from_secs(3);
/// Ollama describes a model with its license and template, which can be long.
const MAX_ANSWER: usize = 8 * 1024 * 1024;
/// How long to remember which program answers at an address.
const REMEMBER: Duration = Duration::from_secs(5 * 60);

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LocalServer {
    /// Requests go to Ollama's own route, in its own format.
    pub ollama: bool,
    /// Tokens the model reads at once, prompt and reply together.
    pub window: Option<u64>,
    /// The window to ask Ollama for. `None` leaves Ollama's own setting.
    pub requested_window: Option<u64>,
    /// Whether the model can think. Ollama refuses the setting on one that can't.
    pub thinks: Option<bool>,
}

/// The server's address without the `/v1` of its OpenAI-compatible routes.
pub fn root(base_url: &str) -> &str {
    let base = base_url.trim().trim_end_matches('/');
    base.strip_suffix("/v1").unwrap_or(base)
}

impl LocalServer {
    /// Where chat requests go: Ollama's own route, or the common one.
    pub fn chat_url(&self, base_url: &str) -> String {
        if self.ollama {
            format!("{}/api/chat", root(base_url))
        } else {
            format!("{}/chat/completions", base_url.trim().trim_end_matches('/'))
        }
    }

    pub async fn inspect(settings: &Settings, model: &str) -> Self {
        let chosen = Some(u64::from(settings.local_context_tokens)).filter(|tokens| *tokens > 0);
        let server = Server::of(settings);
        if server.is_ollama().await {
            let (about, running) = tokio::join!(
                server.ask("/api/show", Some(json!({"model": model}))),
                server.ask("/api/ps", None)
            );
            let about = about.unwrap_or_default();
            return Self {
                ollama: true,
                window: chosen
                    .or_else(|| running_window(&running.unwrap_or_default(), model))
                    .or_else(|| parameter_window(&about)),
                requested_window: chosen,
                thinks: about["capabilities"]
                    .as_array()
                    .map(|all| all.iter().any(|one| one == "thinking")),
            };
        }
        let list = format!("{}/models", server.base);
        let (listed, props, studio) = tokio::join!(
            server.answer(&list, None),
            server.ask("/props", None),
            server.ask("/api/v1/models", None)
        );
        let window = listed_window(&listed.unwrap_or_default(), model)
            .or_else(|| {
                props?["default_generation_settings"]["n_ctx"]
                    .as_u64()
                    .filter(|tokens| *tokens > 0)
            })
            .or_else(|| studio_window(&studio?, model))
            .or(chosen);
        Self {
            window,
            ..Self::default()
        }
    }
}

/// A model an OpenAI-compatible list describes: vLLM names its limit
/// `max_model_len`, and llama.cpp gives the running one under either name.
fn listed_window(list: &Value, model: &str) -> Option<u64> {
    let entry = list["data"]
        .as_array()?
        .iter()
        .find(|entry| entry["id"] == model)?;
    [
        &entry["context_length"],
        &entry["max_model_len"],
        &entry["meta"]["n_ctx"],
    ]
    .into_iter()
    .find_map(|tokens| tokens.as_u64().filter(|tokens| *tokens > 0))
}

/// LM Studio reports the window of each loaded copy. The smallest is the only
/// one every request is sure to have.
fn studio_window(list: &Value, model: &str) -> Option<u64> {
    let entry = list["models"]
        .as_array()?
        .iter()
        .find(|entry| entry["key"] == model)?;
    entry["loaded_instances"]
        .as_array()?
        .iter()
        .filter_map(|copy| copy["config"]["context_length"].as_u64())
        .min()
}

/// Ollama lists `qwen3.6` as `qwen3.6:latest`.
fn same_model(listed: &Value, model: &str) -> bool {
    listed
        .as_str()
        .is_some_and(|name| name == model || name.strip_suffix(":latest") == Some(model))
}

fn running_window(running: &Value, model: &str) -> Option<u64> {
    running["models"]
        .as_array()?
        .iter()
        .find(|entry| same_model(&entry["name"], model))?["context_length"]
        .as_u64()
        .filter(|tokens| *tokens > 0)
}

/// A model file can fix its own window, as a line such as `num_ctx 65536`.
fn parameter_window(about: &Value) -> Option<u64> {
    about["parameters"].as_str()?.lines().find_map(|line| {
        let mut words = line.split_whitespace();
        (words.next() == Some("num_ctx")).then(|| words.next()?.parse().ok())?
    })
}

/// Asks a server about itself.
pub(super) struct Server<'a> {
    base: &'a str,
    root: &'a str,
    key: &'a str,
}

impl<'a> Server<'a> {
    pub(super) fn of(settings: &'a Settings) -> Self {
        Self {
            base: settings.local_base_url.trim().trim_end_matches('/'),
            root: root(&settings.local_base_url),
            key: settings.local_api_key.trim(),
        }
    }

    /// Only Ollama answers here with a version. Another program's refusal is an
    /// answer too, and both are remembered; no answer at all is not.
    pub(super) async fn is_ollama(&self) -> bool {
        static KNOWN: LazyLock<Mutex<HashMap<String, (Instant, bool)>>> =
            LazyLock::new(Default::default);
        let remembered = KNOWN
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .get(self.root)
            .filter(|(at, _)| at.elapsed() < REMEMBER)
            .map(|(_, ollama)| *ollama);
        if let Some(ollama) = remembered {
            return ollama;
        }
        let request = self.request(&format!("{}/api/version", self.root), None);
        let Ok(response) = request.send().await else {
            return false;
        };
        let status = response.status();
        if status.is_server_error() {
            return false; // Still starting, perhaps: ask again next time.
        }
        let ollama = status.is_success()
            && json_within(response)
                .await
                .is_some_and(|answer| answer["version"].is_string());
        KNOWN
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .insert(self.root.to_owned(), (Instant::now(), ollama));
        ollama
    }

    pub(super) async fn ask(&self, path: &str, body: Option<Value>) -> Option<Value> {
        self.answer(&format!("{}{path}", self.root), body).await
    }

    /// The answer to each question, in order, asked together.
    pub(super) async fn ask_each(&self, path: &str, bodies: Vec<Value>) -> Vec<Option<Value>> {
        let url = format!("{}{path}", self.root);
        let mut answers = vec![None; bodies.len()];
        let mut asked = tokio::task::JoinSet::new();
        for (index, body) in bodies.into_iter().enumerate() {
            let request = self.request(&url, Some(body));
            asked.spawn(async move { (index, answer(request).await) });
        }
        while let Some(done) = asked.join_next().await {
            if let Ok((index, answer)) = done {
                answers[index] = answer;
            }
        }
        answers
    }

    async fn answer(&self, url: &str, body: Option<Value>) -> Option<Value> {
        answer(self.request(url, body)).await
    }

    fn request(&self, url: &str, body: Option<Value>) -> reqwest::RequestBuilder {
        let client = custom_endpoint_client(self.base);
        let request = match body {
            Some(body) => client.post(url).json(&body),
            None => client.get(url),
        }
        .timeout(PROBE_LIMIT);
        if self.key.is_empty() {
            request
        } else {
            request.bearer_auth(self.key)
        }
    }
}

async fn answer(request: reqwest::RequestBuilder) -> Option<Value> {
    let response = request.send().await.ok()?;
    if !response.status().is_success() {
        return None;
    }
    json_within(response).await
}

async fn json_within(mut response: reqwest::Response) -> Option<Value> {
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await.ok()? {
        if bytes.len() + chunk.len() > MAX_ANSWER {
            return None;
        }
        bytes.extend_from_slice(&chunk);
    }
    serde_json::from_slice(&bytes).ok()
}

#[cfg(test)]
pub(crate) mod tests;
