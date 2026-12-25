//! App-owned research workspace services.
//!
//! Workspace is deliberately separate from the deterministic Pipeline/Review
//! run engine. `workbench` remains the internal compatibility namespace. The
//! service owns its identities, conversations, store, runtime, and cancellation.

pub(crate) mod api;
pub(crate) mod capabilities;
pub(crate) mod chat_approval;
pub(crate) mod claude;
pub mod codex;
pub mod commands;
pub(crate) mod conversation_tools;
pub(crate) mod discovery;
pub mod error;
pub(crate) mod history;
pub(crate) mod host_requests;
pub(crate) mod idea_agents;
pub(crate) mod ids;
mod live_events;
pub(crate) mod missions;
pub mod project;
mod recall;
pub mod release;
pub mod research;
pub(crate) mod second;
pub(crate) mod shell;
pub mod store;
pub(crate) mod sync;
pub(crate) mod tasks;
pub(crate) mod timing;
pub mod titles;
mod transcript_text;
mod turn_loop;
#[cfg(target_os = "macos")]
pub(crate) mod voice;
pub(crate) mod web;

pub mod acquisition;
pub mod data;
pub mod desk;
pub mod digest;
pub mod search;

pub(crate) mod followups;
pub(crate) mod startup;

pub(crate) mod runtime;
pub(crate) mod runtime_kind;
#[cfg(test)]
mod test_fixture;
