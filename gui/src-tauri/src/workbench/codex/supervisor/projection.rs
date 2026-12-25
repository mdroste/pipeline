//! Projects bound threads' turn and item events into the Workspace store.
//!
//! One router per connection receives each event once and hands it to the
//! worker of the thread it belongs to. Events of threads nothing projects are
//! dropped without a copy. A conversation that moves to a successor thread
//! retires its previous thread's route, so routes do not pile up per thread.
use super::{event_thread_id, turns, NormalizedEvent};
use crate::workbench::codex::AppServerClient;
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex as StdMutex};
use tokio::sync::broadcast;
use tokio::sync::mpsc;
use tokio::task::JoinHandle;

pub(super) enum Work {
    Event(NormalizedEvent),
    /// Events were missed; the worker re-reads its thread's open turns.
    Reconcile,
}

struct Route {
    session_id: String,
    binding_id: String,
    tx: mpsc::UnboundedSender<Work>,
    worker: Option<JoinHandle<()>>,
}

type Routes = Arc<StdMutex<HashMap<String, Route>>>;

#[derive(Default)]
pub(super) struct Projector {
    routes: Routes,
    router: StdMutex<Option<JoinHandle<()>>>,
}

fn lock<T>(mutex: &StdMutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|error| error.into_inner())
}

impl Projector {
    /// Whether this thread's events already reach a live worker for this binding.
    pub(super) fn is_routed(&self, thread_id: &str, binding_id: &str) -> bool {
        lock(&self.routes).get(thread_id).is_some_and(|route| {
            route.binding_id == binding_id
                && !route.tx.is_closed()
                && route
                    .worker
                    .as_ref()
                    .is_none_or(|worker| !worker.is_finished())
        })
    }

    /// Sends a thread's events to `tx`. A route the thread had is replaced and
    /// its worker stopped. A route another thread held for the same session is
    /// retired: its worker finishes what it already received, then ends.
    pub(super) fn route(
        &self,
        subscribe: impl FnOnce() -> broadcast::Receiver<NormalizedEvent>,
        thread_id: String,
        session_id: &str,
        binding_id: String,
        tx: mpsc::UnboundedSender<Work>,
        worker: Option<JoinHandle<()>>,
    ) {
        {
            let mut router = lock(&self.router);
            if router.as_ref().is_none_or(JoinHandle::is_finished) {
                *router = Some(tokio::spawn(run_router(subscribe(), self.routes.clone())));
            }
        }
        let mut routes = lock(&self.routes);
        routes.retain(|thread, route| thread == &thread_id || route.session_id != session_id);
        let replaced = routes.insert(
            thread_id,
            Route {
                session_id: session_id.to_string(),
                binding_id,
                tx,
                worker,
            },
        );
        if let Some(worker) = replaced.and_then(|route| route.worker) {
            worker.abort();
        }
    }

    pub(super) fn shutdown(&self) {
        if let Some(router) = lock(&self.router).take() {
            router.abort();
        }
        for (_, route) in lock(&self.routes).drain() {
            if let Some(worker) = route.worker {
                worker.abort();
            }
        }
    }

    #[cfg(test)]
    pub(super) fn routed_threads(&self) -> Vec<String> {
        let mut threads = lock(&self.routes).keys().cloned().collect::<Vec<_>>();
        threads.sort();
        threads
    }
}

async fn run_router(mut events: broadcast::Receiver<NormalizedEvent>, routes: Routes) {
    loop {
        match events.recv().await {
            Ok(NormalizedEvent::ConnectionClosed { .. }) => break,
            Ok(event) => {
                // Deltas still reach the independent display stream. Avoid storing
                // them behind a busy projection worker only to discard them there.
                if turns::event_turn_id(&event).is_none() {
                    continue;
                }
                let Some(thread_id) = event_thread_id(&event) else {
                    continue;
                };
                let tx = lock(&routes).get(thread_id).map(|route| route.tx.clone());
                if let Some(tx) = tx {
                    let _ = tx.send(Work::Event(event));
                }
            }
            Err(broadcast::error::RecvError::Lagged(_)) => {
                for route in lock(&routes).values() {
                    let _ = route.tx.send(Work::Reconcile);
                }
            }
            Err(broadcast::error::RecvError::Closed) => break,
        }
    }
    // Workers finish what they already received, then end.
    lock(&routes).clear();
}

/// Persists one thread's routed events. Turns that lost events while running,
/// to a lag or a failed write, are re-read once when they end.
pub(super) async fn project_thread(
    client: AppServerClient,
    binding_id: String,
    thread_id: String,
    mut work: mpsc::UnboundedReceiver<Work>,
) {
    let mut gaps = HashSet::new();
    while let Some(item) = work.recv().await {
        match item {
            Work::Event(event) => {
                // Only turn and item events are projected, so token deltas
                // never reach the store.
                let Some(turn_id) = turns::event_turn_id(&event).map(str::to_string) else {
                    continue;
                };
                let ended = matches!(event, NormalizedEvent::TurnCompleted { .. });
                let event_binding_id = binding_id.clone();
                let result = crate::workbench::store::run_store(move |store| {
                    store.project_codex_event(&event_binding_id, &event)
                })
                .await;
                match result {
                    Ok(_) => {
                        if !(ended && gaps.remove(&turn_id)) {
                            continue;
                        }
                        if let Err(error) = turns::repair(
                            &client,
                            client.epoch(),
                            &binding_id,
                            &thread_id,
                            &turn_id,
                        )
                        .await
                        {
                            client.warn(format!(
                                "Workbench could not repair a turn's transcript: {}",
                                error.message
                            ));
                        }
                    }
                    Err(error) => {
                        client.warn(format!(
                            "Workbench could not persist a Codex event: {}",
                            error.message
                        ));
                        gaps.insert(turn_id);
                    }
                }
            }
            Work::Reconcile => {
                client.warn(
                    "Workbench projection lagged; reconciling from thread/turns/list".to_string(),
                );
                match turns::reconcile(&client, client.epoch(), &binding_id, &thread_id).await {
                    Ok(running) => gaps.extend(running),
                    Err(error) => client.warn(format!(
                        "Workbench could not reconcile a lagged thread: {}",
                        error.message
                    )),
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    fn started(thread_id: &str) -> NormalizedEvent {
        NormalizedEvent::TurnStarted {
            epoch: 1,
            thread_id: thread_id.into(),
            turn_id: "turn".into(),
            turn: serde_json::json!({}),
        }
    }

    #[tokio::test]
    async fn one_router_delivers_each_event_only_to_its_threads_route() {
        let (events, _keep) = broadcast::channel(16);
        let projector = Projector::default();
        let (a_tx, mut a_rx) = mpsc::unbounded_channel();
        let (b_tx, mut b_rx) = mpsc::unbounded_channel();
        projector.route(
            || events.subscribe(),
            "a".into(),
            "one",
            "bind-a".into(),
            a_tx,
            None,
        );
        projector.route(
            || unreachable!("the router is shared"),
            "b".into(),
            "two",
            "bind-b".into(),
            b_tx,
            None,
        );
        events.send(started("b")).unwrap();
        events.send(started("unbound")).unwrap();
        events.send(started("a")).unwrap();
        let received = tokio::time::timeout(Duration::from_secs(2), a_rx.recv())
            .await
            .unwrap();
        assert!(
            matches!(received, Some(Work::Event(NormalizedEvent::TurnStarted { thread_id, .. })) if thread_id == "a")
        );
        assert!(matches!(b_rx.recv().await, Some(Work::Event(_))));
        assert!(a_rx.try_recv().is_err());
        assert!(b_rx.try_recv().is_err());
        assert!(projector.is_routed("a", "bind-a"));
        assert!(!projector.is_routed("a", "bind-other"));
        projector.shutdown();
    }

    #[tokio::test]
    async fn a_successor_thread_retires_its_sessions_previous_route() {
        let (events, _keep) = broadcast::channel(16);
        let projector = Projector::default();
        let (old_tx, mut old_rx) = mpsc::unbounded_channel();
        let (new_tx, _new_rx) = mpsc::unbounded_channel();
        let (other_tx, _other_rx) = mpsc::unbounded_channel();
        projector.route(
            || events.subscribe(),
            "old".into(),
            "session",
            "b1".into(),
            old_tx,
            None,
        );
        projector.route(
            || events.subscribe(),
            "other".into(),
            "elsewhere",
            "b2".into(),
            other_tx,
            None,
        );
        projector.route(
            || events.subscribe(),
            "new".into(),
            "session",
            "b3".into(),
            new_tx,
            None,
        );
        assert_eq!(projector.routed_threads(), vec!["new", "other"]);
        // The retired worker's channel closes, so it ends.
        assert!(old_rx.recv().await.is_none());
        projector.shutdown();
        assert!(projector.routed_threads().is_empty());
    }

    #[tokio::test]
    async fn router_does_not_queue_text_behind_projection_writes() {
        let routes = Routes::default();
        let (tx, mut rx) = mpsc::unbounded_channel();
        lock(&routes).insert(
            "thread".to_string(),
            Route {
                session_id: "s".into(),
                binding_id: "b".into(),
                tx,
                worker: None,
            },
        );
        let (events, receiver) = broadcast::channel(64);
        for _ in 0..50 {
            events
                .send(NormalizedEvent::AgentMessageDelta {
                    epoch: 1,
                    thread_id: "thread".into(),
                    turn_id: "t".into(),
                    item_id: "i".into(),
                    delta: "text".into(),
                })
                .unwrap();
        }
        events
            .send(NormalizedEvent::TurnStarted {
                epoch: 1,
                thread_id: "thread".into(),
                turn_id: "t".into(),
                turn: serde_json::json!({}),
            })
            .unwrap();
        drop(events);
        run_router(receiver, routes).await;
        assert!(matches!(
            rx.recv().await,
            Some(Work::Event(NormalizedEvent::TurnStarted { .. }))
        ));
        assert!(rx.recv().await.is_none());
    }
}
