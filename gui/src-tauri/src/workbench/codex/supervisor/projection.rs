//! Projects bound threads' turn and item events into the Workspace store.
//!
//! One router per connection receives each event once and hands it to the
//! worker of the thread it belongs to. Events of threads nothing projects are
//! dropped without a copy. A conversation that moves to a successor thread
//! retires its previous thread's route, so routes do not pile up per thread.
use super::{event_thread_id, owed, turns, NormalizedEvent, RequestError};
use crate::workbench::codex::AppServerClient;
use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex as StdMutex};
use std::time::Duration;
use tokio::sync::{broadcast, watch};
use tokio::sync::{mpsc, OwnedSemaphorePermit, Semaphore};
use tokio::task::JoinHandle;

pub(super) enum Work {
    Event(NormalizedEvent),
    /// Events were missed; the worker re-reads its thread's open turns.
    Reconcile,
}

/// Reserve one slot for recovery. A thread has one producer (the router).
/// During a gap we admit no later completions ahead of reconciliation, which
/// would otherwise make that turn appear complete despite its missing items.
const EVENT_CAP: usize = 128;
const BYTE_CAP: usize = 16 * 1024 * 1024;
type Envelope = (Work, Option<OwnedSemaphorePermit>);

#[derive(Clone)]
pub(super) struct Sender {
    tx: mpsc::Sender<Envelope>,
    bytes: Arc<Semaphore>,
    // Closing a route must wake a worker even while awaiting native history.
    _alive: watch::Sender<()>,
    lagged: Arc<AtomicBool>,
}

pub(super) struct Receiver {
    rx: mpsc::Receiver<Envelope>,
    route: watch::Receiver<()>,
    lagged: Arc<AtomicBool>,
}

pub(super) fn channel() -> (Sender, Receiver) {
    let (tx, rx) = mpsc::channel(EVENT_CAP + 1);
    let (alive, route) = watch::channel(());
    let lagged = Arc::new(AtomicBool::new(false));
    (
        Sender {
            tx,
            _alive: alive,
            bytes: Arc::new(Semaphore::new(BYTE_CAP)),
            lagged: lagged.clone(),
        },
        Receiver { rx, route, lagged },
    )
}

// Charge the serialized size without allocating a second copy of the event.
#[derive(Default)]
struct Size(usize);

impl std::io::Write for Size {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.0 = self.0.saturating_add(buf.len());
        Ok(buf.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

impl Sender {
    fn reconcile(&self) {
        if !self.lagged.swap(true, Ordering::AcqRel) {
            // Only the router may enqueue, and the last slot is always reserved.
            let _ = self.tx.try_send((Work::Reconcile, None));
        }
    }
    fn push(&self, event: NormalizedEvent) {
        if self.lagged.load(Ordering::Acquire) {
            return;
        }
        if self.tx.capacity() <= 1 {
            self.reconcile();
            return;
        }
        let mut size = Size::default();
        if serde_json::to_writer(&mut size, &event).is_err() {
            self.reconcile();
            return;
        }
        let Ok(permit) = self
            .bytes
            .clone()
            .try_acquire_many_owned(size.0.min(BYTE_CAP + 1) as u32)
        else {
            self.reconcile();
            return;
        };
        let _ = self.tx.try_send((Work::Event(event), Some(permit)));
    }
}

// A failed native read must not put later completions ahead of the retry.
// Limit the whole operation, including storage and backoff, so a broken
// server cannot block subsequent terminal events indefinitely.
const BACKOFF: [Duration; 2] = [Duration::from_millis(100), Duration::from_millis(400)];
const RECOVERY_TIMEOUT: Duration = Duration::from_secs(10);

impl Receiver {
    async fn recover<T, F, Fut>(&mut self, mut read: F) -> Option<Result<T, RequestError>>
    where
        F: FnMut() -> Fut,
        Fut: std::future::Future<Output = Result<T, RequestError>>,
    {
        let attempts = async {
            for delay in BACKOFF {
                match read().await {
                    Err(error) if error.retryable => drop(error),
                    result => return result,
                }
                tokio::time::sleep(delay).await;
            }
            read().await
        };
        tokio::select! {
            biased;
            _ = self.route.changed() => None,
            result = tokio::time::timeout(RECOVERY_TIMEOUT, attempts) => {
                Some(result.unwrap_or_else(|_| Err(RequestError::unavailable(
                    "Timed out recovering the conversation from Codex history",
                ))))
            }
        }
    }

    async fn reconcile<F, Fut>(&mut self, gaps: &mut Gaps, read: F) -> Option<RequestError>
    where
        F: FnMut() -> Fut,
        Fut: std::future::Future<Output = Result<Vec<String>, RequestError>>,
    {
        match self.recover(read).await? {
            Ok(running) => {
                gaps.replace(running);
                None
            }
            Err(error) => {
                gaps.uncertain = true;
                Some(error)
            }
        }
    }

    async fn recv(&mut self) -> Option<Work> {
        let (work, _) = self.rx.recv().await?;
        if matches!(work, Work::Reconcile) {
            // From here, new events queue behind the history read.
            self.lagged.store(false, Ordering::Release);
        }
        Some(work)
    }
    #[cfg(test)]
    fn try_recv(&mut self) -> Result<Envelope, mpsc::error::TryRecvError> {
        self.rx.try_recv()
    }
}

struct Route {
    session_id: String,
    binding_id: String,
    tx: Sender,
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
                && !route.tx.tx.is_closed()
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
        tx: Sender,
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
                    tx.push(event);
                }
            }
            Err(broadcast::error::RecvError::Lagged(_)) => {
                for route in lock(&routes).values() {
                    route.tx.reconcile();
                }
            }
            Err(broadcast::error::RecvError::Closed) => break,
        }
    }
    // Workers finish what they already received, then end.
    lock(&routes).clear();
}

/// A successful history walk replaces the open set: another overflow can
/// swallow a completion while the previous walk was still reading. After a
/// failed walk the missing turn ids may be unknown. Until the next successful
/// walk, check every ending rather than accumulate an unbounded list.
#[derive(Default)]
struct Gaps {
    open: HashSet<String>,
    uncertain: bool,
    /// Some ended turn still waits for its repair; see [`owed`].
    owed: bool,
}

impl Gaps {
    fn track(&mut self, id: String) {
        // The store accepts provider ids up to 512 bytes.
        if id.len() > 512 || self.open.len() >= EVENT_CAP {
            self.uncertain = true;
        } else {
            self.open.insert(id);
        }
    }

    fn replace(&mut self, running: Vec<String>) {
        self.open.clear();
        self.uncertain = false;
        for id in running {
            self.track(id);
        }
    }

    fn needs_repair(&self, id: &str) -> bool {
        self.uncertain || self.open.contains(id)
    }
}

/// Whether an ended turn of this thread still waits for its repair.
async fn owes(thread_id: &str) -> bool {
    let thread_id = thread_id.to_string();
    crate::workbench::store::run_store(move |store| owed::any(&store, &thread_id))
        .await
        .unwrap_or(false)
}

/// Persists one thread's routed events. History reads and retries are owned
/// by this worker, so replacing or stopping the worker cancels both.
pub(super) async fn project_thread(
    client: AppServerClient,
    binding_id: String,
    thread_id: String,
    mut work: Receiver,
) {
    let mut gaps = Gaps {
        owed: owes(&thread_id).await,
        ..Gaps::default()
    };
    while let Some(item) = work.recv().await {
        match item {
            Work::Event(event) => {
                let Some(turn_id) = turns::event_turn_id(&event).map(str::to_string) else {
                    continue;
                };
                let started = matches!(event, NormalizedEvent::TurnStarted { .. });
                let ended = matches!(event, NormalizedEvent::TurnCompleted { .. });
                let repairs = ended && gaps.needs_repair(&turn_id);
                let event_binding_id = binding_id.clone();
                let owing = repairs.then(|| (thread_id.clone(), turn_id.clone()));
                let result = crate::workbench::store::run_store(move |store| {
                    // Once its ending is saved, nothing else says that the
                    // turn is incomplete.
                    if let Some((thread_id, turn_id)) = owing {
                        owed::add(&store, &thread_id, &turn_id)?;
                    }
                    store.project_event(&event_binding_id, &event)
                })
                .await;
                if let Err(error) = result {
                    client.warn(format!(
                        "Workbench could not persist a Codex event: {}",
                        error.message
                    ));
                    gaps.track(turn_id);
                    if !ended {
                        continue;
                    }
                    // A failed completion has no later event to trigger repair.
                    // The history walk below recovers its terminal status too.
                } else {
                    if repairs {
                        match work
                            .recover(|| {
                                turns::repair(
                                    &client,
                                    client.epoch(),
                                    &binding_id,
                                    &thread_id,
                                    &turn_id,
                                )
                            })
                            .await
                        {
                            Some(Ok(())) => {
                                gaps.open.remove(&turn_id);
                            }
                            Some(Err(error)) => {
                                gaps.owed = true;
                                client.warn(format!(
                                    "Workbench could not repair a turn's transcript: {}",
                                    error.message
                                ));
                            }
                            None => {}
                        }
                    } else if started && gaps.owed {
                        // This turn lost nothing, so it isn't a gap itself.
                        let again = work
                            .recover(|| {
                                turns::reconcile(&client, client.epoch(), &binding_id, &thread_id)
                            })
                            .await;
                        if let Some(Err(error)) = again {
                            client.warn(format!(
                                "Workbench could not repair an earlier turn's transcript: {}",
                                error.message
                            ));
                        }
                        gaps.owed = owes(&thread_id).await;
                    }
                    continue;
                }
            }
            Work::Reconcile => client.warn(
                "Workbench projection lagged; reconciling from thread/turns/list".to_string(),
            ),
        }
        if let Some(error) = work
            .reconcile(&mut gaps, || {
                turns::reconcile(&client, client.epoch(), &binding_id, &thread_id)
            })
            .await
        {
            client.warn(format!(
                "Workbench could not reconcile a lagged thread: {}",
                error.message
            ));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn started(thread_id: &str) -> NormalizedEvent {
        NormalizedEvent::TurnStarted {
            epoch: 1,
            thread_id: thread_id.into(),
            turn_id: "turn".into(),
            turn: serde_json::json!({}),
        }
    }

    #[tokio::test(start_paused = true)]
    async fn lag_retries_before_a_later_empty_completion_and_retires_repaired_gaps() {
        use crate::workbench::store::{CreateSessionRequest, Store};
        use serde_json::json;
        let root = tempfile::tempdir().unwrap();
        let store = Store::open_at(root.path()).unwrap();
        let session = store
            .create_session(CreateSessionRequest {
                workspace_id: None,
                title: "Read back".into(),
                operation_id: "recovery-session".into(),
            })
            .unwrap()
            .record;
        let binding = store
            .bind_session(&session.id, "codex-epoch-1", "thread")
            .unwrap();
        let (tx, mut rx) = channel();
        let mut gaps = Gaps::default();
        gaps.track("turn".into());
        tx.reconcile();
        assert!(matches!(rx.recv().await, Some(Work::Reconcile)));
        let mut reads = 0;
        let failed = rx
            .reconcile(&mut gaps, || {
                reads += 1;
                if reads == 1 {
                    // An item went missing, and the live ending arrives while
                    // the first read is failing. It must wait for the retry.
                    tx.push(NormalizedEvent::TurnCompleted {
                        epoch: 1,
                        thread_id: "thread".into(),
                        turn_id: "turn".into(),
                        status: "completed".into(),
                        turn: json!({"id":"turn","status":"completed","items":[]}),
                    });
                    return std::future::ready(Err(RequestError::unavailable("busy")));
                }
                let full = json!({"id":"turn","status":"completed","items":[
                    {"id":"answer","type":"agentMessage","text":"Recovered"}
                ]});
                turns::project_turns(&store, &binding.id, "thread", 1, &[full]).unwrap();
                std::future::ready(Ok(vec!["new".into()]))
            })
            .await;
        assert!(failed.is_none());
        assert_eq!(reads, 2);
        assert!(!gaps.needs_repair("turn"));
        assert!(gaps.needs_repair("new"));
        let Some(Work::Event(event)) = rx.recv().await else {
            panic!("missing completion")
        };
        store.project_event(&binding.id, &event).unwrap();
        assert!(store.projected_turn_states(&binding.id).unwrap()["turn"]);
        let items = store.transcript_page(&session.id, None).unwrap().items;
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].payload["text"], "Recovered");
    }

    #[tokio::test(start_paused = true)]
    async fn recovery_exhaustion_is_bounded_and_route_close_cancels_a_pending_read() {
        let (tx, mut rx) = channel();
        let mut gaps = Gaps::default();
        let mut reads = 0;
        let err = rx
            .reconcile(&mut gaps, || {
                reads += 1;
                std::future::ready(Err(RequestError::unavailable("busy")))
            })
            .await;
        assert!(err.is_some());
        assert_eq!(reads, BACKOFF.len() + 1);
        assert!(gaps.needs_repair("unseen-completion"));
        let started = tokio::time::Instant::now();
        let err = rx.reconcile(&mut gaps, std::future::pending).await.unwrap();
        assert!(err.message.contains("Timed out"));
        let timed_out = started.elapsed();
        assert!(timed_out >= RECOVERY_TIMEOUT);
        assert!(timed_out <= RECOVERY_TIMEOUT + Duration::from_millis(10));
        let mut route = Some(tx);
        let finished = rx
            .recover(|| {
                drop(route.take());
                std::future::pending::<Result<(), RequestError>>()
            })
            .await;
        assert!(finished.is_none());
        assert_eq!(started.elapsed(), timed_out);
        assert!(rx.recv().await.is_none());
    }

    #[test]
    fn a_failed_store_cannot_grow_the_gap_set_without_limit() {
        let mut gaps = Gaps::default();
        for i in 0..EVENT_CAP + 50 {
            gaps.track(format!("turn-{i}"));
        }
        assert_eq!(gaps.open.len(), EVENT_CAP);
        assert!(gaps.needs_repair("unrecorded"));
        gaps.replace(vec![]);
        assert!(!gaps.needs_repair("unrecorded"));
        assert!(gaps.open.is_empty());
    }

    #[tokio::test]
    async fn a_slow_consumer_has_a_bounded_queue_and_one_recovery_before_later_events() {
        let (tx, mut rx) = channel();
        for _ in 0..EVENT_CAP + 50 {
            tx.push(started("thread"));
        }
        tx.push(NormalizedEvent::TurnCompleted {
            epoch: 1,
            thread_id: "thread".into(),
            turn_id: "turn".into(),
            status: "completed".into(),
            turn: serde_json::json!({}),
        });
        assert_eq!(rx.rx.len(), EVENT_CAP + 1);
        for _ in 0..EVENT_CAP {
            assert!(matches!(rx.recv().await, Some(Work::Event(_))));
        }
        assert!(matches!(rx.recv().await, Some(Work::Reconcile)));
        assert_eq!(tx.bytes.available_permits(), BYTE_CAP);
        tx.push(started("thread"));
        assert!(matches!(rx.recv().await, Some(Work::Event(_))));
        // A burst of large tool results reaches the byte limit before the
        // event limit. Hold the consumer until the entire burst has arrived.
        let result = NormalizedEvent::ItemCompleted {
            epoch: 1,
            thread_id: "thread".into(),
            turn_id: "turn".into(),
            item_id: "command".into(),
            item_kind: "commandExecution".into(),
            item: serde_json::json!({"aggregatedOutput": "x".repeat(1024 * 1024)}),
        };
        let size = serde_json::to_vec(&result).unwrap().len();
        let fits = BYTE_CAP / size;
        assert!(fits > 0 && fits < EVENT_CAP);
        for _ in 0..fits + 5 {
            tx.push(result.clone());
        }
        tx.reconcile();
        assert_eq!(rx.rx.len(), fits + 1);
        assert_eq!(tx.bytes.available_permits(), BYTE_CAP - fits * size);
        for _ in 0..fits {
            assert!(matches!(rx.recv().await, Some(Work::Event(_))));
        }
        assert_eq!(tx.bytes.available_permits(), BYTE_CAP);
        assert!(matches!(rx.recv().await, Some(Work::Reconcile)));
        assert!(rx.try_recv().is_err());
    }

    #[tokio::test]
    async fn one_router_delivers_each_event_only_to_its_threads_route() {
        let (events, _keep) = broadcast::channel(16);
        let projector = Projector::default();
        let (a_tx, mut a_rx) = channel();
        let (b_tx, mut b_rx) = channel();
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
        let (old_tx, mut old_rx) = channel();
        let (new_tx, _new_rx) = channel();
        let (other_tx, _other_rx) = channel();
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
        let (tx, mut rx) = channel();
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

    /// Answers the next history read with `turns`, newest first.
    async fn answer(
        server: &mut tokio::io::BufReader<tokio::io::DuplexStream>,
        turns: &[serde_json::Value],
    ) {
        use tokio::io::{AsyncBufReadExt as _, AsyncWriteExt as _};
        let mut line = String::new();
        server.read_line(&mut line).await.unwrap();
        let request: serde_json::Value = serde_json::from_str(&line).unwrap();
        assert_eq!(request["method"], "thread/turns/list");
        let limit = request["params"]["limit"].as_u64().unwrap() as usize;
        let skip = request["params"]["cursor"]
            .as_str()
            .map_or(0, |cursor| cursor.parse().unwrap());
        let end = turns.len().min(skip + limit);
        let next = (end < turns.len()).then(|| end.to_string());
        let result = serde_json::json!({"data": &turns[skip..end], "nextCursor": next});
        let reply = serde_json::json!({"id": request["id"], "result": result});
        server
            .write_all(format!("{reply}\n").as_bytes())
            .await
            .unwrap();
    }

    #[tokio::test]
    async fn a_turn_whose_repair_failed_is_repaired_when_the_next_one_starts() {
        use crate::workbench::store::CreateSessionRequest;
        use serde_json::json;
        let store = crate::test_support::disposable_workspace();
        let thread = "thread-with-a-failed-repair";
        let session = store
            .create_session(CreateSessionRequest {
                workspace_id: None,
                title: "Panel data".into(),
                operation_id: "session-with-a-failed-repair".into(),
            })
            .unwrap()
            .record;
        let binding = store
            .bind_session(&session.id, "codex-epoch-1", thread)
            .unwrap();
        let text = |id: &str, text: &str| json!({"id":id,"type":"agentMessage","text":text});
        let started = |turn: &str| NormalizedEvent::TurnStarted {
            epoch: 1,
            thread_id: thread.into(),
            turn_id: turn.into(),
            turn: json!({"id":turn,"status":"inProgress","items":[]}),
        };
        let finished = |turn: &str, item: serde_json::Value| NormalizedEvent::ItemCompleted {
            epoch: 1,
            thread_id: thread.into(),
            turn_id: turn.into(),
            item_id: item["id"].as_str().unwrap().into(),
            item_kind: "agentMessage".into(),
            item,
        };
        let ended = NormalizedEvent::TurnCompleted {
            epoch: 1,
            thread_id: thread.into(),
            turn_id: "one".into(),
            status: "completed".into(),
            turn: json!({"id":"one","status":"completed","items":[]}),
        };

        let (io, server) = tokio::io::duplex(64 * 1024);
        let (reader, writer) = tokio::io::split(io);
        let mut server = tokio::io::BufReader::new(server);
        let client = AppServerClient::from_io(1, reader, writer);
        let (tx, rx) = channel();
        let worker = tokio::spawn(project_thread(
            client,
            binding.id.clone(),
            thread.into(),
            rx,
        ));

        // The answer of the first turn is lost, and Codex doesn't list the
        // turn yet when its ending asks for it.
        let running = json!({"id":"one","status":"inProgress","items":[]});
        tx.push(started("one"));
        tx.push(finished("one", text("plan", "Loading the panel.")));
        tx.reconcile();
        for _ in 0..2 {
            answer(&mut server, std::slice::from_ref(&running)).await;
        }
        tx.push(ended);
        for _ in 0..=BACKOFF.len() {
            answer(&mut server, &[]).await;
        }
        let one = json!({"id":"one","status":"completed","items":[
            text("plan", "Loading the panel."),
            text("answer", "The estimate is stable.")
        ]});
        let two = json!({"id":"two","status":"inProgress","items":[]});
        tx.push(started("two"));
        tx.push(finished("two", text("next", "Checking the tables.")));
        // One page of statuses, then each of the two turns.
        let history = [two, one];
        for _ in 0..4 {
            answer(&mut server, &history).await;
        }
        drop(tx);
        worker.await.unwrap();

        // Its place is in its own turn, above the turn that brought it back.
        let items = store.conversation_snapshot(&session.id).unwrap().items;
        let texts: Vec<_> = items
            .iter()
            .map(|item| item.payload["text"].clone())
            .collect();
        assert_eq!(
            texts,
            [
                "Loading the panel.",
                "The estimate is stable.",
                "Checking the tables."
            ]
        );
        assert!(!owed::any(&store, thread).unwrap());
    }
}
