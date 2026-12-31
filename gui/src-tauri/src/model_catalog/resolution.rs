//! Settles a saved choice on one model. It asks each provider for its list once,
//! however many callers wait for it.
use super::cache::{
    cache_path, catalog_credential_fingerprint, now_epoch, read_cache, write_json_atomic,
    CacheEnvelope, CACHE_SCHEMA_VERSION, CACHE_TTL,
};
use super::discovery::cli_catalog;
use super::listing::api_catalog;
use super::policy::{
    apply_policy, base_catalog, bundled_policy, bundled_policy_fingerprint, entry, policy_for,
    Policy,
};
use super::types::{ModelCatalog, ResolvedModel};
use crate::connections::models::ModelCatalogEntry;
use crate::settings::{ModelSelection, Settings};
use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

const MAX_DISCOVERY_FLIGHTS: usize = 64;
const DISCOVERY_FLIGHT_TTL: Duration = Duration::from_secs(15 * 60);

/// A non-secret identity for one discovery context. Credentials and endpoints
/// are reduced to one-way fingerprints before they can reach this process-wide
/// registry, so the registry can neither retain nor accidentally log secrets.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(super) struct DiscoveryKey {
    pub(super) provider: String,
    pub(super) transport: String,
    pub(super) endpoint_fingerprint: String,
    pub(super) credential_fingerprint: String,
    pub(super) catalog_revision: String,
}

struct DiscoveryFlight {
    result: Mutex<Option<Result<ModelCatalog, String>>>,
    completed: tokio::sync::Notify,
    started_at: std::time::Instant,
}

static DISCOVERY_FLIGHTS: OnceLock<Mutex<HashMap<DiscoveryKey, Arc<DiscoveryFlight>>>> =
    OnceLock::new();

fn fingerprint_discovery_value(domain: &[u8], value: &str) -> String {
    let mut digest = crate::sha256::Hasher::new();
    digest.update(domain);
    digest.update(b"\0");
    digest.update(value.as_bytes());
    digest.hex()
}

fn normalized_discovery_endpoint(provider: &str, transport: &str, settings: &Settings) -> String {
    if provider == "codex" && transport == "cli" {
        return format!("codex:cli:{}", settings.codex_backend);
    }
    if provider != "local" {
        return format!("{provider}:{transport}:provider-default");
    }
    let raw = settings.local_base_url.trim().trim_end_matches('/');
    reqwest::Url::parse(raw)
        .map(|mut url| {
            url.set_fragment(None);
            let scheme = url.scheme().to_ascii_lowercase();
            let host = url.host_str().unwrap_or_default().to_ascii_lowercase();
            let port = url
                .port()
                .map(|value| format!(":{value}"))
                .unwrap_or_default();
            let path = url.path().trim_end_matches('/');
            format!("{scheme}://{host}{port}{path}")
        })
        .unwrap_or_else(|_| raw.to_ascii_lowercase())
}

pub(super) fn discovery_key(provider: &str, transport: &str, settings: &Settings) -> DiscoveryKey {
    let endpoint = normalized_discovery_endpoint(provider, transport, settings);
    DiscoveryKey {
        provider: provider.to_string(),
        transport: transport.to_string(),
        endpoint_fingerprint: fingerprint_discovery_value(
            b"pipeline discovery endpoint v1",
            &endpoint,
        ),
        credential_fingerprint: catalog_credential_fingerprint(provider, transport, settings),
        catalog_revision: format!("{}:{}", CACHE_SCHEMA_VERSION, bundled_policy_fingerprint()),
    }
}

/// How long a completed installed-CLI catalog is reused. Probing the Claude
/// CLI starts three processes, and every pass, step and merge resolves its
/// model, so without reuse a Review would probe before each call.
const CLI_CATALOG_REUSE: Duration = Duration::from_secs(5 * 60);

/// Completed flights stay registered only when worth reusing: a fresh
/// installed-CLI catalog, not an error or a stale fallback.
fn reusable(key: &DiscoveryKey, result: &Result<ModelCatalog, String>) -> bool {
    key.transport == "cli" && result.as_ref().is_ok_and(|catalog| !catalog.stale)
}

fn flight_live(flight: &DiscoveryFlight) -> bool {
    let completed = flight.result.lock().map_or(true, |slot| slot.is_some());
    let limit = if completed {
        CLI_CATALOG_REUSE
    } else {
        DISCOVERY_FLIGHT_TTL
    };
    flight.started_at.elapsed() < limit
}

/// An explicit refresh must probe again rather than reuse a completed flight.
/// A probe still running is fresh enough to join.
pub(super) fn forget_completed_flight(key: &DiscoveryKey) {
    if let Some(registry) = DISCOVERY_FLIGHTS.get() {
        if let Ok(mut flights) = registry.lock() {
            if flights
                .get(key)
                .is_some_and(|flight| flight.result.lock().map_or(true, |slot| slot.is_some()))
            {
                flights.remove(key);
            }
        }
    }
}

pub(super) async fn single_flight_discovery<F, Fut>(
    key: DiscoveryKey,
    operation: F,
) -> Result<ModelCatalog, String>
where
    F: FnOnce() -> Fut + Send + 'static,
    Fut: std::future::Future<Output = Result<ModelCatalog, String>> + Send + 'static,
{
    let registry = DISCOVERY_FLIGHTS.get_or_init(|| Mutex::new(HashMap::new()));
    let (flight, leader) = {
        let mut flights = registry
            .lock()
            .map_err(|_| "Model discovery coordination is unavailable".to_string())?;
        flights.retain(|_, flight| flight_live(flight));
        if let Some(flight) = flights.get(&key) {
            (Arc::clone(flight), false)
        } else {
            if flights.len() >= MAX_DISCOVERY_FLIGHTS {
                return Err(format!(
                    "Too many distinct model catalogs are being discovered at once (limit {MAX_DISCOVERY_FLIGHTS})"
                ));
            }
            let flight = Arc::new(DiscoveryFlight {
                result: Mutex::new(None),
                completed: tokio::sync::Notify::new(),
                started_at: std::time::Instant::now(),
            });
            flights.insert(key.clone(), Arc::clone(&flight));
            (flight, true)
        }
    };

    if leader {
        let coordinated_flight = Arc::clone(&flight);
        let completed_key = key.clone();
        tokio::spawn(async move {
            // Run the fallible operation in its own task so even a panic or a
            // cancelled initiating caller releases every follower.
            let result = match tokio::spawn(operation()).await {
                Ok(result) => result,
                Err(error) => Err(format!("Model discovery task failed: {error}")),
            };
            let keep = reusable(&completed_key, &result);
            if let Ok(mut slot) = coordinated_flight.result.lock() {
                *slot = Some(result);
            }
            if let Some(registry) = DISCOVERY_FLIGHTS.get() {
                if let Ok(mut flights) = registry.lock() {
                    if !keep
                        && flights
                            .get(&completed_key)
                            .is_some_and(|current| Arc::ptr_eq(current, &coordinated_flight))
                    {
                        flights.remove(&completed_key);
                    }
                }
            }
            coordinated_flight.completed.notify_waiters();
        });
    }

    loop {
        // Register before checking the slot to avoid missing the notification
        // between a check and the await.
        let notified = flight.completed.notified();
        let result = flight
            .result
            .lock()
            .map_err(|_| "Model discovery coordination is unavailable".to_string())?
            .clone();
        if let Some(result) = result {
            return result;
        }
        let Some(remaining) = DISCOVERY_FLIGHT_TTL.checked_sub(flight.started_at.elapsed()) else {
            if let Ok(mut flights) = registry.lock() {
                if flights
                    .get(&key)
                    .is_some_and(|current| Arc::ptr_eq(current, &flight))
                {
                    flights.remove(&key);
                }
            }
            return Err("Model discovery coordination expired; try again".to_string());
        };
        if tokio::time::timeout(remaining, notified).await.is_err() {
            if let Ok(mut flights) = registry.lock() {
                if flights
                    .get(&key)
                    .is_some_and(|current| Arc::ptr_eq(current, &flight))
                {
                    flights.remove(&key);
                }
            }
            return Err("Model discovery coordination expired; try again".to_string());
        }
    }
}

pub async fn discover(
    provider: &str,
    settings: &Settings,
    refresh: bool,
) -> Result<ModelCatalog, String> {
    let connection = crate::connections::ConnectionId::for_review(provider, settings)?;
    discover_connection(connection, settings, refresh).await
}

pub async fn discover_connection(
    connection: crate::connections::ConnectionId,
    settings: &Settings,
    refresh: bool,
) -> Result<ModelCatalog, String> {
    let provider = connection.catalog_provider();
    let transport = connection.legacy_transport();
    // API credentials have a stable, non-secret fingerprint. CLI account
    // identity does not, so never reuse an installed-CLI catalog across calls:
    // the user may have switched accounts since it was written.
    let cacheable = provider != "local" && transport == "api";
    if !refresh && cacheable {
        if let Some(cache) = read_cache(provider, transport, settings) {
            // Builds before Claude Agent SDK discovery cached only the three
            // policy roles and an empty model list. Refresh those legacy
            // envelopes immediately after upgrading instead of preserving
            // them for the remainder of the 24-hour TTL.
            let legacy_claude_cli_cache = provider == "claude"
                && transport == "cli"
                && cache.catalog.source == "installed_cli"
                && cache.catalog.models.is_empty();
            if !legacy_claude_cli_cache
                && now_epoch().saturating_sub(cache.saved_at) < CACHE_TTL.as_secs()
            {
                return Ok(cache.catalog);
            }
        }
    }
    let mut key = discovery_key(provider, transport, settings);
    // Never coalesce subscription and Console account probes.
    if connection == crate::connections::ConnectionId::ClaudeCodeApi {
        key.credential_fingerprint.push_str("-claude-code-api");
    }
    if refresh {
        forget_completed_flight(&key);
    }
    let settings = settings.clone();
    single_flight_discovery(key, move || async move {
        discover_uncached(connection, &settings).await
    })
    .await
}

async fn discover_uncached(
    connection: crate::connections::ConnectionId,
    settings: &Settings,
) -> Result<ModelCatalog, String> {
    let provider = connection.catalog_provider();
    let transport = connection.legacy_transport();
    let cacheable = provider != "local" && transport == "api";
    let policy = bundled_policy();
    let live = if connection.transport(settings) == crate::connections::Transport::CodexAppServer {
        super::chatgpt::chatgpt_catalog().await
    } else if transport == "cli" {
        let mode = if connection == crate::connections::ConnectionId::ClaudeCodeApi {
            crate::agent_runtime::claude::AuthMode::Api
        } else {
            crate::agent_runtime::claude::AuthMode::Subscription
        };
        cli_catalog(provider, mode).await
    } else {
        api_catalog(provider, settings).await
    };
    match live {
        Ok(mut catalog) => {
            apply_policy(&mut catalog, &policy);
            // CLI Automatic sends no model, so this is the only advance word
            // on which model the CLI will pick. Keep it for console labels.
            if transport == "cli" {
                if let Some(model) = catalog.default_model.as_deref() {
                    super::remember_cli_default(provider, model);
                }
            }
            let envelope = CacheEnvelope {
                schema_version: CACHE_SCHEMA_VERSION,
                policy_fingerprint: bundled_policy_fingerprint(),
                credential_fingerprint: catalog_credential_fingerprint(
                    provider, transport, settings,
                ),
                saved_at: now_epoch(),
                catalog: catalog.clone(),
            };
            if cacheable {
                let _ = write_json_atomic(&cache_path(provider, transport)?, &envelope);
            }
            Ok(catalog)
        }
        Err(error) => {
            if cacheable {
                if let Some(mut cache) = read_cache(provider, transport, settings) {
                    cache.catalog.stale = true;
                    cache.catalog.warning = Some(format!(
                        "Could not refresh the model list, so Pipeline is using the last saved one. {error}"
                    ));
                    return Ok(cache.catalog);
                }
            }
            let mut catalog = base_catalog(provider, transport, "bundled_policy");
            catalog.stale = true;
            catalog.warning = Some(format!(
                "Could not load the model list. Provider default still works. {error}"
            ));
            catalog.models = bundled_models(&policy, provider, transport);
            apply_policy(&mut catalog, &policy);
            Ok(catalog)
        }
    }
}

pub async fn resolve(
    provider: &str,
    settings: &Settings,
    step_selection: Option<&ModelSelection>,
) -> Result<ResolvedModel, String> {
    let provider = if provider.is_empty() {
        "claude"
    } else {
        provider
    };
    let transport = settings.model_transport(provider).to_string();
    if transport == "api" {
        let key_present = match provider {
            "claude" => !settings.anthropic_api_key.trim().is_empty(),
            "codex" => !settings.openai_api_key.trim().is_empty(),
            "antigravity" => !settings.google_api_key.trim().is_empty(),
            "local" => true,
            _ => false,
        };
        if !key_present {
            // Antigravity has no subscription alternative to point at.
            let remedy = if provider == "antigravity" {
                "Add the key in Settings → Models."
            } else {
                "Add the key in Settings → Models or choose the plan connection there."
            };
            return Err(format!(
                "{provider} API mode is selected, but its API key is missing. {remedy}"
            ));
        }
    }
    let selection = step_selection
        .cloned()
        .unwrap_or_else(|| settings.model_selection(provider));

    // CLI Automatic is deliberately zero-probe at run time: omitting the flag
    // lets the installed CLI choose whatever that installation supports.
    if transport == "cli" && selection == ModelSelection::Automatic {
        return Ok(ResolvedModel {
            connection: crate::connections::ConnectionId::for_review(provider, settings).ok(),
            selection,
            command_model: None,
            resolved_model: "Provider default".to_string(),
            transport,
            source: "provider_default".to_string(),
            catalog_updated_at: String::new(),
            supported_efforts: Vec::new(),
        });
    }

    // A model of an app found on this computer is looked up there.
    let saved = match &selection {
        ModelSelection::Pinned { model } if provider == "local" => model.as_str(),
        _ => "",
    };
    let (app, _) = crate::local_models::app_routes::split(saved);
    let (settings, _) = crate::local_models::app_routes::route(settings, saved).await?;
    let settings = settings.as_ref();
    let catalog = discover(provider, settings, false).await?;
    let command_model = match &selection {
        ModelSelection::Automatic => catalog
            .recommended_model
            .clone()
            .or_else(|| catalog.default_model.clone())
            .or_else(|| catalog.models.first().map(|m| m.id.clone())),
        ModelSelection::Role { role } => {
            let normalized = match (provider, role.as_str()) {
                ("claude", "sonnet") => "balanced",
                ("claude", "opus" | "fable") => "quality",
                ("claude", "haiku") => "fast",
                _ => role,
            };
            catalog
                .roles
                .iter()
                .find(|r| r.id == normalized || r.model == *role)
                .map(|r| r.model.clone())
        }
        ModelSelection::Pinned { model } => {
            let model = match provider {
                "local" => crate::local_models::app_routes::split(model).1,
                _ => model,
            };
            // Ollama lists `qwen3.6` as `qwen3.6:latest` and takes either.
            let tagged = format!("{model}:latest");
            let listed = |name: &str| catalog.models.iter().any(|m| m.id == name);
            let model = if provider == "local" && !listed(model) && listed(&tagged) {
                tagged.as_str()
            } else {
                model
            };
            if !catalog.stale && !catalog.models.is_empty() && !listed(model) {
                return Err(format!("Pinned model '{model}' is not available for {provider} {}. Choose another model or Automatic.", catalog.transport));
            }
            Some(model.to_owned())
        }
    };
    let command_model = command_model.ok_or_else(|| {
        format!(
            "Could not resolve {} for {provider} {}",
            selection.label(),
            catalog.transport
        )
    })?;
    let supported_efforts = catalog
        .models
        .iter()
        .find(|m| m.id == command_model)
        .map(|m| m.supported_efforts.clone())
        .unwrap_or_default();
    let command_model = app.map_or(command_model.clone(), |app| app.qualified(&command_model));
    Ok(ResolvedModel {
        connection: crate::connections::ConnectionId::for_review(provider, settings).ok(),
        selection,
        resolved_model: command_model.clone(),
        command_model: Some(command_model),
        transport: catalog.transport,
        source: catalog.source,
        catalog_updated_at: catalog.fetched_at,
        supported_efforts,
    })
}

/// The models bundled for use when a provider's list can't be loaded.
fn bundled_models(policy: &Policy, provider: &str, transport: &str) -> Vec<ModelCatalogEntry> {
    policy_for(policy, provider, transport)
        .into_iter()
        .flat_map(|transport| &transport.models)
        .map(|model| entry(&model.id))
        .collect()
}

/// The API model that fills `role` when nothing resolved one from the
/// provider's own list.
pub(crate) fn bundled_model(provider: &str, role: &str) -> String {
    let policy = bundled_policy();
    let mut catalog = base_catalog(provider, "api", "bundled_policy");
    catalog.models = bundled_models(&policy, provider, "api");
    apply_policy(&mut catalog, &policy);
    catalog
        .roles
        .into_iter()
        .find(|filled| filled.id == role)
        .map(|filled| filled.model)
        .unwrap_or_default()
}

/// The newest listed model of OpenAI's fast family, for small side work.
pub(crate) fn fastest_openai<'a>(listed: impl Iterator<Item = &'a str>) -> Option<String> {
    let policy = bundled_policy();
    let pattern = policy_for(&policy, "codex", "api")?.newest.get("fast")?;
    let models: Vec<_> = listed.map(entry).collect();
    super::tiers::newest(pattern, &models)
}

/// `fastest_openai` for a caller that hands over the names it holds.
pub(crate) fn fastest_openai_listed(listed: &[&str]) -> Option<String> {
    fastest_openai(listed.iter().copied())
}

/// The model that runs small side work, such as a web search, on an OpenAI key:
/// the newest fast one the key lists, or the one this app shipped with.
pub(crate) async fn openai_side_model(settings: &Settings) -> String {
    let listed = discover_connection(crate::connections::ConnectionId::OpenAiApi, settings, false)
        .await
        .ok();
    listed
        .and_then(|catalog| fastest_openai(catalog.models.iter().map(|model| model.id.as_str())))
        .unwrap_or_else(|| bundled_model("codex", "fast"))
}
