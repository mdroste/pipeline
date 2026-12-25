//! API request encoding, bounded exchange, and terminal reply decoding.
//! Callers own tools, retries, cancellation, and persistence.
//! Native assistant parts are retained within a turn (including Gemini thought
//! signatures), except Anthropic thinking that `make_room` would invalidate;
//! tool arguments are validated before any host action.
use super::records::{arguments_as_text, new_call_id};
use super::{context_budget, responses};
use crate::connections::{ApiConnection as Connection, ApiProvider as Provider};
use serde_json::{json, Value};
use std::sync::LazyLock;
use std::time::Duration;

pub(crate) const MAX_BODY: usize = 8 * 1024 * 1024;
/// The most one tool may add to a request, as encoded for the turn loop.
pub(crate) const MAX_TOOL_RESULT: usize = MAX_BODY / 2;
/// Tool images one request carries. Anthropic tightens its size limit on every
/// image of a request holding more than 20, and a rendered page can exceed it.
const MAX_REQUEST_IMAGES: usize = 20;
/// What the model reads in place of an image a later request left out.
const IMAGE_LEFT_OUT: &str = "An image from this result was left out to keep the request within its size limit. The result's text still identifies it. Request it again if you need to see it.";
/// Reply ceilings for the providers that take one, highest first. These follow
/// the Review default and its fallback; the last is accepted by every model a
/// conversation could already use. OpenAI and local servers send no ceiling, so
/// each model's own maximum applies.
pub(crate) const OUTPUT_LIMITS: [u32; 3] = [32_000, 16_384, 8_192];
pub(crate) const OUTPUT_LIMIT_REFUSED: &str = "The model server refused this request because of its reply length limit. Start a new conversation, use less context, or choose another model.";
pub(crate) const LENGTH_LIMIT: &str = "This reply reached the model's length limit. Ask the assistant to continue, or ask for a shorter answer.";
const BLOCKED: &str = "The provider blocked this reply or ended it early";
/// How long a model may stay silent, and how long a reply that isn't streamed
/// may take in all. A streamed reply may run for as long as it keeps arriving.
const MODEL_SILENCE: Duration = Duration::from_secs(600);
const MODEL_TIMED_OUT: &str =
    "The model sent nothing for 10 minutes, so the request was stopped. It was not retried.";

pub(crate) struct Reply {
    /// The model's own parts, as the next request sends them back.
    pub history: Vec<Value>,
    pub text: String,
    pub calls: Vec<Call>,
    pub usage: Value,
    /// The reply stopped at the length limit. Its text is partial and it never
    /// carries calls, because a cut-off call is not what the model intended.
    pub truncated: bool,
}
pub(crate) struct Call {
    pub id: String,
    pub name: String,
    pub arguments: Value,
    pub response_id: Option<String>,
}

pub(crate) fn initial(provider: Provider, instructions: &str, prompt: &str) -> Vec<Value> {
    match provider {
        Provider::Google => vec![json!({"role":"user","parts":[{"text":prompt}]})],
        Provider::Anthropic => vec![json!({"role":"user","content":prompt})],
        Provider::OpenAi => vec![
            responses::message("developer", instructions),
            responses::message("user", prompt),
        ],
        Provider::Local => vec![
            json!({"role":"system","content":instructions}),
            json!({"role":"user","content":prompt}),
        ],
    }
}

pub(crate) fn body(
    connection: &Connection,
    instructions: &str,
    messages: &[Value],
    specs: &[Value],
) -> Value {
    let mut body = match connection.provider {
        Provider::Anthropic => {
            json!({"model":connection.model,"max_tokens":OUTPUT_LIMITS[0],"system":instructions,"messages":messages})
        }
        Provider::Google => {
            json!({"systemInstruction":{"parts":[{"text":instructions}]},"contents":messages,"generationConfig":{"maxOutputTokens":OUTPUT_LIMITS[0]}})
        }
        Provider::OpenAi => {
            json!({"model":connection.model,"input":messages,"store":false})
        }
        Provider::Local => json!({"model":connection.sent_model(),"messages":messages}),
    };
    if let Some(effort) = &connection.effort {
        match connection.provider {
            Provider::Anthropic => {
                body["output_config"] = json!({"effort":effort});
                if let Some(thinking) = &connection.thinking {
                    body["thinking"] = thinking.clone();
                }
            }
            Provider::Google => {
                if let Some(thinking) = &connection.thinking {
                    body["generationConfig"]["thinkingConfig"] = thinking.clone();
                }
            }
            Provider::OpenAi => {
                if let Some(effort) = crate::connections::openai::effort(&connection.model, effort)
                {
                    body["reasoning"] = json!({"effort":effort});
                }
            }
            Provider::Local => body["reasoning_effort"] = json!(effort),
        }
    }
    if !specs.is_empty() {
        let declarations: Vec<_> = specs
            .iter()
            .map(|spec| {
                super::function_tool(
                    connection.provider,
                    spec["name"].as_str().unwrap_or_default(),
                    spec["description"].as_str().unwrap_or_default(),
                    &spec["inputSchema"],
                )
            })
            .collect();
        body["tools"] = if connection.provider == Provider::Google {
            json!([{"functionDeclarations": declarations}])
        } else {
            json!(declarations)
        };
    }
    body
}

/// Turns tool calls off for a request that has to answer. The tools stay
/// declared, because the conversation it sends holds earlier calls to them.
pub(crate) fn turn_tools_off(provider: Provider, body: &mut Value) {
    // Providers reject a tool choice on a request without tools.
    if body.get("tools").is_none() {
        return;
    }
    match provider {
        Provider::Anthropic => body["tool_choice"] = json!({"type":"none"}),
        Provider::Google => {
            body["toolConfig"] = json!({"functionCallingConfig":{"mode":"NONE"}});
        }
        Provider::OpenAi | Provider::Local => body["tool_choice"] = json!("none"),
    }
}

/// Adds Pipeline's own note after the newest tool results, which must lead the
/// message they are in.
pub(crate) fn append_note(provider: Provider, messages: &mut Vec<Value>, note: &str) {
    let (part, field) = match provider {
        // The developer's message, not the user's: that would start a new
        // turn, which ends the model's use of its earlier thinking.
        Provider::OpenAi => return messages.push(responses::message("developer", note)),
        Provider::Local => {
            // Some models' chat formats refuse a user message here.
            if let Some(result) = messages.last_mut().filter(|last| last["role"] == "tool") {
                if let Some(said) = result["content"].as_str() {
                    result["content"] = json!(format!("{said}\n\n{note}"));
                    return;
                }
            }
            return messages.push(json!({"role":"user","content":note}));
        }
        Provider::Anthropic => (json!({"type":"text","text":note}), "content"),
        Provider::Google => (json!({"text":note}), "parts"),
    };
    if let Some(parts) = messages
        .last_mut()
        .filter(|message| message["role"] == "user")
        .and_then(|message| message.get_mut(field))
        .and_then(Value::as_array_mut)
    {
        return parts.push(part);
    }
    let mut message = json!({"role":"user"});
    message[field] = json!([part]);
    messages.push(message);
}

pub(crate) fn encoded(value: &Value) -> usize {
    #[derive(Default)]
    struct Size(usize);
    impl std::io::Write for Size {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            self.0 += bytes.len();
            Ok(bytes.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    let mut sink = Size::default();
    serde_json::to_writer(&mut sink, value).expect("JSON values can be counted without I/O");
    sink.0
}

#[test]
fn counting_matches_the_encoded_request() {
    for value in [
        json!(null),
        json!(["é", "\n\t\"", "😄", null, 123.45, true]),
        json!({"name":"a".repeat(500000)}),
    ] {
        assert_eq!(encoded(&value), value.to_string().len());
    }
}

/// Replaces the turn's oldest tool images with a note until the request fits, so
/// a turn that reads many pages keeps its newest ones and goes on. The changes
/// stay in `messages`, so later requests of the turn send the same history.
///
/// Tool results change, and with them, for Anthropic, the thinking after them:
/// a thinking block is valid only while everything sent before it is unchanged,
/// and the API can reject a request that sends one back after such a change.
/// So every thinking block from the first changed message on is left out, and
/// stays out. The thinking still sent is the oldest, untouched, and any produced
/// after the change, so each block follows the one it was produced after. Text,
/// tool calls, and every other provider's parts stay byte-for-byte. OpenAI drops
/// such thinking itself.
pub(crate) fn make_room(
    connection: &Connection,
    instructions: &str,
    messages: &mut [Value],
    specs: &[Value],
) {
    let fixed = encoded(&body(connection, instructions, &[], specs));
    // Streaming adds a field to the body just before it is sent.
    let budget = MAX_BODY.saturating_sub(fixed + 128);
    let provider = connection.provider;
    let mut size: usize = messages.iter().map(|message| encoded(message) + 1).sum();
    let mut images: usize = messages.iter().map(|m| tool_images(provider, m)).sum();
    let mut first_changed = None;
    for (index, message) in messages.iter_mut().enumerate() {
        while size > budget || images > MAX_REQUEST_IMAGES {
            let Some(freed) = leave_out_image(provider, message) else {
                break;
            };
            first_changed = first_changed.or(Some(index));
            size = size.saturating_sub(freed);
            images -= 1;
        }
    }
    if let (Provider::Anthropic, Some(first)) = (provider, first_changed) {
        messages[first..].iter_mut().for_each(leave_out_thinking);
    }
}

/// Removes an Anthropic assistant message's thinking and keeps its text and
/// tool calls. All of a message's thinking goes, because the API checks the
/// blocks of one message together.
fn leave_out_thinking(message: &mut Value) {
    if message["role"] != "assistant" {
        return;
    }
    if let Some(blocks) = message.get_mut("content").and_then(Value::as_array_mut) {
        blocks.retain(|block| !is_thinking(block));
    }
}

fn is_thinking(block: &Value) -> bool {
    matches!(
        block["type"].as_str(),
        Some("thinking" | "redacted_thinking")
    )
}

fn is_tool_image(provider: Provider, part: &Value) -> bool {
    match provider {
        Provider::Anthropic => part["type"] == "image",
        Provider::Google => part.get("inlineData").is_some(),
        Provider::OpenAi => part["type"] == "input_image",
        Provider::Local => part["type"] == "image_url",
    }
}

/// Where a message keeps the parts that can be tool images, directly or, for
/// Anthropic, one level down in each tool result.
fn parts_key(provider: Provider) -> &'static str {
    match provider {
        Provider::Google => "parts",
        Provider::OpenAi => "output",
        Provider::Anthropic | Provider::Local => "content",
    }
}

/// The content arrays of one message that can hold tool images. An Anthropic
/// image sits inside its tool result; the others sit in the message.
fn image_parents(provider: Provider, message: &Value) -> Vec<&Vec<Value>> {
    match provider {
        Provider::Anthropic => message["content"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|block| block["content"].as_array())
            .collect(),
        _ => message[parts_key(provider)]
            .as_array()
            .into_iter()
            .collect(),
    }
}

fn tool_images(provider: Provider, message: &Value) -> usize {
    image_parents(provider, message)
        .into_iter()
        .flatten()
        .filter(|part| is_tool_image(provider, part))
        .count()
}

/// Leaves out the first tool image of these messages. False if there is none.
pub(crate) fn leave_out_oldest_image(provider: Provider, messages: &mut [Value]) -> bool {
    messages
        .iter_mut()
        .any(|message| leave_out_image(provider, message).is_some())
}

/// Leaves out the message's first tool image and returns the bytes saved.
fn leave_out_image(provider: Provider, message: &mut Value) -> Option<usize> {
    let top = message.get_mut(parts_key(provider))?.as_array_mut()?;
    let parts: Vec<&mut Vec<Value>> = if provider == Provider::Anthropic {
        top.iter_mut()
            .filter_map(|block| block.get_mut("content")?.as_array_mut())
            .collect()
    } else {
        vec![top]
    };
    for parts in parts {
        let Some(index) = parts.iter().position(|p| is_tool_image(provider, p)) else {
            continue;
        };
        let size = encoded(&parts[index]);
        if provider == Provider::Google {
            // Beside a function response, Gemini is only known to take media,
            // so the note goes in the response this image belongs to.
            parts.remove(index);
            let owner = parts[..index]
                .iter_mut()
                .rev()
                .find_map(|part| part.get_mut("functionResponse"));
            if let Some(response) = owner {
                let content = response["response"]["content"].as_str().unwrap_or_default();
                response["response"]["content"] = json!(format!("{content}\n{IMAGE_LEFT_OUT}"));
            }
        } else {
            parts[index] = text_part(provider, IMAGE_LEFT_OUT);
        }
        return Some(size.saturating_sub(IMAGE_LEFT_OUT.len()));
    }
    None
}

/// Lowers the reply ceiling of a built request.
pub(crate) fn limit_output(provider: Provider, body: &mut Value, tokens: u32) {
    match provider {
        Provider::Anthropic => body["max_tokens"] = json!(tokens),
        Provider::Google => body["generationConfig"]["maxOutputTokens"] = json!(tokens),
        Provider::OpenAi | Provider::Local => (),
    }
}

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

#[cfg(test)]
pub(crate) async fn request(
    client: &reqwest::Client,
    connection: &Connection,
    body: &Value,
) -> Result<Value, String> {
    exchange(client, connection, &mut body.clone(), None).await
}

/// The stream fields belong to this exchange alone. A local server reports
/// what it read only when asked. Restore the retry body
/// before yielding, even on an encoding error. The history and any images stay
/// in place.
fn request_bytes(body: &mut Value, provider: Provider, stream: bool) -> Result<Vec<u8>, String> {
    if !stream || provider == Provider::Google {
        return serde_json::to_vec(body).map_err(|e| e.to_string());
    }
    let map = body
        .as_object_mut()
        .ok_or("Expected a model request object")?;
    let mut fields = vec![("stream", json!(true))];
    if provider == Provider::Local {
        fields.push(("stream_options", json!({"include_usage": true})));
    }
    let originals: Vec<_> = fields
        .into_iter()
        .map(|(name, value)| (name, map.insert(name.into(), value)))
        .collect();
    let encoded = serde_json::to_vec(&map).map_err(|e| e.to_string());
    for (name, original) in originals {
        match original {
            Some(value) => map.insert(name.into(), value),
            None => map.remove(name),
        };
    }
    encoded
}

#[test]
fn stream_encoding_keeps_exact_bytes_and_the_retry_body() {
    for provider in [
        Provider::OpenAi,
        Provider::Google,
        Provider::Anthropic,
        Provider::Local,
    ] {
        for mut body in [
            json!({"messages":["Δ","\n"]}),
            json!({"stream":false,"store":false}),
        ] {
            let before = body.clone();
            let mut expected = before.clone();
            if provider != Provider::Google {
                expected["stream"] = json!(true);
            }
            if provider == Provider::Local {
                expected["stream_options"] = json!({"include_usage": true});
            }
            assert_eq!(
                request_bytes(&mut body, provider, true).unwrap(),
                serde_json::to_vec(&expected).unwrap()
            );
            assert_eq!(
                serde_json::to_vec(&body).unwrap(),
                serde_json::to_vec(&before).unwrap()
            );
        }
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
        let body = super::ollama::request(body, &connection.local, emit.is_some());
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
    request = super::authorize(connection.provider, request, &connection.key);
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
    let mut stream = super::streaming::Stream::new(connection.provider);
    let mut lines = super::ollama::Stream::default();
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
        (false, true) => super::ollama::reply(&bytes)?,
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

#[cfg(test)]
pub(crate) fn client() -> Result<reqwest::Client, String> {
    build_client(true)
}

/// A client with a short silence limit, so a test needn't wait 10 minutes.
#[cfg(test)]
pub(crate) fn client_with_silence(silence: Duration) -> Result<reqwest::Client, String> {
    crate::http_client::api::client(true, Some(silence))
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

fn build_client(no_proxy: bool) -> Result<reqwest::Client, String> {
    crate::http_client::api::client(no_proxy, Some(MODEL_SILENCE))
}

pub(crate) fn parse(provider: Provider, value: Value) -> Result<Reply, String> {
    let reply = match provider {
        Provider::OpenAi => parse_responses(value),
        _ => parse_message(provider, value),
    }?;
    validate(provider, reply)
}

fn parse_responses(value: Value) -> Result<Reply, String> {
    let reply = responses::decode(value)?;
    let truncated = match reply.stop {
        responses::Stop::Complete => false,
        responses::Stop::OutputLimit => true,
        responses::Stop::Blocked(_) => return Err(BLOCKED.into()),
        // The provider's own words can echo research text; don't journal them.
        responses::Stop::Failed(_) => {
            return Err("The model server could not finish this reply. It was not retried.".into())
        }
    };
    let calls = reply.calls.into_iter().filter(|_| !truncated);
    Ok(Reply {
        history: reply.items,
        text: reply.text,
        calls: calls
            .map(|call| {
                Ok(Call {
                    response_id: None,
                    id: call.id,
                    name: call.name,
                    arguments: arguments(&call.arguments)?,
                })
            })
            .collect::<Result<_, String>>()?,
        usage: reply.usage,
        truncated,
    })
}

/// A server can send an empty string for a tool without arguments.
fn arguments(text: &str) -> Result<Value, String> {
    if text.trim().is_empty() {
        return Ok(json!({}));
    }
    serde_json::from_str(text).map_err(|_| "Invalid tool arguments".into())
}

fn parse_message(provider: Provider, value: Value) -> Result<Reply, String> {
    let truncated = match provider {
        Provider::Anthropic => value["stop_reason"] == "max_tokens",
        Provider::Google => value["candidates"][0]["finishReason"] == "MAX_TOKENS",
        _ => value["choices"][0]["finish_reason"] == "length",
    };
    let (mut message, parts, usage) = match provider {
        Provider::Anthropic => {
            if !truncated
                && !matches!(
                    value["stop_reason"].as_str(),
                    Some("end_turn" | "tool_use" | "stop_sequence")
                )
            {
                return Err(BLOCKED.into());
            }
            (
                json!({"role":"assistant","content":value["content"]}),
                value["content"].clone(),
                value["usage"].clone(),
            )
        }
        Provider::Google => {
            let candidate = &value["candidates"][0];
            if !truncated && candidate["finishReason"] != "STOP" {
                return Err(BLOCKED.into());
            }
            (
                candidate["content"].clone(),
                candidate["content"]["parts"].clone(),
                value["usageMetadata"].clone(),
            )
        }
        _ => {
            let choice = &value["choices"][0];
            if !truncated
                && !matches!(
                    choice["finish_reason"].as_str(),
                    Some("stop" | "tool_calls")
                )
            {
                return Err(BLOCKED.into());
            }
            (
                choice["message"].clone(),
                Value::Null,
                value["usage"].clone(),
            )
        }
    };
    let mut text = String::new();
    let mut calls = Vec::new();
    if provider == Provider::Local {
        if message["role"] != "assistant" {
            return Err("Invalid assistant reply".into());
        }
        // The next request repeats the calls, so each gets its ID there too.
        for call in message["tool_calls"].as_array_mut().into_iter().flatten() {
            if call["id"].as_str().is_none_or(str::is_empty) {
                call["id"] = json!(new_call_id());
            }
            call["type"] = match call["type"].take() {
                Value::Null => json!("function"),
                kind => kind,
            };
            call["function"]["arguments"] =
                json!(arguments_as_text(&call["function"]["arguments"]));
        }
        text = message["content"]
            .as_str()
            .filter(|text| !text.is_empty())
            .or_else(|| message["refusal"].as_str())
            .unwrap_or_default()
            .into();
        let tool_calls = message["tool_calls"].as_array().into_iter().flatten();
        for call in tool_calls.filter(|_| !truncated) {
            if !call["type"].is_null() && call["type"] != "function" {
                return Err("Unsupported tool call type".into());
            }
            let name = call["function"]["name"].as_str().unwrap_or_default();
            let said = arguments_as_text(&call["function"]["arguments"]);
            // What can't be read stays as text, which the tool's schema refuses
            // in words the model can act on.
            let arguments = arguments(&said)
                .ok()
                .or_else(|| {
                    super::repair::arguments(&said).filter(|_| !super::repair::changes(name))
                })
                .unwrap_or_else(|| Value::String(said.clone()));
            calls.push(Call {
                response_id: None,
                id: call["id"].as_str().unwrap_or_default().into(),
                name: name.into(),
                arguments,
            });
        }
        for call in message["tool_calls"].as_array_mut().into_iter().flatten() {
            let function = &mut call["function"];
            function["arguments"] = json!(super::repair::repeated(
                function["name"].as_str().unwrap_or_default(),
                function["arguments"].as_str().unwrap_or_default(),
            ));
        }
    } else {
        // A Gemini reply that spent its whole limit on thinking has no parts.
        let no_parts = Vec::new();
        let parts = match parts.as_array() {
            Some(parts) => parts,
            None if truncated => &no_parts,
            None => return Err("Missing reply content".into()),
        };
        for (index, part) in parts.iter().enumerate() {
            if part["thought"] != true {
                if let Some(t) = part["text"].as_str() {
                    text.push_str(t);
                }
            }
            if truncated {
                continue;
            }
            if provider == Provider::Anthropic && part["type"] == "tool_use" {
                calls.push(Call {
                    response_id: None,
                    id: part["id"].as_str().unwrap_or_default().into(),
                    name: part["name"].as_str().unwrap_or_default().into(),
                    arguments: part["input"].clone(),
                });
            } else if let Some(call) = part.get("functionCall") {
                calls.push(Call {
                    response_id: call["id"].as_str().map(str::to_owned),
                    id: call["id"]
                        .as_str()
                        .map(str::to_owned)
                        .unwrap_or_else(|| format!("call-{index}")),
                    name: call["name"].as_str().unwrap_or_default().into(),
                    arguments: call["args"].clone(),
                });
            }
        }
    }
    Ok(Reply {
        history: vec![message],
        text,
        calls,
        usage,
        truncated,
    })
}

/// What every reply must satisfy before its text or calls are used.
/// Only a local model's arguments may still be text, which its tool refuses.
fn validate(provider: Provider, reply: Reply) -> Result<Reply, String> {
    let local = provider == Provider::Local;
    let calls = &reply.calls;
    if calls.len() > 128
        || calls.iter().any(|c| {
            c.id.is_empty()
                || c.id.len() > 512
                || c.name.is_empty()
                || c.name.len() > 200
                || !(c.arguments.is_object() || c.arguments.is_string() && local)
                || encoded(&c.arguments) > 256 * 1024
        })
    {
        return Err("Invalid or oversized tool calls".into());
    }
    let unique: std::collections::HashSet<_> = calls.iter().map(|c| &c.id).collect();
    if unique.len() != calls.len() {
        return Err("Duplicate tool call identifiers".into());
    }
    if reply.text.trim().is_empty() && calls.is_empty() && !reply.truncated {
        return Err("Model returned no assistant response".into());
    }
    Ok(reply)
}

pub(crate) fn tool_results(provider: Provider, results: Vec<(&Call, Value)>) -> Vec<Value> {
    match provider {
        Provider::Anthropic => vec![
            json!({"role":"user","content":results.into_iter().map(|(call,result)| json!({"type":"tool_result","tool_use_id":call.id,"is_error":result["success"]!=true,"content":content(&result,provider)})).collect::<Vec<_>>()}),
        ],
        Provider::Google => vec![
            json!({"role":"user","parts":results.into_iter().flat_map(|(call,result)| {
            let mut function=json!({"name":call.name,"response":{"success":result["success"],"content":text_content(&result)}});
            if let Some(id)=&call.response_id { function["id"]=json!(id); }
            let mut parts=vec![json!({"functionResponse":function})];
            parts.extend(content(&result,provider).into_iter().filter(|p|p.get("inlineData").is_some())); parts
        }).collect::<Vec<_>>()}),
        ],
        // Images stay in the result they belong to. A message from the user here
        // would start a new turn, which ends the model's use of its thinking.
        Provider::OpenAi => results
            .into_iter()
            .map(|(call, result)| {
                let text = json!({"success":result["success"],"content":text_content(&result)})
                    .to_string();
                let images: Vec<_> = content(&result, provider)
                    .into_iter()
                    .filter(|part| is_tool_image(provider, part))
                    .collect();
                if images.is_empty() {
                    return responses::call_output(&call.id, text);
                }
                let mut parts = vec![responses::text_part(&text)];
                parts.extend(images);
                responses::call_output(&call.id, parts)
            })
            .collect(),
        Provider::Local => {
            let mut messages = Vec::new();
            let mut images = Vec::new();
            for (call, result) in results {
                messages.push(json!({"role":"tool","tool_call_id":call.id,"content":json!({"success":result["success"],"content":text_content(&result)}).to_string()}));
                images.extend(
                    content(&result, provider)
                        .into_iter()
                        .filter(|p| p["type"] == "image_url"),
                );
            }
            if !images.is_empty() {
                messages.push(json!({"role":"user","content":images}));
            }
            messages
        }
    }
}
fn text_part(provider: Provider, text: &str) -> Value {
    match provider {
        Provider::Google => json!({"text":text}),
        Provider::OpenAi => responses::text_part(text),
        Provider::Anthropic | Provider::Local => json!({"type":"text","text":text}),
    }
}
fn text_content(result: &Value) -> String {
    result["contentItems"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|p| p["text"].as_str())
        .collect::<Vec<_>>()
        .join("\n")
}
fn content(result: &Value, provider: Provider) -> Vec<Value> {
    result["contentItems"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|part| {
            if let Some(text) = part["text"].as_str() {
                return Some(text_part(provider, text));
            }
            let url = part["imageUrl"].as_str()?;
            let (mime, data) = url.strip_prefix("data:")?.split_once(";base64,")?;
            Some(match provider {
                Provider::Anthropic => {
                    json!({"type":"image","source":{"type":"base64","media_type":mime,"data":data}})
                }
                Provider::Google => json!({"inlineData":{"mimeType":mime,"data":data}}),
                Provider::OpenAi => responses::image_part(url),
                Provider::Local => json!({"type":"image_url","image_url":{"url":url}}),
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn anthropic() -> Connection {
        Connection {
            provider: Provider::Anthropic,
            endpoint: "http://127.0.0.1:1/v1/messages".into(),
            key: "test-key".into(),
            model: "test-model".into(),
            effort: None,
            thinking: None,
            local: Default::default(),
        }
    }

    fn thinking(number: usize) -> Value {
        json!({"type":"thinking","thinking":"","signature":format!("signed-{number}")})
    }

    /// One tool round: a reply that opens with `opening` and calls a tool, then
    /// the call's result, holding one small image when `image` is set.
    fn round(number: usize, opening: Value, image: bool) -> Vec<Value> {
        let call = Call {
            id: format!("call-{number}"),
            name: "workbench_paper_page".into(),
            response_id: None,
            arguments: json!({}),
        };
        let text = format!("page-{number}");
        let mut items = vec![json!({"type":"inputText","text":text})];
        if image {
            let url = format!("data:image/png;base64,PAGE{number:04}");
            items.push(json!({"type":"inputImage","imageUrl":url}));
        }
        let reply = json!({"role":"assistant","content":[
            opening,
            {"type":"text","text":format!("Reading page {number}")},
            {"type":"tool_use","id":call.id,"name":call.name,"input":{}}
        ]});
        let result = json!({"success":true,"contentItems":items});
        let mut messages = vec![reply];
        messages.extend(tool_results(Provider::Anthropic, vec![(&call, result)]));
        messages
    }

    /// The thinking blocks sent, in order.
    fn thinking_sent(messages: &[Value]) -> Vec<&Value> {
        messages
            .iter()
            .flat_map(|message| message["content"].as_array().into_iter().flatten())
            .filter(|block| is_thinking(block))
            .collect()
    }

    #[test]
    fn an_anthropic_request_sends_no_thinking_after_an_image_it_left_out() {
        let conn = anthropic();
        let mut messages = initial(Provider::Anthropic, "instructions", "question");
        for number in 0..20 {
            messages.extend(round(number, thinking(number), true));
        }
        // Twenty images fit, so the turn's thinking is all sent.
        let before = messages.clone();
        make_room(&conn, "instructions", &mut messages, &[]);
        assert_eq!(messages, before);
        assert_eq!(thinking_sent(&messages).len(), 20);

        // A twenty-first leaves out the oldest, in messages[2]. The thinking
        // before it goes as it was and none after it does; every reply keeps
        // its text and its call.
        let sealed = json!({"type":"redacted_thinking","data":"sealed-20"});
        messages.extend(round(20, sealed, true));
        make_room(&conn, "instructions", &mut messages, &[]);
        let request = body(&conn, "instructions", &messages, &[]);
        let sent = request["messages"].as_array().unwrap();
        assert_eq!(sent.len(), 43);
        assert_eq!(request.to_string().matches("was left out").count(), 1);
        assert_eq!(sent[2]["content"][0]["content"][1]["text"], IMAGE_LEFT_OUT);
        assert_eq!(sent[1], before[1]);
        assert_eq!(thinking_sent(sent), [&thinking(0)]);
        for (number, reply) in sent.iter().skip(1).step_by(2).enumerate() {
            let blocks = reply["content"].as_array().unwrap();
            assert_eq!(blocks.len(), if number == 0 { 3 } else { 2 });
            let [.., text, call] = blocks.as_slice() else {
                panic!("{reply}");
            };
            assert_eq!(text["text"], format!("Reading page {number}"));
            assert_eq!(call["id"], format!("call-{number}"));
        }

        // The next round leaves out the next image, in messages[4], so the
        // newest reply, produced before that change, loses its thinking too.
        messages.extend(round(21, thinking(21), true));
        make_room(&conn, "instructions", &mut messages, &[]);
        assert_eq!(
            messages[4]["content"][0]["content"][1]["text"],
            IMAGE_LEFT_OUT
        );
        assert_eq!(thinking_sent(&messages), [&thinking(0)]);

        // Thinking produced after the last change stays while nothing else
        // changes, because it follows the same blocks it was produced after.
        messages.extend(round(22, thinking(22), false));
        let fits = messages.clone();
        make_room(&conn, "instructions", &mut messages, &[]);
        assert_eq!(messages, fits);
        assert_eq!(thinking_sent(&messages), [&thinking(0), &thinking(22)]);
    }
}
