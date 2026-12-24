//! Ollama's own chat format, translated to and from Chat Completions so both
//! runtimes keep one tool loop for every local server.
//!
//! Ollama's OpenAI-compatible route drops the oldest messages of a prompt that
//! doesn't fit, which can be the document itself, and answers as if nothing
//! happened. Its own route can be told not to. It also takes a window size and
//! keeps the model's recommended sampling.
use super::wire::{MAX_BODY, MAX_TOOL_RESULT};
use crate::connections::local_server::LocalServer;
use serde_json::{json, Map, Value};

const ENDED: &str = "The model stream ended before completion; the request was not retried";
const FAILED: &str = "Model server reported a streaming error; the request was not retried";

/// A Chat Completions request as Ollama takes it.
pub(crate) fn request(chat: &Value, server: &LocalServer, stream: bool) -> Value {
    let mut body = Map::new();
    body.insert("model".into(), chat["model"].clone());
    body.insert("messages".into(), json!(messages(&chat["messages"])));
    body.insert("stream".into(), json!(stream));
    // Too long is an error, before the reply and during it.
    body.insert("truncate".into(), json!(false));
    body.insert("shift".into(), json!(false));
    // Ollama has no way to list tools and turn them off.
    if chat["tools"].is_array() && chat["tool_choice"] != "none" {
        body.insert("tools".into(), chat["tools"].clone());
    }
    let format = &chat["response_format"]["json_schema"]["schema"];
    if format.is_object() {
        body.insert("format".into(), format.clone());
    }
    if let Some(think) = think(chat["reasoning_effort"].as_str(), format, server) {
        body.insert("think".into(), think);
    }
    let mut options = Map::new();
    if let Some(window) = server.requested_window {
        options.insert("num_ctx".into(), json!(window));
    }
    if let Some(limit) = chat["max_completion_tokens"].as_u64() {
        options.insert("num_predict".into(), json!(limit));
    }
    if !options.is_empty() {
        body.insert("options".into(), Value::Object(options));
    }
    Value::Object(body)
}

/// Ollama's thinking setting for one of Pipeline's levels. It applies a
/// required format only after a model that can think has done so, and ignores
/// the format otherwise, so such a request always lets it think.
fn think(effort: Option<&str>, format: &Value, server: &LocalServer) -> Option<Value> {
    if server.thinks == Some(false) {
        return None;
    }
    match effort? {
        "none" if format.is_object() => server.thinks.filter(|thinks| *thinks).map(Value::Bool),
        "none" => Some(json!(false)),
        "minimal" | "low" => Some(json!("low")),
        "medium" => Some(json!("medium")),
        "max" => Some(json!("max")),
        _ => Some(json!("high")),
    }
}

/// Text parts become messages of their own, as Ollama's own translation makes
/// them. That also ends a message after text that several requests share, which
/// some models need before they can reuse it.
fn messages(chat: &Value) -> Vec<Value> {
    let chat = chat.as_array().map(Vec::as_slice).unwrap_or_default();
    let mut out = Vec::new();
    for message in chat {
        let role = &message["role"];
        let mut last = json!({"role": role, "content": ""});
        match &message["content"] {
            Value::String(text) => last["content"] = json!(text),
            Value::Array(parts) => {
                let mut texts: Vec<&Value> = parts
                    .iter()
                    .filter(|part| part["type"] == "text")
                    .map(|part| &part["text"])
                    .collect();
                let images: Vec<&str> = parts
                    .iter()
                    .filter_map(|part| part["image_url"]["url"].as_str()?.split_once(";base64,"))
                    .map(|(_, data)| data)
                    .collect();
                if let Some(text) = texts.pop() {
                    last["content"] = text.clone();
                }
                out.extend(
                    texts
                        .into_iter()
                        .map(|text| json!({"role": role, "content": text})),
                );
                if !images.is_empty() {
                    last["images"] = json!(images);
                }
            }
            _ => (),
        }
        if let Some(thinking) = ["reasoning", "reasoning_content"]
            .iter()
            .find_map(|field| message[*field].as_str())
        {
            last["thinking"] = json!(thinking);
        }
        if let Some(calls) = message["tool_calls"].as_array() {
            last["tool_calls"] = calls.iter().map(call).collect();
        }
        if role == "tool" {
            last["tool_call_id"] = message["tool_call_id"].clone();
            if let Some(name) = tool_name(chat, &message["tool_call_id"]) {
                last["tool_name"] = name.clone();
            }
        }
        out.push(last);
    }
    out
}

/// Ollama takes a call's arguments as JSON rather than as text holding JSON.
fn call(call: &Value) -> Value {
    let arguments = call["function"]["arguments"]
        .as_str()
        .and_then(|text| serde_json::from_str::<Value>(text).ok())
        .filter(Value::is_object)
        .unwrap_or_else(|| json!({}));
    json!({
        "id": call["id"],
        "function": {"name": call["function"]["name"], "arguments": arguments}
    })
}

fn tool_name<'a>(chat: &'a [Value], id: &Value) -> Option<&'a Value> {
    chat.iter()
        .rev()
        .filter_map(|message| message["tool_calls"].as_array())
        .flatten()
        .find(|call| call["id"] == *id)
        .map(|call| &call["function"]["name"])
}

/// A whole reply, as a Chat Completions one.
pub(crate) fn reply(bytes: &[u8]) -> Result<Value, String> {
    let mut stream = Stream::default();
    stream.push(bytes, &mut |_| ())?;
    stream.finish()
}

/// Ollama puts a model program's error, itself JSON, in a string. This gives
/// the words alone, in the shape other servers use.
pub(crate) fn error(bytes: &[u8]) -> Vec<u8> {
    let Ok(outer) = serde_json::from_slice::<Value>(bytes) else {
        return bytes.to_vec();
    };
    let Some(text) = outer["error"].as_str() else {
        return bytes.to_vec();
    };
    let inner = serde_json::from_str::<Value>(text).unwrap_or_default();
    let message = inner["error"]["message"]
        .as_str()
        .or_else(|| inner["error"].as_str())
        .unwrap_or(text);
    json!({"error": {"message": message}})
        .to_string()
        .into_bytes()
}

/// A streamed reply: one JSON object on each line, the last marked `done`.
/// Limits match those of the other streams.
#[derive(Default)]
pub(crate) struct Stream {
    pending: Vec<u8>,
    content: String,
    thinking: String,
    calls: Vec<Value>,
    last: Option<Value>,
}

impl Stream {
    pub(crate) fn push(&mut self, bytes: &[u8], emit: &mut dyn FnMut(&str)) -> Result<(), String> {
        self.pending.extend_from_slice(bytes);
        let mut consumed = 0;
        let mut result = Ok(());
        while let Some(length) = memchr::memchr(b'\n', &self.pending[consumed..]) {
            let line = consumed..consumed + length;
            consumed += length + 1;
            let line = self.pending[line].to_vec();
            result = self.line(&line, emit);
            if result.is_err() {
                break;
            }
        }
        self.pending.drain(..consumed);
        if self.pending.len() > MAX_BODY {
            return Err("A model stream event exceeded 8 MB".into());
        }
        result
    }

    fn line(&mut self, line: &[u8], emit: &mut dyn FnMut(&str)) -> Result<(), String> {
        if line.iter().all(u8::is_ascii_whitespace) {
            return Ok(());
        }
        if self.last.is_some() {
            return Err("Unexpected data after model stream completion".into());
        }
        let event: Value =
            serde_json::from_slice(line).map_err(|_| "Invalid JSON in model stream")?;
        if event.get("error").is_some() {
            return Err(FAILED.into());
        }
        let message = &event["message"];
        if let Some(text) = message["content"].as_str().filter(|text| !text.is_empty()) {
            self.content.push_str(text);
            emit(text);
        }
        self.thinking
            .push_str(message["thinking"].as_str().unwrap_or_default());
        self.calls.extend(
            message["tool_calls"]
                .as_array()
                .into_iter()
                .flatten()
                .cloned(),
        );
        let kept = self.content.len()
            + self.thinking.len()
            + self.calls.iter().map(super::wire::encoded).sum::<usize>();
        if kept > MAX_TOOL_RESULT {
            return Err("The model reply exceeded 4 MB".into());
        }
        if event["done"] == true {
            self.last = Some(event);
        }
        Ok(())
    }

    pub(crate) fn finish(mut self) -> Result<Value, String> {
        let rest = std::mem::take(&mut self.pending);
        self.line(&rest, &mut |_| ())?;
        let last = self.last.ok_or(ENDED)?;
        let mut message = json!({"role": "assistant", "content": self.content});
        if !self.thinking.is_empty() {
            message["reasoning"] = json!(self.thinking);
        }
        let truncated = last["done_reason"] == "length";
        let finish_reason = match (truncated, self.calls.is_empty()) {
            (true, _) => "length",
            (false, false) => "tool_calls",
            (false, true) => "stop",
        };
        if !self.calls.is_empty() {
            message["tool_calls"] = self
                .calls
                .iter()
                .map(|call| {
                    let id = call["id"]
                        .as_str()
                        .filter(|id| !id.is_empty())
                        .map(str::to_owned)
                        .unwrap_or_else(super::records::new_call_id);
                    json!({"id": id, "type": "function", "function": {
                        "name": call["function"]["name"],
                        "arguments": call["function"]["arguments"].to_string(),
                    }})
                })
                .collect();
        }
        let mut reply = json!({"choices": [{
            "index": 0, "finish_reason": finish_reason, "message": message
        }]});
        if let (Some(read), Some(written)) = (
            last["prompt_eval_count"].as_u64(),
            last["eval_count"].as_u64(),
        ) {
            reply["usage"] = json!({"prompt_tokens": read, "completion_tokens": written});
            // The same fields llama.cpp gives, from nanoseconds. The prompt's
            // count includes what was already in memory; its time doesn't.
            let ms = |name: &str| last[name].as_f64().unwrap_or(0.0) / 1e6;
            reply["timings"] = json!({
                "prompt_n": read, "prompt_ms": ms("prompt_eval_duration"),
                "predicted_n": written, "predicted_ms": ms("eval_duration"),
                "prompt_n_includes_reused": true,
            });
        }
        Ok(reply)
    }
}

#[cfg(test)]
mod tests;
