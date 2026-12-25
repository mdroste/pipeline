//! Asks a provider's API, or a local server, for its models.
use super::policy::{base_catalog, entry, infer_roles};
use super::types::ModelCatalog;
use super::{effort, local};
use crate::settings::Settings;
use std::time::Duration;

pub(super) const MAX_CATALOG_BYTES: usize = 4 * 1024 * 1024;

const API_DISCOVERY_LIMIT: Duration = Duration::from_secs(15);

async fn response_bytes_limited(
    mut response: reqwest::Response,
    limit: usize,
) -> Result<Vec<u8>, String> {
    if response
        .content_length()
        .is_some_and(|length| length > limit as u64)
    {
        return Err(format!("Response exceeded the {limit} byte safety limit"));
    }
    let mut bytes =
        Vec::with_capacity(response.content_length().unwrap_or(0).min(limit as u64) as usize);
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(|e| format!("Failed to read response: {e}"))?
    {
        if chunk.len() > limit.saturating_sub(bytes.len()) {
            return Err(format!("Response exceeded the {limit} byte safety limit"));
        }
        bytes.extend_from_slice(&chunk);
    }
    Ok(bytes)
}

async fn response_json_limited(
    response: reqwest::Response,
    label: &str,
) -> Result<serde_json::Value, String> {
    let bytes = response_bytes_limited(response, MAX_CATALOG_BYTES)
        .await
        .map_err(|e| format!("{label} model discovery failed: {e}"))?;
    serde_json::from_slice(&bytes).map_err(|e| format!("Invalid {label} model list: {e}"))
}

/// The direct OpenAI transport uses function tools and one streamed reply.
/// `/v1/models` also returns embeddings, media, realtime, search, and coding
/// models, so compatibility must be an allowlist plus explicit specialty
/// exclusions rather than a broad denylist.
pub(super) fn is_openai_model(id: &str) -> bool {
    let id = id.to_ascii_lowercase();
    if id.starts_with("ft:") {
        return false;
    }
    let general_family = id.starts_with("gpt-")
        || id.starts_with("o1")
        || id.starts_with("o3")
        || id.starts_with("o4");
    let specialty = [
        "embedding",
        "moderation",
        "whisper",
        "tts",
        "dall-e",
        "realtime",
        "transcribe",
        "audio",
        "image",
        "sora",
        "search",
        "computer-use",
        "deep-research",
        "codex",
        "babbage",
        "davinci",
        // Completions-only, such as gpt-3.5-turbo-instruct.
        "instruct",
    ];
    // o1-pro, o3-pro and gpt-5*-pro can work in silence for longer than a
    // conversation waits; OpenAI has them run in the background.
    let background = id.split('-').any(|segment| segment == "pro");
    general_family && !background && !specialty.iter().any(|word| id.contains(word))
}

pub(super) fn local_models_base(base_url: &str) -> &str {
    base_url.trim().trim_end_matches('/')
}

/// A slow provider can't hold discovery open: the shared client limits only
/// silence, so a reply that trickles in needs this limit on the whole request.
pub(super) async fn api_catalog(
    provider: &str,
    settings: &Settings,
) -> Result<ModelCatalog, String> {
    api_catalog_within(API_DISCOVERY_LIMIT, provider, settings).await
}

pub(super) async fn api_catalog_within(
    limit: Duration,
    provider: &str,
    settings: &Settings,
) -> Result<ModelCatalog, String> {
    tokio::time::timeout(limit, request_api_catalog(provider, settings))
        .await
        .map_err(|_| "Model discovery timed out.".to_string())?
}

async fn request_api_catalog(provider: &str, settings: &Settings) -> Result<ModelCatalog, String> {
    let client = crate::http_client::api::client(false, Some(API_DISCOVERY_LIMIT))?;
    let mut catalog = base_catalog(provider, "api", "provider_api");
    match provider {
        "claude" => {
            let response = client
                .get("https://api.anthropic.com/v1/models?limit=1000")
                .header("x-api-key", &settings.anthropic_api_key)
                .header("anthropic-version", "2023-06-01")
                .send()
                .await
                .map_err(|e| format!("Anthropic model discovery failed: {e}"))?
                .error_for_status()
                .map_err(|e| format!("Anthropic model discovery failed: {e}"))?;
            let value = response_json_limited(response, "Anthropic").await?;
            for item in value["data"].as_array().into_iter().flatten() {
                if item["id"].is_string() {
                    catalog.models.push(effort::anthropic(item));
                }
            }
        }
        "codex" => {
            let response = client
                .get("https://api.openai.com/v1/models")
                .bearer_auth(&settings.openai_api_key)
                .send()
                .await
                .map_err(|e| format!("OpenAI model discovery failed: {e}"))?
                .error_for_status()
                .map_err(|e| format!("OpenAI model discovery failed: {e}"))?;
            let value = response_json_limited(response, "OpenAI").await?;
            let mut discovered = Vec::new();
            for item in value["data"].as_array().into_iter().flatten() {
                if let Some(id) = item["id"].as_str() {
                    if is_openai_model(id) {
                        let mut model = entry(id);
                        model.supported_efforts = crate::connections::openai::efforts(id)
                            .iter()
                            .map(|level| level.to_string())
                            .collect();
                        discovered.push((item["created"].as_u64().unwrap_or(0), model));
                    }
                }
            }
            // Recency only orders endpoint-compatible general models. The
            // policy's explicit role mapping selects Automatic/role defaults.
            discovered.sort_by_key(|(created, _)| std::cmp::Reverse(*created));
            catalog.models = discovered.into_iter().map(|(_, model)| model).collect();
        }
        "antigravity" => {
            let response = client
                .get("https://generativelanguage.googleapis.com/v1beta/models?pageSize=1000")
                .header("x-goog-api-key", &settings.google_api_key)
                .send()
                .await
                .map_err(|e| format!("Google model discovery failed: {e}"))?
                .error_for_status()
                .map_err(|e| format!("Google model discovery failed: {e}"))?;
            let value = response_json_limited(response, "Google").await?;
            for item in value["models"].as_array().into_iter().flatten() {
                let supports_generate = item["supportedGenerationMethods"]
                    .as_array()
                    .is_none_or(|methods| methods.iter().any(|m| m == "generateContent"));
                if supports_generate {
                    if let Some(id) = item["name"]
                        .as_str()
                        .and_then(|n| n.strip_prefix("models/"))
                    {
                        let mut model = entry(id);
                        model.display_name = item["displayName"].as_str().unwrap_or(id).to_string();
                        model.description = item["description"].as_str().unwrap_or("").to_string();
                        model.supported_efforts = crate::connections::thinking::google_efforts(id);
                        catalog.models.push(model);
                    }
                }
            }
        }
        "local" if settings.local_base_url == crate::local_models::engine::ADDRESS => {
            use crate::local_models::app_routes::LocalApp;
            use crate::local_models::facts;
            let models = facts::installed(LocalApp::Pipeline, "", "").await;
            catalog.models = models
                .into_iter()
                .map(|(id, shown, facts)| local::entry(id, shown, facts))
                .collect();
        }
        "local" => {
            crate::settings::validate_local_base_url(&settings.local_base_url)?;
            // Trimmed like the chat endpoint, which a URL with a stray space
            // also passes validation for.
            let url = format!("{}/models", local_models_base(&settings.local_base_url));
            let mut request =
                crate::http_client::api::custom_endpoint_client(&settings.local_base_url)
                    .get(url)
                    .timeout(Duration::from_secs(15));
            if !settings.local_api_key.trim().is_empty() {
                request = request.bearer_auth(&settings.local_api_key);
            }
            let response = request
                .send()
                .await
                .map_err(|e| format!("Local model discovery failed: {e}"))?;
            if !response.status().is_success() {
                return Err(format!(
                    "Local model discovery failed: HTTP {}",
                    response.status()
                ));
            }
            let value = response_json_limited(response, "Local").await?;
            for item in value["data"].as_array().into_iter().flatten() {
                if let Some(id) = item["id"].as_str() {
                    let mut model = entry(id);
                    // The name people download it by, not a tidied one.
                    model.display_name = id.to_owned();
                    model.supported_efforts = item["supported_efforts"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .filter_map(|e| e.as_str().map(str::to_owned))
                        .collect();
                    catalog.models.push(model);
                }
            }
            // Ollama's native endpoint is a common fallback.
            if catalog.models.is_empty() {
                for item in value["models"].as_array().into_iter().flatten() {
                    if let Some(id) = item["name"].as_str() {
                        let mut model = entry(id);
                        model.display_name = id.to_owned();
                        catalog.models.push(model);
                    }
                }
            }
            local::describe(settings, &mut catalog.models).await;
        }
        _ => return Err(format!("Unknown model provider: {provider}")),
    }
    catalog.roles = infer_roles(provider, &catalog.models);
    Ok(catalog)
}
