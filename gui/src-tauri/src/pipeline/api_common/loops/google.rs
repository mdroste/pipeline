//! The tool loop for Google, in its generateContent format.

use super::super::retry::RequestScope;
use super::{
    authorize, before_request, direct_tool_kind, execute_tool, format_api_error, google_finalize,
    google_hosted_search_count, google_stop_fails, google_tool_result_parts, kept_calling_tools,
    log_finalizing, must_finalize, reserve_turn, response_bytes_limited, send_with_status_retry,
    serialized_size_limited, verbose_log, ApiProvider, GoogleContent, GoogleFunctionCall,
    GoogleRequest, GoogleResponse, LoopContext, ToolBudget, ToolResult, Usage, UsageReceipt,
    DEFAULT_STEP_MAX_OUTPUT_TOKENS, GOOGLE_MEDIA_POLICY, MAX_API_ERROR_BYTES,
    MAX_API_RESPONSE_BYTES, MAX_TOOL_ARGUMENT_BYTES, TOOL_BUDGET_EXHAUSTED,
};

/// Run the tool-use loop for Google. Returns (text, usage).
pub async fn google_tool_loop(
    context: LoopContext<'_>,
    model: &str,
    mut request: GoogleRequest,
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
    let url = format!(
        "https://generativelanguage.googleapis.com/v1beta/models/{}:generateContent",
        model
    );
    let mut usage = UsageReceipt {
        app,
        usage: Usage::default(),
    };
    let mut tool_budget = ToolBudget::for_access(access);
    let mut requests_sent = 0usize;
    let mut tool_rounds = 0usize;
    let mut finalizing = false;

    loop {
        before_request(&clock, &request.contents, "Google", requests_sent)?;
        let request_timeout = clock.remaining();

        let pass_key = crate::pipeline::logging::current_pass();
        let request_builder = authorize(ApiProvider::Google, client.post(&url), api_key)
            .timeout(request_timeout)
            .json(&request);
        let (resp, receipt) = send_with_status_retry(
            app,
            ApiProvider::Google,
            request_builder,
            RequestScope {
                label,
                pass_key: pass_key.as_deref(),
                model,
                output_tokens: request
                    .generation_config
                    .as_ref()
                    .and_then(|v| v["maxOutputTokens"].as_u64())
                    .unwrap_or(u64::from(DEFAULT_STEP_MAX_OUTPUT_TOKENS)),
                logical_start: requests_sent == 0,
                deadline: clock.deadline(),
            },
        )
        .await?;
        requests_sent += 1;

        let status = resp.status();
        if !status.is_success() {
            receipt.settle(model, 0, 0, 0, 0);
            let bytes =
                response_bytes_limited(resp, MAX_API_ERROR_BYTES, pass_key.as_deref()).await?;
            return Err(format_api_error(
                "Google",
                status.as_u16(),
                &String::from_utf8_lossy(&bytes),
            ));
        }

        let bytes =
            response_bytes_limited(resp, MAX_API_RESPONSE_BYTES, pass_key.as_deref()).await?;
        let body: GoogleResponse = serde_json::from_slice(&bytes)
            .map_err(|e| format!("Failed to parse Google response: {e}"))?;

        if let Some(error) = &body.error {
            return Err(format!("Google API error: {}", error.message));
        }

        // Google returns usageMetadata at the top level
        if let Some((um, prompt, candidates)) = body.usage_metadata.as_ref().and_then(|u| {
            Some((
                u,
                u["promptTokenCount"].as_u64()?,
                u["candidatesTokenCount"].as_u64()?,
            ))
        }) {
            let tool_prompt = um
                .get("toolUsePromptTokenCount")
                .and_then(|v| v.as_u64())
                .unwrap_or(0);
            let thoughts = um
                .get("thoughtsTokenCount")
                .and_then(|v| v.as_u64())
                .unwrap_or(0);
            let inp = prompt.saturating_add(tool_prompt);
            let out = candidates.saturating_add(thoughts);
            let cached = um
                .get("cachedContentTokenCount")
                .and_then(|v| v.as_u64())
                .unwrap_or(0);
            receipt.settle(model, inp, out, cached, 0);
            usage.add(inp, out, cached, 0);
            verbose_log(
                app,
                format!(
                    "[api] {label}: tokens in={inp} out={out} cached={cached} thoughts={thoughts} tool-prompt={tool_prompt}"
                ),
            );
        } else {
            usage.requests += 1;
        }

        let candidate = body
            .candidates
            .as_ref()
            .and_then(|c| c.first())
            .ok_or("Google returned no candidates")?;
        let hosted_web_searches = google_hosted_search_count(candidate);
        if hosted_web_searches > 0 {
            usage
                .tool_calls
                .add_kind(crate::models::ToolCallKind::Web, hosted_web_searches);
            verbose_log(
                app,
                format!("[api] {label}: hosted-web-searches={hosted_web_searches}"),
            );
        }

        // Check for function calls
        let function_calls: Vec<GoogleFunctionCall> = candidate
            .content
            .parts
            .iter()
            .filter_map(|part| part.get("functionCall"))
            .map(|call| {
                serde_json::from_value(call.clone())
                    .map_err(|error| format!("Failed to parse Google function call: {error}"))
            })
            .collect::<Result<_, _>>()?;

        if google_stop_fails(
            candidate.finish_reason.as_deref(),
            accept_output_cap && function_calls.is_empty(),
        ) {
            return Err(format!(
                "Google did not complete {label} (finish reason: {})",
                candidate.finish_reason.as_deref().unwrap_or("unknown")
            ));
        }

        if !function_calls.is_empty() {
            if finalizing {
                return Err(kept_calling_tools("Google", label));
            }
            let mut argument_bytes = Vec::with_capacity(function_calls.len());
            for function_call in &function_calls {
                argument_bytes.push(serialized_size_limited(
                    &function_call.args,
                    MAX_TOOL_ARGUMENT_BYTES,
                    "Google tool-call arguments",
                )?);
            }
            let budget_left = reserve_turn(&mut tool_budget, argument_bytes)?;
            if budget_left {
                for function_call in &function_calls {
                    usage
                        .tool_calls
                        .add_kind(direct_tool_kind(&function_call.name), 1);
                }
            }
            // Append model response to contents
            request.contents.push(candidate.content.clone());

            // Build function response parts
            let mut response_parts: Vec<serde_json::Value> =
                Vec::with_capacity(function_calls.len());
            let mut image_parts = Vec::new();
            for fc in &function_calls {
                let result = if budget_left {
                    execute_tool(
                        app,
                        &fc.name,
                        &fc.args,
                        label,
                        tool_rounds,
                        &mut tool_budget,
                        access,
                        &GOOGLE_MEDIA_POLICY,
                    )
                    .await
                } else {
                    ToolResult::Error(TOOL_BUDGET_EXHAUSTED.into())
                };
                let (function_response, images) = google_tool_result_parts(fc, result);
                response_parts.push(function_response);
                image_parts.extend(images);
            }
            response_parts.extend(image_parts);

            request.contents.push(GoogleContent {
                role: "user".to_string(),
                parts: response_parts,
            });
            tool_rounds += 1;
            if must_finalize(tool_rounds, !budget_left || tool_budget.reader_spent()) {
                finalizing = true;
                google_finalize(&mut request);
                log_finalizing(app, label);
            }
            continue;
        }

        // Extract text
        let text: String = candidate
            .content
            .parts
            .iter()
            .filter_map(|part| part.get("text").and_then(serde_json::Value::as_str))
            .collect::<Vec<_>>()
            .join("");

        return Ok((text, usage.usage.clone()));
    }
}
