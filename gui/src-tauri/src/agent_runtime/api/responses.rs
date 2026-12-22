//! OpenAI's Responses format: request items and terminal reply decoding.
//!
//! OpenAI's models take function tools together with thinking only in this
//! format. Local and custom servers keep Chat Completions, which is what they
//! implement. Rules for both callers:
//!
//! - Send `store: false`. OpenAI otherwise keeps each response for later
//!   retrieval, which Chat Completions did not do.
//! - The request then carries the whole history, so every output item goes back
//!   unchanged and in order. Thinking comes back encrypted, and a change to
//!   anything before it makes the API leave it out.
//! - Tools say `strict: false`. When it is missing, the API rewrites their
//!   schemas, which have optional fields.
//! - A reply can hold progress notes beside its answer, marked by `phase`.
use serde_json::{json, Value};

/// What separates two messages of one reply, on screen and when saved.
pub(crate) const MESSAGE_BREAK: &str = "\n\n";

pub(crate) fn message(role: &str, content: impl Into<Value>) -> Value {
    json!({"role":role,"content":content.into()})
}

pub(crate) fn text_part(text: &str) -> Value {
    json!({"type":"input_text","text":text})
}

/// Sent without a detail level, which keeps an exhibit's small print: recent
/// models then read an image at full size.
pub(crate) fn image_part(data_url: &str) -> Value {
    json!({"type":"input_image","image_url":data_url})
}

/// `output` is a string, or an array of text and image parts.
pub(crate) fn call_output(call_id: &str, output: impl Into<Value>) -> Value {
    json!({"type":"function_call_output","call_id":call_id,"output":output.into()})
}

pub(crate) enum Stop {
    Complete,
    /// The reply reached its length limit: its text is partial, and a call in
    /// it is not what the model intended.
    OutputLimit,
    /// OpenAI ended the reply early, for example `content_filter`.
    Blocked(String),
    /// OpenAI's own error, as it reported it.
    Failed(Value),
}

pub(crate) struct Call {
    pub id: String,
    pub name: String,
    /// JSON text, as the model wrote it.
    pub arguments: String,
}

pub(crate) struct Response {
    /// What the next request sends back.
    pub items: Vec<Value>,
    /// Everything the reply says, refusals included.
    pub text: String,
    /// The text without progress notes, when the reply marks its answer.
    pub answer: String,
    pub refusal: Option<String>,
    pub calls: Vec<Call>,
    pub stop: Stop,
    pub usage: Value,
}

pub(crate) fn decode(mut value: Value) -> Result<Response, String> {
    let stop = match value["status"].as_str() {
        Some("completed") => Stop::Complete,
        Some("incomplete") => match value["incomplete_details"]["reason"].as_str() {
            Some("max_output_tokens") => Stop::OutputLimit,
            reason => Stop::Blocked(reason.unwrap_or("unknown").into()),
        },
        Some(_) => Stop::Failed(value["error"].take()),
        None => return Err("Invalid assistant reply".into()),
    };
    let Value::Array(items) = value["output"].take() else {
        return Err("Missing reply content".into());
    };
    let mut messages = Vec::new();
    let mut refusal = None;
    let mut calls = Vec::new();
    for item in &items {
        match item["type"].as_str() {
            Some("message") => {
                let mut text = String::new();
                for part in item["content"].as_array().into_iter().flatten() {
                    if let Some(said) = part["text"].as_str() {
                        text.push_str(said);
                    } else if let Some(said) = part["refusal"].as_str() {
                        text.push_str(said);
                        refusal = Some(said.to_owned());
                    }
                }
                if !text.is_empty() {
                    messages.push((item["phase"] == "final_answer", text));
                }
            }
            Some("function_call") => calls.push(Call {
                id: item["call_id"].as_str().unwrap_or_default().into(),
                name: item["name"].as_str().unwrap_or_default().into(),
                arguments: item["arguments"]
                    .as_str()
                    .ok_or("Missing tool arguments")?
                    .into(),
            }),
            _ => (),
        }
    }
    let marked = messages.iter().any(|(is_answer, _)| *is_answer);
    let joined = |all: bool| {
        messages
            .iter()
            .filter(|(is_answer, _)| all || *is_answer)
            .map(|(_, text)| text.as_str())
            .collect::<Vec<_>>()
            .join(MESSAGE_BREAK)
    };
    Ok(Response {
        text: joined(true),
        answer: joined(!marked),
        items,
        refusal,
        calls,
        stop,
        usage: value["usage"].take(),
    })
}

/// Input, output, cached input, and cache-write tokens. Input counts the
/// cached and written tokens too. `None` when either total is missing.
pub(crate) fn tokens(usage: &Value) -> Option<[u64; 4]> {
    let details = &usage["input_tokens_details"];
    Some([
        usage["input_tokens"].as_u64()?,
        usage["output_tokens"].as_u64()?,
        details["cached_tokens"].as_u64().unwrap_or(0),
        details["cache_write_tokens"].as_u64().unwrap_or(0),
    ])
}

#[cfg(test)]
mod tests {
    use super::*;

    fn said(phase: Value, text: &str) -> Value {
        json!({"type":"message","role":"assistant","phase":phase,
            "content":[{"type":"output_text","text":text,"annotations":[]}]})
    }

    #[test]
    fn a_reply_keeps_every_item_and_separates_its_answer_from_its_notes() {
        let output = json!([
            {"type":"reasoning","id":"rs","summary":[],"encrypted_content":"sealed"},
            said(json!("commentary"), "Checking the tables."),
            said(json!("final_answer"), "{\"issues\":[]}"),
        ]);
        let reply = decode(json!({"status":"completed","output":output,
            "usage":{"input_tokens":75,"input_tokens_details":{"cached_tokens":40,"cache_write_tokens":20},
                "output_tokens":9,"output_tokens_details":{"reasoning_tokens":5}}}))
        .unwrap();
        assert_eq!(json!(reply.items), output);
        assert_eq!(reply.text, "Checking the tables.\n\n{\"issues\":[]}");
        assert_eq!(reply.answer, "{\"issues\":[]}");
        assert!(matches!(reply.stop, Stop::Complete));
        assert_eq!(tokens(&reply.usage), Some([75, 9, 40, 20]));
        assert_eq!(tokens(&json!({"input_tokens":75})), None);
        // Older models mark nothing, so all of it is the answer.
        let reply = decode(json!({"status":"completed","output":[
            said(Value::Null, "One."), said(Value::Null, "Two.")]}))
        .unwrap();
        assert_eq!(reply.answer, "One.\n\nTwo.");
    }

    #[test]
    fn each_ending_is_told_apart() {
        let ended = |status: &str, reason: Value| {
            decode(
                json!({"status":status,"incomplete_details":{"reason":reason},"output":[],
                "error":{"code":"server_error","message":"Try again"}}),
            )
            .unwrap()
            .stop
        };
        assert!(matches!(
            ended("incomplete", json!("max_output_tokens")),
            Stop::OutputLimit
        ));
        for (reason, name) in [
            (json!("content_filter"), "content_filter"),
            (Value::Null, "unknown"),
        ] {
            let Stop::Blocked(found) = ended("incomplete", reason) else {
                panic!("not blocked")
            };
            assert_eq!(found, name);
        }
        let Stop::Failed(error) = ended("failed", Value::Null) else {
            panic!("not failed")
        };
        assert_eq!(error["code"], "server_error");
        for broken in [
            json!({}),
            json!({"status":"completed"}),
            json!({"output":[]}),
        ] {
            assert!(decode(broken).is_err());
        }
    }

    #[test]
    fn a_refusal_is_text_to_read_and_a_reason_to_stop() {
        let reply = decode(json!({"status":"completed","output":[
            {"type":"message","role":"assistant","content":[{"type":"refusal","refusal":"I can't help with that."}]}
        ]}))
        .unwrap();
        assert_eq!(reply.text, "I can't help with that.");
        assert_eq!(reply.refusal.as_deref(), Some("I can't help with that."));
    }
}
