//! OpenAI review calls, in its Responses format. Local and custom servers use
//! Chat Completions instead; see `api_local`.

use super::api_common::*;
use super::providers::LlmOverrides;
use crate::agent_runtime::api::responses;
use crate::connections::{openai, ApiProvider};
use crate::settings::Settings;
use std::time::Instant;

/// Map a resolved model shorthand to an OpenAI model ID. An empty override
/// uses the provider's automatic model.
fn resolve_model(_settings: &Settings, override_model: Option<&str>) -> String {
    let raw = override_model
        .filter(|s| !s.trim().is_empty())
        .unwrap_or("");
    match raw {
        "" => crate::model_catalog::bundled_model("codex", "balanced"),
        other => other.to_string(),
    }
}

/// The function tools of an OpenAI, local, or custom model, by allowed name.
pub(super) fn build_tools(provider: ApiProvider, allowed_tools: &[&str]) -> Vec<serde_json::Value> {
    let mut tools = Vec::new();
    if allowed_tools.contains(&"Read") {
        let def = ReadToolDef::default();
        tools.push(crate::agent_runtime::api::function_tool(
            provider,
            &def.name,
            &def.description,
            &def.input_schema,
        ));
        let def = ReadTextBatchToolDef::default();
        tools.push(crate::agent_runtime::api::function_tool(
            provider,
            &def.name,
            &def.description,
            &def.input_schema,
        ));
    }
    if allowed_tools.contains(&"ReadDocumentAsset") {
        let def = DocumentAssetToolDef::default();
        tools.push(crate::agent_runtime::api::function_tool(
            provider,
            &def.name,
            &def.description,
            &def.input_schema,
        ));
        let def = DocumentAssetsBatchToolDef::default();
        tools.push(crate::agent_runtime::api::function_tool(
            provider,
            &def.name,
            &def.description,
            &def.input_schema,
        ));
    }
    if allowed_tools.contains(&"Write") {
        let def = WriteToolDef::default();
        tools.push(crate::agent_runtime::api::function_tool(
            provider,
            &def.name,
            &def.description,
            &def.input_schema,
        ));
    }
    if allowed_tools.contains(&"WebSearch") {
        tools.extend(super::api_common::web::tools(provider));
    }
    tools
}

/// A step's output schema and whether OpenAI can enforce it exactly, which it
/// can only when every declared object property is required. Portable Pipeline
/// schemas may contain optional fields; those guide the model and the host
/// check stays authoritative.
pub(super) fn output_schema(
    schema: Option<&serde_json::Value>,
) -> Result<Option<(serde_json::Value, bool)>, String> {
    let Some(schema) = schema else {
        return Ok(None);
    };
    let schema = crate::pipeline::structured::provider_schema(schema)?;
    Ok(Some(match openai_strict_schema(schema.clone()) {
        Some(strict) => (strict, true),
        None => (schema, false),
    }))
}

fn text_format(schema: Option<&serde_json::Value>) -> Result<Option<serde_json::Value>, String> {
    Ok(output_schema(schema)?.map(|(schema, strict)| {
        serde_json::json!({"format": {
            "type": "json_schema",
            "name": "pipeline_artifact",
            "strict": strict,
            "schema": schema,
        }})
    }))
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

/// The first request's input. A PDF comes first, then the shared context, then
/// the task, so that steps on one paper share the longest possible prefix.
///
/// Recent models reuse a prompt only up to a marked point or a message's end.
/// The task differs from step to step and shares its message with the context,
/// so without the mark no step could read what the warm-up stored.
fn build_input(
    model: &str,
    prompt: &str,
    system_prompt: Option<&str>,
    pdf_attachment: Option<&std::path::Path>,
    shared_context: Option<&super::context_cache::PreparedContext>,
) -> Result<Vec<serde_json::Value>, String> {
    let mut input = Vec::new();
    if let Some(system) = system_prompt {
        input.push(responses::message("developer", system));
    }
    if pdf_attachment.is_none() && shared_context.is_none() {
        input.push(responses::message("user", prompt));
        return Ok(input);
    }
    let mut parts = Vec::new();
    if let Some(pdf) = pdf_attachment {
        let data = pdf_attachment_base64(pdf, MAX_ATTACH_PDF)?;
        let filename = pdf
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_else(|| "document.pdf".to_string());
        parts.push(serde_json::json!({
            "type": "input_file",
            "filename": filename,
            "file_data": format!("data:application/pdf;base64,{data}")
        }));
    }
    if let Some(context) = shared_context {
        let mut part = responses::text_part(context.content());
        if openai::marks_cached_prefix(model) {
            part["prompt_cache_breakpoint"] = serde_json::json!({"mode": "explicit"});
        }
        parts.push(part);
    }
    parts.push(responses::text_part(prompt));
    input.push(responses::message("user", parts));
    Ok(input)
}

/// Warm the shared-context prefix once per compatible request shape. The slot
/// ends `ready`, or `implicit` when the endpoint would not take the warm-up,
/// which also drops the routing hint. Returns what the warm-up spent.
#[allow(clippy::too_many_arguments)]
async fn warm_shared_context(
    app: &crate::emit::EventBus,
    client: &reqwest::Client,
    url: &str,
    api_key: &str,
    request: &mut ResponsesRequest,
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
        warm_request.input = build_input(
            &request.model,
            "Acknowledge this shared context by replying only: Context prepared. Do not call tools.",
            system_prompt,
            pdf_attachment,
            Some(context),
        )?;
        // The thinking level and output format stay as they are, though the
        // reply doesn't matter and may stop at this cap: OpenAI places their
        // instructions ahead of the input, so a change would warm a prefix
        // that no real request uses.
        warm_request.max_output_tokens = Some(32);
        let warm_label = format!("{label} · cache warm-up");
        match responses_tool_loop(
            app,
            client,
            url,
            api_key,
            warm_request,
            clock.capped(WARM_UP_MAX),
            &warm_label,
            true,
            access,
            "",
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
    // Without a warm prefix there is nothing for the routing hint to find.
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
    let url = ApiProvider::OpenAi.endpoint(settings, &model)?;
    let api_key = ApiProvider::OpenAi.key(settings)?;
    log(
        app,
        format!("{label} started (API: OpenAI, model: {model})"),
    );

    let client = &*super::api_common::HTTP_CLIENT;
    let access = ToolAccess::new(read_dirs, overrides.write_dir)
        .with_reader(settings, overrides.output_schema);
    let tools = build_tools(ApiProvider::OpenAi, allowed_tools);
    let shared_context = overrides.shared_context.as_deref();
    let input = build_input(
        &model,
        prompt,
        system_prompt,
        overrides.pdf_attachment,
        shared_context,
    )?;

    let effort_src = overrides
        .effort
        .filter(|s| !s.trim().is_empty())
        .unwrap_or("");
    let effort = openai::effort(&model, effort_src.trim());
    if effort != Some(effort_src.trim()) && !effort_src.is_empty() {
        log(
            app,
            match effort {
                Some(sent) => {
                    format!("{label}: {model} doesn't take {effort_src} thinking; sending {sent}")
                }
                None => format!(
                    "{label}: {model} doesn't take {effort_src} thinking; using its default"
                ),
            },
        );
    }
    let tools_key = serde_json::to_string(&tools).unwrap_or_default();
    let attachment_key = overrides
        .pdf_attachment
        .map(|path| path.to_string_lossy().into_owned())
        .unwrap_or_default();
    let text = text_format(overrides.output_schema)?;
    // Steps with different output schemas have different cached prefixes.
    let format_key = serde_json::to_string(&text).unwrap_or_default();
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

    let mut request = ResponsesRequest {
        model,
        input,
        store: false,
        tools,
        reasoning: effort.map(|effort| serde_json::json!({ "effort": effort })),
        max_output_tokens: overrides.max_output_tokens,
        prompt_cache_key,
        text,
    };

    let mut warm_usage = Usage::default();
    if let Some(context) = shared_context {
        warm_usage = warm_shared_context(
            app,
            client,
            &url,
            api_key,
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

    let search_model = if allowed_tools.contains(&"WebSearch") {
        crate::model_catalog::openai_side_model(settings).await
    } else {
        String::new()
    };
    let (text, mut usage) = responses_tool_loop(
        app,
        client,
        &url,
        api_key,
        request,
        clock,
        label,
        false,
        &access,
        &search_model,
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

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    async fn warm_up_against(
        reason: &str,
    ) -> (Option<String>, Option<String>, Usage, serde_json::Value) {
        let (url, requests) = crate::pipeline::api_common::web_tests::server(vec![(
            200,
            serde_json::json!({
                "status": "incomplete",
                "incomplete_details": {"reason": reason},
                "output": [{"type": "reasoning", "id": "rs", "summary": []}],
                "usage": {"input_tokens": 900, "output_tokens": 32}
            }),
        )])
        .await;
        let context = super::super::context_cache::PreparedContext::new(
            "Paper text",
            &serde_json::Value::Null,
        )
        .unwrap();
        let mut request = ResponsesRequest {
            model: "gpt-6.2-sol".to_string(),
            input: Vec::new(),
            store: false,
            tools: Vec::new(),
            reasoning: Some(serde_json::json!({"effort": "high"})),
            max_output_tokens: None,
            prompt_cache_key: Some("cache-key".to_string()),
            text: Some(serde_json::json!({"format": {"type": "json_object"}})),
        };
        let app: crate::emit::EventBus = std::sync::Arc::new(crate::emit::NullEvents);
        let run = crate::run_scope::ActiveScope::begin(format!("warm-up-{reason}"));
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
        let (state, cache_key, usage, sent) = warm_up_against("max_output_tokens").await;
        assert_eq!(state.as_deref(), Some("ready"));
        assert_eq!(cache_key.as_deref(), Some("cache-key"));
        assert_eq!(usage.input_tokens, 900);
        assert_eq!(sent["max_output_tokens"], 32);
        assert_eq!(sent["store"], false);
        // These precede the context in the prefix, so they match the real request.
        assert_eq!(sent["reasoning"]["effort"], "high");
        assert_eq!(sent["text"]["format"]["type"], "json_object");
    }

    #[tokio::test]
    async fn a_blocked_warm_up_falls_back_to_automatic_caching() {
        let (state, cache_key, _, _) = warm_up_against("content_filter").await;
        assert_eq!(state.as_deref(), Some("implicit"));
        assert_eq!(cache_key, None);
    }

    #[test]
    fn the_output_format_carries_the_pipeline_schema() {
        let schema = serde_json::json!({
            "type": "object",
            "required": ["issues"],
            "properties": {
                "issues": {"type": "array", "items": {"type": "string"}}
            }
        });
        let format = text_format(Some(&schema)).unwrap().unwrap()["format"].take();
        assert_eq!(format["type"], "json_schema");
        assert_eq!(format["name"], "pipeline_artifact");
        assert_eq!(format["strict"], true);
        assert_eq!(format["schema"]["additionalProperties"], false);
        assert_eq!(format["schema"]["required"], serde_json::json!(["issues"]));
        assert!(text_format(None).unwrap().is_none());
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
        let format = text_format(Some(&schema)).unwrap().unwrap()["format"].take();
        assert_eq!(format["strict"], false);
        assert!(format["schema"].get("additionalProperties").is_none());
    }

    #[test]
    fn shared_context_is_a_stable_prefix_that_recent_models_can_reuse() {
        let context = super::super::context_cache::PreparedContext::new(
            "paper body",
            &serde_json::json!({"map": "orientation"}),
        )
        .unwrap();
        let input = |model: &str, task: &str| {
            build_input(model, task, Some("system"), None, Some(&context)).unwrap()
        };
        let sent = input("gpt-6.2-sol", "task-specific request");
        assert_eq!(
            sent[0],
            serde_json::json!({"role":"developer","content":"system"})
        );
        let parts = sent[1]["content"].as_array().unwrap();
        assert!(parts[0]["text"].as_str().unwrap().contains("paper body"));
        assert_eq!(parts[0]["prompt_cache_breakpoint"]["mode"], "explicit");
        assert_eq!(parts[1]["text"], "task-specific request");
        assert!(parts[1].get("prompt_cache_breakpoint").is_none());
        // Up to the mark, every step on the paper sends the same thing.
        let other = input("gpt-6.2-sol", "another task");
        assert_eq!(other[0], sent[0]);
        assert_eq!(other[1]["content"][0], parts[0]);
        // Earlier models refuse the mark.
        let earlier = input("gpt-5.5", "task");
        assert!(earlier[1]["content"][0]
            .get("prompt_cache_breakpoint")
            .is_none());
    }

    #[test]
    fn a_plain_prompt_and_a_pdf_use_the_input_types() {
        let plain = build_input("gpt-6.2-sol", "question", None, None, None).unwrap();
        assert_eq!(
            plain,
            [serde_json::json!({"role":"user","content":"question"})]
        );
        let dir = tempfile::tempdir().unwrap();
        let pdf = dir.path().join("paper.pdf");
        std::fs::write(&pdf, b"%PDF-1.4").unwrap();
        let sent = build_input("gpt-6.2-sol", "question", None, Some(&pdf), None).unwrap();
        let file = &sent[0]["content"][0];
        assert_eq!(file["type"], "input_file");
        assert_eq!(file["filename"], "paper.pdf");
        assert!(file["file_data"]
            .as_str()
            .unwrap()
            .starts_with("data:application/pdf;base64,"));
        assert_eq!(sent[0]["content"][1]["text"], "question");
    }

    #[test]
    fn openai_and_local_tools_include_batch_fallback_pairs() {
        for provider in [ApiProvider::OpenAi, ApiProvider::Local] {
            let names = |allowed: &[&str]| {
                build_tools(provider, allowed)
                    .iter()
                    .map(|tool| match provider {
                        ApiProvider::OpenAi => tool["name"].as_str().unwrap().to_owned(),
                        _ => tool["function"]["name"].as_str().unwrap().to_owned(),
                    })
                    .collect::<Vec<_>>()
            };
            assert_eq!(
                names(&["Read", "ReadDocumentAsset"]),
                [
                    "Read",
                    "ReadTextBatch",
                    "ReadDocumentAsset",
                    "ReadDocumentAssetsBatch"
                ]
            );
            assert!(names(&[]).is_empty());
            assert_eq!(names(&["WebSearch"]), ["WebSearch", "WebFetch"]);
        }
    }

    /// One paid review step: a warm-up, a file read, and an answer that must
    /// match a schema. `PIPELINE_RESPONSES_URL` and `PIPELINE_RESPONSES_MODEL`
    /// point it at another server.
    #[tokio::test]
    #[ignore = "Calls OpenAI with OPENAI_API_KEY, or the server you name"]
    async fn live_review_step_reads_a_file_and_answers_in_its_schema() {
        let (url, key, model) = live_target();
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("estimate.txt");
        std::fs::write(&file, "The estimated elasticity is 0.4173.").unwrap();
        let root = dir.path().to_str().unwrap();
        let context = super::super::context_cache::PreparedContext::new(
            &format!(
                "The paper reports its estimate in {}. {}",
                file.display(),
                "Background sentence. ".repeat(400)
            ),
            &serde_json::Value::Null,
        )
        .unwrap();
        let schema = serde_json::json!({"type":"object","required":["elasticity"],
            "properties":{"elasticity":{"type":"number"}}});
        let system = Some("You check papers. Read files with the Read tool.");
        let mut request = ResponsesRequest {
            input: build_input(
                &model,
                "Read the file that holds the estimate, then report the elasticity.",
                system,
                None,
                Some(&context),
            )
            .unwrap(),
            store: false,
            tools: build_tools(ApiProvider::OpenAi, &["Read"]),
            reasoning: openai::effort(&model, "low")
                .map(|effort| serde_json::json!({ "effort": effort })),
            max_output_tokens: Some(4_000),
            prompt_cache_key: Some("pipeline-live-check".into()),
            text: text_format(Some(&schema)).unwrap(),
            model,
        };
        let app: crate::emit::EventBus = std::sync::Arc::new(crate::emit::CliEvents);
        let access = ToolAccess::new(&[root], None);
        let clock = StepClock::starting_now(300);
        let client = custom_endpoint_client(&url);
        let run = crate::run_scope::ActiveScope::begin("live-openai-review");
        let (text, usage) = crate::run_scope::scoped(run.scope().clone(), async {
            let warmed = warm_shared_context(
                &app,
                client,
                &url,
                &key,
                &mut request,
                &context,
                system,
                None,
                clock,
                "live",
                &access,
            )
            .await
            .unwrap();
            println!("warm-up: {warmed:?}");
            assert!(
                request.prompt_cache_key.is_some(),
                "the warm-up was refused"
            );
            responses_tool_loop(
                &app, client, &url, &key, request, clock, "live", false, &access, "",
            )
            .await
            .unwrap()
        })
        .await;
        println!("answer: {text}\n{usage:?}");
        let answer: serde_json::Value = serde_json::from_str(&text).unwrap();
        assert_eq!(answer["elasticity"], 0.4173);
        assert!(usage.tool_calls.text_file > 0);
        assert!(usage.input_tokens > 0 && usage.output_tokens > 0);
    }

    pub(crate) fn live_target() -> (String, String, String) {
        let set = |name: &str| std::env::var(name).ok().filter(|value| !value.is_empty());
        let url = set("PIPELINE_RESPONSES_URL");
        let key = match &url {
            Some(_) => String::new(),
            None => set("OPENAI_API_KEY").expect("OPENAI_API_KEY"),
        };
        (
            url.unwrap_or_else(|| "https://api.openai.com/v1/responses".into()),
            key,
            set("PIPELINE_RESPONSES_MODEL").unwrap_or_else(|| "gpt-6-luna".into()),
        )
    }
}
