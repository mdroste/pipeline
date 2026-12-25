//! Durable, local task orchestration. Product runtimes retain their ownership.
//!
//! `owner.lock` lets one Pipeline process run tasks; a second instance gets an
//! error instead of a shared store. The coordinator saves before it dispatches
//! and advances only after an action's response is journaled. An interrupted
//! action is marked uncertain and never replayed. Conversations and Reviews are
//! reached only through `adapters`, which pin profiles at preparation and resolve
//! Review credentials at dispatch. A failure that provably did nothing is tried
//! again on its own (`coordinator/retries.rs`). At most four leaf actions run at once, with
//! one Review run and one step in each conversation.
pub(crate) mod adapters;
mod allowance;
pub(crate) mod background;
pub(crate) mod claims;
pub mod commands;
#[path = "coordinator/completion.rs"]
mod completion;
pub mod definition;
#[path = "coordinator/deletion.rs"]
pub mod deletion;
pub mod discovery;
pub(crate) mod durable;
pub mod input_files;
pub mod missions;
pub mod project_events;
#[path = "coordinator/recovery.rs"]
mod recovery;
#[path = "coordinator/retention.rs"]
mod retention;
#[path = "coordinator/retries.rs"]
mod retries;
#[path = "coordinator/scheduler.rs"]
mod scheduler;
pub mod state;
pub(crate) mod store;
pub mod triggers;

#[cfg(test)]
use serde_json::Value;
#[cfg(test)]
use state::{Advance, Receipt};
use std::collections::HashMap;
use std::sync::{
    atomic::{AtomicBool, AtomicUsize, Ordering},
    Arc, Mutex, OnceLock,
};
use store::*;
use tauri::Emitter;
use tokio::sync::{watch, Notify};

/// How a researcher approves a check that changed, in the words of the page
/// that does it. Captured plans have no such page.
pub(crate) const APPROVE_CHECK: &str = "Approve it in Project settings → Commands: choose Run, check the command, then choose Authorize this command and run";

static INSTANCE: OnceLock<Arc<Coordinator>> = OnceLock::new();
static INITIALIZE: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
static DB_WORKERS: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(2);
/// Set once a window listens for notices; a coordinator started later takes it up.
static WINDOW_LISTENING: AtomicBool = AtomicBool::new(false);
/// Action outcomes still being saved. A worker leaves `active` before it
/// saves its outcome, so shutdown waits for these as well.
static PUBLISHING: AtomicUsize = AtomicUsize::new(0);
/// Counts one outcome as being saved until it is dropped.
struct Publishing;
impl Publishing {
    fn start() -> Self {
        PUBLISHING.fetch_add(1, Ordering::AcqRel);
        Self
    }
}
impl Drop for Publishing {
    fn drop(&mut self) {
        PUBLISHING.fetch_sub(1, Ordering::AcqRel);
    }
}
pub struct Coordinator {
    pub(crate) store: Store,
    pub(crate) gate: tokio::sync::Mutex<()>,
    wake: Notify,
    active: Mutex<HashMap<String, (String, watch::Sender<bool>)>>,
    stopping: AtomicBool,
    pub(crate) background: AtomicBool,
    listening: AtomicBool,
    _owner: std::fs::File,
    app: Option<tauri::AppHandle>,
}
pub(crate) async fn manager(app: tauri::AppHandle) -> Result<Arc<Coordinator>> {
    if let Some(value) = INSTANCE.get() {
        return Ok(value.clone());
    }
    let _init = INITIALIZE.lock().await;
    if let Some(value) = INSTANCE.get() {
        return Ok(value.clone());
    }
    let (store, lock, idle) = tokio::task::spawn_blocking(|| {
        let root = Store::default_root()?;
        std::fs::create_dir_all(&root).map_err(err)?;
        let lock = std::fs::OpenOptions::new()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .open(root.join("owner.lock"))
            .map_err(err)?;
        lock.try_lock().map_err(|_| {
            "Another Pipeline instance owns task execution. Open that instance to manage tasks."
                .to_string()
        })?;
        let store = Store::open(&root)?;
        store.recover()?;
        // Parked below only once this process is the coordinator. A failed
        // start drops it here and leaves the store as it did before.
        let idle = store.connection().ok();
        if let Err(error) = adapters::reconcile_abandoned_reviews(&store) {
            eprintln!("Abandoned Review retention needs attention: {error}");
        }
        if let Err(error) = adapters::reconcile_adopted_reviews(&store) {
            eprintln!("Completed Review retention needs attention: {error}");
        }
        if let Err(error) = crate::commands::orchestration::reconcile_failed_pins() {
            eprintln!("Review retention reconciliation needs attention: {error}");
        }
        Ok::<_, String>((store, lock, idle))
    })
    .await
    .map_err(err)??;
    let background = store
        .preference("background")?
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    if background {
        background::install(&app)?;
    }
    let manager = Arc::new(Coordinator {
        store,
        gate: tokio::sync::Mutex::new(()),
        wake: Notify::new(),
        active: Mutex::new(HashMap::new()),
        stopping: AtomicBool::new(false),
        background: AtomicBool::new(background),
        listening: AtomicBool::new(WINDOW_LISTENING.load(Ordering::Acquire)),
        _owner: lock,
        app: Some(app),
    });
    if let Some(idle) = idle {
        Store::hold_idle_connection(idle);
    }
    let _ = INSTANCE.set(manager.clone());
    project_events::listen(manager.clone());
    project_events::watch_folders(manager.clone());
    let runner = manager.clone();
    tokio::spawn(async move {
        runner.run().await;
    });
    Ok(manager)
}
pub fn start_if_present(app: tauri::AppHandle) {
    if Store::default_root().is_ok_and(|r| r.join("tasks.sqlite3").exists()) {
        tauri::async_runtime::spawn(async move {
            if let Err(e) = manager(app.clone()).await {
                let _ = app.emit("tasks:error", e);
            }
        });
    }
}
/// The window is listening, so what it missed can go out. With no store yet there
/// is nothing owed, and asking must not create one.
pub(crate) async fn window_listening(app: tauri::AppHandle) -> Result<()> {
    WINDOW_LISTENING.store(true, Ordering::Release);
    if INSTANCE.get().is_none()
        && !Store::default_root().is_ok_and(|r| r.join("tasks.sqlite3").exists())
    {
        return Ok(());
    }
    let m = manager(app).await?;
    let owed = m.release_notices().await?;
    if let Some(app) = &m.app {
        for notice in owed {
            let _ = app.emit(&notice.event, notice.payload);
        }
    }
    Ok(())
}
pub fn background_enabled() -> bool {
    INSTANCE
        .get()
        .is_some_and(|s| s.background.load(Ordering::Acquire))
}
/// Task runs in progress, for warning before a restart.
pub fn running_count() -> usize {
    INSTANCE.get().map_or(0, |m| {
        m.active.lock().unwrap_or_else(|e| e.into_inner()).len()
    })
}
pub async fn shutdown() {
    if let Some(m) = INSTANCE.get() {
        m.stopping.store(true, Ordering::Release);
        for (_, stop) in m.active.lock().unwrap_or_else(|e| e.into_inner()).values() {
            let _ = stop.send(true);
        }
        m.wake.notify_one();
        for _ in 0..100 {
            if m.active
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .is_empty()
                && PUBLISHING.load(Ordering::Acquire) == 0
            {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        }
    }
    Store::close_idle_connection();
}
impl Coordinator {
    pub(crate) fn notify(&self) {
        self.wake.notify_one();
        if let Some(app) = &self.app {
            let _ = app.emit("tasks:changed", ());
        }
    }
    /// Raises a notice now, or saves it for the next window that can hear it. It
    /// is saved directly, without a store worker, because a notice can be raised
    /// outside any task: this is one short write, and only as the app starts or quits.
    pub(crate) fn announce(&self, event: &str, payload: serde_json::Value) {
        if self.listening.load(Ordering::Acquire) && !self.stopping.load(Ordering::Acquire) {
            if let Some(app) = &self.app {
                let _ = app.emit(event, payload);
            }
        } else if let Err(error) = self.store.owe_notice(event, &payload) {
            eprintln!("An automation notice was not saved: {error}");
        }
    }
    async fn release_notices(&self) -> Result<Vec<store::OwedNotice>> {
        self.listening.store(true, Ordering::Release);
        self.db(|s| s.take_notices()).await
    }
    pub(crate) async fn db<T: Send + 'static>(
        &self,
        f: impl FnOnce(Store) -> Result<T> + Send + 'static,
    ) -> Result<T> {
        let _permit = DB_WORKERS.acquire().await.map_err(err)?;
        let s = self.store.clone();
        tokio::task::spawn_blocking(move || f(s))
            .await
            .map_err(err)?
    }
    pub(crate) fn stop_children(&self, id: &str) {
        let prefix = format!("{id}/");
        for (key, (_, sender)) in self.active.lock().unwrap_or_else(|e| e.into_inner()).iter() {
            if key.starts_with(&prefix) {
                let _ = sender.send(true);
            }
        }
    }
}
#[cfg(test)]
pub(crate) mod tests;
