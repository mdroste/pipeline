//! Direct Google Gemini API client.

use super::api_common::*;
use super::providers::LlmOverrides;
use crate::settings::Settings;
use std::time::Instant;

/// Resolve the Google model ID for this call. `override_model` carries the
/// dispatcher-resolved selection; empty means the current default.
fn resolve_model(override_model: Option<&str>) -> String {
    match override_model.filter(|s| !s.trim().is_empty()) {
        Some(other) => other.to_string(),
        None => crate::model_catalog::bundled_model("antigravity", "balanced"),
    }
}

/// Build Google tools array from allowed tool names.
fn build_tools(allowed_tools: &[&str]) -> Vec<serde_json::Value> {
    let mut declarations = Vec::new();
    if allowed_tools.contains(&"Read") {
        let def = ReadToolDef::default();
        declarations.push(crate::agent_runtime::api::function_tool(
            crate::connections::ApiProvider::Google,
            &def.name,
            &def.description,
            &def.input_schema,
        ));
        let def = ReadTextBatchToolDef::default();
        declarations.push(crate::agent_runtime::api::function_tool(
            crate::connections::ApiProvider::Google,
            &def.name,
            &def.description,
            &def.input_schema,
        ));
    }
    if allowed_tools.contains(&"ReadDocumentAsset") {
        let def = DocumentAssetToolDef::default();
        declarations.push(crate::agent_runtime::api::function_tool(
            crate::connections::ApiProvider::Google,
            &def.name,
            &def.description,
            &def.input_schema,
        ));
        let def = DocumentAssetsBatchToolDef::default();
        declarations.push(crate::agent_runtime::api::function_tool(
            crate::connections::ApiProvider::Google,
            &def.name,
            &def.description,
            &def.input_schema,
        ));
    }
    if allowed_tools.contains(&"Write") {
        let def = WriteToolDef::default();
        declarations.push(crate::agent_runtime::api::function_tool(
            crate::connections::ApiProvider::Google,
            &def.name,
            &def.description,
            &def.input_schema,
        ));
    }
    let mut tools = Vec::new();
    if !declarations.is_empty() {
        tools.push(serde_json::json!({ "functionDeclarations": declarations }));
    }
    if allowed_tools.contains(&"WebSearch") {
        // Gemini may issue multiple grounding queries within this one
        // GenerateContent request; usage is recovered from grounding metadata.
        tools.push(serde_json::json!({ "googleSearch": {} }));
    }
    tools
}

fn has_hosted_search(request: &GoogleRequest) -> bool {
    request
        .tools
        .iter()
        .any(|tool| tool.get("googleSearch").is_some())
}

fn has_custom_functions(request: &GoogleRequest) -> bool {
    request
        .tools
        .iter()
        .any(|tool| tool.get("functionDeclarations").is_some())
}

fn generation_config(
    model: &str,
    effort: &str,
    max_output_tokens: u32,
    schema: Option<&serde_json::Value>,
) -> Result<serde_json::Value, String> {
    let mut config = serde_json::json!({"maxOutputTokens": max_output_tokens});
    // A level chosen for another model must not end the step.
    let listed = crate::connections::thinking::google_efforts(model);
    let effort =
        crate::connections::thinking::nearest(listed.iter().map(String::as_str), effort.trim())
            .unwrap_or_default();
    if let Some(thinking) = crate::connections::thinking::google_config(model, effort)? {
        config["thinkingConfig"] = thinking;
    }
    if let Some(schema) = schema {
        config["responseMimeType"] = serde_json::Value::String("application/json".to_string());
        config["responseJsonSchema"] = crate::pipeline::structured::provider_schema(schema)?;
    }
    Ok(config)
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
    let identifies_search = error.contains("googlesearch")
        || error.contains("google_search")
        || error.contains("google search")
        || error.contains("includeserversidetoolinvocations")
        || error.contains("include_server_side_tool_invocations")
        || error.contains("tool use with function calling")
        || (error.contains("search") && error.contains("function"));
    let identifies_capability = [
        "not supported",
        "unsupported",
        "not available",
        "not enabled",
        "cannot be combined",
        "only one tool",
        "invalid tool",
    ]
    .iter()
    .any(|needle| error.contains(needle));
    identifies_search && identifies_capability
}

fn build_contents(
    prompt: &str,
    pdf_attachment: Option<&std::path::Path>,
    shared_context: Option<&super::context_cache::PreparedContext>,
) -> Result<Vec<GoogleContent>, String> {
    let mut parts = Vec::new();
    if let Some(pdf) = pdf_attachment {
        let data = pdf_attachment_base64(pdf, MAX_ATTACH_PDF_GOOGLE)?;
        parts.push(serde_json::json!({
            "inlineData": {
                "mimeType": "application/pdf",
                "data": data,
            }
        }));
    }
    if let Some(context) = shared_context {
        parts.push(serde_json::json!({ "text": context.content() }));
    }
    parts.push(serde_json::json!({ "text": prompt }));
    Ok(vec![GoogleContent {
        role: "user".to_string(),
        parts,
    }])
}

/// The request that warms a shared context. It keeps the response schema and
/// MIME type, which shape the prompt the context is cached under. Only the
/// output cap and thinking change, so the warm-up stays short.
fn warm_up_request(request: &GoogleRequest, contents: Vec<GoogleContent>) -> GoogleRequest {
    let mut warm_request = request.clone();
    warm_request.contents = contents;
    let mut generation = request
        .generation_config
        .clone()
        .filter(serde_json::Value::is_object)
        .unwrap_or_else(|| serde_json::json!({}));
    generation["maxOutputTokens"] = WARM_UP_OUTPUT_TOKENS.into();
    if let Some(config) = generation.as_object_mut() {
        config.remove("thinkingConfig");
    }
    warm_request.generation_config = Some(generation);
    warm_request
}

/// Call the Google Gemini API directly, with tool-use loop for Read.
#[allow(clippy::too_many_arguments)]
pub async fn call_google_api(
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
    let model = resolve_model(overrides.model);
    log(
        app,
        format!("{label} started (API: Google, model: {model})"),
    );

    let client = &*super::api_common::HTTP_CLIENT;
    let access = ToolAccess::new(read_dirs, overrides.write_dir)
        .with_reader(settings, overrides.output_schema);
    let tools = build_tools(allowed_tools);

    let system_instruction = system_prompt.map(|s| GoogleContent {
        role: "user".to_string(),
        parts: vec![serde_json::json!({ "text": s })],
    });

    // With a PDF attachment, the user content is [inline PDF, text] parts;
    // otherwise just text. Google's inline-data path has a smaller request
    // cap than the other providers (see MAX_ATTACH_PDF_GOOGLE).
    let shared_context = overrides.shared_context.as_deref();
    let contents = build_contents(prompt, overrides.pdf_attachment, shared_context)?;

    let mut request = GoogleRequest {
        contents,
        system_instruction,
        tools,
        tool_config: None,
        generation_config: Some(generation_config(
            &model,
            overrides.effort.unwrap_or(""),
            overrides.output_ceiling(),
            overrides.output_schema,
        )?),
    };
    if has_hosted_search(&request) && has_custom_functions(&request) {
        request.tool_config = Some(serde_json::json!({
            "includeServerSideToolInvocations": true
        }));
    }

    let api_key = crate::connections::ApiProvider::Google.key(settings)?;
    let mut warm_usage = Usage::default();
    if let Some(context) = shared_context {
        let tools_key = serde_json::to_string(&(request.tools.as_slice(), &request.tool_config))
            .unwrap_or_default();
        let system_key = serde_json::to_string(&request.system_instruction).unwrap_or_default();
        let attachment_key = overrides
            .pdf_attachment
            .map(|path| path.to_string_lossy().into_owned())
            .unwrap_or_default();
        let generation_key = serde_json::to_string(&request.generation_config).unwrap_or_default();
        let cache_key = context.compatibility_key(
            "google-api",
            [
                model.as_str(),
                generation_key.as_str(),
                system_key.as_str(),
                tools_key.as_str(),
                attachment_key.as_str(),
            ],
        );
        warm_usage = WarmUp {
            app,
            label,
            clock,
            provider: "Google",
            fallback: "implicit prefix caching",
        }
        .run(
            context,
            cache_key,
            || {
                let contents =
                    build_contents(WARM_UP_PROMPT, overrides.pdf_attachment, Some(context))?;
                Ok(warm_up_request(&request, contents))
            },
            |warm_request, clock, label| {
                let (model, access) = (&model, &access);
                async move {
                    google_tool_loop(
                        GoogleToolLoopContext {
                            app,
                            client,
                            api_key,
                            model,
                            clock,
                            label: &label,
                            access,
                            accept_output_cap: true,
                        },
                        warm_request,
                    )
                    .await
                }
            },
        )
        .await?
        .usage;
    }

    let hosted_search_enabled = has_hosted_search(&request);
    let result = google_tool_loop(
        GoogleToolLoopContext {
            app,
            client,
            api_key,
            model: &model,
            clock,
            label,
            access: &access,
            accept_output_cap: false,
        },
        request,
    )
    .await;
    // The step asked for search; a review must never read as searched when it
    // was not, for example on a model that cannot combine search with the
    // Read functions.
    let (text, mut usage) = result.map_err(|error| {
        if hosted_search_enabled && hosted_search_capability_error(&error) {
            web_search_refused("Google", &error)
        } else {
            error
        }
    })?;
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
        return Err(format!("{label}: Google API returned empty output"));
    }

    Ok(text.trim().to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shared_context_precedes_google_task_content() {
        let context = super::super::context_cache::PreparedContext::new(
            "paper body",
            &serde_json::json!({"map": "orientation"}),
        )
        .unwrap();
        let contents = build_contents("task-specific request", None, Some(&context)).unwrap();
        let shared = contents[0].parts[0]["text"].as_str().unwrap();
        let task = contents[0].parts[1]["text"].as_str().unwrap();
        assert!(shared.contains("paper body"));
        assert_eq!(task, "task-specific request");
    }

    #[test]
    fn a_warm_up_keeps_the_schema_and_drops_the_thinking() {
        let schema = serde_json::json!({"type": "object"});
        let config = generation_config("gemini-2.5-pro", "medium", 1234, Some(&schema)).unwrap();
        assert!(config.get("thinkingConfig").is_some());
        let request = GoogleRequest {
            contents: Vec::new(),
            system_instruction: None,
            tools: Vec::new(),
            tool_config: None,
            generation_config: Some(config.clone()),
        };
        let warm = warm_up_request(&request, Vec::new())
            .generation_config
            .unwrap();
        assert_eq!(warm["maxOutputTokens"], 32);
        assert!(warm.get("thinkingConfig").is_none());
        for key in ["responseMimeType", "responseJsonSchema"] {
            assert_eq!(warm[key], config[key]);
        }
    }

    #[test]
    fn generation_config_enables_json_schema_output() {
        let schema = serde_json::json!({
            "type": "object",
            "required": ["ok"],
            "properties": {"ok": {"type": "boolean"}}
        });
        let config = generation_config("gemini-3-pro-preview", "", 1234, Some(&schema)).unwrap();
        assert_eq!(config["maxOutputTokens"], 1234);
        assert_eq!(config["responseMimeType"], "application/json");
        assert_eq!(
            config["responseJsonSchema"]["required"],
            serde_json::json!(["ok"])
        );
        let plain = generation_config("gemini-3-pro-preview", "", 32, None).unwrap();
        assert!(plain.get("responseMimeType").is_none());
        assert!(plain.get("thinkingConfig").is_none());
    }

    #[tokio::test]
    async fn review_and_conversation_encode_the_same_google_thinking() {
        use crate::connections::{ApiConnection, ApiProvider};
        let settings = Settings {
            google_api_key: "fixture-key".into(),
            ..Default::default()
        };
        for (model, effort, expected) in [
            (
                "gemini-2.5-flash",
                "none",
                serde_json::json!({"thinkingBudget": 0}),
            ),
            (
                "gemini-2.5-pro",
                "medium",
                serde_json::json!({"thinkingBudget": 4096}),
            ),
            (
                "gemini-3-pro-preview",
                "high",
                serde_json::json!({"thinkingLevel": "high"}),
            ),
        ] {
            let connection = ApiConnection::from_settings(
                ApiProvider::Google,
                Some(model),
                Some(effort),
                &settings,
            )
            .await
            .unwrap();
            let conversation = crate::agent_runtime::api::wire::body(&connection, "", &[], &[]);
            let review = generation_config(model, effort, 16384, None).unwrap();
            assert_eq!(review["thinkingConfig"], expected);
            assert_eq!(
                review["thinkingConfig"],
                conversation["generationConfig"]["thinkingConfig"]
            );
        }
        let sent = |model| generation_config(model, "medium", 16384, None).unwrap();
        // A level chosen for another model: the nearest one below, or none.
        assert_eq!(
            sent("gemini-3-pro-preview")["thinkingConfig"]["thinkingLevel"],
            "low"
        );
        assert!(sent("gemini-9-new").get("thinkingConfig").is_none());
    }

    #[test]
    fn tools_include_batch_pairs_and_google_search() {
        let tools = build_tools(&["Read", "ReadDocumentAsset", "WebSearch"]);
        let declarations = tools[0]["functionDeclarations"].as_array().unwrap();
        let names = declarations
            .iter()
            .filter_map(|tool| tool["name"].as_str())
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
        assert!(tools[1]["googleSearch"].is_object());
    }

    #[test]
    fn hosted_search_refusal_is_narrow_and_stops_the_step() {
        assert!(hosted_search_capability_error(
            "Google API error (HTTP 400): googleSearch is unsupported with function declarations"
        ));
        assert!(!hosted_search_capability_error(
            "Google API error (HTTP 400): maxOutputTokens is invalid"
        ));
        assert!(!hosted_search_capability_error(
            "Google API error (HTTP 500): googleSearch is unsupported"
        ));
        assert!(hosted_search_capability_error(
            "Google API error (HTTP 403): access to googleSearch is not enabled"
        ));

        let request = GoogleRequest {
            contents: Vec::new(),
            system_instruction: None,
            tools: build_tools(&["Read", "WebSearch"]),
            tool_config: Some(serde_json::json!({
                "includeServerSideToolInvocations": true
            })),
            generation_config: None,
        };
        assert!(has_hosted_search(&request));
        assert!(has_custom_functions(&request));
        // A refused search never becomes a plain, unsearched success.
        let error = web_search_refused(
            "Google",
            "Google API error (HTTP 400): googleSearch is unsupported with function declarations",
        );
        assert!(error.contains("turn off Web search"), "{error}");
        assert!(crate::pipeline::provider_error::Failure::from_legacy(&error).stops_retries());
    }
}
