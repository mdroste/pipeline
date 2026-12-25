//! Conversation runtime services below the Tauri facade.
//! Turns owns one slot for each conversation; admission reports the running
//! turns; storage holds them all for maintenance; codex owns submission and event
//! reconciliation; local_turns owns an API or Claude turn from its saved
//! submission (local_submission) to its ending; steering adds a message to a
//! running turn; queued sends the messages that wait for one; kind says which
//! runtime a conversation or a saved name is.
//! Providers never import IPC wrappers.
pub(crate) mod admission;
pub(crate) mod chat_approval;
pub(crate) mod codex;
pub(crate) mod codex_submission;
pub(crate) mod contracts;
pub(crate) mod control;
pub(crate) mod interrupt;
pub(crate) mod lease;
pub(crate) mod limits;
pub(crate) mod local_submission;
pub(crate) mod local_turns;
pub(crate) mod queued;
pub(crate) mod reconcile;
pub(crate) mod session_state;
pub(crate) mod steering;
pub(crate) mod storage;
pub(crate) mod style_draft;
pub(crate) mod submission;
pub(crate) mod titles;
pub(crate) mod tool_calls;
pub(crate) mod turns;
pub(crate) use admission::{
    accept_local_turn, announce_active_turn, begin_turn_setup, close_active_connection,
    complete_active_turn, finish_local_turn, finish_turn_setup, record_ending, record_stop,
    research_team_permit, stop_connection_tools, turn_has_live_owner, turn_origin,
    turns_on_connection, with_session, ActiveTurn, PendingRequest, TurnOrigin,
};
pub(crate) use chat_approval::has_saved_chat_approval;
pub(crate) use codex::{ensure_event_bridge, stop_codex_runtime};
pub(crate) use contracts::{
    QueuedTurn, ResolveServerRequest, RuntimeCommandError, SendTurnRequest, SendTurnResult,
    QUEUED_FOR_ANOTHER,
};
pub(crate) use interrupt::interrupt_runtime_turn;
pub(crate) use limits::usage_resets_at;
pub(crate) use reconcile::{codex_reconcile_session, reconcile_local_session};
pub(crate) use session_state::clear_sent_draft;
pub(crate) use steering::steer_turn;
pub(crate) use storage::{run_storage_maintenance, storage_turn_hold};
pub(crate) use titles::{spawn_title_generation, TitleRuntime};
pub(crate) use turns::{
    admit_turn, bind_turn_folder, bind_turn_project, conversation_available,
    conversation_files_scope, hold_turns, hold_turns_or, thread_in_setup, turn_in_setup, turns,
    wait_for_thread_setup, with_turn, Busy, TurnAdmission, TurnHold, TurnScope,
};

pub(crate) use submission::{definitely_not_sent, submit_turn, task_turn_available};

#[cfg(test)]
pub(crate) use session_state::clear_sent_draft_with;
