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
use crate::pipeline::provider_error::API_REFUSAL_MARKER;

/// Finish reasons that the same prompt would get again. `RECITATION` is not one
/// of them: Google raises it on some attempts and not on others.
const REFUSALS: [&str; 4] = ["SAFETY", "BLOCKLIST", "PROHIBITED_CONTENT", "SPII"];

/// Why a reply without candidates fails the call.
fn no_candidates(body: &GoogleResponse, label: &str) -> String {
    let feedback = body.prompt_feedback.as_ref();
    match feedback.and_then(|feedback| feedback["blockReason"].as_str()) {
        Some(reason) => format!(
            "{API_REFUSAL_MARKER} Google declined the prompt of {label} (block reason: {reason})"
        ),
        None => "Google returned no candidates".into(),
    }
}

/// Why a reply that ended for `reason` fails the call.
fn stop_error(reason: Option<&str>, label: &str) -> String {
    let reason = reason.unwrap_or("unknown");
    if REFUSALS.contains(&reason) {
        format!(
            "{API_REFUSAL_MARKER} Google declined to complete {label} (finish reason: {reason})"
        )
    } else {
        format!("Google did not complete {label} (finish reason: {reason})")
    }
}

/// Google's usage record with its prompt and reply tokens, if it gives both. A
/// blocked prompt has no reply to count.
fn counted(body: &GoogleResponse) -> Option<(&serde_json::Value, u64, u64)> {
    let usage = body.usage_metadata.as_ref()?;
    let replied = body.candidates.as_ref().is_some_and(|c| !c.is_empty());
    let reply = usage["candidatesTokenCount"].as_u64();
    Some((
        usage,
        usage["promptTokenCount"].as_u64()?,
        if replied { reply? } else { reply.unwrap_or(0) },
    ))
}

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
        if let Some((um, prompt, candidates)) = counted(&body) {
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
            .ok_or_else(|| no_candidates(&body, label))?;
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
            return Err(stop_error(candidate.finish_reason.as_deref(), label));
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pipeline::provider_error::is_non_retryable_error;
    use serde_json::json;

    fn reply(body: serde_json::Value) -> GoogleResponse {
        serde_json::from_value(body).unwrap()
    }

    #[test]
    fn a_blocked_prompt_names_the_reason_and_is_not_sent_again() {
        let blocked = reply(json!({
            "promptFeedback": {"blockReason": "PROHIBITED_CONTENT"},
            "usageMetadata": {"promptTokenCount": 1200, "totalTokenCount": 1200}
        }));
        let error = no_candidates(&blocked, "Methods review");
        assert!(error.contains("PROHIBITED_CONTENT") && error.contains("Methods review"));
        assert!(is_non_retryable_error(&error));
        // Its tokens are known, so the step's allowance is settled with them.
        let (_, prompt, answer) = counted(&blocked).unwrap();
        assert_eq!((prompt, answer), (1200, 0));
        // Nothing said why, so another try may work.
        let empty = reply(json!({"candidates": []}));
        assert!(!is_non_retryable_error(&no_candidates(&empty, "Review")));
    }

    #[test]
    fn a_blocked_reply_is_final_but_a_recitation_or_a_cut_one_is_not() {
        for reason in REFUSALS {
            let error = stop_error(Some(reason), "Methods review");
            assert!(error.contains(reason) && is_non_retryable_error(&error));
        }
        for reason in ["RECITATION", "MAX_TOKENS", "MALFORMED_FUNCTION_CALL"] {
            let error = stop_error(Some(reason), "Methods review");
            assert!(error.contains(reason) && !is_non_retryable_error(&error));
        }
    }

    #[test]
    fn a_reply_without_its_own_count_keeps_the_estimate() {
        let partial = reply(json!({
            "candidates": [{"finishReason": "STOP"}],
            "usageMetadata": {"promptTokenCount": 1200}
        }));
        assert!(counted(&partial).is_none());
    }
}
