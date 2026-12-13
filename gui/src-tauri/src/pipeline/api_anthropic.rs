//! Direct Anthropic Messages API client.

use super::api_common::*;
use super::providers::LlmOverrides;
use crate::settings::Settings;
use std::time::Instant;

/// Map a resolved model shorthand to a full Anthropic model ID. An empty
/// override uses the provider's automatic model.
fn resolve_model(_settings: &Settings, override_model: Option<&str>) -> String {
    let raw = override_model
        .filter(|s| !s.trim().is_empty())
        .unwrap_or("");
    // Dateless aliases track the current model in each tier; dated snapshots
    // get retired (the 20250514 snapshots died 2026-06-15 and broke this path).
    match raw {
        "" | "sonnet" => "claude-sonnet-4-6".to_string(),
        "opus" => "claude-opus-4-6".to_string(),
        "haiku" => "claude-haiku-4-5".to_string(),
        other => other.to_string(),
    }
}

/// Map the effort setting to the Messages API's `output_config`.
/// Connection resolution validates the selected level against model metadata
/// before this encoder runs.
fn effort_config(effort: &str) -> Option<serde_json::Value> {
    crate::connections::thinking::anthropic_config(effort)
}

fn output_config(
    effort: &str,
    schema: Option<&serde_json::Value>,
) -> Result<Option<serde_json::Value>, String> {
    let mut config = effort_config(effort)
        .and_then(|value| value.as_object().cloned())
        .unwrap_or_default();
    if let Some(schema) = schema {
        let projected = crate::pipeline::structured::provider_schema(schema)?;
        // A schema the Messages API cannot express goes without a native
        // constraint; the host still validates the response.
        if let Some(schema) = crate::pipeline::structured::anthropic_schema(&projected) {
            config.insert(
                "format".to_string(),
                serde_json::json!({ "type": "json_schema", "schema": schema }),
            );
        }
    }
    Ok((!config.is_empty()).then_some(serde_json::Value::Object(config)))
}

fn has_structured_format(config: Option<&serde_json::Value>) -> bool {
    config.is_some_and(|config| config.get("format").is_some())
}

/// A 400 that rejects the structured-output schema itself, for example one
/// the API finds too complex to compile.
fn structured_format_capability_error(error: &str) -> bool {
    let error = error.to_ascii_lowercase();
    error.contains("http 400")
        && [
            "output_config",
            "json_schema",
            "schema is too complex",
            "too complex",
        ]
        .iter()
        .any(|needle| error.contains(needle))
}

fn remove_structured_format(config: &mut Option<serde_json::Value>) {
    let Some(object) = config.as_mut().and_then(serde_json::Value::as_object_mut) else {
        return;
    };
    object.remove("format");
    if object.is_empty() {
        *config = None;
    }
}

/// The request that warms a shared context. It keeps the real request's
/// `thinking`, effort and structured-output format: each is rendered into the
/// prompt ahead of the cached context, so a warm-up without them would write a
/// cache entry the real request never reads. The warm-up accepts stopping at
/// its output cap, so a cut-off JSON reply does not matter.
fn warm_up_request(
    request: &AnthropicRequest,
    messages: Vec<AnthropicMessage>,
) -> AnthropicRequest {
    let mut warm_request = request.clone();
    warm_request.max_tokens = 32;
    warm_request.messages = messages;
    warm_request
}

/// Build Anthropic tools array from allowed tool names.
fn build_tools(allowed_tools: &[&str]) -> Vec<serde_json::Value> {
    let mut tools = Vec::new();
    if allowed_tools.contains(&"Read") {
        let def = ReadToolDef::default();
        tools.push(crate::agent_runtime::api::function_tool(
            crate::connections::ApiProvider::Anthropic,
            &def.name,
            &def.description,
            &def.input_schema,
        ));
        let def = ReadTextBatchToolDef::default();
        tools.push(crate::agent_runtime::api::function_tool(
            crate::connections::ApiProvider::Anthropic,
            &def.name,
            &def.description,
            &def.input_schema,
        ));
    }
    if allowed_tools.contains(&"ReadDocumentAsset") {
        let def = DocumentAssetToolDef::default();
        tools.push(crate::agent_runtime::api::function_tool(
            crate::connections::ApiProvider::Anthropic,
            &def.name,
            &def.description,
            &def.input_schema,
        ));
        let def = DocumentAssetsBatchToolDef::default();
        tools.push(crate::agent_runtime::api::function_tool(
            crate::connections::ApiProvider::Anthropic,
            &def.name,
            &def.description,
            &def.input_schema,
        ));
    }
    if allowed_tools.contains(&"WebSearch") {
        // Hosted search can execute several queries inside one Messages API
        // request. Keep a hard per-request cap so a broad literature prompt
        // cannot generate an unbounded number of billable searches.
        tools.push(serde_json::json!({
            "type": "web_search_20250305",
            "name": "web_search",
            "max_uses": MAX_HOSTED_WEB_SEARCH_USES,
        }));
    }
    if allowed_tools.contains(&"Write") {
        let def = WriteToolDef::default();
        tools.push(crate::agent_runtime::api::function_tool(
            crate::connections::ApiProvider::Anthropic,
            &def.name,
            &def.description,
            &def.input_schema,
        ));
    }
    tools
}

fn has_hosted_search(request: &AnthropicRequest) -> bool {
    request.tools.iter().any(|tool| {
        tool.get("type")
            .and_then(serde_json::Value::as_str)
            .is_some_and(|kind| kind.starts_with("web_search_"))
    })
}

fn remove_hosted_search(request: &mut AnthropicRequest) {
    request.tools.retain(|tool| {
        !tool
            .get("type")
            .and_then(serde_json::Value::as_str)
            .is_some_and(|kind| kind.starts_with("web_search_"))
    });
}

/// Ceiling accepted by every current Claude model, used when a model rejects
/// the DEFAULT_STEP_MAX_OUTPUT_TOKENS default.
const FALLBACK_MAX_OUTPUT_TOKENS: u32 = 16_384;

/// A 400 whose body says max_tokens exceeds the model's output ceiling, e.g.
/// "max_tokens: 32000 > 16384, which is the maximum allowed number of output
/// tokens for ...".
fn max_tokens_capability_error(error: &str) -> bool {
    let error = error.to_ascii_lowercase();
    error.contains("http 400") && error.contains("max_tokens") && error.contains("maximum")
}

fn hosted_search_capability_error(error: &str) -> bool {
    let error = error.to_ascii_lowercase();
    let validation_error = error.contains("http 400");
    let permission_error = error.contains("http 403")
        && ["permission", "not enabled", "access"]
            .iter()
            .any(|needle| error.contains(needle));
    if !validation_error && !permission_error {
        return false;
    }
    let identifies_search = error.contains("web_search") || error.contains("web search");
    let identifies_capability = [
        "not supported",
        "unsupported",
        "not available",
        "not enabled",
        "permission",
        "invalid tool",
        "unrecognized tool",
    ]
    .iter()
    .any(|needle| error.contains(needle));
    identifies_search && identifies_capability
}

fn build_content(
    prompt: &str,
    pdf_attachment: Option<&std::path::Path>,
    shared_context: Option<&super::context_cache::PreparedContext>,
) -> Result<serde_json::Value, String> {
    if pdf_attachment.is_none() && shared_context.is_none() {
        return Ok(serde_json::Value::String(prompt.to_string()));
    }
    let mut blocks = Vec::new();
    if let Some(pdf) = pdf_attachment {
        let data = pdf_attachment_base64(pdf, MAX_ATTACH_PDF)?;
        blocks.push(serde_json::json!({
            "type": "document",
            "source": {
                "type": "base64",
                "media_type": "application/pdf",
                "data": data
            }
        }));
    }
    if let Some(context) = shared_context {
        blocks.push(serde_json::json!({
            "type": "text",
            "text": context.content(),
            "cache_control": { "type": "ephemeral" }
        }));
    }
    blocks.push(serde_json::json!({ "type": "text", "text": prompt }));
    Ok(serde_json::Value::Array(blocks))
}

/// Call the Anthropic API directly, with tool-use loop for Read.
#[allow(clippy::too_many_arguments)]
pub async fn call_anthropic_api(
    app: &crate::emit::EventBus,
    prompt: &str,
    allowed_tools: &[&str],
    system_prompt: Option<&str>,
    timeout_secs: u64,
    label: &str,
    settings: &Settings,
    read_dirs: &[&str],
    overrides: &LlmOverrides<'_>,
) -> Result<String, String> {
    let start = Instant::now();
    let clock = StepClock::new(start, timeout_secs);
    let model = resolve_model(settings, overrides.model);
    let effort = overrides
        .effort
        .filter(|s| !s.trim().is_empty())
        .unwrap_or("");
    let connection = crate::connections::ApiConnection::from_settings(
        crate::connections::ApiProvider::Anthropic,
        Some(&model),
        Some(effort).filter(|value| !value.trim().is_empty()),
        settings,
    )
    .await?;
    let output_config = output_config(effort.trim(), overrides.output_schema)?;
    log(
        app,
        format!("{label} started (API: Anthropic, model: {model})"),
    );
    if overrides.output_schema.is_some() && !has_structured_format(output_config.as_ref()) {
        log(
            app,
            format!(
                "{label}: this output contract has no Anthropic structured-output form; Pipeline checks the reply against it instead"
            ),
        );
    }

    let client = &*super::api_common::HTTP_CLIENT;
    let access = ToolAccess::new(read_dirs, overrides.write_dir)
        .with_reader(settings, overrides.output_schema);
    let tools = build_tools(allowed_tools);

    // With a PDF attachment, the user message is [document, text] content
    // blocks; otherwise a plain string.
    let shared_context = overrides.shared_context.as_deref();
    let content = build_content(prompt, overrides.pdf_attachment, shared_context)?;
    let messages = vec![AnthropicMessage {
        role: "user".to_string(),
        content,
    }];

    let request = AnthropicRequest {
        model,
        max_tokens: overrides
            .max_output_tokens
            .unwrap_or(DEFAULT_STEP_MAX_OUTPUT_TOKENS),
        system: system_prompt.map(|s| s.to_string()),
        messages,
        tools,
        output_config,
        thinking: connection.thinking,
    };

    let mut warm_usage = Usage::default();
    if let Some(context) = shared_context {
        let tools_key = serde_json::to_string(&request.tools).unwrap_or_default();
        // The output format is rendered into the prompt, so steps with
        // different contracts cannot share one warmed prefix.
        let output_key = serde_json::to_string(&request.output_config).unwrap_or_default();
        let attachment_key = overrides
            .pdf_attachment
            .map(|path| path.to_string_lossy().into_owned())
            .unwrap_or_default();
        let cache_key = context.compatibility_key(
            "anthropic-api",
            [
                request.model.as_str(),
                effort,
                system_prompt.unwrap_or(""),
                tools_key.as_str(),
                attachment_key.as_str(),
                output_key.as_str(),
            ],
        );
        let slot = context.slot(cache_key).await;
        let state = clock.lock_slot(&slot).await;
        if state.is_none() {
            log_slot_wait_skipped(app, label);
        }
        // Only an unprepared slot needs the warm-up.
        let unprepared = state.filter(|state| state.is_none());
        if let Some(mut state) = unprepared {
            let warm_request = warm_up_request(
                &request,
                vec![AnthropicMessage {
                    role: "user".to_string(),
                    content: build_content(
                        "Acknowledge this shared context by replying only: Context prepared. Do not call tools.",
                        overrides.pdf_attachment,
                        Some(context),
                    )?,
                }],
            );
            let warm_label = format!("{label} · cache warm-up");
            match anthropic_tool_loop(
                app,
                client,
                crate::connections::ApiProvider::Anthropic.key(settings)?,
                warm_request,
                clock.capped(WARM_UP_MAX),
                &warm_label,
                true,
                &access,
            )
            .await
            {
                Ok((_text, usage)) => {
                    warm_usage = usage;
                    *state = Some("ready".to_string());
                    log(app, format!("{label}: Anthropic shared context warmed"));
                }
                Err(error) => {
                    *state = Some("implicit".to_string());
                    log(
                        app,
                        format!(
                            "WARNING: {label}: Anthropic cache warm-up was unavailable ({error}); continuing with the cached prefix"
                        ),
                    );
                }
            }
        }
    }

    let mut fallback_request = request.clone();
    let hosted_search_enabled = has_hosted_search(&request);
    let result = anthropic_tool_loop(
        app,
        client,
        crate::connections::ApiProvider::Anthropic.key(settings)?,
        request,
        clock,
        label,
        false,
        &access,
    )
    .await;
    let (text, mut usage) = match result {
        Err(error) if hosted_search_enabled && hosted_search_capability_error(&error) => {
            if !clock.has_time_for_request() {
                return Err(error);
            }
            log(
                app,
                format!(
                    "WARNING: {label}: Anthropic rejected hosted web search for this model or organization; retrying once without hosted search"
                ),
            );
            remove_hosted_search(&mut fallback_request);
            anthropic_tool_loop(
                app,
                client,
                crate::connections::ApiProvider::Anthropic.key(settings)?,
                fallback_request,
                clock,
                label,
                false,
                &access,
            )
            .await?
        }
        Err(error)
            if has_structured_format(fallback_request.output_config.as_ref())
                && structured_format_capability_error(&error) =>
        {
            if !clock.has_time_for_request() {
                return Err(error);
            }
            log(
                app,
                format!(
                    "WARNING: {label}: Anthropic rejected the structured-output schema; retrying once without it. Pipeline still checks the reply against the contract."
                ),
            );
            remove_structured_format(&mut fallback_request.output_config);
            anthropic_tool_loop(
                app,
                client,
                crate::connections::ApiProvider::Anthropic.key(settings)?,
                fallback_request,
                clock,
                label,
                false,
                &access,
            )
            .await?
        }
        Err(error)
            if fallback_request.max_tokens > FALLBACK_MAX_OUTPUT_TOKENS
                && max_tokens_capability_error(&error) =>
        {
            if !clock.has_time_for_request() {
                return Err(error);
            }
            log(
                app,
                format!(
                    "{label}: this model's output ceiling is below max_tokens={}; retrying once with {FALLBACK_MAX_OUTPUT_TOKENS}",
                    fallback_request.max_tokens
                ),
            );
            fallback_request.max_tokens = FALLBACK_MAX_OUTPUT_TOKENS;
            anthropic_tool_loop(
                app,
                client,
                crate::connections::ApiProvider::Anthropic.key(settings)?,
                fallback_request,
                clock,
                label,
                false,
                &access,
            )
            .await?
        }
        result => result?,
    };
    usage.merge(warm_usage);

    let elapsed = start.elapsed().as_secs();
    log(
        app,
        format!(
            "{label} finished ({elapsed}s, {} chars output{})",
            text.len(),
            usage.summary()
        ),
    );

    if text.trim().is_empty() {
        return Err(format!("{label}: Anthropic API returned empty output"));
    }

    Ok(text.trim().to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_warm_up_keeps_the_settings_rendered_into_the_cached_prefix() {
        let request = AnthropicRequest {
            model: "claude-opus-5-5".to_string(),
            max_tokens: 4096,
            system: None,
            messages: Vec::new(),
            tools: Vec::new(),
            output_config: Some(serde_json::json!({
                "effort": "high",
                "format": {"type": "json_schema", "schema": {}}
            })),
            thinking: Some(serde_json::json!({"type": "adaptive"})),
        };
        let warm = warm_up_request(&request, Vec::new());
        assert_eq!(warm.max_tokens, 32);
        assert_eq!(warm.thinking, request.thinking);
        assert_eq!(warm.output_config, request.output_config);
    }

    #[test]
    fn resolve_model_uses_dateless_aliases() {
        // Regression: the dated 20250514 snapshots were retired 2026-06-15 and
        // started returning 404. Aliases must not carry date suffixes.
        let settings = Settings::default();
        for (shorthand, expected) in [
            ("", "claude-sonnet-4-6"),
            ("sonnet", "claude-sonnet-4-6"),
            ("opus", "claude-opus-4-6"),
            ("haiku", "claude-haiku-4-5"),
        ] {
            assert_eq!(resolve_model(&settings, Some(shorthand)), expected);
        }
        // Explicit full model IDs pass through untouched.
        assert_eq!(
            resolve_model(&settings, Some("claude-opus-4-8")),
            "claude-opus-4-8"
        );
    }

    #[test]
    fn effort_config_sends_every_level_a_catalog_can_list() {
        // from_settings has already checked the level against the model's
        // metadata, which is also what the conversation path relies on.
        for effort in ["low", "medium", "high", "xhigh", "max"] {
            assert_eq!(
                effort_config(effort),
                Some(serde_json::json!({ "effort": effort }))
            );
        }
        // Empty or unrecognized values are dropped rather than sent.
        assert_eq!(effort_config(""), None);
        assert_eq!(effort_config("extreme"), None);
    }

    #[test]
    fn structured_output_merges_with_effort_and_can_be_removed_for_a_retry() {
        let schema = serde_json::json!({
            "type": "object",
            "required": ["notes"],
            "properties": {"notes": {"type": "array", "maxItems": 40, "items": {"type": "string"}}}
        });
        let mut config = output_config("high", Some(&schema)).unwrap();
        let format = &config.as_ref().unwrap()["format"];
        assert_eq!(config.as_ref().unwrap()["effort"], "high");
        assert_eq!(format["type"], "json_schema");
        assert_eq!(format["schema"]["additionalProperties"], false);
        assert!(format["schema"]["properties"]["notes"]
            .get("maxItems")
            .is_none());
        remove_structured_format(&mut config);
        assert_eq!(config, Some(serde_json::json!({"effort": "high"})));

        let mut schema_only = output_config("", Some(&schema)).unwrap();
        remove_structured_format(&mut schema_only);
        assert!(schema_only.is_none());
    }

    #[test]
    fn a_contract_the_api_cannot_express_is_sent_without_a_format() {
        let free_form = serde_json::json!({"type": "object"});
        let config = output_config("high", Some(&free_form)).unwrap();
        assert_eq!(config, Some(serde_json::json!({"effort": "high"})));
        assert!(!has_structured_format(config.as_ref()));
    }

    #[test]
    fn schema_fallback_matches_only_structured_output_rejections() {
        assert!(structured_format_capability_error(
            "Anthropic API error (HTTP 400): output_config.format.schema: Schema is too complex for compilation"
        ));
        assert!(!structured_format_capability_error(
            "Anthropic API error (HTTP 400): max_tokens must be positive"
        ));
        assert!(!structured_format_capability_error(
            "Anthropic API error (HTTP 500): json_schema compiler unavailable"
        ));
    }

    #[test]
    fn shared_context_block_has_anthropic_cache_breakpoint() {
        let context = super::super::context_cache::PreparedContext::new(
            "paper body",
            &serde_json::json!({"map": "orientation"}),
        )
        .unwrap();
        let content = build_content("task-specific request", None, Some(&context)).unwrap();
        let blocks = content.as_array().unwrap();
        assert!(blocks[0]["text"].as_str().unwrap().contains("paper body"));
        assert_eq!(blocks[0]["cache_control"]["type"], "ephemeral");
        assert_eq!(blocks[1]["text"], "task-specific request");
    }

    #[test]
    fn tools_include_batch_pairs_and_bounded_hosted_search() {
        let tools = build_tools(&["Read", "ReadDocumentAsset", "WebSearch"]);
        let names = tools
            .iter()
            .filter_map(|tool| tool["name"].as_str())
            .collect::<Vec<_>>();
        assert_eq!(
            names,
            vec![
                "Read",
                "ReadTextBatch",
                "ReadDocumentAsset",
                "ReadDocumentAssetsBatch",
                "web_search"
            ]
        );
        let hosted = tools.last().unwrap();
        assert_eq!(hosted["type"], "web_search_20250305");
        assert_eq!(hosted["max_uses"], MAX_HOSTED_WEB_SEARCH_USES);
    }

    #[test]
    fn max_tokens_fallback_matches_only_output_ceiling_rejections() {
        assert!(max_tokens_capability_error(
            "Anthropic API error (HTTP 400): max_tokens: 32000 > 16384, which is the maximum allowed number of output tokens for claude-haiku-4-5"
        ));
        assert!(!max_tokens_capability_error(
            "Anthropic API error (HTTP 400): max_tokens must be positive"
        ));
        assert!(!max_tokens_capability_error(
            "Anthropic API error (HTTP 500): internal error"
        ));
        assert!(!max_tokens_capability_error(
            "Anthropic API error (HTTP 400): web_search_20250305 is not enabled for this organization"
        ));
    }

    #[test]
    fn hosted_search_fallback_is_narrow_and_removes_only_server_tool() {
        assert!(hosted_search_capability_error(
            "Anthropic API error (HTTP 400): web_search_20250305 is not enabled for this organization"
        ));
        assert!(!hosted_search_capability_error(
            "Anthropic API error (HTTP 400): max_tokens must be positive"
        ));
        assert!(!hosted_search_capability_error(
            "Anthropic API error (HTTP 500): web_search is not available"
        ));
        assert!(hosted_search_capability_error(
            "Anthropic API error (HTTP 403): permission denied for web_search"
        ));

        let mut request = AnthropicRequest {
            thinking: None,
            model: "model".to_string(),
            max_tokens: 10,
            system: None,
            messages: Vec::new(),
            tools: build_tools(&["Read", "WebSearch"]),
            output_config: None,
        };
        assert!(has_hosted_search(&request));
        remove_hosted_search(&mut request);
        assert!(!has_hosted_search(&request));
        assert!(request.tools.iter().any(|tool| tool["name"] == "Read"));
    }
}
