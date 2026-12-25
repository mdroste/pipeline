//! Durable, local task orchestration. Product runtimes retain their ownership.
//!
//! `owner.lock` lets one Pipeline process run tasks; a second instance gets an
//! error instead of a shared store. The coordinator saves before it dispatches
//! and advances only after an action's response is journaled. An interrupted
//! action is marked uncertain and never replayed. Conversations and Reviews are
//! reached only through `adapters`, which pin profiles at preparation and resolve
//! Review credentials at dispatch. A failure that provably did nothing is tried
//! again on its own (`coordinator/retries.rs`). At most four leaf actions run at once, with
//! one Review run and one step in each conversation.
pub(crate) mod adapters;
mod allowance;
pub(crate) mod background;
pub(crate) mod claims;
pub mod commands;
pub mod coordinator;
pub mod definition;
pub mod discovery;
pub(crate) mod durable;
mod folder_watch;
pub mod input_files;
pub(crate) mod managed;
pub mod missions;
pub mod project_events;
pub mod state;
pub(crate) mod store;
pub mod triggers;

pub use coordinator::{background_enabled, running_count, shutdown, start_if_present, Coordinator};
pub(crate) use coordinator::{manager, window_listening};
pub(crate) use definition::APPROVE_CHECK;
#[cfg(test)]
use serde_json::Value;
#[cfg(test)]
use state::{Advance, Receipt};
use store::*;

#[cfg(test)]
pub(crate) mod tests;
