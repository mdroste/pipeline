//! The tool loop for Anthropic, in its Messages format.

use super::super::retry::RequestScope;
use super::{
    anthropic_append_final_note, anthropic_extract_text, anthropic_final_body,
    anthropic_has_tool_use, anthropic_hosted_search_count, anthropic_stop_error,
    anthropic_tool_result_content, authorize, before_request, direct_tool_kind, execute_tool,
    format_api_error, kept_calling_tools, log_finalizing, must_finalize, reserve_turn,
    response_bytes_limited, send_with_status_retry, serialized_size_limited, verbose_log,
    AnthropicMessage, AnthropicRequest, AnthropicResponse, ApiProvider, LoopContext, ToolBudget,
    ToolResult, Usage, UsageReceipt, ANTHROPIC_MEDIA_POLICY, MAX_API_ERROR_BYTES,
    MAX_API_RESPONSE_BYTES, MAX_PAUSE_CONTINUATIONS, MAX_TOOL_ARGUMENT_BYTES,
    TOOL_BUDGET_EXHAUSTED,
};

/// Run the tool-use loop for Anthropic. Returns (text, usage).
pub async fn anthropic_tool_loop(
    context: LoopContext<'_>,
    mut request: AnthropicRequest,
) -> Result<(String, Usage), String> {
    let LoopContext {
        app,
        client,
        api_key,
        clock,
        label,
        access,
        accept_output_cap,
    } = context;
    let mut usage = UsageReceipt {
        app,
        usage: Usage::default(),
    };
    let mut tool_budget = ToolBudget::for_access(access);
    let mut requests_sent = 0usize;
    let mut tool_rounds = 0usize;
    let mut pauses = 0usize;
    let mut finalizing = false;

    loop {
        before_request(&clock, &request.messages, "Anthropic", requests_sent)?;
        let request_timeout = clock.remaining();

        let pass_key = crate::pipeline::logging::current_pass();
        let request_builder = authorize(
            ApiProvider::Anthropic,
            client.post("https://api.anthropic.com/v1/messages"),
            api_key,
        )
        .timeout(request_timeout);
        let request_builder = if finalizing {
            request_builder.json(&anthropic_final_body(&request)?)
        } else {
            request_builder.json(&request)
        };
        let (resp, receipt) = send_with_status_retry(
            app,
            ApiProvider::Anthropic,
            request_builder,
            RequestScope {
                label,
                pass_key: pass_key.as_deref(),
                model: &request.model,
                output_tokens: u64::from(request.max_tokens),
                logical_start: requests_sent == 0,
                deadline: clock.deadline(),
            },
        )
        .await?;
        requests_sent += 1;

        let status = resp.status();
        if !status.is_success() {
            receipt.settle(&request.model, 0, 0, 0, 0);
            let bytes =
                response_bytes_limited(resp, MAX_API_ERROR_BYTES, pass_key.as_deref()).await?;
            return Err(format_api_error(
                "Anthropic",
                status.as_u16(),
                &String::from_utf8_lossy(&bytes),
            ));
        }

        let bytes =
            response_bytes_limited(resp, MAX_API_RESPONSE_BYTES, pass_key.as_deref()).await?;
        let body: AnthropicResponse = serde_json::from_slice(&bytes)
            .map_err(|e| format!("Failed to parse Anthropic response: {e}"))?;

        // An incomplete provider receipt leaves the reservation in force.
        if let Some((u, uncached, out)) = body
            .usage
            .as_ref()
            .and_then(|u| Some((u, u.input_tokens?, u.output_tokens?)))
        {
            let cached = u.cache_read_input_tokens.unwrap_or(0);
            let cache_write = u.cache_creation_input_tokens.unwrap_or(0);
            let inp = uncached.saturating_add(cached).saturating_add(cache_write);
            let web_searches = anthropic_hosted_search_count(u);
            receipt.settle(&request.model, inp, out, cached, cache_write);
            usage.add(inp, out, cached, cache_write);
            usage
                .tool_calls
                .add_kind(crate::models::ToolCallKind::Web, web_searches);
            verbose_log(
                app,
                format!(
                    "[api] {label}: tokens in={inp} out={out} cached={cached} cache-write={cache_write} hosted-web-searches={web_searches}"
                ),
            );
        } else {
            usage.requests = usage.requests.saturating_add(1);
        }

        if body.stop_reason.as_deref() == Some("pause_turn") {
            pauses += 1;
            if pauses > MAX_PAUSE_CONTINUATIONS {
                return Err(format!(
                    "Anthropic paused {label} more than {MAX_PAUSE_CONTINUATIONS} times"
                ));
            }
            request.messages.push(AnthropicMessage {
                role: "assistant".to_string(),
                content: serde_json::Value::Array(body.content),
            });
            continue;
        }

        if !anthropic_has_tool_use(&body.content) || body.stop_reason.as_deref() != Some("tool_use")
        {
            if let Some(error) =
                anthropic_stop_error(body.stop_reason.as_deref(), accept_output_cap, label)
            {
                return Err(error);
            }
            return Ok((anthropic_extract_text(&body.content), usage.usage.clone()));
        }
        if finalizing {
            return Err(kept_calling_tools("Anthropic", label));
        }

        let mut argument_bytes = Vec::new();
        for block in &body.content {
            if block.get("type").and_then(serde_json::Value::as_str) == Some("tool_use") {
                let input = block.get("input").unwrap_or(&serde_json::Value::Null);
                argument_bytes.push(serialized_size_limited(
                    input,
                    MAX_TOOL_ARGUMENT_BYTES,
                    "Anthropic tool-call arguments",
                )?);
            }
        }
        let budget_left = reserve_turn(&mut tool_budget, argument_bytes)?;
        if budget_left {
            for block in &body.content {
                if block.get("type").and_then(serde_json::Value::as_str) == Some("tool_use") {
                    if let Some(name) = block.get("name").and_then(serde_json::Value::as_str) {
                        usage.tool_calls.add_kind(direct_tool_kind(name), 1);
                    }
                }
            }
        }

        // Build tool results
        let mut tool_results: Vec<serde_json::Value> = Vec::new();
        for block in &body.content {
            if block.get("type").and_then(serde_json::Value::as_str) != Some("tool_use") {
                continue;
            }
            let id = block
                .get("id")
                .and_then(serde_json::Value::as_str)
                .unwrap_or("");
            let name = block
                .get("name")
                .and_then(serde_json::Value::as_str)
                .unwrap_or("");
            let input = block.get("input").unwrap_or(&serde_json::Value::Null);
            let result = if budget_left {
                execute_tool(
                    app,
                    name,
                    input,
                    label,
                    tool_rounds,
                    &mut tool_budget,
                    access,
                    &ANTHROPIC_MEDIA_POLICY,
                )
                .await
            } else {
                ToolResult::Error(TOOL_BUDGET_EXHAUSTED.into())
            };
            let (content, is_error) = anthropic_tool_result_content(result);
            let mut tool_result = serde_json::json!({
                "type": "tool_result",
                "tool_use_id": id,
                "content": content,
            });
            if is_error {
                tool_result["is_error"] = serde_json::Value::Bool(true);
            }
            tool_results.push(tool_result);
        }

        // Append assistant response + tool results to messages
        request.messages.push(AnthropicMessage {
            role: "assistant".to_string(),
            content: serde_json::Value::Array(body.content),
        });
        request.messages.push(AnthropicMessage {
            role: "user".to_string(),
            content: serde_json::Value::Array(tool_results),
        });
        tool_rounds += 1;
        if must_finalize(tool_rounds, !budget_left || tool_budget.reader_spent()) {
            finalizing = true;
            anthropic_append_final_note(&mut request.messages);
            log_finalizing(app, label);
        }
    }
}
