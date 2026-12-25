//! Shared timing, partial text, and event projection for API and Claude turns.

use crate::agent_runtime::events::NormalizedEvent;
use crate::workbench::store::run_store;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tauri::Emitter;

/// Host time allowed for one turn: two research runs at the longest profile
/// timeout (7,200 seconds), or one that first waits behind another job.
pub(crate) const HOST_TIME_LIMIT: Duration = Duration::from_secs(4 * 60 * 60);

/// A turn deadline that stands still during host work, which has its own
/// allowance for the turn.
pub(crate) struct ModelClock {
    deadline: tokio::time::Instant,
    host_left: Duration,
}

impl ModelClock {
    pub(crate) fn new(model_limit: Duration, host_limit: Duration) -> Self {
        Self {
            deadline: tokio::time::Instant::now() + model_limit,
            host_left: host_limit,
        }
    }

    /// Waits for model output or input; `None` once the model time is used up.
    pub(crate) async fn model<T>(&self, work: impl std::future::Future<Output = T>) -> Option<T> {
        tokio::time::timeout_at(self.deadline, work).await.ok()
    }

    /// Runs host work and moves the deadline by the time it took; `None`
    /// once the turn's host time is used up.
    pub(crate) async fn host<T>(
        &mut self,
        work: impl std::future::Future<Output = T>,
    ) -> Option<T> {
        let started = tokio::time::Instant::now();
        let result = tokio::time::timeout(self.host_left, work).await.ok();
        let elapsed = started.elapsed();
        self.deadline += elapsed;
        self.host_left = self.host_left.saturating_sub(elapsed);
        result
    }
}

/// Reply text a turn has streamed and not saved, by item. Deltas reach the
/// screen and no store, so a turn that ends early saves what is here.
#[derive(Clone, Default)]
pub(crate) struct UnsavedText(Arc<Mutex<Vec<(String, String)>>>);

/// Well inside what one transcript item may hold once encoded.
const MAX_UNSAVED_TEXT: usize = 4 * 1024 * 1024;

impl UnsavedText {
    fn items(&self) -> std::sync::MutexGuard<'_, Vec<(String, String)>> {
        self.0.lock().unwrap_or_else(|error| error.into_inner())
    }

    pub(crate) fn append(&self, item: &str, delta: &str) {
        let mut items = self.items();
        match items.iter_mut().find(|(id, _)| id == item) {
            Some((_, text)) if text.len() + delta.len() <= MAX_UNSAVED_TEXT => text.push_str(delta),
            Some(_) => {}
            None => items.push((item.into(), delta.into())),
        }
    }

    /// The item's whole text so far, which replaces its deltas.
    pub(crate) fn set(&self, item: &str, text: &str) {
        self.saved(item);
        self.items().push((item.into(), text.into()));
    }

    /// The item's text reached the store by its normal route.
    pub(crate) fn saved(&self, item: &str) {
        self.items().retain(|(id, _)| id != item);
    }

    pub(crate) fn take(&self) -> Vec<(String, String)> {
        std::mem::take(&mut *self.items())
    }
}

/// Where a turn's live events go once they are saved.
pub(crate) trait TurnEvents: Send + Sync {
    fn publish(&self, event: &NormalizedEvent) -> Result<(), String>;

    fn publish_request(&self, event: NormalizedEvent) -> Result<(), String> {
        self.publish(&event)
    }

    /// Tells a provider that would otherwise move its turn on that the turn
    /// waits for the researcher, until the returned value is dropped.
    fn hold_for_person(&self, _thread: &str) -> Option<tokio::sync::oneshot::Sender<()>> {
        None
    }
}

/// Persist the event before exposing it to the live transcript.
pub(crate) async fn persist_and_publish(
    binding: &str,
    sink: &impl TurnEvents,
    event: NormalizedEvent,
) -> Result<(), String> {
    let binding = binding.to_owned();
    let persisted = event.clone();
    run_store(move |store| store.project_codex_event(&binding, &persisted))
        .await
        .map_err(|error| error.message)?;
    sink.publish(&event)
}

impl TurnEvents for tauri::AppHandle {
    fn publish(&self, event: &NormalizedEvent) -> Result<(), String> {
        super::tasks::activity::observe(event);
        self.emit("workbench:event", event)
            .map_err(|error| error.to_string())
    }

    fn publish_request(&self, event: NormalizedEvent) -> Result<(), String> {
        self.emit("workbench:event", super::runtime::with_session(event))
            .map_err(|error| error.to_string())
    }
}

/// Keeps a test's events, and can stand in for a slow step of the turn.
#[cfg(test)]
#[derive(Default)]
pub(crate) struct RecordedEvents {
    pub(crate) events: std::sync::Mutex<Vec<NormalizedEvent>>,
    /// How long publishing a started tool takes. It happens inside the tool
    /// step, so it plays the part of a long-running tool.
    pub(crate) tool_delay: Duration,
}

#[cfg(test)]
impl TurnEvents for RecordedEvents {
    fn publish(&self, event: &NormalizedEvent) -> Result<(), String> {
        if matches!(event, NormalizedEvent::ItemStarted { .. }) {
            std::thread::sleep(self.tool_delay);
        }
        self.events.lock().unwrap().push(event.clone());
        Ok(())
    }
}
