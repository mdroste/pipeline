//! Reading a provider's finished reply into text and tool calls.
use super::encoded;
use crate::agent_runtime::api::records::{arguments_as_text, new_call_id};
use crate::agent_runtime::api::{failures, responses};
use crate::connections::ApiProvider as Provider;
use serde_json::{json, Value};

const INVALID: &str = "Invalid assistant reply";
const BLOCKED: &str = "The provider blocked this reply or ended it early";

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
        responses::Stop::Failed(error) => {
            return Err(failures::sentence(&error)
                .unwrap_or("The model server could not finish this reply. It was not retried.")
                .into())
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
            return Err(INVALID.into());
        }
        // The next request repeats the calls, so each gets its ID there too.
        for call in message["tool_calls"].as_array_mut().into_iter().flatten() {
            if !call.is_object() || !(call["function"].is_object() || call["function"].is_null()) {
                return Err(INVALID.into());
            }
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
                    crate::agent_runtime::api::repair::arguments(&said)
                        .filter(|_| !crate::agent_runtime::api::repair::changes(name))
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
            function["arguments"] = json!(crate::agent_runtime::api::repair::repeated(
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
        return Err(super::NO_REPLY.into());
    }
    Ok(reply)
}
