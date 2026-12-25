//! The records of a model list, as the app and saved results hold them.
use crate::connections::models::ModelCatalogEntry;
use crate::settings::ModelSelection;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct ModelRole {
    pub id: String,
    pub label: String,
    pub description: String,
    pub model: String,
}

/// The models one provider lists, with the tiers they fill. What a conversation offers
/// is `connections::models::ModelCatalog`.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct ModelCatalog {
    pub provider: String,
    pub transport: String,
    pub source: String,
    pub source_version: String,
    pub fetched_at: String,
    #[serde(default)]
    pub stale: bool,
    #[serde(default)]
    pub warning: Option<String>,
    #[serde(default)]
    pub default_model: Option<String>,
    #[serde(default)]
    pub recommended_model: Option<String>,
    #[serde(default)]
    pub models: Vec<ModelCatalogEntry>,
    #[serde(default)]
    pub roles: Vec<ModelRole>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ResolvedModel {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub connection: Option<crate::connections::ConnectionId>,
    pub selection: ModelSelection,
    /// Omitted for CLI Automatic, preserving the CLI's own default selection.
    pub command_model: Option<String>,
    pub resolved_model: String,
    pub transport: String,
    pub source: String,
    pub catalog_updated_at: String,
    #[serde(default)]
    pub supported_efforts: Vec<String>,
}
