//! The tool loop for OpenAI, in its Responses format. Every reply's items go
//! back unchanged with the results of its calls, so the model keeps its
//! thinking across the step; see `agent_runtime::api::responses`.

use super::finalize::{
    kept_calling_tools, log_finalizing, must_finalize, reserve_turn, responses_append_final_note,
    responses_final_body, TOOL_BUDGET_EXHAUSTED,
};
use super::loops::{run_function, FunctionScope, UsageReceipt};
use super::retry::api_error_detail;
use super::{
    direct_tool_kind, format_api_error, log, response_bytes_limited, responses_tool_output,
    send_with_status_retry, validate_tool_history, verbose_log, web, ResponsesRequest, StepClock,
    ToolAccess, ToolBudget, ToolResult, Usage, DEFAULT_STEP_MAX_OUTPUT_TOKENS, MAX_API_ERROR_BYTES,
    MAX_API_RESPONSE_BYTES,
};
use crate::agent_runtime::api::responses::{self, Stop};
use crate::pipeline::provider_error::API_REFUSAL_MARKER;
use crate::{agent_runtime::api::authorize, connections::ApiProvider};

const PROVIDER: &str = "OpenAI";

/// Why a reply fails the call, or `None` when it is complete. A warm-up
/// accepts the output cap, because OpenAI read the prompt before reaching it.
/// A refusal fails the call even when the reply is otherwise complete.
fn stop_error(
    stop: &Stop,
    refusal: Option<&str>,
    accept_output_cap: bool,
    label: &str,
) -> Option<String> {
    if let Some(refusal) = refusal.map(str::trim).filter(|text| !text.is_empty()) {
        return Some(format!(
            "{API_REFUSAL_MARKER} {PROVIDER} declined to complete {label}: {refusal}"
        ));
    }
    match stop {
        Stop::Complete => None,
        Stop::OutputLimit if accept_output_cap => None,
        Stop::OutputLimit => Some(format!(
            "{PROVIDER} did not complete {label} because the output-token limit was reached"
        )),
        Stop::Blocked(reason) => Some(format!(
            "{PROVIDER} did not complete {label} (reason: {reason})"
        )),
        Stop::Failed(error) => {
            let body = serde_json::json!({ "error": error }).to_string();
            // The statuses these have when OpenAI refuses the request outright.
            Some(match error["code"].as_str() {
                Some("rate_limit_exceeded" | "insufficient_quota") => {
                    format_api_error(PROVIDER, 429, &body)
                }
                Some("context_length_exceeded") => format_api_error(PROVIDER, 400, &body),
                _ => format!(
                    "{PROVIDER} did not complete {label}: {}",
                    api_error_detail(&body)
                ),
            })
        }
    }
}

/// Run the tool-use loop for OpenAI. Returns (text, usage). `search_model` runs
/// the web searches of a step that may search.
#[allow(clippy::too_many_arguments)]
pub async fn responses_tool_loop(
    app: &crate::emit::EventBus,
    client: &reqwest::Client,
    url: &str,
    api_key: &str,
    mut request: ResponsesRequest,
    clock: StepClock,
    label: &str,
    accept_output_cap: bool,
    access: &ToolAccess,
    search_model: &str,
) -> Result<(String, Usage), String> {
    let mut usage = UsageReceipt {
        app,
        usage: Usage::default(),
    };
    let mut tool_budget = ToolBudget::for_access(access);
    let mut web_budget = web::Budget::default();
    let mut effort_retry_used = false;
    // The compatibility retry is one-shot and doesn't count as a tool round.
    let mut requests_sent = 0usize;
    let mut tool_rounds = 0usize;
    let mut finalizing = false;

    loop {
        if crate::cancellation::is_cancelled() {
            return Err("Pipeline cancelled".into());
        }
        validate_tool_history(&request.input, PROVIDER)?;
        if !clock.has_time_for_request() {
            return Err(format!(
                "Step timeout ({}s) exceeded after {requests_sent} API requests",
                clock.timeout_secs()
            ));
        }

        let mut req = client.post(url).timeout(clock.remaining());
        req = if finalizing {
            req.json(&responses_final_body(&request)?)
        } else {
            req.json(&request)
        };
        req = authorize(ApiProvider::OpenAi, req, api_key);
        let pass_key = crate::pipeline::logging::current_pass();
        let (resp, receipt) = send_with_status_retry(
            app,
            ApiProvider::OpenAi,
            label,
            req,
            pass_key.as_deref(),
            &request.model,
            // An uncapped request can produce as much as any other step:
            // reserve the step ceiling, not a small guess, so a cost limit
            // holds while parallel calls are in flight.
            u64::from(
                request
                    .max_output_tokens
                    .unwrap_or(DEFAULT_STEP_MAX_OUTPUT_TOKENS),
            ),
            requests_sent == 0,
            clock.deadline(),
        )
        .await?;
        requests_sent += 1;

        let status = resp.status();
        if !status.is_success() {
            receipt.settle(&request.model, 0, 0, 0, 0);
            let bytes =
                response_bytes_limited(resp, MAX_API_ERROR_BYTES, pass_key.as_deref()).await?;
            let body = String::from_utf8_lossy(&bytes);
            if !effort_retry_used
                && status.as_u16() == 400
                && request.reasoning.is_some()
                && (body.contains("reasoning.effort") || body.contains("Unsupported parameter"))
            {
                log(
                    app,
                    format!(
                        "WARNING: {label}: {PROVIDER} rejected the thinking level for this model — retrying once without it"
                    ),
                );
                request.reasoning = None;
                effort_retry_used = true;
                continue;
            }
            return Err(format_api_error(PROVIDER, status.as_u16(), &body));
        }

        let bytes =
            response_bytes_limited(resp, MAX_API_RESPONSE_BYTES, pass_key.as_deref()).await?;
        let reply = serde_json::from_slice(&bytes)
            .map_err(|e| e.to_string())
            .and_then(responses::decode)
            .map_err(|e| format!("Failed to parse {PROVIDER} response: {e}"))?;

        if let Some([inp, out, cached, cache_write]) = responses::tokens(&reply.usage) {
            receipt.settle(&request.model, inp, out, cached, cache_write);
            usage.add(inp, out, cached, cache_write);
            verbose_log(
                app,
                format!(
                    "[api] {label}: tokens in={inp} out={out} cached={cached} cache-write={cache_write}"
                ),
            );
        } else {
            usage.requests = usage.requests.saturating_add(1);
        }

        if let Some(error) = stop_error(
            &reply.stop,
            reply.refusal.as_deref(),
            accept_output_cap && reply.calls.is_empty(),
            label,
        ) {
            return Err(error);
        }
        if reply.calls.is_empty() {
            return Ok((reply.answer, usage.usage.clone()));
        }
        if finalizing {
            return Err(kept_calling_tools(PROVIDER, label));
        }

        let budget_left = reserve_turn(
            &mut tool_budget,
            reply.calls.iter().map(|call| call.arguments.len()),
        )?;
        request.input.extend(reply.items);
        for call in &reply.calls {
            let result = if budget_left {
                usage.tool_calls.add_kind(direct_tool_kind(&call.name), 1);
                run_function(
                    FunctionScope {
                        app,
                        label,
                        tools: &request.tools,
                        access,
                        clock,
                        tool_rounds,
                        finder: web::Finder::OpenAi {
                            client,
                            url,
                            key: api_key,
                            model: search_model,
                        },
                    },
                    &call.name,
                    &call.arguments,
                    &mut tool_budget,
                    &mut web_budget,
                )
                .await?
            } else {
                ToolResult::Error(TOOL_BUDGET_EXHAUSTED.into())
            };
            usage.merge(web_budget.take_spent());
            request.input.push(responses_tool_output(&call.id, result));
        }
        tool_rounds += 1;
        if must_finalize(tool_rounds, !budget_left || tool_budget.reader_spent()) {
            finalizing = true;
            responses_append_final_note(&mut request.input);
            log_finalizing(app, label);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pipeline::provider_error::{is_non_retryable_error, is_usage_limit_error};
    use serde_json::json;

    #[test]
    fn each_ending_says_why_the_step_stopped() {
        let refused = stop_error(&Stop::Complete, Some("I can't."), true, "review").unwrap();
        assert!(refused.contains("declined"), "{refused}");
        assert!(is_non_retryable_error(&refused));
        assert!(stop_error(&Stop::Complete, None, false, "review").is_none());
        assert!(stop_error(&Stop::OutputLimit, None, true, "warm-up").is_none());
        assert!(stop_error(&Stop::OutputLimit, None, false, "review").is_some());
        let blocked = Stop::Blocked("content_filter".into());
        assert!(stop_error(&blocked, None, true, "warm-up")
            .unwrap()
            .contains("content_filter"));
        let failed = |code: &str, message: &str| {
            let error = Stop::Failed(json!({"code":code,"message":message}));
            stop_error(&error, None, false, "review").unwrap()
        };
        assert!(is_usage_limit_error(&failed(
            "insufficient_quota",
            "You exceeded your current quota"
        )));
        assert!(is_non_retryable_error(&failed(
            "context_length_exceeded",
            "Your input exceeds the context window"
        )));
        let server = failed("server_error", "The model failed");
        assert!(server.contains("The model failed"), "{server}");
        assert!(!is_non_retryable_error(&server));
    }
}
