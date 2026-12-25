//! The command that lists the conversations with a running turn.
// Tauri wrappers; runtime services own mutable turn state.
use super::ActiveTurn;
/// Every running turn, one for each conversation that has one.
#[tauri::command]
pub async fn workbench_active_turns() -> Vec<ActiveTurn> {
    crate::workbench::runtime::admission::active_turns().await
}
