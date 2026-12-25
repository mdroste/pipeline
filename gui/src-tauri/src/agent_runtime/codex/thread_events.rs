//! Guaranteed delivery of one thread's notifications.
//!
//! The broadcast queue drops events when a subscriber falls behind, and a
//! subscriber normally recovers by reading the thread back. An ephemeral
//! thread can't be read back, so its owner registers here instead and gets
//! every notification in order. Text deltas are only a preview, so they give
//! way first when the owner is slow. If the queue still fills, delivery stops
//! and the owner is told, rather than being handed a stream with a gap.

use crate::agent_runtime::events::NormalizedEvent;
use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard};
use tokio::sync::{broadcast::error::RecvError, mpsc};

const CAPACITY: usize = 4096;

struct Sink {
    sender: mpsc::Sender<NormalizedEvent>,
    /// Tells two registrations of one thread apart when the older one drops.
    serial: u64,
}

#[derive(Default)]
struct Registry {
    sinks: HashMap<String, Sink>,
    next_serial: u64,
}

#[derive(Clone, Default)]
pub(super) struct ThreadEventHub(Arc<Mutex<Registry>>);

impl ThreadEventHub {
    fn registry(&self) -> MutexGuard<'_, Registry> {
        self.0.lock().unwrap_or_else(|error| error.into_inner())
    }

    pub(super) fn register(&self, thread_id: &str) -> ThreadEvents {
        let (sender, receiver) = mpsc::channel(CAPACITY);
        let mut registry = self.registry();
        registry.next_serial += 1;
        let serial = registry.next_serial;
        registry
            .sinks
            .insert(thread_id.to_string(), Sink { sender, serial });
        drop(registry);
        ThreadEvents {
            hub: self.clone(),
            thread_id: thread_id.to_string(),
            serial,
            receiver,
            closed: false,
        }
    }

    pub(super) fn publish(&self, event: &NormalizedEvent) {
        let mut registry = self.registry();
        if registry.sinks.is_empty() {
            return;
        }
        if matches!(event, NormalizedEvent::ConnectionClosed { .. }) {
            // The last event any thread gets. A full queue ends without it.
            for (_, sink) in registry.sinks.drain() {
                let _ = sink.sender.try_send(event.clone());
            }
            return;
        }
        let Some(thread_id) = thread_id(event) else {
            return;
        };
        let Some(sink) = registry.sinks.get(thread_id) else {
            return;
        };
        let preview = matches!(event, NormalizedEvent::AgentMessageDelta { .. });
        if preview && sink.sender.capacity() < CAPACITY / 2 {
            return;
        }
        if sink.sender.try_send(event.clone()).is_err() {
            registry.sinks.remove(thread_id);
        }
    }
}

/// One thread's notifications. Dropping it ends the registration.
pub struct ThreadEvents {
    hub: ThreadEventHub,
    thread_id: String,
    serial: u64,
    receiver: mpsc::Receiver<NormalizedEvent>,
    closed: bool,
}

impl ThreadEvents {
    /// The next notification. `Lagged` means the queue overflowed and the rest
    /// of this thread's notifications are lost. `Closed` follows the
    /// connection's own closing event.
    pub async fn recv(&mut self) -> Result<NormalizedEvent, RecvError> {
        match self.receiver.recv().await {
            Some(event) => {
                self.closed |= matches!(event, NormalizedEvent::ConnectionClosed { .. });
                Ok(event)
            }
            None if self.closed => Err(RecvError::Closed),
            None => Err(RecvError::Lagged(1)),
        }
    }
}

impl Drop for ThreadEvents {
    fn drop(&mut self) {
        let mut registry = self.hub.registry();
        if registry
            .sinks
            .get(&self.thread_id)
            .is_some_and(|sink| sink.serial == self.serial)
        {
            registry.sinks.remove(&self.thread_id);
        }
    }
}

fn thread_id(event: &NormalizedEvent) -> Option<&str> {
    match event {
        NormalizedEvent::ThreadStarted { thread_id, .. }
        | NormalizedEvent::ThreadStatusChanged { thread_id, .. }
        | NormalizedEvent::TurnStarted { thread_id, .. }
        | NormalizedEvent::TurnCompleted { thread_id, .. }
        | NormalizedEvent::ItemStarted { thread_id, .. }
        | NormalizedEvent::ItemCompleted { thread_id, .. }
        | NormalizedEvent::AgentMessageDelta { thread_id, .. }
        | NormalizedEvent::ServerRequestResolved { thread_id, .. } => Some(thread_id),
        // Requests nobody's sink took, and notifications this app doesn't model.
        NormalizedEvent::ServerRequest { params, .. }
        | NormalizedEvent::UnknownNotification { params, .. } => params["threadId"].as_str(),
        NormalizedEvent::ConnectionReady { .. }
        | NormalizedEvent::ConnectionClosed { .. }
        | NormalizedEvent::AccountLoginCompleted { .. }
        | NormalizedEvent::AccountUpdated { .. }
        | NormalizedEvent::AccountRateLimitsUpdated { .. }
        | NormalizedEvent::ProtocolWarning { .. } => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn completed(thread: &str, turn: &str) -> NormalizedEvent {
        NormalizedEvent::TurnCompleted {
            epoch: 1,
            thread_id: thread.into(),
            turn_id: turn.into(),
            status: "completed".into(),
            turn: json!({}),
        }
    }

    fn delta(thread: &str) -> NormalizedEvent {
        NormalizedEvent::AgentMessageDelta {
            epoch: 1,
            thread_id: thread.into(),
            turn_id: "turn".into(),
            item_id: "item".into(),
            delta: "text".into(),
        }
    }

    fn usage(thread: &str, total: usize) -> NormalizedEvent {
        NormalizedEvent::UnknownNotification {
            epoch: 1,
            method: "thread/tokenUsage/updated".into(),
            params: json!({"threadId":thread,"total":total}),
        }
    }

    #[tokio::test]
    async fn a_slow_owner_keeps_every_event_but_previews() {
        let hub = ThreadEventHub::default();
        let mut events = hub.register("mine");
        for _ in 0..CAPACITY * 2 {
            hub.publish(&delta("mine"));
            hub.publish(&delta("other"));
        }
        for total in 0..CAPACITY / 4 {
            hub.publish(&usage("mine", total));
        }
        hub.publish(&completed("other", "theirs"));
        hub.publish(&completed("mine", "turn"));

        let mut totals = 0;
        loop {
            match events.recv().await.unwrap() {
                NormalizedEvent::AgentMessageDelta { thread_id, .. } => {
                    assert_eq!(thread_id, "mine");
                }
                NormalizedEvent::UnknownNotification { params, .. } => {
                    assert_eq!(params["total"], totals);
                    totals += 1;
                }
                NormalizedEvent::TurnCompleted { turn_id, .. } => {
                    assert_eq!(turn_id, "turn");
                    break;
                }
                other => panic!("unexpected {other:?}"),
            }
        }
        assert_eq!(totals, CAPACITY / 4);
    }

    #[tokio::test]
    async fn an_overflow_is_reported_and_a_closed_connection_is_not_one() {
        let hub = ThreadEventHub::default();
        let mut full = hub.register("full");
        for total in 0..=CAPACITY {
            hub.publish(&usage("full", total));
        }
        for _ in 0..CAPACITY {
            full.recv().await.unwrap();
        }
        assert!(matches!(full.recv().await, Err(RecvError::Lagged(_))));

        let mut open = hub.register("open");
        hub.publish(&NormalizedEvent::ConnectionClosed {
            epoch: 1,
            reason: "gone".into(),
            retryable: true,
        });
        assert!(matches!(
            open.recv().await,
            Ok(NormalizedEvent::ConnectionClosed { .. })
        ));
        assert!(matches!(open.recv().await, Err(RecvError::Closed)));
    }

    #[tokio::test]
    async fn dropping_an_older_registration_keeps_the_newer_one() {
        let hub = ThreadEventHub::default();
        let older = hub.register("thread");
        let mut newer = hub.register("thread");
        drop(older);
        hub.publish(&completed("thread", "turn"));
        assert!(newer.recv().await.is_ok());
        drop(newer);
        assert!(hub.registry().sinks.is_empty());
    }
}
