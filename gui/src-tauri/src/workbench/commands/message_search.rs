//! Conversation message search for the Command/Ctrl+K palette.

use super::run_store;
use crate::workbench::store::{MessageSearchPage, MessageSearchRequest, WorkbenchResult};

/// One bounded page of matching messages. The page's cursor reads further back.
#[tauri::command]
pub async fn workbench_message_search(
    request: MessageSearchRequest,
) -> WorkbenchResult<MessageSearchPage> {
    run_store(move |store| store.search_messages(&request)).await
}
