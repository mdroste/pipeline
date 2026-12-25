//! Thin asynchronous Tauri facade for the blocking Workbench research store.

use super::store::{WorkbenchError, WorkbenchResult};

#[cfg(test)]
use serde_json::json;
use serde_json::Value;
#[cfg(test)]
use std::collections::HashMap;
#[cfg(test)]
use std::sync::Arc;
#[cfg(test)]
use std::sync::Mutex as StdMutex;
use tauri_plugin_shell::ShellExt;

mod active_turn;
pub(crate) mod activity;
pub(crate) mod codex;
mod desk;
mod folders;
pub(crate) mod followups;
mod message_search;
mod project;
mod project_integrations;
mod research;
mod sessions;
mod style;
mod sync;
mod tasks;
mod titles;
mod version_control;
mod workspaces;

#[cfg(test)]
#[path = "commands/tests.rs"]
mod tests;

#[cfg(test)]
use crate::agent_runtime::codex::is_safe_auth_url;
#[cfg(test)]
use crate::workbench::runtime::codex::validate_pending_request;
#[cfg(test)]
use crate::workbench::runtime::codex::validate_server_response;

use super::transcript_text::transcript_text;
pub use active_turn::*;
pub use codex::*;
pub use desk::*;
pub use message_search::*;
pub use project::*;
pub use project_integrations::*;
pub use research::*;
pub use version_control::*;

use sessions::conversation_turn_hold;
#[cfg(test)]
use sessions::default_session_overrides;
pub use sessions::*;
pub use style::*;
mod passage_review;
pub use passage_review::*;
mod review_edits;
pub use folders::*;
pub use review_edits::*;
pub use sync::*;
pub(crate) use tasks::deliver_task;
pub use titles::*;
pub use workspaces::*;

#[cfg(test)]
use crate::workbench::runtime::{
    admit_turn, begin_turn_setup, bind_turn_project, clear_sent_draft, clear_sent_draft_with,
    complete_active_turn, conversation_available, finish_local_turn, finish_turn_setup,
    storage_turn_hold, turns, with_turn, Busy, ResolveServerRequest, TurnOrigin,
};
use crate::workbench::runtime::{
    conversation_files_scope, hold_turns, hold_turns_or, run_storage_maintenance, ActiveTurn,
    RuntimeCommandError, SendTurnRequest, SendTurnResult, TurnHold, TurnScope,
};
use crate::workbench::store::{run_store, run_store_exclusive};
#[cfg(test)]
use crate::workbench::store::{run_store_owned, DATABASE_GATE, DATABASE_WORKER_LIMIT};

#[cfg(test)]
use crate::workbench::runtime::turn_has_live_owner;
