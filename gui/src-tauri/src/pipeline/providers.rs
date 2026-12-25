//! Provider dispatch.

use super::request::LlmOverrides;
use artifacts::{event_text_preview, supervise_artifact_writes};
pub(super) mod artifacts;
use std::{future::Future, pin::Pin};
pub(super) type BoxedProviderFuture<'a> =
    Pin<Box<dyn Future<Output = Result<String, String>> + Send + 'a>>;

use super::claude::call_claude;

/// Dispatch an LLM call to the configured provider (Claude, Codex,
/// Google, or a local OpenAI-compatible server).
/// All pipeline code should call this instead of provider-specific functions directly.
///
/// `cwd`: optional working directory for the subprocess. Pass the paper's source
/// directory when the LLM needs to read figures or other assets alongside the paper.
/// When `None`, the subprocess runs in the system temp dir.
pub(crate) fn request_provider_label(provider: &str, transport: &str) -> &'static str {
    crate::model_catalog::model_chooser(provider, transport)
}

/// 356343 → "356,343", for console lines.
fn thousands(value: usize) -> String {
    let digits = value.to_string();
    let mut grouped = String::with_capacity(digits.len() + digits.len() / 3);
    for (index, digit) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index).is_multiple_of(3) {
            grouped.push(',');
        }
        grouped.push(digit);
    }
    grouped
}

pub(crate) fn request_effort(
    provider: &str,
    transport: &str,
    _model: &str,
    _settings: &crate::settings::Settings,
    overrides: &LlmOverrides<'_>,
) -> String {
    let configured = match provider {
        "claude" | "codex" | "antigravity" | "local" => overrides.effort.unwrap_or("").trim(),
        _ => return "Not configurable".to_string(),
    };
    if configured.is_empty() {
        // Name who decides, so an unset level never reads as a bare "default".
        return format!("{} default", request_provider_label(provider, transport));
    }
    // The same rule the Anthropic encoder applies. A level the model does not
    // list never reaches here: the dispatcher drops it first.
    if provider == "claude"
        && transport == "api"
        && crate::connections::thinking::anthropic_config(configured).is_none()
    {
        return "Not sent (unsupported value)".to_string();
    }
    configured.to_string()
}

/// The console line for one request. It is written before sign-in checks
/// and admission, so it names the request rather than claiming it was sent,
/// and counts everything the call carries: prompt, instructions and shared
/// context.
fn request_summary(
    destination: &str,
    model: &str,
    effort: &str,
    prompt_chars: usize,
    system_prompt_chars: usize,
    shared_context_chars: usize,
) -> String {
    let characters = prompt_chars
        .saturating_add(system_prompt_chars)
        .saturating_add(shared_context_chars);
    format!(
        "Request to {destination} · model {model} · effort {effort} · {} characters",
        thousands(characters)
    )
}

/// The reply limit this call's request carries, or none when it names none:
/// a CLI takes no limit, and OpenAI and local servers apply their own unless
/// the caller sets one.
fn sent_output_ceiling(
    provider: &str,
    transport: &str,
    overrides: &LlmOverrides<'_>,
) -> Option<u32> {
    match (transport, provider) {
        ("api", "claude" | "antigravity") => Some(overrides.output_ceiling()),
        ("api", _) => overrides.max_output_tokens,
        _ => None,
    }
}

/// Whether the Anthropic catalog lists `effort` for this call's model. The
/// encoder refuses an unlisted level, so a Review call sends the provider's
/// default instead, as the dispatcher already does when its own resolution
/// lists other levels. When the catalog can't be read, or doesn't know the
/// model, the level stays and the encoder reports the real problem.
async fn anthropic_lists_effort(
    settings: &crate::settings::Settings,
    model: Option<&str>,
    effort: &str,
) -> bool {
    let model = crate::pipeline::api_anthropic::resolve_model(settings, model);
    let catalog = crate::cancellation::await_or_cancel(
        crate::model_catalog::discover_connection(
            crate::connections::ConnectionId::AnthropicApi,
            settings,
            false,
        ),
        None,
    )
    .await;
    let Ok(Ok(catalog)) = catalog else {
        return true;
    };
    catalog_lists_effort(&catalog.models, &model, effort)
}

/// The encoder's rule for one catalog: a known model must list the level.
fn catalog_lists_effort(
    models: &[crate::model_catalog::ModelCatalogEntry],
    model: &str,
    effort: &str,
) -> bool {
    models
        .iter()
        .find(|entry| entry.id == model)
        .is_none_or(|entry| {
            crate::connections::capabilities::effort(entry, effort)
                == crate::connections::capabilities::Support::Supported
        })
}

#[allow(clippy::too_many_arguments)]
pub async fn call_llm(
    app: &crate::emit::EventBus,
    prompt: &str,
    allowed_tools: &[&str],
    system_prompt: Option<&str>,
    output_format: &str,
    timeout_secs: u64,
    label: &str,
    provider_override: Option<&str>,
    cwd: Option<&str>,
    extra_read_dirs: &[&str],
    overrides: &LlmOverrides<'_>,
) -> Result<String, String> {
    // Tag every log line this call produces with a unique session id so the
    // frontend can separate concurrently running headless invocations.
    let session_id = crate::pipeline::logging::next_session_id();
    // Type-erase the dispatcher body before entering the generic task-local
    // scope. This prevents TaskLocalFuture from embedding and duplicating the
    // complete cross-provider state machine in debug builds.
    let operation: BoxedProviderFuture<'_> = Box::pin(async move {
        let settings = overrides
            .settings
            .cloned()
            .unwrap_or_else(crate::settings::load);
        let provider = provider_override.unwrap_or(&settings.preferred_provider);
        let provider = if provider.is_empty() {
            "claude"
        } else {
            provider
        };

        // Resolve a durable policy at the dispatch boundary. API Automatic
        // becomes a concrete available ID; CLI Automatic intentionally omits
        // the model flag so an older installed CLI keeps using its own default.
        let requested = overrides
            .model
            .map(crate::settings::ModelSelection::from_legacy);
        let resolution = if overrides.model_resolved {
            None
        } else {
            Some(
                crate::cancellation::await_or_cancel(
                    crate::model_catalog::resolve(provider, &settings, requested.as_ref()),
                    None,
                )
                .await??,
            )
        };
        let fitted;
        let mut effective_overrides = overrides.clone();
        effective_overrides.claude_auth = if settings.claude_access_mode == "code_api" {
            crate::agent_runtime::claude::AuthMode::Api
        } else {
            crate::agent_runtime::claude::AuthMode::Subscription
        };
        if let Some(resolution) = &resolution {
            effective_overrides.model = resolution.command_model.as_deref();
            effective_overrides.model_resolved = true;
            if let Some(effort) = effective_overrides.effort {
                fitted = crate::pipeline::request::thinking_for(
                    app,
                    label,
                    resolution,
                    effort.to_string(),
                );
                effective_overrides.effort = Some(fitted.as_str());
            }
        }
        let connection = crate::connections::ConnectionId::for_review(provider, &settings)?;
        if connection == crate::connections::ConnectionId::ClaudeCode {
            crate::agent_runtime::claude::plan_notice_confirmed(
                effective_overrides.claude_auth,
                settings.claude_plan_notice,
            )?;
        }
        if connection == crate::connections::ConnectionId::AnthropicApi {
            if let Some(effort) = effective_overrides
                .effort
                .filter(|effort| !effort.trim().is_empty())
            {
                if !anthropic_lists_effort(&settings, effective_overrides.model, effort).await {
                    crate::pipeline::logging::emit(
                        app,
                        format!(
                            "{label}: this model doesn't list {effort} thinking; the request uses Anthropic's default"
                        ),
                    );
                    effective_overrides.effort = None;
                }
            }
        }
        let overrides = &effective_overrides;

        let transport = connection.legacy_transport();
        // CLI Automatic sends no model flag, so the CLI picks. Name the model
        // it is expected to pick (from its model list or an earlier call) and
        // check it against what the CLI reports once the call finishes.
        let cli_chooses =
            transport != "api" && overrides.model.map(str::trim).is_none_or(str::is_empty);
        let chooser = if connection == crate::connections::ConnectionId::ClaudeCodeApi {
            "Claude Code (API)"
        } else {
            request_provider_label(provider, transport)
        };
        let expected_model = cli_chooses
            .then(|| crate::model_catalog::cli_default_model(provider))
            .flatten();
        let model = overrides
            .model_display
            .filter(|value| !value.trim().is_empty())
            .or(overrides.model.filter(|value| !value.trim().is_empty()))
            .map(str::to_string)
            .or_else(|| {
                resolution
                    .as_ref()
                    .map(|value| value.resolved_model.clone())
            })
            .unwrap_or_else(|| "Automatic (provider CLI default)".to_string());
        let model_policy = overrides
            .model_policy
            .filter(|value| !value.trim().is_empty())
            .map(str::to_string)
            .or_else(|| resolution.as_ref().map(|value| value.selection.label()))
            .unwrap_or_else(|| {
                if overrides.model.is_some() {
                    "Resolved model".to_string()
                } else {
                    "Automatic".to_string()
                }
            });
        let effort = request_effort(provider, transport, &model, &settings, overrides);
        crate::pipeline::logging::record_resolved_model(&model);
        let provider_label = chooser;
        let (model_text, model_basis) = if cli_chooses {
            match expected_model.as_deref() {
                Some(expected) => (format!("{expected} ({chooser}'s choice)"), "expected"),
                None => (format!("chosen by {chooser}"), "unknown"),
            }
        } else {
            (model.clone(), "requested")
        };
        // A correction continues a conversation that already holds the prompt,
        // instructions and shared context, so only its notice is sent.
        let notice = overrides
            .correction
            .as_ref()
            .and_then(|correction| correction.waiting_notice());
        let sent = notice.unwrap_or(prompt);
        let system_prompt_sent = system_prompt.filter(|_| notice.is_none());
        let prompt_chars = sent.chars().count();
        let prompt_preview = event_text_preview(sent);
        let system_prompt_chars = system_prompt_sent
            .map(|value| value.chars().count())
            .unwrap_or(0);
        let system_prompt_preview = system_prompt_sent.map(event_text_preview);
        let shared_context = overrides
            .shared_context
            .as_ref()
            .filter(|_| notice.is_none())
            .map(|context| context.content());
        let shared_context_chars = shared_context
            .map(|value| value.chars().count())
            .unwrap_or(0);
        let shared_context_preview = shared_context.map(event_text_preview);
        let max_output_tokens = sent_output_ceiling(provider, transport, overrides);
        // Name the service, not the transport: subscription tools read as
        // "Codex" or "Claude Code", hosted APIs as "OpenAI API".
        let destination =
            if transport == "api" && matches!(provider, "claude" | "codex" | "antigravity") {
                format!("{provider_label} API")
            } else {
                provider_label.to_string()
            };
        let summary = request_summary(
            &destination,
            &model_text,
            &effort,
            prompt_chars,
            system_prompt_chars,
            shared_context_chars,
        );
        let local_endpoint = match provider {
            "local" => Some(crate::connections::local_apps::endpoint(&settings, &model).await),
            _ => None,
        };
        crate::pipeline::logging::emit_request(
            app,
            summary,
            serde_json::json!({
                "provider": provider,
                "provider_label": provider_label,
                "connection": connection,
                "transport": transport,
                "model": if cli_chooses {
                    expected_model.as_deref().unwrap_or("")
                } else {
                    model.as_str()
                },
                "model_basis": model_basis,
                "model_chosen_by": cli_chooses.then_some(chooser),
                "model_policy": model_policy,
                "effort": effort,
                "tools": allowed_tools,
                "timeout_secs": timeout_secs,
                "max_output_tokens": max_output_tokens,
                "output_format": output_format,
                "structured_output": overrides.output_schema.is_some(),
                "prompt": prompt_preview.text,
                "prompt_truncated": prompt_preview.truncated,
                "prompt_chars": prompt_chars,
                "system_prompt": system_prompt_preview.as_ref().map(|preview| preview.text.as_str()),
                "system_prompt_truncated": system_prompt_preview.as_ref().is_some_and(|preview| preview.truncated),
                "system_prompt_chars": system_prompt_chars,
                "shared_context": shared_context_preview.as_ref().map(|preview| preview.text.as_str()),
                "shared_context_truncated": shared_context_preview.as_ref().is_some_and(|preview| preview.truncated),
                "shared_context_chars": shared_context_chars,
                "pdf_attached": overrides.pdf_attachment.is_some() && transport == "api",
                "write_enabled": overrides.write_dir.is_some(),
                "working_directory": cwd,
                "read_directories": extra_read_dirs,
                "write_directory": overrides.write_dir,
                "local_endpoint": local_endpoint,
            }),
        );

        let dispatch: BoxedProviderFuture<'_> = Box::pin(async {
            // Direct API path is an explicit credential-mode choice. A saved key
            // may remain available while subscription mode is active, and must
            // not silently change the transport.
            use crate::connections::ConnectionId;
            if let Some(api) = connection.api() {
                api.key(&settings)?;
            }
            match connection {
                ConnectionId::AnthropicApi => {
                    return crate::pipeline::api_anthropic::call_anthropic_api(
                        app,
                        prompt,
                        allowed_tools,
                        system_prompt,
                        timeout_secs,
                        label,
                        &settings,
                        extra_read_dirs,
                        overrides,
                    )
                    .await;
                }
                ConnectionId::OpenAiApi => {
                    return crate::pipeline::api_openai::call_openai_api(
                        app,
                        prompt,
                        allowed_tools,
                        system_prompt,
                        timeout_secs,
                        label,
                        &settings,
                        extra_read_dirs,
                        overrides,
                    )
                    .await;
                }
                ConnectionId::GeminiApi => {
                    return crate::pipeline::api_google::call_google_api(
                        app,
                        prompt,
                        allowed_tools,
                        system_prompt,
                        timeout_secs,
                        label,
                        &settings,
                        extra_read_dirs,
                        overrides,
                    )
                    .await;
                }
                // Local OpenAI-compatible server (Ollama, LM Studio, llama.cpp, vLLM).
                // Always direct HTTP — there is no CLI fallback for this provider.
                ConnectionId::Local => {
                    return crate::pipeline::api_local::call_local_api(
                        app,
                        prompt,
                        allowed_tools,
                        system_prompt,
                        timeout_secs,
                        label,
                        &settings,
                        extra_read_dirs,
                        overrides,
                    )
                    .await;
                }
                _ => {}
            }

            // Remaining subscription transports use their owning CLI adapters.
            let cli_call: BoxedProviderFuture<'_> = Box::pin(async {
                match provider {
                    "codex" => {
                        if connection.transport(&settings)
                            == crate::connections::Transport::CodexAppServer
                        {
                            return crate::pipeline::codex_server::call_codex(
                                app,
                                prompt,
                                allowed_tools,
                                system_prompt,
                                timeout_secs,
                                label,
                                extra_read_dirs,
                                overrides,
                            )
                            .await;
                        }
                        let codex_cwd = cwd.or_else(|| {
                            extra_read_dirs
                                .iter()
                                .copied()
                                .find(|path| !path.trim().is_empty())
                        });
                        crate::pipeline::codex::call_codex(
                            app,
                            prompt,
                            allowed_tools,
                            system_prompt,
                            output_format,
                            timeout_secs,
                            label,
                            codex_cwd,
                            overrides,
                        )
                        .await
                    }
                    _ => {
                        call_claude(
                            app,
                            prompt,
                            allowed_tools,
                            system_prompt,
                            output_format,
                            timeout_secs,
                            label,
                            cwd,
                            extra_read_dirs,
                            overrides,
                        )
                        .await
                    }
                }
            });
            if let Some(write_dir) = overrides.write_dir {
                supervise_artifact_writes(
                    cli_call,
                    write_dir,
                    crate::pipeline::logging::current_pass(),
                )
                .await
            } else {
                cli_call.await
            }
        });
        let (result, reported) = crate::pipeline::logging::observe_reported_model(dispatch).await;
        if let Some(reported) = reported.as_deref() {
            // Hand the report on to the caller's call record.
            crate::pipeline::logging::record_reported_model(reported);
            if cli_chooses {
                note_cli_choice(
                    app,
                    label,
                    provider,
                    chooser,
                    expected_model.as_deref(),
                    reported,
                );
            }
        }
        result
    });
    let observed: BoxedProviderFuture<'_> = Box::pin(async move {
        let started = std::time::Instant::now();
        let result = operation.await;
        let outcome = match &result {
            Ok(text) => Ok(text.as_str()),
            Err(error) => Err(error.as_str()),
        };
        crate::pipeline::logging::emit_finished(app, outcome, started.elapsed());
        result
    });
    crate::pipeline::logging::with_session(session_id, label, observed).await
}

/// Report which model a CLI picked on its own. A model that differs from the
/// one Pipeline expected is a warning: what the app showed before the call
/// was wrong.
fn note_cli_choice(
    app: &crate::emit::EventBus,
    label: &str,
    provider: &str,
    chooser: &str,
    expected: Option<&str>,
    reported: &str,
) {
    crate::model_catalog::remember_cli_default(provider, reported);
    match expected {
        Some(expected) if expected == reported => {}
        Some(expected) => crate::pipeline::logging::emit(
            app,
            format!(
                "WARNING: {label}: {chooser} used {reported}, not {expected} as expected. \
                 Its default model may have changed."
            ),
        ),
        None => crate::pipeline::logging::emit(app, format!("{label}: {chooser} chose {reported}")),
    }
}

#[cfg(test)]
mod tests {
    /// The line is written before admission and counts the shared context,
    /// which for a Paper Review step is most of what is sent.
    #[test]
    fn request_line_names_the_request_and_counts_everything_sent() {
        assert_eq!(
            super::request_summary("OpenAI API", "gpt-5.6", "high", 2_000, 500, 300_000),
            "Request to OpenAI API · model gpt-5.6 · effort high · 302,500 characters"
        );
    }

    /// Claude and Google requests must name a limit, so the console shows the
    /// default they carry; the others name one only when the caller does.
    #[test]
    fn the_console_shows_the_reply_limit_that_is_sent() {
        let unset = super::LlmOverrides::default();
        for provider in ["claude", "antigravity"] {
            assert_eq!(
                super::sent_output_ceiling(provider, "api", &unset),
                Some(crate::pipeline::api_common::DEFAULT_STEP_MAX_OUTPUT_TOKENS)
            );
        }
        assert_eq!(super::sent_output_ceiling("codex", "api", &unset), None);
        let set = super::LlmOverrides {
            max_output_tokens: Some(64_000),
            ..Default::default()
        };
        assert_eq!(
            super::sent_output_ceiling("claude", "api", &set),
            Some(64_000)
        );
        assert_eq!(
            super::sent_output_ceiling("codex", "api", &set),
            Some(64_000)
        );
        assert_eq!(super::sent_output_ceiling("claude", "cli", &set), None);
    }

    /// A Claude API step that inherits a thinking level its model doesn't list
    /// (Haiku lists none) runs on the provider's default instead of being
    /// refused; a listed level, xhigh included, is kept.
    #[test]
    fn an_unlisted_anthropic_thinking_level_is_dropped_not_refused() {
        let entry = |id: &str, efforts: &[&str]| crate::model_catalog::ModelCatalogEntry {
            id: id.into(),
            supported_efforts: efforts.iter().map(|effort| effort.to_string()).collect(),
            ..Default::default()
        };
        let models = [
            entry("claude-haiku-4-5", &[]),
            entry(
                "claude-opus-5-5",
                &["low", "medium", "high", "xhigh", "max"],
            ),
        ];
        assert!(!super::catalog_lists_effort(
            &models,
            "claude-haiku-4-5",
            "high"
        ));
        assert!(super::catalog_lists_effort(
            &models,
            "claude-opus-5-5",
            "xhigh"
        ));
        assert!(!super::catalog_lists_effort(
            &models,
            "claude-opus-5-5",
            "minimal"
        ));
        // An unknown model keeps the level; the encoder explains the problem.
        assert!(super::catalog_lists_effort(&models, "claude-new", "high"));
    }

    #[test]
    fn console_counts_group_digits() {
        assert_eq!(super::thousands(0), "0");
        assert_eq!(super::thousands(999), "999");
        assert_eq!(super::thousands(7_693), "7,693");
        assert_eq!(super::thousands(1_356_343), "1,356,343");
    }
}
