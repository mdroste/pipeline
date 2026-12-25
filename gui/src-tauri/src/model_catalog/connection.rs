//! What one request needs to reach a provider: its address, key, model and
//! thinking level, from the caller's own copy of the settings.
use super::discover_connection;
use crate::connections::{capabilities, thinking, ApiConnection, ApiProvider};
use crate::local_models::{app_routes, server::LocalServer};
use crate::settings::Settings;
use serde_json::json;

/// Without a model, it takes the one the settings or the provider's list name.
pub async fn api_connection(
    provider: ApiProvider,
    model: Option<&str>,
    effort: Option<&str>,
    settings: &Settings,
) -> Result<ApiConnection, String> {
    if provider == ApiProvider::Local {
        crate::settings::validate_local_base_url(&settings.local_base_url)?;
    }
    provider.key(settings)?;
    let model = match model.filter(|m| !m.trim().is_empty()) {
        Some(model) => model.trim().to_owned(),
        None if provider == ApiProvider::Local && !settings.local_model.trim().is_empty() => {
            settings.local_model.trim().to_owned()
        }
        None => {
            let catalog = discover_connection(provider.connection(), settings, false).await?;
            catalog
                .recommended_model
                .or(catalog.default_model)
                .or_else(|| catalog.models.first().map(|m| m.id.clone()))
                .ok_or("Choose a model for this connection")?
        }
    };
    if model.len() > 200 || model.chars().any(|c| c.is_control()) {
        return Err("Invalid model name".into());
    }
    let effort = effort.filter(|e| !e.is_empty()).map(str::to_owned);
    let mut thinking = None;
    if let Some(effort) = effort.as_deref() {
        if !matches!(
            effort,
            "none" | "minimal" | "low" | "medium" | "high" | "xhigh" | "max"
        ) {
            return Err("Choose an available thinking level.".into());
        }
        if provider == ApiProvider::Google {
            thinking = thinking::google_config(&model, effort)?;
        } else if provider == ApiProvider::Anthropic {
            let catalog = discover_connection(provider.connection(), settings, false).await?;
            let metadata = catalog
                .models
                .iter()
                .find(|m| m.id == model)
                .ok_or("Choose a discovered model to configure thinking")?;
            if capabilities::effort(metadata, effort) != capabilities::Support::Supported {
                return Err("Choose a thinking level listed for this model.".into());
            }
            if capabilities::feature(metadata, "adaptive_thinking")
                == capabilities::Support::Supported
            {
                thinking = Some(json!({"type":"adaptive"}));
            }
        }
    }
    let (endpoint, key, local) = if provider == ApiProvider::Local {
        let measured_as = app_routes::measured_as(settings, &model);
        let (settings, name) = app_routes::route(settings, &model).await?;
        let mut local = LocalServer::inspect(&settings, name).await;
        local.measured_as = measured_as;
        let endpoint = local.chat_url(&settings.local_base_url);
        (endpoint, settings.local_api_key.clone(), local)
    } else {
        let key = provider.key(settings)?.to_owned();
        (
            provider.endpoint(settings, &model)?,
            key,
            Default::default(),
        )
    };
    Ok(ApiConnection {
        provider,
        endpoint,
        key,
        model,
        effort,
        thinking,
        local,
    })
}
