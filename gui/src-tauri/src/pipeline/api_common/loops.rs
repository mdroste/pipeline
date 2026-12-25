//! What the tool loops of the direct API providers share: the call's context,
//! the checks before each request, the usage receipt, how a reply can stop a
//! step, and running one function call. Each provider's loop has its own file.

use super::finalize::{
    anthropic_append_final_note, anthropic_final_body, google_finalize, kept_calling_tools,
    log_finalizing, must_finalize, openai_append_final_note, openai_final_body, reserve_turn,
    HeldFormat, MAX_PAUSE_CONTINUATIONS, TOOL_BUDGET_EXHAUSTED,
};
use super::retry::{context_overflow, refused_evidence};
use super::{
    anthropic_extract_text, anthropic_has_tool_use, anthropic_hosted_search_count,
    anthropic_output_incomplete, anthropic_tool_result_content, append_openai_image_message,
    append_openai_tool_result, direct_tool_kind, execute_tool, format_api_error,
    google_hosted_search_count, google_output_incomplete, google_tool_result_parts, log,
    openai_output_incomplete, response_bytes_limited, send_with_status_retry,
    serialized_size_limited, validate_tool_history, verbose_log, web, AnthropicMessage,
    AnthropicRequest, AnthropicResponse, GoogleContent, GoogleFunctionCall, GoogleRequest,
    GoogleResponse, OpenAIRequest, OpenAIResponse, StepClock, ToolAccess, ToolBudget, ToolResult,
    Usage, ANTHROPIC_MEDIA_POLICY, DEFAULT_STEP_MAX_OUTPUT_TOKENS, GOOGLE_MEDIA_POLICY,
    MAX_API_ERROR_BYTES, MAX_API_RESPONSE_BYTES, MAX_TOOL_ARGUMENT_BYTES, OPENAI_MEDIA_POLICY,
};
use crate::agent_runtime::api::{
    authorize, context_budget, ollama, repair,
    repeats::{Repeats, Seen},
};
use crate::connections::ApiProvider;
use crate::local_models::server::LocalServer;
use crate::pipeline::provider_error::{API_CAPABILITY_MARKER, API_REFUSAL_MARKER};

mod anthropic;
mod chat;
mod google;

pub use anthropic::anthropic_tool_loop;
pub use chat::openai_tool_loop;
pub use google::google_tool_loop;

/// What a tool loop needs from its call besides the request itself.
#[derive(Clone, Copy)]
pub struct LoopContext<'a> {
    pub app: &'a crate::emit::EventBus,
    pub client: &'a reqwest::Client,
    pub api_key: &'a str,
    pub clock: StepClock,
    pub label: &'a str,
    pub access: &'a ToolAccess,
    /// A cache warm-up accepts a reply cut at the output cap; see
    /// [`anthropic_stop_error`]. The Chat Completions loop has no warm-up.
    pub accept_output_cap: bool,
}

/// Whether another request may be sent. Checks for a cancellation, then the
/// size of the conversation, then the time left, in that order.
pub(super) fn before_request<T: serde::Serialize>(
    clock: &StepClock,
    history: &[T],
    provider: &str,
    requests_sent: usize,
) -> Result<(), String> {
    if crate::cancellation::is_cancelled() {
        return Err("Pipeline cancelled".into());
    }
    validate_tool_history(history, provider)?;
    if !clock.has_time_for_request() {
        return Err(format!(
            "Step timeout ({}s) exceeded after {requests_sent} API requests",
            clock.timeout_secs()
        ));
    }
    Ok(())
}

// Every exit (including a later HTTP/tool failure or cancellation) accounts for
// the responses already received. Successful callers use the returned totals
// for display only, avoiding double counting warm-up and consumer calls.
pub(super) struct UsageReceipt<'a> {
    pub app: &'a crate::emit::EventBus,
    pub usage: Usage,
}
impl std::ops::Deref for UsageReceipt<'_> {
    type Target = Usage;
    fn deref(&self) -> &Usage {
        &self.usage
    }
}
impl std::ops::DerefMut for UsageReceipt<'_> {
    fn deref_mut(&mut self) -> &mut Usage {
        &mut self.usage
    }
}
impl Drop for UsageReceipt<'_> {
    fn drop(&mut self) {
        crate::pipeline::logging::emit_usage(self.app, self.usage.call_usage());
    }
}

/// Why an Anthropic stop reason fails the call, or `None` when the reply is
/// complete. Only known-good reasons pass. A cache warm-up accepts the output
/// cap and a full context window: the provider read the prompt, which was the
/// point of the request, and adaptive thinking can spend a small cap before
/// any answer. A context overflow or a refusal is marked non-retryable, since
/// the same request would stop the same way again.
pub(crate) fn anthropic_stop_error(
    reason: Option<&str>,
    accept_output_cap: bool,
    label: &str,
) -> Option<String> {
    match reason {
        None | Some("end_turn" | "stop_sequence" | "tool_use") => None,
        Some("max_tokens" | "model_context_window_exceeded") if accept_output_cap => None,
        Some(reason) if anthropic_output_incomplete(Some(reason)) => Some(format!(
            "Anthropic truncated {label} because the output-token limit was reached"
        )),
        Some("model_context_window_exceeded") => Some(format!(
            "{API_CAPABILITY_MARKER} Anthropic stopped {label} because the request filled the model's context window. Use fewer page images or a model with a larger context window."
        )),
        Some("refusal") => Some(format!(
            "{API_REFUSAL_MARKER} Anthropic declined to complete {label} (stop reason: refusal)"
        )),
        Some(other) => Some(format!(
            "Anthropic did not complete {label} (stop reason: {other})"
        )),
    }
}

/// Why an OpenAI-compatible reply fails the call, or `None` when it is
/// complete. A `message.refusal` fails the call even when the finish reason is `stop`.
pub(crate) fn openai_stop_error(
    finish_reason: Option<&str>,
    refusal: Option<&str>,
    provider: &str,
    label: &str,
) -> Option<String> {
    if let Some(refusal) = refusal.map(str::trim).filter(|text| !text.is_empty()) {
        return Some(format!(
            "{API_REFUSAL_MARKER} {provider} declined to complete {label}: {refusal}"
        ));
    }
    openai_output_incomplete(finish_reason).then(|| {
        format!(
            "{provider} did not complete {label} (finish reason: {})",
            finish_reason.unwrap_or("unknown")
        )
    })
}

/// The first choice's `message.refusal`, which the shared response record does
/// not keep. Check every round before accepting output or dispatching tools.
pub(crate) fn openai_refusal(bytes: &[u8]) -> Option<String> {
    #[derive(serde::Deserialize)]
    struct Message {
        refusal: Option<String>,
    }
    #[derive(serde::Deserialize)]
    struct Choice {
        message: Message,
    }
    #[derive(serde::Deserialize)]
    struct Body {
        choices: Vec<Choice>,
    }
    serde_json::from_slice::<Body>(bytes)
        .ok()?
        .choices
        .into_iter()
        .next()?
        .message
        .refusal
}

/// Whether a Google finish reason fails the call. Only the output cap can be
/// accepted, by a warm-up: see [`anthropic_stop_error`]. A blocked or malformed
/// response never counts.
pub(crate) fn google_stop_fails(reason: Option<&str>, accept_output_cap: bool) -> bool {
    google_output_incomplete(reason) && !(reason == Some("MAX_TOKENS") && accept_output_cap)
}

/// What one function call of an OpenAI or local model may use.
pub(super) struct FunctionScope<'a> {
    pub app: &'a crate::emit::EventBus,
    pub label: &'a str,
    pub tools: &'a [serde_json::Value],
    pub access: &'a ToolAccess,
    pub clock: StepClock,
    pub tool_rounds: usize,
    pub finder: web::Finder<'a>,
}

/// Runs one call. A mistake the model can correct comes back as its result.
pub(super) async fn run_function(
    scope: FunctionScope<'_>,
    name: &str,
    arguments: &str,
    tool_budget: &mut ToolBudget,
    web_budget: &mut web::Budget,
) -> Result<ToolResult, String> {
    // A local model's near miss is understood, unless it would change a file.
    let declared = scope
        .tools
        .iter()
        .filter_map(|tool| tool["function"]["name"].as_str());
    let name = repair::name(name, declared)
        .filter(|meant| !repair::changes(meant))
        .unwrap_or(name);
    let input = match serde_json::from_str::<serde_json::Value>(arguments) {
        Ok(input) if input.is_object() => input,
        read => match repair::arguments(arguments).filter(|_| !repair::changes(name)) {
            Some(input) => input,
            None => {
                let why = read.err().map_or_else(
                    || "they are not a JSON object".to_owned(),
                    |error| error.to_string(),
                );
                return Ok(ToolResult::Error(format!(
                    "Tool arguments were not valid JSON: {why}"
                )));
            }
        },
    };
    if !web::declared(scope.tools, name) {
        return Ok(ToolResult::Error(format!(
            "Tool {name} is not enabled for this step"
        )));
    }
    if web::is_web(name) {
        return web::within_deadline(
            web::execute(
                scope.app,
                name,
                &input,
                scope.label,
                web_budget,
                scope.finder,
            ),
            scope.clock.remaining(),
            crate::pipeline::logging::current_pass().as_deref(),
        )
        .await;
    }
    Ok(execute_tool(
        scope.app,
        name,
        &input,
        scope.label,
        scope.tool_rounds,
        tool_budget,
        scope.access,
        &OPENAI_MEDIA_POLICY,
    )
    .await)
}

#[cfg(test)]
mod receipt_tests {
    use super::*;
    #[tokio::test]
    async fn failed_consumer_retains_warmup_and_partial_loop_usage_once() {
        let app: crate::emit::EventBus = std::sync::Arc::new(crate::emit::NullEvents);
        let (result, total) = crate::pipeline::logging::measure_usage(async {
            {
                let mut warm = UsageReceipt {
                    app: &app,
                    usage: Usage::default(),
                };
                warm.add(11, 2, 0, 0);
            }
            let mut consumer = UsageReceipt {
                app: &app,
                usage: Usage::default(),
            };
            consumer.add(7, 3, 4, 0);
            consumer
                .tool_calls
                .add_kind(crate::models::ToolCallKind::Web, 1);
            Err::<(), _>("a later HTTP request failed")
        })
        .await;
        assert!(result.is_err());
        assert_eq!(total.input_tokens, 18);
        assert_eq!(total.output_tokens, 5);
        assert_eq!(total.cached_input_tokens, 4);
        assert_eq!(total.model_round_trips, 2);
        assert!(!total.tool_calls.is_empty());
    }
}
