//! The last request of a tool loop whose tool budget is used up: tools stay
//! declared but are turned off, and the model is asked for its final answer
//! from the evidence it already gathered, instead of the whole call failing.

use super::*;

/// The result every tool call gets once the step's tool budget is used up.
pub(super) const TOOL_BUDGET_EXHAUSTED: &str =
    "Tool budget exhausted for this step; write your final answer from the evidence already gathered.";

/// Appended to the conversation before the final request.
const FINAL_ANSWER_NOTE: &str =
    "The tool budget for this step is used up, so tools are now turned off. \
Do not call any more tools. Write your final answer now from the evidence already gathered. Do not ask the user. \
Flag any findings still requiring visual checks for manual review.";

/// Anthropic `pause_turn` continuations allowed in one call. They are not
/// tool rounds, so they don't use up [`MAX_TOOL_ITERATIONS`].
pub(super) const MAX_PAUSE_CONTINUATIONS: usize = 3;

/// Whether the next request must be the final one: the budget ran out in the
/// last turn, or only one request is left under [`MAX_TOOL_ITERATIONS`].
pub(super) fn must_finalize(tool_rounds: usize, budget_exhausted: bool) -> bool {
    budget_exhausted || tool_rounds + 1 >= MAX_TOOL_ITERATIONS
}

pub(super) fn kept_calling_tools(provider: &str, label: &str) -> String {
    format!(
        "{} {provider} kept calling tools in {label} after the tool budget for this step was used up", crate::pipeline::provider_error::TOOL_LIMIT_MARKER
    )
}

pub(super) fn log_finalizing(app: &crate::emit::EventBus, label: &str) {
    log(
        app,
        format!(
            "{label}: tool budget used up; asking the model for its final answer without tools"
        ),
    );
}

/// Reserve every tool call of one model turn before any of them runs. Returns
/// false once the call-count or cumulative-argument budget is used up; the
/// per-call size limit stays fatal.
pub(super) fn reserve_turn(
    budget: &mut ToolBudget,
    argument_bytes: impl IntoIterator<Item = usize>,
) -> Result<bool, String> {
    for bytes in argument_bytes {
        if !budget.reserve_loop_tool_call(bytes)? {
            return Ok(false);
        }
    }
    Ok(true)
}

fn with_tool_choice<T: Serialize>(
    request: &T,
    tools_declared: bool,
    choice: serde_json::Value,
) -> Result<serde_json::Value, String> {
    let mut body = serde_json::to_value(request)
        .map_err(|error| format!("Failed to encode the final request: {error}"))?;
    // Providers reject a tool choice on a request without tools.
    if tools_declared {
        body["tool_choice"] = choice;
    }
    Ok(body)
}

pub(super) fn anthropic_final_body(
    request: &AnthropicRequest,
) -> Result<serde_json::Value, String> {
    with_tool_choice(
        request,
        !request.tools.is_empty(),
        serde_json::json!({"type": "none"}),
    )
}

/// Tool results must lead their user message, so the note follows them.
pub(super) fn anthropic_append_final_note(messages: &mut Vec<AnthropicMessage>) {
    let note = serde_json::json!({"type": "text", "text": FINAL_ANSWER_NOTE});
    match messages.last_mut() {
        Some(message) if message.role == "user" && message.content.is_array() => {
            if let Some(content) = message.content.as_array_mut() {
                content.push(note);
            }
        }
        _ => messages.push(AnthropicMessage {
            role: "user".to_string(),
            content: serde_json::Value::Array(vec![note]),
        }),
    }
}

pub(super) fn openai_final_body(request: &OpenAIRequest) -> Result<serde_json::Value, String> {
    with_tool_choice(
        request,
        !request.tools.is_empty(),
        serde_json::json!("none"),
    )
}

pub(super) fn responses_final_body(
    request: &ResponsesRequest,
) -> Result<serde_json::Value, String> {
    with_tool_choice(
        request,
        !request.tools.is_empty(),
        serde_json::json!("none"),
    )
}

/// The developer's message, not the user's: that would start a new turn, which
/// ends the model's use of its earlier thinking.
pub(super) fn responses_append_final_note(input: &mut Vec<serde_json::Value>) {
    input.push(crate::agent_runtime::api::responses::message(
        "developer",
        FINAL_ANSWER_NOTE,
    ));
}

pub(super) fn openai_append_final_note(messages: &mut Vec<OpenAIMessage>) {
    messages.push(OpenAIMessage {
        role: "user".to_string(),
        content: Some(serde_json::json!(FINAL_ANSWER_NOTE)),
        tool_calls: None,
        tool_call_id: None,
    });
}

/// Turn off function calls (keeping any other tool settings) and add the note
/// to the turn that carries the function responses.
pub(super) fn google_finalize(request: &mut GoogleRequest) {
    if !request.tools.is_empty() {
        let mut config = request
            .tool_config
            .take()
            .filter(serde_json::Value::is_object)
            .unwrap_or_else(|| serde_json::json!({}));
        config["functionCallingConfig"] = serde_json::json!({"mode": "NONE"});
        request.tool_config = Some(config);
    }
    let note = serde_json::json!({"text": FINAL_ANSWER_NOTE});
    match request.contents.last_mut() {
        Some(content) if content.role == "user" => content.parts.push(note),
        _ => request.contents.push(GoogleContent {
            role: "user".to_string(),
            parts: vec![note],
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn the_last_allowed_request_is_the_final_one() {
        assert!(!must_finalize(0, false));
        assert!(!must_finalize(MAX_TOOL_ITERATIONS - 2, false));
        assert!(must_finalize(MAX_TOOL_ITERATIONS - 1, false));
        assert!(must_finalize(1, true));
    }

    #[test]
    fn a_used_up_call_budget_ends_the_turn_but_an_oversized_call_still_fails() {
        let mut budget = ToolBudget::default();
        assert!(reserve_turn(&mut budget, vec![0; MAX_TOOL_CALLS]).unwrap());
        assert!(!reserve_turn(&mut budget, [0]).unwrap());
        let mut fresh = ToolBudget::default();
        assert!(reserve_turn(&mut fresh, [MAX_TOOL_ARGUMENT_BYTES + 1])
            .unwrap_err()
            .contains("per-call"));
    }

    #[test]
    fn anthropic_final_request_turns_tools_off_after_the_tool_results() {
        let mut request = AnthropicRequest {
            model: "claude-fixture".into(),
            max_tokens: 100,
            system: None,
            messages: vec![
                AnthropicMessage {
                    role: "user".into(),
                    content: json!("Review"),
                },
                AnthropicMessage {
                    role: "assistant".into(),
                    content: json!([{"type":"tool_use","id":"t1","name":"Read","input":{}}]),
                },
                AnthropicMessage {
                    role: "user".into(),
                    content: json!([{"type":"tool_result","tool_use_id":"t1","content":"x"}]),
                },
            ],
            tools: vec![json!({"name":"Read"})],
            output_config: None,
            thinking: None,
        };
        anthropic_append_final_note(&mut request.messages);
        let body = anthropic_final_body(&request).unwrap();
        assert_eq!(body["tool_choice"], json!({"type":"none"}));
        assert_eq!(body["tools"], json!([{"name":"Read"}]));
        let last = body["messages"].as_array().unwrap().last().unwrap();
        assert_eq!(last["content"][0]["type"], "tool_result");
        assert_eq!(last["content"][1]["text"], FINAL_ANSWER_NOTE);
        request.tools.clear();
        assert!(anthropic_final_body(&request)
            .unwrap()
            .get("tool_choice")
            .is_none());
    }

    #[test]
    fn google_final_request_keeps_server_tool_settings_and_disables_functions() {
        let mut request = GoogleRequest {
            contents: vec![GoogleContent {
                role: "user".into(),
                parts: vec![json!({"functionResponse":{"name":"Read","response":{}}})],
            }],
            system_instruction: None,
            tools: vec![
                json!({"functionDeclarations":[]}),
                json!({"googleSearch":{}}),
            ],
            tool_config: Some(json!({"includeServerSideToolInvocations": true})),
            generation_config: None,
        };
        google_finalize(&mut request);
        let body = serde_json::to_value(&request).unwrap();
        assert_eq!(
            body["toolConfig"],
            json!({"includeServerSideToolInvocations": true, "functionCallingConfig": {"mode": "NONE"}})
        );
        assert_eq!(body["contents"][0]["parts"][1]["text"], FINAL_ANSWER_NOTE);
    }
}
