//! How reviews reach Codex on a subscription. No Workspace state is used here.
//! `codex.rs` is the older way, with one process for each call.
//!
//! The App Server process starts lazily and serves every run, so calls never
//! compete for one credential home. It stops after five minutes without use and
//! the next call starts it again. If it closes during a review, the next call
//! replaces it, but never while a call or its cleanup still holds the old one.
//! Threads kept for later calls end with it and are loaded again.
//! Each call submits exactly one turn on a thread of its own, unless it corrects
//! a rejected answer: then it continues the finished thread that wrote the answer
//! (`attempt.rs`). Reviewers who start from the same material fork the thread that
//! loaded it (`shared.rs`). The server receives no research roots: file authority
//! sits in the host tool handlers, and the permission profile denies native writes
//! and command networking. State lives under ~/.pipeline/providers/workflows/,
//! owned through `runtime.lock`.

mod attempt;
pub mod connection;
mod invocation;
mod journal;
pub mod probe;
mod rounds;
mod shared;
mod threads;
mod tools;
mod turn_events;
mod web;

pub(crate) use attempt::KeptThread;
pub use connection::{shutdown, workflow_codex_connection_status};
pub use invocation::call_codex;
pub(crate) use invocation::TIMED_OUT;
pub(crate) use shared::SharedThreads;

#[cfg(test)]
mod correction_tests;
#[cfg(test)]
mod scripted_tests;
#[cfg(test)]
mod shared_tests;
#[cfg(test)]
mod tests;
