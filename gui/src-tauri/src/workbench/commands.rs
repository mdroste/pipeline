//! The commands the interface calls for everything in Workspace. Each file holds
//! one subject's handlers; they check, hold turns where needed, and pass the
//! work on.

mod active_turn;
pub(crate) mod activity;
pub(crate) mod codex;
mod conversation_files;
mod desk;
mod execution;
mod folders;
pub(crate) mod followups;
mod message_search;
mod passage_review;
mod project;
mod project_files;
mod project_integrations;
mod research;
mod review_edits;
mod sessions;
mod studio;
mod style;
mod sync;
mod tasks;
mod titles;
mod version_control;
mod workspaces;

pub use active_turn::*;
pub use codex::*;
pub use conversation_files::*;
pub use desk::*;
pub use execution::*;
pub use folders::*;
pub use message_search::*;
pub use passage_review::*;
pub use project::*;
pub use project_files::*;
pub use project_integrations::*;
pub use research::*;
pub use review_edits::*;
pub use sessions::*;
pub use studio::*;
pub use style::*;
pub use sync::*;
pub(crate) use tasks::deliver_task;
pub use titles::*;
pub use version_control::*;
pub use workspaces::*;

use super::store::{run_store, run_store_exclusive, WorkbenchError, WorkbenchResult};
use super::transcript_text::transcript_text;
use crate::workbench::runtime::{
    conversation_files_scope, hold_turns, hold_turns_or, run_storage_maintenance, ActiveTurn,
    RuntimeCommandError, SendTurnRequest, SendTurnResult, TurnHold, TurnScope,
};
use sessions::conversation_turn_hold;
