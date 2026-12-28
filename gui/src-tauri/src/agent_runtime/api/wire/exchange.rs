//! One bounded request and its reply. Nothing here retries.
use super::request::request_bytes;
use super::{MAX_BODY, OUTPUT_LIMIT_REFUSED};
use crate::agent_runtime::api::context_budget;
use crate::connections::{ApiConnection as Connection, ApiProvider as Provider};
use serde_json::Value;
use std::sync::LazyLock;
use std::time::Duration;

/// How long a model may stay silent, and how long a reply that isn't streamed
/// may take in all. A streamed reply may run for as long as it keeps arriving.
const MODEL_SILENCE: Duration = Duration::from_secs(600);

const MODEL_TIMED_OUT: &str =
    "The model sent nothing for 10 minutes, so the request was stopped. It was not retried.";

/// A 400 that names the reply ceiling, such as "max_tokens: 32000 > 16384,
/// which is the maximum allowed number of output tokens" or input plus
/// `max_tokens` exceeding the context limit. Only this verdict leaves the body.
fn output_limit_refused(provider: Provider, status: reqwest::StatusCode, body: &[u8]) -> bool {
    if status != reqwest::StatusCode::BAD_REQUEST {
        return false;
    }
    let body = String::from_utf8_lossy(body).to_ascii_lowercase();
    match provider {
        Provider::Anthropic => {
            body.contains("max_tokens")
                && (body.contains("maximum") || body.contains("context limit"))
        }
        Provider::Google => body.contains("maxoutputtokens"),
        Provider::OpenAi | Provider::Local => false,
    }
}

pub(crate) async fn exchange(
    client: &reqwest::Client,
    connection: &Connection,
    body: &mut Value,
    mut emit: Option<&mut (dyn FnMut(&str) + Send + '_)>,
) -> Result<Value, String> {
    let mut endpoint = connection.endpoint.clone();
    if emit.is_some() && connection.provider == Provider::Google {
        endpoint = endpoint.replace(":generateContent", ":streamGenerateContent");
        endpoint.push_str("?alt=sse");
    }
    let local = connection.provider == Provider::Local;
    let ollama = connection.local.ollama;
    if local {
        if let Some(overflow) =
            context_budget::surely_too_long(&body["messages"], connection.local.window)
        {
            return Err(overflow.to_string());
        }
    }
    let bytes = if ollama {
        let body =
            crate::agent_runtime::api::ollama::request(body, &connection.local, emit.is_some());
        serde_json::to_vec(&body).map_err(|e| e.to_string())?
    } else {
        request_bytes(body, connection.provider, emit.is_some())?
    };
    if bytes.len() > MAX_BODY {
        return Err("Conversation exceeds the 8 MB request limit. Start a new conversation or use less context.".into());
    }
    let mut request = client
        .post(&endpoint)
        .header("content-type", "application/json")
        .body(bytes);
    request = crate::agent_runtime::api::authorize(connection.provider, request, &connection.key);
    if emit.is_none() {
        request = request.timeout(MODEL_SILENCE);
    }
    let sent = std::time::Instant::now();
    let mut first_words = None;
    let mut response = request.send().await.map_err(|error| {
        if error.is_timeout() {
            return MODEL_TIMED_OUT.to_string();
        }
        "Could not reach the model server. The request was not retried.".to_string()
    })?;
    let status = response.status();
    let streamed = response
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| {
            v.split(';').next().is_some_and(|v| {
                v.trim().eq_ignore_ascii_case(if ollama {
                    "application/x-ndjson"
                } else {
                    "text/event-stream"
                })
            })
        });
    let mut stream = crate::agent_runtime::api::streaming::Stream::new(connection.provider);
    let mut lines = crate::agent_runtime::api::ollama::Stream::default();
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|error| {
        if error.is_timeout() {
            return MODEL_TIMED_OUT;
        }
        "The model connection ended while receiving its reply. The request was not retried."
    })? {
        if streamed && status.is_success() {
            let mut show = |text: &str| {
                first_words.get_or_insert_with(std::time::Instant::now);
                if let Some(emit) = emit.as_mut() {
                    emit(text);
                }
            };
            if ollama {
                lines.push(&chunk, &mut show)?;
            } else {
                stream.push(&chunk, &mut show)?;
            }
            continue;
        }
        if bytes.len() + chunk.len() > MAX_BODY {
            return Err("Model response exceeded 8 MB".into());
        }
        bytes.extend_from_slice(&chunk);
    }
    // Provider error bodies can echo credentials or research text; do not journal them.
    if !status.is_success() {
        // Only a definite parameter refusal permits another local call.
        // Never pass a server-supplied error string to the retry decision.
        if local && matches!(status.as_u16(), 400 | 422) && body["reasoning_effort"] == "none" {
            if let Ok(response) = serde_json::from_slice::<Value>(&bytes) {
                let error = &response["error"];
                if matches!(
                    error["param"].as_str(),
                    Some("reasoning_effort" | "max_completion_tokens")
                ) && matches!(
                    error["code"].as_str(),
                    Some("unsupported_parameter" | "unsupported_value" | "unknown_parameter")
                ) {
                    return Err(super::QUICK_OPTIONS_REFUSED.into());
                }
            }
        }
        if output_limit_refused(connection.provider, status, &bytes) {
            return Err(OUTPUT_LIMIT_REFUSED.into());
        }
        // Its two counts are safe to show.
        let overflow = context_budget::Overflow::from_refusal(&String::from_utf8_lossy(&bytes));
        if let Some(overflow) = overflow.filter(|_| local) {
            return Err(overflow.to_string());
        }
        return Err(format!("Model server returned HTTP {}. Check the connection, model, and account limits. The request was not retried.",status.as_u16()));
    }
    let reply = match (streamed, ollama) {
        (true, true) => lines.finish()?,
        (true, false) => stream.finish()?,
        (false, true) => crate::agent_runtime::api::ollama::reply(&bytes)?,
        (false, false) => {
            serde_json::from_slice(&bytes).map_err(|_| "Model server returned invalid JSON")?
        }
    };
    if local {
        if let Some(error) = context_budget::dropped_text(&body["messages"], &reply["usage"]) {
            return Err(error);
        }
        use crate::local_models::speed;
        let name = &connection.local.measured_as;
        match first_words {
            Some(first) if !reply["timings"].is_object() => speed::learn_from_stream(
                name,
                &reply["usage"],
                (first - sent).as_secs_f64(),
                first.elapsed().as_secs_f64(),
            ),
            _ => {
                speed::learn(name, &reply);
            }
        }
    }
    Ok(reply)
}

/// One client per proxy policy, so turns reuse their TCP and TLS connections.
/// Credentials travel on each request, never in a client.
static CLIENT: LazyLock<Result<reqwest::Client, String>> = LazyLock::new(|| build_client(false));

static LOOPBACK_CLIENT: LazyLock<Result<reqwest::Client, String>> =
    LazyLock::new(|| build_client(true));

pub(crate) fn client_for(connection: &Connection) -> Result<reqwest::Client, String> {
    // Plain HTTP is admitted only for loopback local servers. Never route
    // those prompts or credentials through an inherited enterprise proxy.
    if connection.provider == Provider::Local && connection.endpoint.starts_with("http://") {
        LOOPBACK_CLIENT.clone()
    } else {
        CLIENT.clone()
    }
}

pub(super) fn build_client(no_proxy: bool) -> Result<reqwest::Client, String> {
    crate::http_client::api::client(no_proxy, Some(MODEL_SILENCE))
}
