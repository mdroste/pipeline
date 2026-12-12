//! Conversation message search for the Command/Ctrl+K palette.

use super::run_store;
use crate::workbench::store::{MessageSearchPage, MessageSearchRequest, WorkbenchResult};

use std::{
    collections::HashMap,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, LazyLock, Mutex,
    },
};

type Key = (String, String);
static RUNNING: LazyLock<Mutex<HashMap<Key, Arc<AtomicBool>>>> = LazyLock::new(Default::default);
struct Search(Key, Arc<AtomicBool>);
impl Search {
    fn register(key: Key) -> Self {
        let flag = Arc::new(AtomicBool::new(false));
        let mut active = RUNNING.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(previous) = active.insert(key.clone(), flag.clone()) {
            previous.store(true, Ordering::Relaxed);
        }
        Self(key, flag)
    }
}
impl Drop for Search {
    fn drop(&mut self) {
        let mut active = RUNNING.lock().unwrap_or_else(|e| e.into_inner());
        if active
            .get(&self.0)
            .is_some_and(|current| Arc::ptr_eq(current, &self.1))
        {
            active.remove(&self.0);
        }
    }
}

#[tauri::command]
pub fn workbench_cancel_message_search(window: tauri::WebviewWindow, request_id: String) {
    if let Some(flag) = RUNNING
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get(&(window.label().into(), request_id))
    {
        flag.store(true, Ordering::Relaxed);
    }
}

/// One bounded page of matching messages. The page's cursor reads further back.
#[tauri::command]
pub async fn workbench_message_search(
    window: tauri::WebviewWindow,
    request_id: Option<String>,
    request: MessageSearchRequest,
) -> WorkbenchResult<MessageSearchPage> {
    let search = request_id.map(|id| Search::register((window.label().into(), id)));
    run_store(move |store| match search {
        Some(search) => store.search_messages_until(&request, &search.1),
        None => store.search_messages(&request),
    })
    .await
}
