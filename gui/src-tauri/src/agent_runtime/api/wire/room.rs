//! Keeping a long turn within a request's size and image limits.
use super::{body, MAX_BODY};
use crate::agent_runtime::api::tool_output::text_part;
use crate::connections::{ApiConnection as Connection, ApiProvider as Provider};
use serde_json::{json, Value};

/// Tool images one request carries. Anthropic tightens its size limit on every
/// image of a request holding more than 20, and a rendered page can exceed it.
pub(crate) const MAX_REQUEST_IMAGES: usize = 20;

/// What the model reads in place of an image a later request left out.
pub(super) const IMAGE_LEFT_OUT: &str = "An image from this result was left out to keep the request within its size limit. The result's text still identifies it. Request it again if you need to see it.";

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

pub(super) fn is_thinking(block: &Value) -> bool {
    matches!(
        block["type"].as_str(),
        Some("thinking" | "redacted_thinking")
    )
}

pub(in crate::agent_runtime::api) fn is_tool_image(provider: Provider, part: &Value) -> bool {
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
