//! The tool loop for the Chat Completions format, which local and custom
//! servers speak. OpenAI itself has `responses_loop`.

use super::super::retry::RequestScope;
use super::{
    append_openai_image_message, append_openai_tool_result, authorize, before_request,
    context_budget, context_overflow, direct_tool_kind, format_api_error, kept_calling_tools, log,
    log_finalizing, must_finalize, ollama, openai_append_final_note, openai_final_body,
    openai_refusal, openai_stop_error, refused_evidence, repair, reserve_turn,
    response_bytes_limited, run_function, send_with_status_retry, verbose_log, web, ApiProvider,
    FunctionScope, HeldFormat, LocalServer, LoopContext, OpenAIRequest, OpenAIResponse, Repeats,
    Seen, ToolBudget, ToolResult, Usage, UsageReceipt, API_CAPABILITY_MARKER,
    DEFAULT_STEP_MAX_OUTPUT_TOKENS, MAX_API_ERROR_BYTES, MAX_API_RESPONSE_BYTES,
    TOOL_BUDGET_EXHAUSTED,
};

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
pub async fn openai_tool_loop(
    context: LoopContext<'_>,
    base_url: &str,
    server: &LocalServer,
    mut request: OpenAIRequest,
    schema: Option<&serde_json::Value>,
) -> Result<(String, Usage), String> {
    let LoopContext {
        app,
        client,
        api_key,
        clock,
        label,
        access,
        ..
    } = context;
    let identity = ApiProvider::Local;
    let mut usage = UsageReceipt {
        app,
        usage: Usage::default(),
    };
    let mut tool_budget = ToolBudget::for_access(access);
    let mut web_budget = web::Budget::default();
    let mut repeats = Repeats::default();
    let provider = super::super::retry::provider_label(identity);
    let url = server.chat_url(base_url);
    let mut held = HeldFormat::hold(&mut request, schema);
    let mut effort_retry_used = false;
    // Compatibility retries are one-shot each and don't count as tool rounds.
    let mut requests_sent = 0usize;
    let mut tool_rounds = 0usize;
    let mut finalizing = false;

    loop {
        before_request(&clock, &request.messages, provider, requests_sent)?;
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
            req,
            RequestScope {
                label,
                pass_key: pass_key.as_deref(),
                model: &request.model,
                // An uncapped request can produce as much as any other step:
                // reserve the step ceiling, not a small guess, so a cost limit
                // holds while parallel calls are in flight.
                output_tokens: u64::from(
                    request
                        .max_completion_tokens
                        .unwrap_or(DEFAULT_STEP_MAX_OUTPUT_TOKENS),
                ),
                logical_start: requests_sent == 0,
                deadline: clock.deadline(),
            },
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
                    let result = super::super::given::leave_out(result, access.given.as_deref());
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
