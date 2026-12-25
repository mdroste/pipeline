//! Runs the workflow of a review. `executor` follows the steps, and every model call
//! goes through `call`.

pub mod analyzers;
pub mod api_anthropic;
pub mod api_common;
pub mod api_google;
pub mod api_local;
pub mod api_openai;
pub(crate) mod author_note;
pub mod budget;
pub(crate) mod call;
pub mod claude;
pub(crate) mod cli_paths;
mod cli_process;
mod cli_session;
pub mod codex;
pub mod codex_server;
pub mod conditions;
pub mod context_cache;
pub(crate) mod correction;
pub(crate) mod editorial;
pub mod executor;
pub mod extract;
pub mod glob;
pub mod logging;
pub mod merge;
pub mod orient;
mod provenance;
pub(crate) mod provider_error;
pub mod providers;
pub mod reconcile;
pub(crate) mod request;
pub(crate) mod response_journal;
mod review_context;
pub(crate) mod step_outputs;
pub mod structured;
pub(crate) mod style_examples;
pub(crate) mod unit_files;
