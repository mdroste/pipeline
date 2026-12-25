//! What the app itself knows about models: which one fills each tier, prices, and
//! which are retired.
use super::cache::now_iso;
use super::types::{ModelCatalog, ModelRole};
use super::{pricing, tiers};
use crate::connections::models::ModelCatalogEntry;
use serde::Deserialize;
use std::collections::HashMap;

const BUNDLED_POLICY: &str = include_str!("../../model-policy.json");

#[derive(Debug, Clone, Deserialize, Default)]
pub(super) struct Policy {
    pub(super) schema_version: u32,
    #[serde(default)]
    pub(super) updated_at: String,
    #[serde(default)]
    pub(super) transports: HashMap<String, TransportPolicy>,
    #[serde(default)]
    pub(super) prices: Vec<pricing::PriceEntry>,
}

#[derive(Debug, Clone, Deserialize, Default)]
pub(super) struct TransportPolicy {
    /// Tiers filled by the newest listed model that fits a name pattern.
    #[serde(default)]
    pub(super) newest: HashMap<String, String>,
    /// Tiers pinned to one model or CLI alias.
    #[serde(default)]
    pub(super) roles: HashMap<String, String>,
    #[serde(default)]
    pub(super) models: Vec<PolicyModel>,
}

#[derive(Debug, Clone, Deserialize, Default)]
pub(super) struct PolicyModel {
    pub(super) id: String,
    #[serde(default)]
    deprecated: bool,
    #[serde(default)]
    replacement: Option<String>,
}

pub(super) fn bundled_policy() -> Policy {
    let policy = serde_json::from_str::<Policy>(BUNDLED_POLICY).unwrap_or_default();
    if policy.schema_version == 1 {
        policy
    } else {
        Policy::default()
    }
}

pub(super) fn bundled_policy_fingerprint() -> String {
    crate::sha256::hex(BUNDLED_POLICY.as_bytes())
}

pub(super) fn policy_for<'a>(
    policy: &'a Policy,
    provider: &str,
    transport: &str,
) -> Option<&'a TransportPolicy> {
    policy.transports.get(&format!("{provider}:{transport}"))
}

pub(super) fn display_name(id: &str) -> String {
    id.replace('-', " ")
        .split_whitespace()
        .map(|part| {
            let mut chars = part.chars();
            chars
                .next()
                .map(|first| first.to_uppercase().collect::<String>() + chars.as_str())
                .unwrap_or_default()
        })
        .collect::<Vec<_>>()
        .join(" ")
}

pub(super) fn entry(id: impl Into<String>) -> ModelCatalogEntry {
    let id = id.into();
    ModelCatalogEntry {
        display_name: display_name(&id),
        id,
        ..Default::default()
    }
}

pub(super) fn infer_roles(provider: &str, models: &[ModelCatalogEntry]) -> Vec<ModelRole> {
    let stable = |id: &str| {
        let s = id.to_ascii_lowercase();
        !s.contains("preview") && !s.contains("experimental") && !s.contains("-exp")
    };
    let pick = |needles: &[&str]| {
        models
            .iter()
            .find(|m| {
                stable(&m.id)
                    && needles
                        .iter()
                        .all(|n| m.id.to_ascii_lowercase().contains(n))
            })
            .or_else(|| {
                models.iter().find(|m| {
                    needles
                        .iter()
                        .all(|n| m.id.to_ascii_lowercase().contains(n))
                })
            })
            .map(|m| m.id.clone())
    };
    let mut roles = Vec::new();
    let mut add = |id: &str, label: &str, description: &str, model: Option<String>| {
        if let Some(model) = model {
            roles.push(ModelRole {
                id: id.into(),
                label: label.into(),
                description: description.into(),
                model,
            });
        }
    };
    match provider {
        "claude" => {
            add(
                "quality",
                "Quality",
                "Best available quality tier",
                pick(&["opus"]),
            );
            add(
                "balanced",
                "Balanced",
                "Default balance of quality and speed",
                pick(&["sonnet"]),
            );
            add("fast", "Fast", "Lowest-latency tier", pick(&["haiku"]));
        }
        "antigravity" => {
            add(
                "quality",
                "Quality",
                "Best available quality tier",
                pick(&["pro"]),
            );
            add(
                "balanced",
                "Balanced",
                "Default balance of quality and speed",
                pick(&["flash"]).filter(|m| !m.contains("lite")),
            );
            add(
                "fast",
                "Fast",
                "Lowest-latency tier",
                pick(&["flash", "lite"]),
            );
        }
        "codex" => {
            let small = |m: &&ModelCatalogEntry| {
                ["mini", "nano", "luna"]
                    .iter()
                    .any(|word| m.id.contains(word))
            };
            let quality = models.iter().find(|m| !small(m)).map(|m| m.id.clone());
            let fast = models.iter().find(small).map(|m| m.id.clone());
            add(
                "quality",
                "Quality",
                "Best available quality tier",
                quality.clone(),
            );
            add(
                "balanced",
                "Balanced",
                "Provider-recommended general model",
                quality,
            );
            add("fast", "Fast", "Lower-latency model", fast);
        }
        _ => {}
    }
    roles
}

pub(super) fn apply_policy(catalog: &mut ModelCatalog, policy: &Policy) {
    if catalog.source_version.is_empty() {
        catalog.source_version = policy.updated_at.clone();
    }
    let Some(transport_policy) = policy_for(policy, &catalog.provider, &catalog.transport) else {
        return;
    };
    for model in &mut catalog.models {
        if let Some(meta) = transport_policy.models.iter().find(|m| m.id == model.id) {
            model.deprecated = meta.deprecated;
            model.replacement.clone_from(&meta.replacement);
        }
        if catalog.transport == "api" {
            let price = pricing::list_price(&model.id, 0);
            model.input_price_per_million = price.map(|price| price.input);
            model.output_price_per_million = price.map(|price| price.output);
        }
    }
    if catalog.roles.is_empty() {
        catalog.roles = infer_roles(&catalog.provider, &catalog.models);
    }
    let pinned = transport_policy
        .roles
        .iter()
        .filter(|(_, model)| {
            catalog.models.is_empty()
                || catalog.models.iter().any(|m| m.id == **model)
                || catalog.transport == "cli"
        })
        .map(|(id, model)| (id, model.clone()));
    let newest = transport_policy
        .newest
        .iter()
        .filter_map(|(id, pattern)| Some((id, tiers::newest(pattern, &catalog.models)?)));
    let filled: Vec<_> = pinned.chain(newest).collect();
    for (id, model) in filled {
        let role = ModelRole {
            id: id.clone(),
            label: display_name(id),
            description: format!("Provider {id} tier"),
            model,
        };
        if let Some(existing) = catalog.roles.iter_mut().find(|role| role.id == *id) {
            *existing = role;
        } else {
            catalog.roles.push(role);
        }
    }
    if catalog.recommended_model.is_none() {
        catalog.recommended_model = catalog
            .roles
            .iter()
            .find(|r| r.id == "balanced")
            .map(|r| r.model.clone())
            .or_else(|| catalog.default_model.clone())
            .or_else(|| catalog.models.first().map(|m| m.id.clone()));
    }
}

pub(super) fn base_catalog(provider: &str, transport: &str, source: &str) -> ModelCatalog {
    ModelCatalog {
        provider: provider.into(),
        transport: transport.into(),
        source: source.into(),
        fetched_at: now_iso(),
        ..Default::default()
    }
}
