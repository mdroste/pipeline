//! One App Server for each conversation with ChatGPT work.
//!
//! A conversation's App Server starts on first use and belongs to that
//! conversation alone, so another conversation's lost connection, restart or
//! shutdown cannot end its turn. Launches for different conversations run side
//! by side, and no lookup waits on a launch. One that sits unused is stopped by
//! its owner through `take_idle`.

use super::{AppServerSupervisor, RequestError};
use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex as StdMutex, OnceLock};
use std::time::{Duration, Instant};
use tokio::sync::Mutex;

pub struct SupervisorManager {
    next_epoch: AtomicU64,
    /// The shared connection. No conversation's turn runs on it.
    current: Mutex<Option<Arc<AppServerSupervisor>>>,
    /// One App Server for each conversation with ChatGPT work.
    conversations: StdMutex<HashMap<String, Arc<Conversation>>>,
}

static SUPERVISOR_MANAGER: OnceLock<SupervisorManager> = OnceLock::new();

pub fn supervisor_manager() -> &'static SupervisorManager {
    SUPERVISOR_MANAGER.get_or_init(SupervisorManager::default)
}

impl Default for SupervisorManager {
    fn default() -> Self {
        Self {
            next_epoch: AtomicU64::new(1),
            current: Mutex::new(None),
            conversations: StdMutex::new(HashMap::new()),
        }
    }
}

impl SupervisorManager {
    pub async fn connect(&self) -> Result<Arc<AppServerSupervisor>, RequestError> {
        let mut current = self.current.lock().await;
        if let Some(supervisor) = current.as_ref() {
            if supervisor.status().connected {
                return Ok(supervisor.clone());
            }
        }
        if let Some(stale) = current.take() {
            stale.shutdown().await;
        }
        let epoch = self.next_epoch.fetch_add(1, Ordering::Relaxed);
        let supervisor = Arc::new(AppServerSupervisor::launch(epoch).await?);
        *current = Some(supervisor.clone());
        Ok(supervisor)
    }

    pub async fn current(&self) -> Option<Arc<AppServerSupervisor>> {
        self.current.lock().await.clone()
    }

    #[cfg(test)]
    pub(crate) async fn install(&self, supervisor: Arc<AppServerSupervisor>) {
        *self.current.lock().await = Some(supervisor);
    }

    /// Stops the shared connection and every conversation's App Server.
    pub async fn shutdown(&self) {
        self.shutdown_conversations().await;
        if let Some(supervisor) = self.current.lock().await.take() {
            supervisor.shutdown().await;
        }
    }
}

pub(super) struct Conversation {
    /// Held while this conversation's App Server starts or is retired.
    launching: Mutex<()>,
    supervisor: StdMutex<Option<Arc<AppServerSupervisor>>>,
    used: StdMutex<Instant>,
}

impl Default for Conversation {
    fn default() -> Self {
        Self {
            launching: Mutex::new(()),
            supervisor: StdMutex::new(None),
            used: StdMutex::new(Instant::now()),
        }
    }
}

impl Conversation {
    fn live(&self) -> Option<Arc<AppServerSupervisor>> {
        self.supervisor
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .clone()
    }

    fn touch(&self) {
        *self.used.lock().unwrap_or_else(|error| error.into_inner()) = Instant::now();
    }

    fn idle_for(&self) -> Duration {
        self.used
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .elapsed()
    }
}

impl SupervisorManager {
    fn conversation(&self, session_id: &str) -> Arc<Conversation> {
        self.conversations
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .entry(session_id.to_owned())
            .or_default()
            .clone()
    }

    fn conversation_entries(&self) -> Vec<(String, Arc<Conversation>)> {
        self.conversations
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .iter()
            .map(|(session, entry)| (session.clone(), entry.clone()))
            .collect()
    }

    /// The conversation's own App Server, started when it has none or its last
    /// one disconnected. Only that conversation waits for the launch.
    pub async fn connect_for(
        &self,
        session_id: &str,
    ) -> Result<Arc<AppServerSupervisor>, RequestError> {
        let entry = self.conversation(session_id);
        let _launching = entry.launching.lock().await;
        entry.touch();
        if let Some(supervisor) = entry.live() {
            if supervisor.status().connected {
                return Ok(supervisor);
            }
            entry
                .supervisor
                .lock()
                .unwrap_or_else(|error| error.into_inner())
                .take();
            supervisor.shutdown().await;
        }
        let epoch = self.next_epoch.fetch_add(1, Ordering::Relaxed);
        let supervisor = Arc::new(AppServerSupervisor::launch(epoch).await?);
        *entry
            .supervisor
            .lock()
            .unwrap_or_else(|error| error.into_inner()) = Some(supervisor.clone());
        Ok(supervisor)
    }

    /// The conversation's App Server when it has a connected one. Starts nothing.
    pub fn existing_for(&self, session_id: &str) -> Option<Arc<AppServerSupervisor>> {
        let entry = self
            .conversations
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .get(session_id)
            .cloned()?;
        let supervisor = entry.live().filter(|found| found.status().connected)?;
        entry.touch();
        Some(supervisor)
    }

    /// The connection with this epoch: a conversation's, or the shared one that
    /// serves account, catalog and side calls. A request is answered only on
    /// the connection that asked it.
    pub async fn for_epoch(&self, epoch: u64) -> Option<Arc<AppServerSupervisor>> {
        let found = self
            .conversation_entries()
            .into_iter()
            .find_map(|(_, entry)| entry.live().filter(|found| found.status().epoch == epoch));
        if found.is_some() {
            return found;
        }
        self.current()
            .await
            .filter(|shared| shared.status().epoch == epoch)
    }

    /// Every App Server this manager started that it has not stopped.
    pub async fn all(&self) -> Vec<Arc<AppServerSupervisor>> {
        let mut all: Vec<_> = self
            .conversation_entries()
            .into_iter()
            .filter_map(|(_, entry)| entry.live())
            .collect();
        all.extend(self.current().await);
        all
    }

    /// Takes out of the pool each conversation's App Server that has gone
    /// unused for `idle`, for the caller to stop. `busy` is asked with the
    /// conversation and its epoch while nothing can start using the
    /// connection; a busy one counts as used now.
    pub fn take_idle(
        &self,
        idle: Duration,
        busy: impl Fn(&str, u64) -> bool,
    ) -> Vec<Arc<AppServerSupervisor>> {
        let mut retired = Vec::new();
        for (session, entry) in self.conversation_entries() {
            let Ok(_launching) = entry.launching.try_lock() else {
                continue;
            };
            let Some(supervisor) = entry.live() else {
                continue;
            };
            if busy(&session, supervisor.status().epoch) {
                entry.touch();
                continue;
            }
            if supervisor.status().connected && entry.idle_for() < idle {
                continue;
            }
            entry
                .supervisor
                .lock()
                .unwrap_or_else(|error| error.into_inner())
                .take();
            retired.push(supervisor);
        }
        // Forget conversations with nothing left to hold. One being connected
        // right now is still referenced from outside the map.
        self.conversations
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .retain(|_, entry| Arc::strong_count(entry) > 1 || entry.live().is_some());
        retired
    }

    /// Stops every conversation's App Server.
    pub(super) async fn shutdown_conversations(&self) {
        let entries: Vec<_> = self
            .conversations
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .drain()
            .collect();
        for (_, entry) in entries {
            let supervisor = entry
                .supervisor
                .lock()
                .unwrap_or_else(|error| error.into_inner())
                .take();
            if let Some(supervisor) = supervisor {
                supervisor.shutdown().await;
            }
        }
    }

    #[cfg(test)]
    pub(crate) fn install_for(&self, session_id: &str, supervisor: Arc<AppServerSupervisor>) {
        let entry = self.conversation(session_id);
        entry.touch();
        *entry
            .supervisor
            .lock()
            .unwrap_or_else(|error| error.into_inner()) = Some(supervisor);
    }

    /// Makes a conversation's App Server look unused for this long.
    #[cfg(test)]
    pub(crate) fn age_for(&self, session_id: &str, unused: Duration) {
        let entry = self.conversation(session_id);
        *entry.used.lock().unwrap_or_else(|error| error.into_inner()) = Instant::now()
            .checked_sub(unused)
            .expect("the clock has run this long");
    }
}

#[cfg(test)]
mod tests;
