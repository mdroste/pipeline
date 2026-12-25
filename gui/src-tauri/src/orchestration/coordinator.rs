//! The one coordinator of this process: how it starts, what it holds, and how it
//! stops. Its work is in the files beside it: `scheduler` starts steps,
//! `completion` records how they ended, `retries` tries again, `recovery` settles
//! what a restart left open, `retention` clears old runs, and `deletion` removes an
//! automation.
//!
//! `active` holds the steps in progress. Its lock is a plain mutex: never keep it
//! across an await.
use super::store::{self, err, Result, Store};
use super::{adapters, background, project_events};
use std::collections::HashMap;
use std::sync::{
    atomic::{AtomicBool, AtomicUsize, Ordering},
    Arc, Mutex, OnceLock,
};
use tauri::Emitter;
use tokio::sync::{watch, Notify};

pub(super) mod completion;
pub mod deletion;
mod recovery;
mod retention;
pub(super) mod retries;
pub(super) mod scheduler;

static INSTANCE: OnceLock<Arc<Coordinator>> = OnceLock::new();
static INITIALIZE: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
static DB_WORKERS: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(2);
type DbAnswer = Box<dyn std::any::Any + Send>;
type DbJob = Box<dyn FnOnce(Store) -> Result<DbAnswer> + Send>;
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
    pub(in crate::orchestration) wake: Notify,
    pub(in crate::orchestration) active: Mutex<HashMap<String, (String, watch::Sender<bool>)>>,
    pub(in crate::orchestration) stopping: AtomicBool,
    pub(crate) background: AtomicBool,
    pub(in crate::orchestration) listening: AtomicBool,
    pub(in crate::orchestration) _owner: std::fs::File,
    pub(in crate::orchestration) app: Option<tauri::AppHandle>,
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
    project_events::start(manager.clone());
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
    pub(in crate::orchestration) async fn release_notices(&self) -> Result<Vec<store::OwedNotice>> {
        self.listening.store(true, Ordering::Release);
        self.db(|s| s.take_notices()).await
    }
    /// Runs `f` on a store worker. The closure is boxed, so the worker below is
    /// compiled once.
    pub(crate) fn db<T: Send + 'static>(
        &self,
        f: impl FnOnce(Store) -> Result<T> + Send + 'static,
    ) -> impl std::future::Future<Output = Result<T>> + Send + '_ {
        self.db_typed(Box::new(move |store| {
            f(store).map(|value| Box::new(value) as DbAnswer)
        }))
    }
    /// Generic over the answer only: one copy per answer type, not per caller.
    async fn db_typed<T: Send + 'static>(&self, job: DbJob) -> Result<T> {
        let answer = self.db_job(job).await?;
        Ok(*answer
            .downcast::<T>()
            .expect("a store job answers with its own type"))
    }
    async fn db_job(&self, job: DbJob) -> Result<DbAnswer> {
        let _permit = DB_WORKERS.acquire().await.map_err(err)?;
        let s = self.store.clone();
        tokio::task::spawn_blocking(move || job(s))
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
