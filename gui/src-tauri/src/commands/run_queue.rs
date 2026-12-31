//! Review run queue.
//!
//! Reviews started from the app enter one queue. Up to
//! `Settings::max_concurrent_reviews` run at once, each in its own run scope
//! holding a shared run slot; the rest wait in order. The queue publishes its
//! state as `runs:queue` and tags each run's `pipeline:*` events with the run's
//! `runKey`, so the window can follow several runs and return to any of them.
//! Runs are owned by the queue, not by the invoking window: closing or
//! reloading the view never cancels them. Each entry keeps the run's planned
//! schedule, its stages with each reviewer's status, the reviewers it chose,
//! and the tokens it used, so a reloaded window shows the same progress.
//! `waiting` keeps a list on disk of the reviews that no run folder records
//! yet, for the next launch: those that have not started and those still
//! reading their document.

use super::{
    acquire_run_slot, basename, is_pipeline_cancellation_error, prepare_batch_launch,
    prepare_foreground_launch, rerun_run_inner, run_pipeline_inner_with_snapshot, PipelineTask,
    RunModelOverrides, RunSnapshot,
};
use std::sync::{LazyLock, Mutex};

/// Finished entries and full results kept (oldest are dropped first). The
/// latest batch keeps every entry, so its page can say how each one ended.
const MAX_FINISHED: usize = 20;
// Retain a lossless copy for the lifetime of each queue entry. Disk history
// may already have been purged or damaged when the window first opens it.
pub(crate) mod commands;
mod retained;
use retained::Retained;
mod progress;
pub(crate) mod waiting;
/// Delay before retrying a start blocked by an exclusive job or another
/// Pipeline process.
const BLOCKED_RETRY: std::time::Duration = std::time::Duration::from_secs(3);

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "lowercase")]
pub enum QueuedRunStatus {
    Queued,
    Running,
    Done,
    Failed,
    Cancelled,
}

#[derive(Clone, Debug, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct QueuedRun {
    pub key: String,
    /// Native launch identity, also returned with each enqueue response.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub batch_id: Option<String>,
    /// "review" or "rerun".
    pub kind: String,
    pub label: String,
    pub input_path: String,
    pub profile_name: String,
    pub status: QueuedRunStatus,
    /// Latest runtime stage kind and label while running.
    pub stage: Option<String>,
    pub stage_label: Option<String>,
    /// The planned schedule its progress shows. Kept here, with the progress
    /// below, so a reloaded window shows the same steps and statuses.
    pub plan: Vec<crate::pipeline::executor::ExecutionPlanStage>,
    /// Every stage the run reported, with each reviewer's status.
    pub stages: Vec<progress::QueuedStage>,
    pub pass_times: std::collections::BTreeMap<String, progress::PassTiming>,
    /// The reviewers the run chose, as it announced them.
    pub review_routing: Option<serde_json::Value>,
    /// What its model calls have used so far.
    pub usage: crate::models::CallUsage,
    /// Only present during a live PaddleOCR parse. A pause keeps its run slot.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub paddle_paused: Option<bool>,
    /// Why a queued run cannot start yet beyond waiting its turn.
    pub waiting: Option<String>,
    pub queued_at: u64,
    pub started_at: Option<u64>,
    pub finished_at: Option<u64>,
    /// The saved run: known once its folder exists, also when it then stops.
    pub run_id: Option<String>,
    /// Stopped or failed, and Resume can continue it.
    pub resumable: bool,
    pub error: Option<String>,
    /// Finished, but one or more steps failed.
    pub partial: bool,
    pub result_available: bool,
    /// Older hosts could evict a result while its entry was still visible.
    pub result_retained: bool,
}

/// The queue as the window sees it.
#[derive(Clone, Debug, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RunQueueSnapshot {
    /// Reviews that may run at the same time.
    pub limit: usize,
    /// Assigned under the queue lock. Two publishers can finish encoding out of order.
    pub sequence: u64,
    pub runs: Vec<QueuedRun>,
}

struct ReviewLaunch {
    paper_path: String,
    input_interpretation: Option<String>,
    diff: bool,
    setup: std::sync::Arc<ReviewSetup>,
}

/// Frozen once at enqueue. Only admitted workers need owned copies.
#[derive(Clone)]
struct ReviewSetup {
    variables: std::collections::HashMap<String, String>,
    extra_inputs: std::collections::HashMap<String, String>,
    snapshot: RunSnapshot,
}

enum Launch {
    Review(Box<ReviewLaunch>),
    Rerun {
        run_id: String,
        /// The source must survive both the wait and the execution.
        parent_hold: crate::runs::RetentionHold,
        from_step: Option<String>,
        only_failed: bool,
        plan: Box<super::rerun::RerunPlan>,
        /// Secrets entered again for this re-run. Held only until it starts.
        secret_variables: std::collections::HashMap<String, String>,
    },
}

impl Launch {
    fn rerun(
        run_id: String,
        parent_hold: crate::runs::RetentionHold,
        from_step: Option<String>,
        only_failed: bool,
        secret_variables: std::collections::HashMap<String, String>,
        plan: super::rerun::RerunPlan,
    ) -> Self {
        Self::Rerun {
            plan: Box::new(plan),
            parent_hold,
            run_id,
            from_step,
            only_failed,
            secret_variables,
        }
    }

    fn set_up(&self) -> SetUp {
        match self {
            Launch::Review(review) => {
                let snapshot = &review.setup.snapshot;
                SetUp {
                    input_interpretation: review.input_interpretation.clone(),
                    profile_id: snapshot.settings.active_profile.clone(),
                    review_handoff_id: snapshot.review_handoff_id.clone(),
                    run_id: None,
                }
            }
            Launch::Rerun { run_id, .. } => SetUp {
                run_id: Some(run_id.clone()),
                ..Default::default()
            },
        }
    }
}

/// What offering the review again needs beyond its row in the queue. A
/// started review's `launch` belongs to its worker, so this is a copy.
#[derive(Default)]
struct SetUp {
    input_interpretation: Option<String>,
    profile_id: String,
    review_handoff_id: Option<String>,
    /// The earlier review a re-run repeats.
    run_id: Option<String>,
}

struct Entry {
    info: QueuedRun,
    set_up: SetUp,
    launch: Option<Launch>,
    /// Queued entries have no workers. Register a scope at admission so dropping
    /// a large waiting batch never scans the active-scope list per entry.
    run: Option<crate::run_scope::ActiveScope>,
    result: Option<std::sync::Arc<Retained>>,
}

#[derive(Default)]
struct Queue {
    entries: Vec<Entry>,
    bus: Option<crate::emit::EventBus>,
    retry_pending: bool,
}

static QUEUE: LazyLock<Mutex<Queue>> = LazyLock::new(Mutex::default);
static SEQUENCE: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);

fn lock_queue() -> std::sync::MutexGuard<'static, Queue> {
    QUEUE.lock().unwrap_or_else(|e| e.into_inner())
}

fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|elapsed| elapsed.as_millis() as u64)
        .unwrap_or_default()
}

/// A process-unique key for a run scope.
pub(crate) fn next_run_key() -> String {
    let sequence = SEQUENCE.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    format!("run-{}-{sequence}", now_ms())
}

/// Tags a queued run's `pipeline:*` events with its key and mirrors stage
/// transitions into the queue entry.
struct QueuedRunEvents {
    inner: crate::emit::EventBus,
    key: String,
}

impl crate::emit::Events for QueuedRunEvents {
    fn emit_event(
        &self,
        event: &str,
        mut payload: serde_json::Value,
    ) -> Result<(), crate::emit::EmitError> {
        if event.starts_with("pipeline:") {
            if let serde_json::Value::Object(fields) = &mut payload {
                fields.insert("runKey".into(), self.key.clone().into());
            }
            if event == "pipeline:parser" {
                publish();
                return Ok(());
            }
            if matches!(
                event,
                "pipeline:stage" | "pipeline:pass" | "pipeline:routing" | "pipeline:usage"
            ) {
                progress::note(&self.key, event, &payload);
            }
        }
        self.inner.emit_event(event, payload)
    }
}

fn snapshot(queue: &Queue, limit: usize) -> RunQueueSnapshot {
    static SNAPSHOT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
    RunQueueSnapshot {
        sequence: SNAPSHOT.fetch_add(1, std::sync::atomic::Ordering::Relaxed),
        limit,
        runs: queue
            .entries
            .iter()
            .map(|entry| {
                let mut info = entry.info.clone();
                info.paddle_paused = entry
                    .run
                    .as_ref()
                    .and_then(|run| run.scope().paddle.status());
                info
            })
            .collect(),
    }
}

/// What the next launch needs to offer these reviews again. Launch options,
/// notes, and the settings snapshot stay in memory.
fn waiting_reviews(queue: &Queue) -> Vec<waiting::WaitingReview> {
    waiting_rows(&queue.entries)
}

/// The reviews only the queue knows about. A started one stays until its folder
/// exists, because Review history has nothing of it before that. One stopped by
/// hand is done with, even while its worker is still ending.
fn waiting_rows(entries: &[Entry]) -> Vec<waiting::WaitingReview> {
    entries
        .iter()
        .filter(|entry| match entry.info.status {
            QueuedRunStatus::Queued => true,
            QueuedRunStatus::Running => entry
                .run
                .as_ref()
                .is_some_and(|run| run.scope().run_id().is_none() && !run.scope().is_cancelled()),
            _ => false,
        })
        .map(|entry| waiting::WaitingReview {
            key: entry.info.key.clone(),
            title: entry.info.label.clone(),
            input_path: entry.info.input_path.clone(),
            input_interpretation: entry.set_up.input_interpretation.clone(),
            profile_id: entry.set_up.profile_id.clone(),
            profile_name: entry.info.profile_name.clone(),
            queued_at: entry.info.queued_at,
            run_id: entry.set_up.run_id.clone(),
            review_handoff_id: entry.set_up.review_handoff_id.clone(),
            started: entry.info.status == QueuedRunStatus::Running,
        })
        .collect()
}

/// Whether this queue started the run, rather than an automation or the
/// command line.
fn owns(queue: &Queue, scope: &std::sync::Arc<crate::run_scope::RunScope>) -> bool {
    queue
        .entries
        .iter()
        .filter_map(|entry| entry.run.as_ref())
        .any(|run| std::sync::Arc::ptr_eq(run.scope(), scope))
}

fn publish() {
    waiting::update();
    // Read settings before taking the queue lock.
    let limit = concurrency_limit();
    let (bus, snapshot) = {
        let queue = lock_queue();
        (queue.bus.clone(), snapshot(&queue, limit))
    };
    if let Some(bus) = bus {
        let _ = bus.emit_event(
            "runs:queue",
            serde_json::to_value(snapshot).unwrap_or_default(),
        );
    }
}

/// Publish a changed concurrency limit and start reviews it now allows.
pub(crate) fn settings_changed() {
    *lock_limit() = None;
    publish();
    pump();
}

/// The concurrency limit last read from Settings, and when. Loading Settings
/// decrypts every stored key, too much for each stage event of each run.
static LIMIT: std::sync::Mutex<Option<(std::time::Instant, usize)>> = std::sync::Mutex::new(None);
/// How long a read limit is used before Settings are read again. Saving
/// Settings in the app refreshes it at once; this bounds other writers.
const LIMIT_TTL: std::time::Duration = std::time::Duration::from_secs(5);

fn lock_limit() -> std::sync::MutexGuard<'static, Option<(std::time::Instant, usize)>> {
    LIMIT.lock().unwrap_or_else(|e| e.into_inner())
}

fn concurrency_limit() -> usize {
    cached_limit(&mut lock_limit(), std::time::Instant::now(), || {
        crate::settings::load_persisted().max_concurrent_reviews
    })
}

fn cached_limit(
    cache: &mut Option<(std::time::Instant, usize)>,
    now: std::time::Instant,
    read: impl FnOnce() -> u32,
) -> usize {
    match *cache {
        Some((read_at, limit)) if now.saturating_duration_since(read_at) < LIMIT_TTL => limit,
        _ => {
            let limit = read().clamp(1, 4) as usize;
            *cache = Some((now, limit));
            limit
        }
    }
}

fn is_finished(status: &QueuedRunStatus) -> bool {
    matches!(
        status,
        QueuedRunStatus::Done | QueuedRunStatus::Failed | QueuedRunStatus::Cancelled
    )
}

/// Drop the oldest finished entries and results beyond their limits.
fn prune(queue: &mut Queue) {
    let kept_batches: std::collections::HashSet<String> = queue
        .entries
        .iter()
        .filter(|entry| !is_finished(&entry.info.status))
        .chain(
            queue
                .entries
                .iter()
                .rfind(|entry| entry.info.batch_id.is_some()),
        )
        .filter_map(|entry| entry.info.batch_id.clone())
        .collect();
    let mut finished: Vec<(u64, usize)> = queue
        .entries
        .iter()
        .enumerate()
        .filter(|(_, entry)| is_finished(&entry.info.status))
        .map(|(index, entry)| (entry.info.finished_at.unwrap_or_default(), index))
        .collect();
    finished.sort_unstable();
    let excess = finished.len().saturating_sub(MAX_FINISHED);
    let mut dropped = std::collections::HashSet::new();
    for (_, index) in finished.into_iter().take(excess) {
        let entry = &mut queue.entries[index];
        if entry
            .info
            .batch_id
            .as_ref()
            .is_some_and(|batch| kept_batches.contains(batch))
        {
            // The row stays and opens its saved report; the copy here goes.
            entry.result = None;
            entry.info.result_available = false;
            entry.info.result_retained = false;
        } else {
            dropped.insert(entry.info.key.clone());
        }
    }
    queue
        .entries
        .retain(|entry| !dropped.contains(&entry.info.key));
}

/// Queue one review.
fn enqueue(
    bus: crate::emit::EventBus,
    kind: &str,
    label: String,
    input_path: String,
    profile_name: String,
    plan: Vec<crate::pipeline::executor::ExecutionPlanStage>,
    launch: Launch,
) -> Result<QueuedRun, String> {
    let entry = new_entry(kind, label, input_path, profile_name, plan, launch);
    let info = entry.info.clone();
    enqueue_all(bus, vec![entry])?;
    Ok(info)
}

/// Queue several reviews with one update to the window and to the list on disk.
fn enqueue_all(bus: crate::emit::EventBus, entries: Vec<Entry>) -> Result<(), String> {
    waiting::admit(bus, entries)?;
    publish();
    pump();
    Ok(())
}

fn new_entry(
    kind: &str,
    label: String,
    input_path: String,
    profile_name: String,
    plan: Vec<crate::pipeline::executor::ExecutionPlanStage>,
    launch: Launch,
) -> Entry {
    let key = next_run_key();
    let info = QueuedRun {
        batch_id: None,
        key: key.clone(),
        kind: kind.to_string(),
        label,
        input_path,
        profile_name,
        status: QueuedRunStatus::Queued,
        stage: None,
        stage_label: None,
        plan,
        stages: Vec::new(),
        pass_times: Default::default(),
        usage: Default::default(),
        review_routing: None,
        paddle_paused: None,
        waiting: None,
        queued_at: now_ms(),
        started_at: None,
        finished_at: None,
        run_id: None,
        resumable: false,
        error: None,
        partial: false,
        result_available: false,
        result_retained: false,
    };
    Entry {
        info,
        set_up: launch.set_up(),
        launch: Some(launch),
        run: None,
        result: None,
    }
}

fn schedule_retry(queue: &mut Queue) {
    if std::mem::replace(&mut queue.retry_pending, true) {
        return;
    }
    tauri::async_runtime::spawn(async {
        tokio::time::sleep(BLOCKED_RETRY).await;
        lock_queue().retry_pending = false;
        pump();
    });
}

/// Start queued runs while slots are free. Called after every enqueue,
/// completion, cancellation, and concurrency change.
pub(crate) fn pump() {
    let limit = concurrency_limit();
    loop {
        let started = {
            // A shutdown between slots can hand the waiting list to a new process.
            let Some(mut queue) = waiting::for_start() else {
                return;
            };
            let running = queue
                .entries
                .iter()
                .filter(|entry| entry.info.status == QueuedRunStatus::Running)
                .count();
            if running >= limit {
                return;
            }
            let Some(bus) = queue.bus.clone() else {
                return;
            };
            let Some(index) = queue
                .entries
                .iter()
                .position(|entry| entry.info.status == QueuedRunStatus::Queued)
            else {
                return;
            };
            let guard = match acquire_run_slot() {
                Ok(guard) => guard,
                Err(error) => {
                    // An exclusive job (batch, automation, history purge) or
                    // another Pipeline process holds the run lock.
                    let waiting = Some(error);
                    let changed = queue.entries[index].info.waiting != waiting;
                    queue.entries[index].info.waiting = waiting;
                    schedule_retry(&mut queue);
                    drop(queue);
                    if changed {
                        publish();
                    }
                    return;
                }
            };
            let entry = &mut queue.entries[index];
            entry.info.status = QueuedRunStatus::Running;
            entry.info.waiting = None;
            entry.info.started_at = Some(now_ms());
            let key = entry.info.key.clone();
            let active = crate::run_scope::ActiveScope::begin(&key);
            let scope = active.scope().clone();
            entry.run = Some(active);
            let launch = entry.launch.take().expect("queued run launch missing");
            let run_bus: crate::emit::EventBus = std::sync::Arc::new(QueuedRunEvents {
                inner: bus,
                key: key.clone(),
            });
            (key, scope, launch, run_bus, guard)
        };
        publish();
        let (key, scope, launch, bus, guard) = started;
        tauri::async_runtime::spawn(async move {
            let result = PipelineTask::spawn_future(scope, async move {
                let _guard = guard;
                match launch {
                    Launch::Review(review) => {
                        let review = *review;
                        let setup = std::sync::Arc::unwrap_or_clone(review.setup);
                        run_pipeline_inner_with_snapshot(
                            &bus,
                            &review.paper_path,
                            review.input_interpretation.as_deref(),
                            review.diff,
                            setup.variables,
                            setup.extra_inputs,
                            Some(setup.snapshot),
                        )
                        .await
                    }
                    Launch::Rerun {
                        run_id,
                        parent_hold,
                        from_step,
                        only_failed,
                        secret_variables,
                        plan,
                    } => {
                        let _parent_hold = parent_hold;
                        rerun_run_inner(
                            &bus,
                            &run_id,
                            from_step,
                            only_failed,
                            secret_variables,
                            *plan,
                        )
                        .await
                    }
                }
            })
            .join()
            .await;
            // Encoding large papers is CPU work. Do it outside both the
            // queue mutex and the async runtime's scheduling threads.
            let finished = key.clone();
            if let Err(e) = tokio::task::spawn_blocking(move || finish(&finished, result)).await {
                finish(
                    &key,
                    Err(format!("Could not finish the queued review: {e}")),
                );
            }
            pump();
        });
    }
}

fn finish(key: &str, result: Result<serde_json::Value, String>) {
    // A review that stopped leaves its folder, unless it had none yet.
    let stopped = result
        .is_err()
        .then(|| {
            let queue = lock_queue();
            let entry = queue.entries.iter().find(|entry| entry.info.key == key)?;
            entry.run.as_ref()?.scope().run_id()
        })
        .flatten()
        .map(|run_id| (crate::runs::can_resume(&run_id), run_id));
    let result = result.map(|value| {
        let run_id = value
            .get("run_id")
            .and_then(|v| v.as_str())
            .map(str::to_string);
        let partial = value
            .pointer("/report/failed_steps")
            .and_then(|v| v.as_array())
            .is_some_and(|steps| !steps.is_empty())
            || value.get("status").and_then(|v| v.as_str()) == Some("partial");
        (run_id, partial, std::sync::Arc::new(Retained::new(value)))
    });
    {
        let mut queue = lock_queue();
        let Some(entry) = queue.entries.iter_mut().find(|entry| entry.info.key == key) else {
            return;
        };
        let cancelled = entry
            .run
            .take()
            .is_some_and(|run| run.scope().is_cancelled());
        entry.info.finished_at = Some(now_ms());
        match result {
            Ok((run_id, partial, value)) => {
                entry.info.run_id = run_id;
                entry.info.partial = partial;
                entry.info.result_retained = true;
                entry.info.status = QueuedRunStatus::Done;
                entry.info.result_available = true;
                entry.result = Some(value);
            }
            Err(error) => {
                entry.info.status = if cancelled || is_pipeline_cancellation_error(&error) {
                    QueuedRunStatus::Cancelled
                } else {
                    QueuedRunStatus::Failed
                };
                entry.info.error = Some(error);
                if let Some((resumable, run_id)) = stopped {
                    entry.info.run_id = Some(run_id);
                    entry.info.resumable = resumable;
                }
            }
        }
        prune(&mut queue);
    }
    publish();
}

/// Cancel one run: a queued run never starts; a running one stops.
pub(super) fn cancel(key: &str) -> Result<(), String> {
    {
        let mut queue = lock_queue();
        let entry = queue
            .entries
            .iter_mut()
            .find(|entry| entry.info.key == key)
            .ok_or("That review is no longer in the queue")?;
        match entry.info.status {
            QueuedRunStatus::Queued => {
                entry.info.status = QueuedRunStatus::Cancelled;
                entry.info.finished_at = Some(now_ms());
                entry.info.waiting = None;
                entry.launch = None;
                entry.run = None;
                prune(&mut queue);
            }
            QueuedRunStatus::Running => {
                if let Some(run) = &entry.run {
                    run.scope().cancel();
                }
            }
            _ => return Ok(()),
        }
    }
    publish();
    pump();
    Ok(())
}

/// Remove all matching waiting reviews together, before a freed slot can start
/// another member of the batch. Running workers finalize their own receipts.
fn stop_matching(
    queue: &mut Queue,
    batch: Option<&str>,
) -> Vec<std::sync::Arc<crate::run_scope::RunScope>> {
    let mut running = Vec::new();
    let at = now_ms();
    for entry in &mut queue.entries {
        if batch.is_some() && entry.info.batch_id.as_deref() != batch {
            continue;
        }
        match entry.info.status {
            QueuedRunStatus::Queued => {
                entry.info.status = QueuedRunStatus::Cancelled;
                entry.info.finished_at = Some(at);
                entry.info.waiting = None;
                entry.launch = None;
                entry.run = None;
            }
            QueuedRunStatus::Running => {
                if let Some(active) = &entry.run {
                    running.push(active.scope().clone());
                }
            }
            _ => {}
        }
    }
    prune(queue);
    running
}

fn cancel_group(batch: Option<&str>) {
    let running = stop_matching(&mut lock_queue(), batch);
    for scope in running {
        scope.cancel();
    }
    if !waiting::closing() {
        publish();
        pump();
    }
}

pub(super) fn cancel_all() {
    cancel_group(None);
}

#[cfg(test)]
mod tests;
