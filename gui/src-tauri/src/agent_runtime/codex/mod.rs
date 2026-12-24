//! Shared Codex protocol; runtime and storage ownership belong to callers.
pub(crate) mod account;
pub(crate) mod chatgpt;
pub(crate) mod compatibility;
pub(crate) mod invocation;
pub(crate) mod process;
#[cfg(test)]
pub(crate) mod simulator;
pub(crate) mod thread_events;
pub(crate) mod transport;
pub(crate) mod wire;
pub use account::*;
pub(crate) use transport::CHATGPT_UNREACHABLE;
pub use transport::{
    AppServerClient, PlacedRequest, RequestError, ServerRequestSink, DEFAULT_REQUEST_TIMEOUT,
};
pub use wire::{InitializeResult, NormalizedEvent};
pub(crate) mod session;
mod tool_reply;
pub(crate) mod turn_error;
