//! Tool output records and provider media encoding. File access and permission
//! checks stay with the calling runtime; these functions only transform data.
use super::records::{GoogleFunctionCall, GoogleFunctionResponse, OpenAIMessage};
use super::responses;
use super::wire::{room::is_tool_image, Call};
use crate::connections::ApiProvider as Provider;
use serde_json::{json, Value};
/// Result of executing a tool call.
pub enum ToolResult {
    /// Plain text content.
    Text(String),
    /// PDF content as base64-encoded bytes.
    PdfBase64(String),
    /// Image content with the media type required by multimodal APIs.
    ImageBase64 { data: String, media_type: String },
    /// Several images plus compact JSON metadata describing their request
    /// indices, errors, and duplicate references.
    ImageBatch {
        metadata: String,
        images: Vec<ToolImage>,
    },
    /// Error message.
    Error(String),
}

pub struct ToolImage {
    pub data: String,
    pub media_type: String,
}

pub(crate) fn anthropic_tool_result_content(result: ToolResult) -> (serde_json::Value, bool) {
    match result {
        ToolResult::Text(text) => (serde_json::Value::String(text), false),
        ToolResult::PdfBase64(data) => (
            serde_json::json!([{
                "type": "document",
                "source": {
                    "type": "base64",
                    "media_type": "application/pdf",
                    "data": data
                }
            }]),
            false,
        ),
        ToolResult::ImageBase64 { data, media_type } => (
            serde_json::json!([{
                "type": "image",
                "source": {
                    "type": "base64",
                    "media_type": media_type,
                    "data": data
                }
            }]),
            false,
        ),
        ToolResult::ImageBatch { metadata, images } => {
            let mut blocks = vec![serde_json::json!({ "type": "text", "text": metadata })];
            blocks.extend(images.into_iter().map(|image| {
                serde_json::json!({
                    "type": "image",
                    "source": {
                        "type": "base64",
                        "media_type": image.media_type,
                        "data": image.data
                    }
                })
            }));
            (serde_json::Value::Array(blocks), false)
        }
        ToolResult::Error(message) => (serde_json::Value::String(message), true),
    }
}

/// Text and images of a result for an OpenAI format, which has no PDF results.
fn text_and_images(result: ToolResult, image_note: &str) -> (String, Vec<ToolImage>) {
    match result {
        ToolResult::Text(text) | ToolResult::Error(text) => (text, Vec::new()),
        ToolResult::PdfBase64(_) => (
            "Cannot read PDF visually via this API. Use the extracted paper text or rendered page assets instead.".to_string(),
            Vec::new(),
        ),
        ToolResult::ImageBase64 { data, media_type } => {
            (image_note.to_string(), vec![ToolImage { data, media_type }])
        }
        ToolResult::ImageBatch { metadata, images } => (metadata, images),
    }
}

fn data_url(image: &ToolImage) -> String {
    format!("data:{};base64,{}", image.media_type, image.data)
}

/// One OpenAI tool result. Its images stay inside it.
pub(crate) fn responses_tool_output(call_id: &str, result: ToolResult) -> serde_json::Value {
    let (text, images) = text_and_images(result, "The requested document image follows.");
    if images.is_empty() {
        return responses::call_output(call_id, text);
    }
    let mut parts = vec![responses::text_part(&text)];
    parts.extend(
        images
            .iter()
            .map(|image| responses::image_part(&data_url(image))),
    );
    responses::call_output(call_id, parts)
}

/// One Chat Completions tool result. Its images follow in a user message.
pub(crate) fn append_openai_tool_result(
    messages: &mut Vec<OpenAIMessage>,
    tool_call_id: &str,
    result: ToolResult,
    pending_images: &mut Vec<ToolImage>,
) {
    let (tool_text, images) = text_and_images(
        result,
        "The requested document image is attached in the next message.",
    );
    messages.push(OpenAIMessage {
        role: "tool".to_string(),
        content: Some(serde_json::Value::String(tool_text)),
        tool_calls: None,
        tool_call_id: Some(tool_call_id.to_string()),
        ..Default::default()
    });
    pending_images.extend(images);
}

pub(crate) fn append_openai_image_message(
    messages: &mut Vec<OpenAIMessage>,
    images: Vec<ToolImage>,
) {
    if images.is_empty() {
        return;
    }
    let mut parts = vec![serde_json::json!({
        "type": "text",
        "text": "Visual document assets returned by the preceding tool call, in media_index order."
    })];
    parts.extend(images.iter().map(|image| {
        serde_json::json!({
            "type": "image_url",
            "image_url": { "url": data_url(image) }
        })
    }));
    messages.push(OpenAIMessage {
        role: "user".to_string(),
        content: Some(serde_json::Value::Array(parts)),
        tool_calls: None,
        tool_call_id: None,
        ..Default::default()
    });
}

pub(crate) fn google_tool_result_parts(
    call: &GoogleFunctionCall,
    result: ToolResult,
) -> (serde_json::Value, Vec<serde_json::Value>) {
    let (content, images) = match result {
        ToolResult::Text(text) => (text, Vec::new()),
        ToolResult::PdfBase64(_) => (
            "Cannot read PDF visually via this tool. Use the extracted paper text or rendered page assets instead.".to_string(),
            Vec::new(),
        ),
        ToolResult::ImageBase64 { data, media_type } => (
            "The requested document image is included as inline visual data.".to_string(),
            vec![ToolImage { data, media_type }],
        ),
        ToolResult::ImageBatch { metadata, images } => (metadata, images),
        ToolResult::Error(message) => (message, Vec::new()),
    };
    let function_response = serde_json::json!({
        "functionResponse": GoogleFunctionResponse {
            name: call.name.clone(),
            response: serde_json::json!({ "content": content }),
            id: call.id.clone(),
        },
    });
    let image_parts = images
        .into_iter()
        .map(|image| {
            serde_json::json!({
                "inlineData": {
                    "data": image.data,
                    "mimeType": image.media_type,
                }
            })
        })
        .collect();
    (function_response, image_parts)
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

pub(super) fn text_part(provider: Provider, text: &str) -> Value {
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
