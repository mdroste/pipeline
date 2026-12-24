//! Bounded SSE assembly. Only complete, terminal provider replies enter the
//! tool loop. Text deltas are presentation only; signatures and tool arguments
//! are retained in native messages and never emitted as assistant text.
use super::{responses::MESSAGE_BREAK, wire};
use crate::connections::ApiProvider as Provider;
use serde_json::{json, Value};
use std::collections::BTreeMap;

/// A sanity cap on the raw SSE bytes of one reply. Framing and per-event JSON
/// envelopes make the wire several times larger than the reply itself, so
/// this is far above the cap on what a reply may assemble.
const MAX_STREAM: usize = 64 * 1024 * 1024;
/// The most a streamed reply may retain. The next request carries the reply,
/// so this stays well under the request limit.
const MAX_ASSEMBLED: usize = wire::MAX_TOOL_RESULT;

pub(crate) struct Stream {
    provider: Provider,
    pending: Vec<u8>,
    /// Leading bytes of `pending` already searched for a line feed.
    scanned: usize,
    data: String,
    value: Value,
    /// Tool calls, or for Anthropic and OpenAI every part of the reply.
    calls: BTreeMap<usize, Value>,
    /// The OpenAI output item whose text arrived last.
    speaking: Option<usize>,
    inputs: BTreeMap<usize, String>,
    done: bool,
    total: usize,
    assembled: usize,
}

impl Stream {
    pub fn new(provider: Provider) -> Self {
        Self {
            provider,
            pending: vec![],
            scanned: 0,
            data: String::new(),
            calls: BTreeMap::new(),
            speaking: None,
            inputs: BTreeMap::new(),
            done: false,
            total: 0,
            assembled: 0,
            value: match provider {
                Provider::Anthropic => json!({"content":[],"usage":{}}),
                Provider::Google => json!({"candidates":[{"content":{"role":"model","parts":[]}}]}),
                // The last event carries the whole response.
                Provider::OpenAi => Value::Null,
                Provider::Local => {
                    json!({"choices":[{"message":{"role":"assistant","content":""}}]})
                }
            },
        }
    }

    pub fn push(&mut self, bytes: &[u8], emit: &mut dyn FnMut(&str)) -> Result<(), String> {
        self.total += bytes.len();
        if self.total > MAX_STREAM {
            return Err("The model stream exceeded 64 MB".into());
        }
        self.pending.extend_from_slice(bytes);
        if self.pending.len() + self.data.len() > wire::MAX_BODY {
            return Err("A model stream event exceeded 8 MB".into());
        }
        // Lines are read in place and removed together once the chunk is
        // done, also when one fails, leaving what a per-line removal would.
        let mut consumed = 0;
        let result = self.lines(&mut consumed, emit);
        self.pending.drain(..consumed);
        self.scanned = if result.is_ok() {
            self.pending.len()
        } else {
            0
        };
        result
    }

    /// Handles each complete line of `pending`, setting `consumed` past the
    /// last line handled (the failing one, on error).
    fn lines(&mut self, consumed: &mut usize, emit: &mut dyn FnMut(&str)) -> Result<(), String> {
        let mut from = self.scanned;
        while let Some(offset) = memchr::memchr(b'\n', &self.pending[from..]) {
            let start = *consumed;
            let end = from + offset;
            *consumed = end + 1;
            from = end + 1;
            let line = std::str::from_utf8(&self.pending[start..=end])
                .map_err(|_| "Invalid UTF-8 in model stream")?
                .trim_end_matches(['\r', '\n']);
            if let Some(data) = line.strip_prefix("data:") {
                self.data.push_str(data.strip_prefix(' ').unwrap_or(data));
                self.data.push('\n');
            } else if line.is_empty() && !self.data.is_empty() {
                let data = std::mem::take(&mut self.data);
                self.event(data.trim_end_matches('\n'), emit)?;
            }
        }
        Ok(())
    }

    fn event(&mut self, data: &str, emit: &mut dyn FnMut(&str)) -> Result<(), String> {
        if self.done {
            return Err("Unexpected data after model stream completion".into());
        }
        if data == "[DONE]" && self.provider == Provider::Local {
            self.done = true;
            return Ok(());
        }
        let event: Value =
            serde_json::from_str(data).map_err(|_| "Invalid JSON in model stream")?;
        if event.get("error").is_some() || event["type"] == "error" {
            return Err(
                "Model server reported a streaming error; the request was not retried".into(),
            );
        }
        match self.provider {
            Provider::OpenAi => self.response_event(event, emit)?,
            Provider::Local => {
                if event["usage"].is_object() {
                    self.value["usage"] = event["usage"].clone();
                }
                for choice in event["choices"].as_array().into_iter().flatten() {
                    if choice["index"].as_u64().unwrap_or(0) != 0 {
                        continue;
                    }
                    let delta = &choice["delta"];
                    for field in ["content", "refusal"] {
                        if let Some(text) = delta[field].as_str() {
                            keep(&mut self.assembled, text.len())?;
                            append(&mut self.value["choices"][0]["message"][field], text);
                            emit(text);
                        }
                    }
                    // Some OpenAI-compatible reasoning servers require these
                    // opaque fields on subsequent tool exchanges.
                    for field in ["reasoning_content", "reasoning"] {
                        if let Some(text) = delta[field].as_str() {
                            keep(&mut self.assembled, text.len())?;
                            append(&mut self.value["choices"][0]["message"][field], text);
                        }
                    }
                    for call in delta["tool_calls"].as_array().into_iter().flatten() {
                        // Without an index, a call that has an ID or a name
                        // starts here, and anything else continues the last.
                        let starts = !call["id"].is_null() || !call["function"]["name"].is_null();
                        let index = match (&call["index"], starts) {
                            (Value::Null, true) => self.calls.len(),
                            (Value::Null, false) => self.calls.len().saturating_sub(1),
                            _ => index(call)?,
                        };
                        if index >= 128 {
                            return Err("Invalid streamed content index".into());
                        }
                        let target = self.calls.entry(index).or_insert_with(|| json!({"type":"function","id":"","function":{"name":"","arguments":""}}));
                        if let Some(id) = call["id"].as_str() {
                            keep(&mut self.assembled, id.len())?;
                            append(&mut target["id"], id);
                        }
                        if let Some(kind) = call["type"].as_str() {
                            if kind != "function" {
                                return Err("Unsupported streamed tool type".into());
                            }
                        }
                        if call["function"]["arguments"].is_object() {
                            let whole = call["function"]["arguments"].to_string();
                            keep(&mut self.assembled, whole.len())?;
                            append(&mut target["function"]["arguments"], &whole);
                        }
                        for field in ["name", "arguments"] {
                            if let Some(text) = call["function"][field].as_str() {
                                keep(&mut self.assembled, text.len())?;
                                append(&mut target["function"][field], text);
                            }
                        }
                    }
                    if !choice["finish_reason"].is_null() {
                        self.value["choices"][0]["finish_reason"] = choice["finish_reason"].clone();
                    }
                }
            }
            Provider::Anthropic => match event["type"].as_str() {
                Some("message_start") => {
                    self.value["usage"] = event["message"]["usage"].clone();
                }
                Some("content_block_start") => {
                    let index = index(&event)?;
                    keep(
                        &mut self.assembled,
                        event["content_block"].to_string().len(),
                    )?;
                    if self
                        .calls
                        .insert(index, event["content_block"].clone())
                        .is_some()
                    {
                        return Err("Duplicate streamed content block".into());
                    }
                    if event["content_block"]["type"] == "text" {
                        if let Some(text) = event["content_block"]["text"].as_str() {
                            emit(text);
                        }
                    }
                }
                Some("content_block_delta") => {
                    let index = index(&event)?;
                    let target = self
                        .calls
                        .get_mut(&index)
                        .ok_or("Missing streamed content block")?;
                    let delta = &event["delta"];
                    match delta["type"].as_str() {
                        Some("text_delta") => {
                            let text = delta["text"].as_str().ok_or("Missing text delta")?;
                            keep(&mut self.assembled, text.len())?;
                            append(&mut target["text"], text);
                            emit(text);
                        }
                        Some("input_json_delta") => {
                            let text = delta["partial_json"]
                                .as_str()
                                .ok_or("Missing argument delta")?;
                            keep(&mut self.assembled, text.len())?;
                            self.inputs.entry(index).or_default().push_str(text);
                        }
                        Some("thinking_delta") => {
                            let text =
                                delta["thinking"].as_str().ok_or("Missing thinking delta")?;
                            keep(&mut self.assembled, text.len())?;
                            append(&mut target["thinking"], text);
                        }
                        Some("signature_delta") => {
                            let text = delta["signature"]
                                .as_str()
                                .ok_or("Missing signature delta")?;
                            keep(&mut self.assembled, text.len())?;
                            append(&mut target["signature"], text);
                        }
                        _ => (),
                    }
                }
                Some("message_delta") => {
                    self.value["stop_reason"] = event["delta"]["stop_reason"].clone();
                    if let Some(usage) = event["usage"].as_object() {
                        if !self.value["usage"].is_object() {
                            self.value["usage"] = json!({});
                        }
                        self.value["usage"]
                            .as_object_mut()
                            .unwrap()
                            .extend(usage.clone());
                    }
                }
                Some("message_stop") => self.done = true,
                _ => (),
            },
            Provider::Google => {
                if event["usageMetadata"].is_object() {
                    self.value["usageMetadata"] = event["usageMetadata"].clone();
                }
                for candidate in event["candidates"].as_array().into_iter().flatten() {
                    if candidate["index"].as_u64().unwrap_or(0) != 0 {
                        continue;
                    }
                    for part in candidate["content"]["parts"]
                        .as_array()
                        .into_iter()
                        .flatten()
                    {
                        keep(&mut self.assembled, part.to_string().len())?;
                        if part["thought"] != true {
                            if let Some(text) = part["text"].as_str() {
                                emit(text);
                            }
                        }
                        self.value["candidates"][0]["content"]["parts"]
                            .as_array_mut()
                            .unwrap()
                            .push(part.clone());
                    }
                    if !candidate["finishReason"].is_null() {
                        self.value["candidates"][0]["finishReason"] =
                            candidate["finishReason"].clone();
                    }
                }
            }
        }
        Ok(())
    }

    /// OpenAI's Responses events. Each finished item is kept as it was sent,
    /// because its encrypted thinking is complete only then.
    fn response_event(
        &mut self,
        mut event: Value,
        emit: &mut dyn FnMut(&str),
    ) -> Result<(), String> {
        match event["type"].as_str().unwrap_or_default() {
            "response.output_text.delta" | "response.refusal.delta" => {
                let text = event["delta"].as_str().ok_or("Missing text delta")?;
                if text.is_empty() {
                    return Ok(());
                }
                let item = output_index(&event)?;
                if self.speaking.is_some_and(|last| last != item) {
                    emit(MESSAGE_BREAK);
                }
                self.speaking = Some(item);
                emit(text);
            }
            "response.output_item.done" => {
                let item = event["item"].take();
                keep(&mut self.assembled, wire::encoded(&item))?;
                if self.calls.insert(output_index(&event)?, item).is_some() {
                    return Err("Duplicate streamed output item".into());
                }
            }
            "response.completed" | "response.incomplete" => {
                self.value = event["response"].take();
                self.done = true;
            }
            "response.failed" => {
                return Err(
                    "Model server reported a streaming error; the request was not retried".into(),
                )
            }
            _ => (),
        }
        Ok(())
    }

    pub fn finish(mut self) -> Result<Value, String> {
        if !self.pending.iter().all(u8::is_ascii_whitespace)
            || !self.data.is_empty()
            || (self.provider != Provider::Google && !self.done)
        {
            return Err(
                "The model stream ended before completion; the request was not retried".into(),
            );
        }
        match self.provider {
            Provider::Anthropic => {
                // A tool without arguments streams an empty delta and keeps the
                // block's own `input: {}`. A reply cut off at the length limit
                // can end mid-argument, and its calls never run.
                let truncated = self.value["stop_reason"] == "max_tokens";
                for (index, input) in self.inputs {
                    if truncated || input.trim().is_empty() {
                        continue;
                    }
                    self.calls.get_mut(&index).ok_or("Missing tool block")?["input"] =
                        serde_json::from_str(&input)
                            .map_err(|_| "Invalid streamed tool arguments")?;
                }
                self.value["content"] = json!(self.calls.into_values().collect::<Vec<_>>());
            }
            Provider::OpenAi if !self.calls.is_empty() => {
                self.value["output"] = json!(self.calls.into_values().collect::<Vec<_>>())
            }
            Provider::Local if !self.calls.is_empty() => {
                self.value["choices"][0]["message"]["tool_calls"] =
                    json!(self.calls.into_values().collect::<Vec<_>>())
            }
            _ => (),
        }
        Ok(self.value)
    }
}
fn index(value: &Value) -> Result<usize, String> {
    value["index"]
        .as_u64()
        .filter(|n| *n < 128)
        .map(|n| n as usize)
        .ok_or_else(|| "Invalid streamed content index".into())
}
/// Thinking, notes, and calls are separate items, so a reply can hold more of
/// them than it may hold calls.
fn output_index(event: &Value) -> Result<usize, String> {
    event["output_index"]
        .as_u64()
        .filter(|n| *n < 1024)
        .map(|n| n as usize)
        .ok_or_else(|| "Invalid streamed output index".into())
}
/// Counts what a reply retains, so the cap applies to the assembled reply
/// rather than to the SSE framing around it.
fn keep(assembled: &mut usize, n: usize) -> Result<(), String> {
    *assembled += n;
    if *assembled > MAX_ASSEMBLED {
        return Err("The model reply exceeded 4 MB".into());
    }
    Ok(())
}
fn append(value: &mut Value, text: &str) {
    match value {
        Value::String(joined) => joined.push_str(text),
        _ => *value = Value::String(text.to_owned()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The assembled reply and emitted text, or the first error, when `bytes`
    /// arrive in the given chunks.
    fn assemble(
        provider: Provider,
        bytes: &[u8],
        chunks: impl IntoIterator<Item = usize>,
    ) -> Result<(Value, String), String> {
        let mut stream = Stream::new(provider);
        let mut text = String::new();
        let mut rest = bytes;
        for size in chunks {
            let (chunk, after) = rest.split_at(size.min(rest.len()));
            stream.push(chunk, &mut |delta| text.push_str(delta))?;
            rest = after;
        }
        stream.push(rest, &mut |delta| text.push_str(delta))?;
        Ok((stream.finish()?, text))
    }

    fn chat_stream(newline: &str) -> String {
        let deltas = ["Café ", "naïve — ", "日本語 ", "🎉"];
        let mut bytes = String::new();
        for (index, delta) in deltas.iter().enumerate() {
            let event = json!({"choices":[{"index":0,"delta":{"content":delta}}]});
            // Comments, other fields, and an event split over two data lines.
            bytes.push_str(&format!(
                ": keep-alive {index}{newline}event: delta{newline}"
            ));
            let event = event.to_string();
            let (head, tail) = event.split_at(event.find("\"delta\"").unwrap());
            bytes.push_str(&format!(
                "data: {head}{newline}data:{tail}{newline}{newline}"
            ));
        }
        let stop = json!({"choices":[{"index":0,"delta":{},"finish_reason":"stop"}]});
        bytes.push_str(&format!(
            "data: {stop}{newline}{newline}data: [DONE]{newline}{newline}"
        ));
        bytes
    }

    #[test]
    fn chunks_split_inside_utf8_and_crlf_assemble_the_same_reply() {
        for newline in ["\n", "\r\n", "\r\r\n"] {
            let bytes = chat_stream(newline);
            let bytes = bytes.as_bytes();
            let whole = assemble(Provider::Local, bytes, []).unwrap();
            assert_eq!(whole.1, "Café naïve — 日本語 🎉");
            let mut inside_utf8 = 0;
            let mut inside_crlf = 0;
            for split in 0..=bytes.len() {
                if split > 0 && split < bytes.len() {
                    inside_utf8 += usize::from(bytes[split] & 0xC0 == 0x80);
                    inside_crlf += usize::from(bytes[split - 1] == b'\r');
                }
                assert_eq!(
                    assemble(Provider::Local, bytes, [split]).as_ref(),
                    Ok(&whole),
                    "{newline:?} split at {split}"
                );
            }
            assert!(inside_utf8 > 10);
            assert_eq!(inside_crlf > 0, newline != "\n");
            for size in 1..=9 {
                let chunks = std::iter::repeat_n(size, bytes.len() / size);
                assert_eq!(
                    assemble(Provider::Local, bytes, chunks).as_ref(),
                    Ok(&whole),
                    "{newline:?} in chunks of {size}"
                );
            }
        }
    }

    #[test]
    fn invalid_utf8_fails_its_line_and_unfinished_bytes_fail_the_stream() {
        let mut stream = Stream::new(Provider::Local);
        assert_eq!(
            stream.push(b"data: \xff\n", &mut |_| {}).unwrap_err(),
            "Invalid UTF-8 in model stream"
        );
        // The error is the line's, wherever the chunk ends.
        let mut stream = Stream::new(Provider::Local);
        stream.push(b"data: \xc3", &mut |_| {}).unwrap();
        assert_eq!(
            stream.push(b"(\n", &mut |_| {}).unwrap_err(),
            "Invalid UTF-8 in model stream"
        );
        let mut stream = Stream::new(Provider::Local);
        stream.push(b"data: \xff", &mut |_| {}).unwrap();
        assert!(stream.finish().is_err());
        // Trailing whitespace without a line feed still ends a stream.
        let mut stream = Stream::new(Provider::Local);
        stream
            .push(b"data: [DONE]\r\n\r\n \t\r", &mut |_| {})
            .unwrap();
        assert!(stream.finish().is_ok());
    }

    #[test]
    fn a_failed_line_leaves_the_lines_after_it_pending() {
        let mut stream = Stream::new(Provider::Local);
        assert_eq!(
            stream
                .push(b"data: {bad\n\ndata: [DONE]\n\npartial", &mut |_| {})
                .unwrap_err(),
            "Invalid JSON in model stream"
        );
        assert_eq!(stream.pending, b"data: [DONE]\n\npartial");
        stream.push(b"", &mut |_| {}).unwrap();
        assert!(stream.done);
        assert_eq!(stream.pending, b"partial");
        assert!(stream.finish().is_err());
    }

    #[test]
    fn the_event_cap_counts_unread_lines_and_assembled_data() {
        let cap = "A model stream event exceeded 8 MB";
        // Checked before the chunk's lines are read, so one chunk holding a
        // whole event over the cap fails even though its lines are complete.
        let event = format!("data: {}\n\n", "a".repeat(wire::MAX_BODY));
        let mut stream = Stream::new(Provider::Local);
        assert_eq!(stream.push(event.as_bytes(), &mut |_| {}).unwrap_err(), cap);
        // Assembled data lines and the unfinished line count together, up to
        // exactly the cap.
        let line = format!("data: {}\n", "a".repeat(5 * 1024 * 1024));
        let data = line.len() - "data: ".len();
        let mut stream = Stream::new(Provider::Local);
        stream.push(line.as_bytes(), &mut |_| {}).unwrap();
        assert_eq!(stream.data.len(), data);
        let partial = "b".repeat(wire::MAX_BODY - data);
        stream.push(partial.as_bytes(), &mut |_| {}).unwrap();
        assert_eq!(stream.push(b"b", &mut |_| {}).unwrap_err(), cap);
    }
}
