//! Conversation runtime services below the Tauri facade.
//! Turns owns one slot for each conversation; admission reports the running
//! turns; storage owns bounded workers; codex owns submission and event
//! reconciliation; local_turns owns an API or Claude turn from its saved
//! submission (local_submission) to its ending; steering adds a message to a running turn; queued sends the messages that
//! wait for one; kind says which runtime a conversation or a saved name is.
//! Providers never import IPC wrappers.
pub(crate) mod admission;
pub(crate) mod chat_approval;
pub(crate) mod codex;
pub(crate) mod contracts;
pub(crate) mod kind;
pub(crate) mod limits;
pub(crate) mod local_submission;
pub(crate) mod local_turns;
pub(crate) mod queued;
pub(crate) mod session_state;
pub(crate) mod steering;
pub(crate) mod storage;
pub(crate) mod style_draft;
pub(crate) mod submission;
pub(crate) mod timing;
pub(crate) mod titles;
pub(crate) mod turns;
pub(crate) use admission::{
    accept_local_turn, announce_active_turn, begin_turn_setup, close_active_connection,
    complete_active_turn, finish_local_turn, finish_turn_setup, record_ending, record_stop,
    research_team_permit, stop_connection_tools, turn_has_live_owner, turn_origin,
    turns_on_connection, with_session, ActiveTurn, PendingRequest, TurnOrigin,
};
pub(crate) use chat_approval::has_saved_chat_approval;
pub(crate) use codex::{
    codex_reconcile_session, ensure_event_bridge, interrupt_runtime_turn, reconcile_local_session,
    stop_codex_runtime,
};
pub(crate) use contracts::{
    QueuedTurn, ResolveServerRequest, RuntimeCommandError, SecondKind, SecondTurn, SendTurnRequest,
    SendTurnResult, QUEUED_FOR_ANOTHER,
};
pub(crate) use kind::RuntimeKind;
pub(crate) use limits::usage_resets_at;
pub(crate) use session_state::clear_sent_draft;
pub(crate) use steering::steer_turn;
pub(crate) use storage::{
    run_gated_files_then_store, run_storage_maintenance, run_store, run_store_exclusive,
    run_store_owned, run_store_phased, storage_turn_hold,
};
pub(crate) use titles::{spawn_title_generation, TitleRuntime};
pub(crate) use turns::{
    admit_turn, bind_turn_folder, bind_turn_project, conversation_available,
    conversation_files_scope, hold_turns, hold_turns_or, thread_in_setup, turn_in_setup, turns,
    wait_for_thread_setup, with_turn, Busy, TurnAdmission, TurnHold, TurnScope,
};

pub(crate) use submission::{definitely_not_sent, submit_turn, task_turn_available};

#[cfg(test)]
pub(crate) use session_state::clear_sent_draft_with;
#[cfg(test)]
pub(crate) use storage::{DATABASE_GATE, DATABASE_WORKER_LIMIT};
