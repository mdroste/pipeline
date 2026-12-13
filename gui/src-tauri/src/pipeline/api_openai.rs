//! Direct OpenAI Chat Completions API client.

use super::api_common::*;
use super::providers::LlmOverrides;
use crate::settings::Settings;
use std::time::Instant;

/// Map a resolved model shorthand to an OpenAI model ID. An empty override
/// uses the provider's automatic model.
fn resolve_model(_settings: &Settings, override_model: Option<&str>) -> String {
    let raw = override_model
        .filter(|s| !s.trim().is_empty())
        .unwrap_or("");
    match raw {
        "" => "gpt-5.6-terra".to_string(),
        other => other.to_string(),
    }
}

/// Build OpenAI tools array from allowed tool names.
fn build_tools(allowed_tools: &[&str]) -> Vec<serde_json::Value> {
    let mut tools = Vec::new();
    if allowed_tools.contains(&"Read") {
        let def = ReadToolDef::default();
        tools.push(crate::agent_runtime::api::function_tool(
            crate::connections::ApiProvider::OpenAi,
            &def.name,
            &def.description,
            &def.input_schema,
        ));
        let def = ReadTextBatchToolDef::default();
        tools.push(crate::agent_runtime::api::function_tool(
            crate::connections::ApiProvider::OpenAi,
            &def.name,
            &def.description,
            &def.input_schema,
        ));
    }
    if allowed_tools.contains(&"ReadDocumentAsset") {
        let def = DocumentAssetToolDef::default();
        tools.push(crate::agent_runtime::api::function_tool(
            crate::connections::ApiProvider::OpenAi,
            &def.name,
            &def.description,
            &def.input_schema,
        ));
        let def = DocumentAssetsBatchToolDef::default();
        tools.push(crate::agent_runtime::api::function_tool(
            crate::connections::ApiProvider::OpenAi,
            &def.name,
            &def.description,
            &def.input_schema,
        ));
    }
    if allowed_tools.contains(&"Write") {
        let def = WriteToolDef::default();
        tools.push(crate::agent_runtime::api::function_tool(
            crate::connections::ApiProvider::OpenAi,
            &def.name,
            &def.description,
            &def.input_schema,
        ));
    }
    if allowed_tools.contains(&"WebSearch") {
        tools.extend(super::api_common::web::tools());
    }
    tools
}

/// Chat Completions accepts only these `reasoning_effort` values. The codex
/// CLI additionally understands "xhigh", which maps to the API's nearest
/// tier; anything else is dropped rather than sent so a CLI-tuned setting
/// cannot 400 the whole step.
fn sanitize_reasoning_effort(effort: &str) -> Option<&'static str> {
    crate::connections::thinking::openai_effort(effort)
}

fn structured_response_format(
    schema: Option<&serde_json::Value>,
) -> Result<Option<serde_json::Value>, String> {
    let Some(schema) = schema else {
        return Ok(None);
    };
    let schema = crate::pipeline::structured::provider_schema(schema)?;
    let strict_schema = openai_strict_schema(schema.clone());
    Ok(Some(serde_json::json!({
        "type": "json_schema",
        "json_schema": {
            "name": "pipeline_artifact",
            // Use exact constrained decoding whenever every declared object
            // property is required. Portable Pipeline schemas may contain
            // optional fields, which OpenAI's strict subset does not permit;
            // those retain json_schema mode plus authoritative host checks.
            "strict": strict_schema.is_some(),
            "schema": strict_schema.unwrap_or(schema)
        }
    })))
}

/// Whether a provider-projected schema qualifies for OpenAI's strict
/// constrained decoding (every declared object property required). Used by
/// the editor's projection preview to badge the effective mode.
pub(crate) fn strict_capable(schema: &serde_json::Value) -> bool {
    openai_strict_schema(schema.clone()).is_some()
}

fn openai_strict_schema(mut schema: serde_json::Value) -> Option<serde_json::Value> {
    let object = schema.as_object_mut()?;
    match object.get("type").and_then(serde_json::Value::as_str) {
        Some("object") => {
            let property_keys = {
                let properties = object.get_mut("properties")?.as_object_mut()?;
                for child in properties.values_mut() {
                    *child = openai_strict_schema(child.clone())?;
                }
                properties
                    .keys()
                    .cloned()
                    .collect::<std::collections::HashSet<_>>()
            };
            let required = object.get("required")?.as_array()?;
            let required = required
                .iter()
                .map(|value| serde_json::Value::as_str(value).map(str::to_string))
                .collect::<Option<std::collections::HashSet<_>>>()?;
            if required != property_keys {
                return None;
            }
            object.insert(
                "additionalProperties".to_string(),
                serde_json::Value::Bool(false),
            );
        }
        Some("array") => {
            let items = object.get_mut("items")?;
            *items = openai_strict_schema(items.clone())?;
        }
        Some(_) => {}
        None => return None,
    }
    Some(schema)
}

/// Build the system + user messages shared by the OpenAI and local providers.
/// With a PDF attachment, the user message is [file, text] content parts;
/// otherwise a plain string.
fn build_messages(
    prompt: &str,
    system_prompt: Option<&str>,
    pdf_attachment: Option<&std::path::Path>,
    shared_context: Option<&super::context_cache::PreparedContext>,
) -> Result<Vec<OpenAIMessage>, String> {
    let mut messages = Vec::new();
    if let Some(sys) = system_prompt {
        messages.push(OpenAIMessage {
            role: "system".to_string(),
            content: Some(serde_json::Value::String(sys.to_string())),
            tool_calls: None,
            tool_call_id: None,
        });
    }
    let user_content = if pdf_attachment.is_some() || shared_context.is_some() {
        let mut parts = Vec::new();
        if let Some(pdf) = pdf_attachment {
            let data = pdf_attachment_base64(pdf, MAX_ATTACH_PDF)?;
            let filename = pdf
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_else(|| "document.pdf".to_string());
            parts.push(serde_json::json!({
                "type": "file",
                "file": {
                    "filename": filename,
                    "file_data": format!("data:application/pdf;base64,{data}")
                }
            }));
        }
        if let Some(context) = shared_context {
            parts.push(serde_json::json!({
                "type": "text",
                "text": context.content()
            }));
        }
        parts.push(serde_json::json!({ "type": "text", "text": prompt }));
        serde_json::Value::Array(parts)
    } else {
        serde_json::Value::String(prompt.to_string())
    };
    messages.push(OpenAIMessage {
        role: "user".to_string(),
        content: Some(user_content),
        tool_calls: None,
        tool_call_id: None,
    });
    Ok(messages)
}

/// Warm the shared-context prefix once per compatible request shape. The slot
/// ends `ready`, or `implicit` when the endpoint would not take the warm-up,
/// which also drops the routing hint. Returns what the warm-up spent.
#[allow(clippy::too_many_arguments)]
async fn warm_shared_context(
    app: &crate::emit::EventBus,
    client: &reqwest::Client,
    base_url: &str,
    api_key: &str,
    request: &mut OpenAIRequest,
    context: &super::context_cache::PreparedContext,
    system_prompt: Option<&str>,
    pdf_attachment: Option<&std::path::Path>,
    clock: StepClock,
    label: &str,
    access: &ToolAccess,
) -> Result<Usage, String> {
    let mut warm_usage = Usage::default();
    let cache_key = request
        .prompt_cache_key
        .clone()
        .unwrap_or_else(|| context.key().to_string());
    let slot = context.slot(cache_key).await;
    let Some(mut state) = clock.lock_slot(&slot).await else {
        log_slot_wait_skipped(app, label);
        return Ok(warm_usage);
    };
    if state.is_none() {
        let mut warm_request = request.clone();
        warm_request.messages = build_messages(
            "Acknowledge this shared context by replying only: Context prepared. Do not call tools.",
            system_prompt,
            pdf_attachment,
            Some(context),
        )?;
        warm_request.max_completion_tokens = Some(32);
        // Reasoning would spend the small cap. It is not part of the cached
        // prefix, so the real request still reads what this one writes. The
        // response format stays: OpenAI places its schema ahead of the
        // messages, so dropping it would warm a prefix no real request uses.
        warm_request.reasoning_effort = None;
        let warm_label = format!("{label} · cache warm-up");
        match openai_tool_loop(
            app,
            client,
            base_url,
            api_key,
            crate::connections::ApiProvider::OpenAi,
            warm_request,
            clock.capped(WARM_UP_MAX),
            &warm_label,
            true,
            access,
        )
        .await
        {
            Ok((_text, usage)) => {
                warm_usage = usage;
                *state = Some("ready".to_string());
                log(app, format!("{label}: OpenAI shared context warmed"));
            }
            Err(error) => {
                *state = Some("implicit".to_string());
                log(
                    app,
                    format!(
                        "WARNING: {label}: OpenAI cache warm-up was unavailable ({error}); continuing with automatic prefix caching"
                    ),
                );
            }
        }
    }
    // Older compatible endpoints may reject the routing hint even though
    // ordinary prefix caching still works.
    if state.as_deref() == Some("implicit") {
        request.prompt_cache_key = None;
    }
    Ok(warm_usage)
}

/// Call the OpenAI API directly, with tool-use loop for Read.
#[allow(clippy::too_many_arguments)]
pub async fn call_openai_api(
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
    let endpoint = crate::connections::ApiProvider::OpenAi.endpoint(settings, &model)?;
    let base_url = endpoint.trim_end_matches("/chat/completions");
    log(
        app,
        format!("{label} started (API: OpenAI, model: {model})"),
    );

    let client = &*super::api_common::HTTP_CLIENT;
    let access = ToolAccess::new(read_dirs, overrides.write_dir)
        .with_reader(settings, overrides.output_schema);
    let tools = build_tools(allowed_tools);
    let shared_context = overrides.shared_context.as_deref();
    let messages = build_messages(
        prompt,
        system_prompt,
        overrides.pdf_attachment,
        shared_context,
    )?;

    let effort_src = overrides
        .effort
        .filter(|s| !s.trim().is_empty())
        .unwrap_or("");
    let reasoning_effort = if effort_src.is_empty() {
        None
    } else {
        match sanitize_reasoning_effort(effort_src.trim()) {
            Some(value) => {
                if value != effort_src.trim() {
                    log(
                        app,
                        format!("{label}: mapping reasoning effort '{effort_src}' to '{value}' for the OpenAI API"),
                    );
                }
                Some(value.to_string())
            }
            None => {
                log(
                    app,
                    format!("{label}: reasoning effort '{effort_src}' is not supported by the OpenAI API; sending none"),
                );
                None
            }
        }
    };
    let tools_key = serde_json::to_string(&tools).unwrap_or_default();
    let attachment_key = overrides
        .pdf_attachment
        .map(|path| path.to_string_lossy().into_owned())
        .unwrap_or_default();
    let response_format = structured_response_format(overrides.output_schema)?;
    // Steps with different output schemas have different cached prefixes.
    let format_key = serde_json::to_string(&response_format).unwrap_or_default();
    let prompt_cache_key = shared_context.map(|context| {
        context.compatibility_key(
            "openai-api",
            [
                model.as_str(),
                effort_src,
                system_prompt.unwrap_or(""),
                tools_key.as_str(),
                attachment_key.as_str(),
                format_key.as_str(),
            ],
        )
    });

    let mut request = OpenAIRequest {
        model,
        messages,
        tools,
        reasoning_effort,
        max_completion_tokens: overrides.max_output_tokens,
        prompt_cache_key,
        response_format,
    };

    let mut warm_usage = Usage::default();
    if let Some(context) = shared_context {
        warm_usage = warm_shared_context(
            app,
            client,
            base_url,
            crate::connections::ApiProvider::OpenAi.key(settings)?,
            &mut request,
            context,
            system_prompt,
            overrides.pdf_attachment,
            clock,
            label,
            &access,
        )
        .await?;
    }

    let (text, mut usage) = openai_tool_loop(
        app,
        client,
        base_url,
        crate::connections::ApiProvider::OpenAi.key(settings)?,
        crate::connections::ApiProvider::OpenAi,
        request,
        clock,
        label,
        false,
        &access,
    )
    .await?;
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
        return Err(format!("{label}: OpenAI API returned empty output"));
    }

    Ok(text.trim().to_string())
}

/// Call a local OpenAI-compatible server (Ollama, LM Studio, llama.cpp,
/// vLLM) configured via `settings.local_base_url` / `local_model`.
///
/// Sends the selected thinking level and uses host tools to read documents.
/// Explicit tool rejection follows the local compatibility policy in the loop.
#[allow(clippy::too_many_arguments)]
pub async fn call_local_api(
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

    let base_url = settings.local_base_url.trim();
    if base_url.is_empty() {
        return Err(
            "Local provider: no server URL configured. Set it in Settings → Models.".into(),
        );
    }
    crate::settings::validate_local_base_url(base_url)?;
    let model = overrides
        .model
        .filter(|s| !s.trim().is_empty())
        .unwrap_or(settings.local_model.as_str())
        .trim()
        .to_string();
    if model.is_empty() {
        return Err(
            "Local provider: no model configured. Set one in Settings → Models \
             (e.g. `ollama pull llama3.3`, then enter \"llama3.3\")."
                .into(),
        );
    }
    if overrides.pdf_attachment.is_some() {
        return Err(
            "Local provider: PDF attachments are not supported by local servers. \
             Use PaddleOCR-VL or pdftotext extraction with the local provider."
                .into(),
        );
    }

    log(
        app,
        format!("{label} started (API: local, {base_url}, model: {model})"),
    );

    let client = super::api_common::custom_endpoint_client(&settings.local_base_url);
    let access = ToolAccess::new(read_dirs, overrides.write_dir)
        .with_reader(settings, overrides.output_schema);
    let request = OpenAIRequest {
        model,
        messages: build_messages(
            prompt,
            system_prompt,
            None,
            overrides.shared_context.as_deref(),
        )?,
        tools: build_tools(allowed_tools),
        reasoning_effort: overrides
            .effort
            .filter(|value| !value.trim().is_empty())
            .map(str::to_owned),
        max_completion_tokens: overrides.max_output_tokens,
        prompt_cache_key: None,
        response_format: structured_response_format(overrides.output_schema)?,
    };

    let (text, usage) = openai_tool_loop(
        app,
        client,
        base_url,
        crate::connections::ApiProvider::Local.key(settings)?,
        crate::connections::ApiProvider::Local,
        request,
        StepClock::new(start, timeout_secs),
        label,
        false,
        &access,
    )
    .await?;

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
        return Err(format!("{label}: local server returned empty output"));
    }

    Ok(text.trim().to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    async fn warm_up_against(
        finish_reason: &str,
    ) -> (Option<String>, Option<String>, Usage, serde_json::Value) {
        let (url, requests) = crate::pipeline::api_common::web_tests::server(vec![(
            200,
            serde_json::json!({
                "choices": [{"finish_reason": finish_reason, "message": {"role": "assistant", "content": null}}],
                "usage": {"prompt_tokens": 900, "completion_tokens": 32}
            }),
        )])
        .await;
        let context = super::super::context_cache::PreparedContext::new(
            "Paper text",
            &serde_json::Value::Null,
        )
        .unwrap();
        let mut request = OpenAIRequest {
            model: "fixture".to_string(),
            messages: Vec::new(),
            tools: Vec::new(),
            reasoning_effort: Some("high".to_string()),
            max_completion_tokens: None,
            prompt_cache_key: Some("cache-key".to_string()),
            response_format: Some(serde_json::json!({"type": "json_object"})),
        };
        let app: crate::emit::EventBus = std::sync::Arc::new(crate::emit::NullEvents);
        let run = crate::run_scope::ActiveScope::begin(format!("warm-up-{finish_reason}"));
        let usage = crate::run_scope::scoped(
            run.scope().clone(),
            warm_shared_context(
                &app,
                custom_endpoint_client(&url),
                &url,
                "",
                &mut request,
                &context,
                None,
                None,
                StepClock::starting_now(120),
                "fixture",
                &ToolAccess::default(),
            ),
        )
        .await
        .unwrap();
        let state = context
            .slot("cache-key".to_string())
            .await
            .lock()
            .await
            .clone();
        let sent = requests.await.unwrap().remove(0);
        (state, request.prompt_cache_key, usage, sent)
    }

    #[tokio::test]
    async fn a_warm_up_that_stops_at_its_cap_still_warmed_the_context() {
        let (state, cache_key, usage, sent) = warm_up_against("length").await;
        assert_eq!(state.as_deref(), Some("ready"));
        assert_eq!(cache_key.as_deref(), Some("cache-key"));
        assert_eq!(usage.input_tokens, 900);
        assert_eq!(sent["max_completion_tokens"], 32);
        assert!(sent.get("reasoning_effort").is_none());
        assert_eq!(sent["response_format"]["type"], "json_object");
    }

    #[tokio::test]
    async fn a_blocked_warm_up_falls_back_to_automatic_caching() {
        let (state, cache_key, _, _) = warm_up_against("content_filter").await;
        assert_eq!(state.as_deref(), Some("implicit"));
        assert_eq!(cache_key, None);
    }

    #[test]
    fn reasoning_effort_is_whitelisted_for_chat_completions() {
        for value in ["minimal", "low", "medium", "high"] {
            assert_eq!(sanitize_reasoning_effort(value), Some(value));
        }
        // codex-CLI's extra tier maps to the API's nearest value.
        assert_eq!(sanitize_reasoning_effort("xhigh"), Some("high"));
        // Unknown values are dropped rather than sent.
        assert_eq!(sanitize_reasoning_effort("max"), None);
        assert_eq!(sanitize_reasoning_effort(""), None);
    }

    #[test]
    fn structured_response_format_carries_pipeline_schema() {
        let schema = serde_json::json!({
            "type": "object",
            "required": ["issues"],
            "properties": {
                "issues": {"type": "array", "items": {"type": "string"}}
            }
        });
        let format = structured_response_format(Some(&schema)).unwrap().unwrap();
        assert_eq!(format["type"], "json_schema");
        assert_eq!(format["json_schema"]["name"], "pipeline_artifact");
        assert_eq!(format["json_schema"]["strict"], true);
        assert_eq!(
            format["json_schema"]["schema"]["additionalProperties"],
            false
        );
        assert_eq!(
            format["json_schema"]["schema"]["required"],
            serde_json::json!(["issues"])
        );
        assert!(structured_response_format(None).unwrap().is_none());
    }

    #[test]
    fn optional_properties_use_non_strict_openai_schema_mode() {
        let schema = serde_json::json!({
            "type": "object",
            "required": ["title"],
            "properties": {
                "title": {"type": "string"},
                "note": {"type": "string"}
            }
        });
        let format = structured_response_format(Some(&schema)).unwrap().unwrap();
        assert_eq!(format["json_schema"]["strict"], false);
        assert!(format["json_schema"]["schema"]
            .get("additionalProperties")
            .is_none());
    }

    #[test]
    fn shared_context_is_a_stable_prefix_before_the_task() {
        let context = super::super::context_cache::PreparedContext::new(
            "paper body",
            &serde_json::json!({"map": "orientation"}),
        )
        .unwrap();
        let messages = build_messages(
            "task-specific request",
            Some("system"),
            None,
            Some(&context),
        )
        .unwrap();
        assert_eq!(messages[0].role, "system");
        let parts = messages[1].content.as_ref().unwrap().as_array().unwrap();
        assert!(parts[0]["text"].as_str().unwrap().contains("paper body"));
        assert_eq!(parts[1]["text"], "task-specific request");
    }

    #[test]
    fn direct_and_local_tools_include_batch_fallback_pairs() {
        let tools = build_tools(&["Read", "ReadDocumentAsset"]);
        let names = tools
            .iter()
            .filter_map(|tool| tool["function"]["name"].as_str())
            .collect::<Vec<_>>();
        assert_eq!(
            names,
            vec![
                "Read",
                "ReadTextBatch",
                "ReadDocumentAsset",
                "ReadDocumentAssetsBatch"
            ]
        );
        assert!(build_tools(&[]).is_empty());
        let web = build_tools(&["WebSearch"]);
        assert_eq!(web.len(), 2);
        assert_eq!(web[0]["function"]["name"], "WebSearch");
        assert_eq!(web[1]["function"]["name"], "WebFetch");
    }
}
