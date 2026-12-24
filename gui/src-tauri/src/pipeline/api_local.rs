//! Review calls to local and custom servers, in the Chat Completions format
//! they implement. OpenAI's own API has `api_openai`.

use super::api_common::*;
use super::api_openai::{build_tools, output_schema};
use super::providers::LlmOverrides;
use crate::connections::ApiProvider;
use crate::settings::Settings;
use std::time::Instant;

fn response_format(
    schema: Option<&serde_json::Value>,
) -> Result<Option<serde_json::Value>, String> {
    Ok(output_schema(schema)?.map(|(schema, strict)| {
        serde_json::json!({
            "type": "json_schema",
            "json_schema": {
                "name": "pipeline_artifact",
                "strict": strict,
                "schema": schema
            }
        })
    }))
}

/// The system and user messages. Shared context comes before the task.
fn build_messages(
    prompt: &str,
    system_prompt: Option<&str>,
    shared_context: Option<&super::context_cache::PreparedContext>,
) -> Result<Vec<OpenAIMessage>, String> {
    let mut messages = Vec::new();
    if let Some(sys) = system_prompt {
        messages.push(OpenAIMessage {
            role: "system".to_string(),
            content: Some(serde_json::Value::String(sys.to_string())),
            tool_calls: None,
            tool_call_id: None,
            ..Default::default()
        });
    }
    let user_content = match shared_context {
        Some(context) => serde_json::json!([
            {"type": "text", "text": context.content()},
            {"type": "text", "text": prompt}
        ]),
        None => serde_json::Value::String(prompt.to_string()),
    };
    messages.push(OpenAIMessage {
        role: "user".to_string(),
        content: Some(user_content),
        tool_calls: None,
        tool_call_id: None,
        ..Default::default()
    });
    Ok(messages)
}

/// Call a local OpenAI-compatible server (Ollama, LM Studio, llama.cpp,
/// vLLM) configured via `settings.local_base_url` / `local_model`.
///
/// Sends the selected thinking level and uses host tools to read documents.
/// A server that refuses them stops a step that needs its documents.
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
        return Err("Local provider: no model configured. Choose one in Settings → Models.".into());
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
        messages: build_messages(prompt, system_prompt, overrides.shared_context.as_deref())?,
        tools: build_tools(ApiProvider::Local, allowed_tools),
        reasoning_effort: overrides
            .effort
            .filter(|value| !value.trim().is_empty())
            .map(str::to_owned),
        max_completion_tokens: overrides.max_output_tokens,
        response_format: response_format(overrides.output_schema)?,
    };

    let server =
        crate::connections::local_server::LocalServer::inspect(settings, &request.model).await;
    let (text, usage) = openai_tool_loop(
        app,
        client,
        base_url,
        &server,
        ApiProvider::Local.key(settings)?,
        request,
        overrides.output_schema,
        StepClock::new(start, timeout_secs),
        label,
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

    #[test]
    fn shared_context_and_the_schema_use_the_chat_format() {
        let context = super::super::context_cache::PreparedContext::new(
            "paper body",
            &serde_json::json!({"map": "orientation"}),
        )
        .unwrap();
        let messages = build_messages("task", Some("system"), Some(&context)).unwrap();
        assert_eq!(messages[0].role, "system");
        let parts = messages[1].content.as_ref().unwrap().as_array().unwrap();
        assert!(parts[0]["text"].as_str().unwrap().contains("paper body"));
        assert_eq!(parts[1], serde_json::json!({"type":"text","text":"task"}));
        let schema = serde_json::json!({"type":"object","required":[],"properties":{"note":{"type":"string"}}});
        let format = response_format(Some(&schema)).unwrap().unwrap();
        assert_eq!(format["type"], "json_schema");
        assert_eq!(format["json_schema"]["name"], "pipeline_artifact");
        assert_eq!(format["json_schema"]["strict"], false);
        assert!(response_format(None).unwrap().is_none());
    }
}
