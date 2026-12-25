//! What each provider is asked: the first messages, the body, and the bytes
//! sent. A request keeps the prefix of the one before it, which is what a
//! provider's cache needs.
use super::OUTPUT_LIMITS;
use crate::agent_runtime::api::responses;
use crate::connections::{ApiConnection as Connection, ApiProvider as Provider};
use serde_json::{json, Value};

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
                crate::agent_runtime::api::function_tool(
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

/// Lowers the reply ceiling of a built request.
pub(crate) fn limit_output(provider: Provider, body: &mut Value, tokens: u32) {
    match provider {
        Provider::Anthropic => body["max_tokens"] = json!(tokens),
        Provider::Google => body["generationConfig"]["maxOutputTokens"] = json!(tokens),
        Provider::OpenAi | Provider::Local => (),
    }
}

/// The stream fields belong to this exchange alone. A local server reports
/// what it read only when asked. Restore the retry body
/// before yielding, even on an encoding error. The history and any images stay
/// in place.
pub(super) fn request_bytes(
    body: &mut Value,
    provider: Provider,
    stream: bool,
) -> Result<Vec<u8>, String> {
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
