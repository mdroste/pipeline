//! Commands for a conversation's turn with ChatGPT.

mod account;
pub(crate) mod requests;
pub use account::*;
// Tauri wrappers; runtime services own mutable turn state.
use super::{RuntimeCommandError, SendTurnRequest, SendTurnResult};

#[tauri::command]
pub async fn workbench_codex_send_turn(
    app: tauri::AppHandle,
    request: SendTurnRequest,
) -> Result<SendTurnResult, RuntimeCommandError> {
    crate::workbench::runtime::interrupt::send_turn(app, request).await
}

#[tauri::command]
pub async fn workbench_codex_interrupt_turn(
    thread_id: String,
    turn_id: String,
) -> Result<(), crate::workbench::error::RequestError> {
    crate::workbench::runtime::interrupt::interrupt_turn(thread_id, turn_id).await
}

#[tauri::command]
pub async fn workbench_codex_reconcile_session(
    app: tauri::AppHandle,
    session_id: String,
    opening: Option<bool>,
) -> Result<bool, RuntimeCommandError> {
    if opening.unwrap_or(false) {
        return crate::workbench::runtime::reconcile::reconcile_on_open(app, session_id).await;
    }
    crate::workbench::runtime::reconcile::reconcile_session(app, session_id).await
}
