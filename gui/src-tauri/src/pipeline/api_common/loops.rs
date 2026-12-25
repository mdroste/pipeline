//! Provider tool loops for direct API providers.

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
use crate::connections::{local_server::LocalServer, ApiProvider};
use crate::pipeline::provider_error::{API_CAPABILITY_MARKER, API_REFUSAL_MARKER};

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

/// Run the tool-use loop for Anthropic. Returns (text, usage).
#[allow(clippy::too_many_arguments)]
pub async fn anthropic_tool_loop(
    app: &crate::emit::EventBus,
    client: &reqwest::Client,
    api_key: &str,
    mut request: AnthropicRequest,
    clock: StepClock,
    label: &str,
    accept_output_cap: bool,
    access: &ToolAccess,
) -> Result<(String, Usage), String> {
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
        if crate::cancellation::is_cancelled() {
            return Err("Pipeline cancelled".into());
        }
        validate_tool_history(&request.messages, "Anthropic")?;

        if !clock.has_time_for_request() {
            return Err(format!(
                "Step timeout ({}s) exceeded after {requests_sent} API requests",
                clock.timeout_secs()
            ));
        }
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
            label,
            request_builder,
            pass_key.as_deref(),
            &request.model,
            u64::from(request.max_tokens),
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

/// Run the tool-use loop for an OpenAI-compatible Chat Completions endpoint.
/// Returns (text, usage).
///
/// Only local and custom servers use it; OpenAI has `responses_tool_loop`.
/// `base_url` is the API root without the `/chat/completions` suffix
/// (e.g. "http://localhost:11434/v1").
/// The required format is sent only once tools are off; see `HeldFormat`.
/// `schema` is the step's own schema, which decides whether an answer already
/// has that format. A server that refuses tools stops a step that must open
/// files or search; see `refused_evidence`. `server` is what answers at
/// `base_url`: Ollama is asked in its own format, which never cuts a prompt.
#[allow(clippy::too_many_arguments)]
pub async fn openai_tool_loop(
    app: &crate::emit::EventBus,
    client: &reqwest::Client,
    base_url: &str,
    server: &LocalServer,
    api_key: &str,
    mut request: OpenAIRequest,
    schema: Option<&serde_json::Value>,
    clock: StepClock,
    label: &str,
    access: &ToolAccess,
) -> Result<(String, Usage), String> {
    let identity = ApiProvider::Local;
    let mut usage = UsageReceipt {
        app,
        usage: Usage::default(),
    };
    let mut tool_budget = ToolBudget::for_access(access);
    let mut web_budget = web::Budget::default();
    let mut repeats = Repeats::default();
    let provider = super::retry::provider_label(identity);
    let url = server.chat_url(base_url);
    let mut held = HeldFormat::hold(&mut request, schema);
    let mut effort_retry_used = false;
    // Compatibility retries are one-shot each and don't count as tool rounds.
    let mut requests_sent = 0usize;
    let mut tool_rounds = 0usize;
    let mut finalizing = false;

    loop {
        if crate::cancellation::is_cancelled() {
            return Err("Pipeline cancelled".into());
        }
        validate_tool_history(&request.messages, provider)?;

        if !clock.has_time_for_request() {
            return Err(format!(
                "Step timeout ({}s) exceeded after {requests_sent} API requests",
                clock.timeout_secs()
            ));
        }
        let request_timeout = clock.remaining();

        let chat = if finalizing {
            openai_final_body(&request)?
        } else {
            serde_json::to_value(&request)
                .map_err(|error| format!("Failed to encode the request: {error}"))?
        };
        if let Some(overflow) = context_budget::surely_too_long(&chat["messages"], server.window) {
            return Err(format!("{API_CAPABILITY_MARKER} {overflow}"));
        }
        let mut req = client.post(&url).timeout(request_timeout);
        req = if server.ollama {
            req.json(&ollama::request(&chat, server, false))
        } else {
            req.json(&chat)
        };
        req = authorize(identity, req, api_key);
        let pass_key = crate::pipeline::logging::current_pass();
        let (resp, receipt) = send_with_status_retry(
            app,
            identity,
            label,
            req,
            pass_key.as_deref(),
            &request.model,
            // An uncapped request can produce as much as any other step:
            // reserve the step ceiling, not a small guess, so a cost limit
            // holds while parallel calls are in flight.
            u64::from(
                request
                    .max_completion_tokens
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
            let mut bytes =
                response_bytes_limited(resp, MAX_API_ERROR_BYTES, pass_key.as_deref()).await?;
            if server.ollama {
                bytes = ollama::error(&bytes);
            }
            let body = String::from_utf8_lossy(&bytes);
            if let Some(overflow) = context_budget::Overflow::from_refusal(&body) {
                return Err(format!("{API_CAPABILITY_MARKER} {overflow}"));
            }
            if !effort_retry_used
                && status.as_u16() == 400
                && request.reasoning_effort.is_some()
                && [
                    "reasoning_effort",
                    "Unsupported parameter",
                    "does not support thinking",
                ]
                .iter()
                .any(|words| body.contains(words))
            {
                log(
                    app,
                    format!(
                        "WARNING: {label}: {provider} rejected reasoning_effort for this model — retrying once without it"
                    ),
                );
                request.reasoning_effort = None;
                effort_retry_used = true;
                continue;
            }
            if status.as_u16() == 400 && !request.tools.is_empty() {
                // The final request can't call tools, so it can do without them.
                let stop = if finalizing {
                    context_overflow(&body)
                        .then(|| format_api_error(provider, status.as_u16(), &body))
                } else {
                    refused_evidence(&request.tools, provider, status.as_u16(), &body)
                };
                if let Some(error) = stop {
                    return Err(error);
                }
                log(
                    app,
                    format!("{label}: {provider} rejected the request with tools declared — retrying without tools"),
                );
                request.tools = Vec::new();
                held.restore(&mut request);
                continue;
            }
            return Err(format_api_error(provider, status.as_u16(), &body));
        }

        let mut bytes =
            response_bytes_limited(resp, MAX_API_RESPONSE_BYTES, pass_key.as_deref()).await?;
        if server.ollama {
            bytes = ollama::reply(&bytes)?.to_string().into_bytes();
        }
        let reply: serde_json::Value = serde_json::from_slice(&bytes)
            .map_err(|e| format!("Failed to parse {provider} response: {e}"))?;
        let dropped = context_budget::dropped_text(&chat["messages"], &reply["usage"]);
        usage.read_anew += crate::local_models::speed::learn(&server.measured_as, &reply);
        let body: OpenAIResponse = serde_json::from_value(reply)
            .map_err(|e| format!("Failed to parse {provider} response: {e}"))?;

        if let Some((u, inp, out)) = body
            .usage
            .as_ref()
            .and_then(|u| Some((u, u.prompt_tokens?, u.completion_tokens?)))
        {
            let cached = u
                .prompt_tokens_details
                .as_ref()
                .and_then(|details| details.cached_tokens)
                .unwrap_or(0);
            let cache_write = u
                .prompt_tokens_details
                .as_ref()
                .and_then(|details| details.cache_write_tokens)
                .unwrap_or(0);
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
        if let Some(error) = dropped {
            return Err(format!("{API_CAPABILITY_MARKER} {error}"));
        }

        let choice = body
            .choices
            .first()
            .ok_or_else(|| format!("{provider} returned no choices"))?;

        if let Some(error) = openai_stop_error(
            choice.finish_reason.as_deref(),
            openai_refusal(&bytes).as_deref(),
            provider,
            label,
        ) {
            return Err(error);
        }
        if let Some(tool_calls) = &choice.message.tool_calls {
            if !tool_calls.is_empty() {
                if finalizing {
                    return Err(kept_calling_tools(provider, label));
                }
                let budget_left = reserve_turn(
                    &mut tool_budget,
                    tool_calls
                        .iter()
                        .map(|tool_call| tool_call.function.arguments.len()),
                )?;
                if budget_left {
                    for tool_call in tool_calls {
                        usage
                            .tool_calls
                            .add_kind(direct_tool_kind(&tool_call.function.name), 1);
                    }
                }
                // Append assistant message with tool calls
                let mut said = choice.message.clone();
                for call in said.tool_calls.iter_mut().flatten() {
                    let function = &mut call.function;
                    function.arguments = repair::repeated(&function.name, &function.arguments);
                }
                request.messages.push(said);

                // Execute each tool and append results
                let mut stuck = false;
                let mut pending_images = Vec::new();
                for tc in tool_calls {
                    let result = if budget_left {
                        run_function(
                            FunctionScope {
                                app,
                                label,
                                tools: &request.tools,
                                access,
                                clock,
                                tool_rounds,
                                finder: web::Finder::Papers,
                            },
                            &tc.function.name,
                            &tc.function.arguments,
                            &mut tool_budget,
                            &mut web_budget,
                        )
                        .await?
                    } else {
                        ToolResult::Error(TOOL_BUDGET_EXHAUSTED.into())
                    };
                    let result = super::given::leave_out(result, access.given.as_deref());
                    let result = match &result {
                        // A call the budget refused never ran, so it says
                        // nothing about going in circles.
                        ToolResult::Text(text) | ToolResult::Error(text) if budget_left => {
                            let (name, given) = (&tc.function.name, &tc.function.arguments);
                            match repeats.add(name, given, text) {
                                Seen::New => result,
                                seen => {
                                    stuck |= seen == Seen::Stuck;
                                    ToolResult::Error(Repeats::note().into())
                                }
                            }
                        }
                        _ => result,
                    };
                    append_openai_tool_result(
                        &mut request.messages,
                        &tc.id,
                        result,
                        &mut pending_images,
                    );
                }
                // OpenAI requires the complete set of tool messages to follow
                // the assistant tool-call message before any new user content.
                append_openai_image_message(&mut request.messages, pending_images);
                tool_rounds += 1;
                if stuck {
                    log(
                        app,
                        format!("{label}: the model kept repeating one tool call"),
                    );
                }
                if stuck || must_finalize(tool_rounds, !budget_left || tool_budget.reader_spent()) {
                    finalizing = true;
                    held.restore(&mut request);
                    openai_append_final_note(&mut request.messages);
                    log_finalizing(app, label);
                }
                continue;
            }
        }

        let text = choice
            .message
            .content
            .as_ref()
            .and_then(|v| v.as_str())
            .unwrap_or_default()
            .to_string();
        if !held.accepts(&text) {
            finalizing = true;
            log(
                app,
                format!("{label}: asking for the answer in its required format"),
            );
            held.ask_again(&mut request, text);
            continue;
        }
        return Ok((text, usage.usage.clone()));
    }
}

pub struct GoogleToolLoopContext<'a> {
    pub app: &'a crate::emit::EventBus,
    pub client: &'a reqwest::Client,
    pub api_key: &'a str,
    pub model: &'a str,
    pub clock: StepClock,
    pub label: &'a str,
    pub access: &'a ToolAccess,
    pub accept_output_cap: bool,
}

/// Run the tool-use loop for Google. Returns (text, usage).
pub async fn google_tool_loop(
    context: GoogleToolLoopContext<'_>,
    mut request: GoogleRequest,
) -> Result<(String, Usage), String> {
    let GoogleToolLoopContext {
        app,
        client,
        api_key,
        model,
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
        if crate::cancellation::is_cancelled() {
            return Err("Pipeline cancelled".into());
        }
        validate_tool_history(&request.contents, "Google")?;

        if !clock.has_time_for_request() {
            return Err(format!(
                "Step timeout ({}s) exceeded after {requests_sent} API requests",
                clock.timeout_secs()
            ));
        }
        let request_timeout = clock.remaining();

        let pass_key = crate::pipeline::logging::current_pass();
        let request_builder = authorize(ApiProvider::Google, client.post(&url), api_key)
            .timeout(request_timeout)
            .json(&request);
        let (resp, receipt) = send_with_status_retry(
            app,
            ApiProvider::Google,
            label,
            request_builder,
            pass_key.as_deref(),
            model,
            request
                .generation_config
                .as_ref()
                .and_then(|v| v["maxOutputTokens"].as_u64())
                .unwrap_or(u64::from(DEFAULT_STEP_MAX_OUTPUT_TOKENS)),
            requests_sent == 0,
            clock.deadline(),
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

// ── Shared helpers ─────────────────────────────────────────────────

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
