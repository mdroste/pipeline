//! Dynamic provider model discovery and durable selection resolution.
//!
//! Availability comes from the installed CLI or authenticated API. The tiers,
//! prices, and deprecation policy are bundled with the signed application. A
//! provider's list can move a tier only to a later version of the same family
//! (see `tiers`), so other remote content cannot change model selection.

mod cache;
mod chatgpt;
mod choice;
mod connection;
mod discovery;
pub(crate) mod effort;
mod listing;
mod local;
pub mod local_check;
mod policy;
mod pricing;
mod resolution;
mod tiers;
mod types;

pub use crate::connections::models::ModelCatalogEntry;

pub use types::{ModelCatalog, ResolvedModel};

pub use choice::{
    cli_default_model, describe_resolution, model_chooser, recorded_effort_label,
    recorded_model_label, remember_cli_default,
};
pub use connection::api_connection;
pub(crate) use discovery::rpc_exchange;
pub use local::choices;
pub(crate) use pricing::{list_price, ListPrice};
pub(crate) use resolution::{bundled_model, fastest_openai_listed, openai_side_model};
pub use resolution::{discover_connection, resolve};

#[cfg(test)]
mod tests;
