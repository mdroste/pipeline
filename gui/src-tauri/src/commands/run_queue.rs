//! Review run queue.
//!
//! Reviews started from the app enter one queue. Up to
//! `Settings::max_concurrent_reviews` run at once, each in its own run scope
//! holding a shared run slot; the rest wait in order. The queue publishes its
//! state as `runs:queue` and tags each run's `pipeline:*` events with the run's
//! `runKey`, so the window can follow several runs and return to any of them.
//! Runs are owned by the queue, not by the invoking window: closing or
//! reloading the view never cancels them. Each entry keeps the run's planned
//! schedule, its stages with each reviewer's status, and the reviewers it
//! chose, so a reloaded window shows the same progress. `waiting` keeps a list
//! on disk of the reviews that have not started, for the next launch.

use super::{
    acquire_run_slot, basename, is_pipeline_cancellation_error, prepare_batch_launch,
    prepare_foreground_launch, rerun_run_inner, run_pipeline_inner_with_snapshot, PipelineTask,
    RunModelOverrides, RunSnapshot,
};
use std::sync::{LazyLock, Mutex};
use tauri::AppHandle;

/// Finished entries and full results kept (oldest are dropped first). The
/// latest batch keeps every entry, so its page can say how each one ended.
const MAX_FINISHED: usize = 20;
// Retain a lossless copy for the lifetime of each queue entry. Disk history
// may already have been purged or damaged when the window first opens it.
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
    pub runs: Vec<QueuedRun>,
}

struct ReviewLaunch {
    paper_path: String,
    input_interpretation: Option<String>,
    diff: bool,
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
}

struct Entry {
    info: QueuedRun,
    launch: Option<Launch>,
    /// Registered while queued or running, so cancellation reaches the run.
    run: Option<crate::run_scope::ActiveScope>,
    result: Option<std::sync::Arc<Retained>>,
    /// The reviews started together from several documents.
    batch: Option<String>,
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
                "pipeline:stage" | "pipeline:pass" | "pipeline:routing"
            ) {
                progress::note(&self.key, event, &payload);
            }
        }
        self.inner.emit_event(event, payload)
    }
}

fn snapshot(queue: &Queue, limit: usize) -> RunQueueSnapshot {
    RunQueueSnapshot {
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

/// What the next launch needs to offer the waiting reviews again. Launch
/// options, notes, and the settings snapshot stay in memory.
fn waiting_reviews(queue: &Queue) -> Vec<waiting::WaitingReview> {
    queue
        .entries
        .iter()
        .filter(|entry| entry.info.status == QueuedRunStatus::Queued)
        .filter_map(|entry| {
            let mut waiting = waiting::WaitingReview {
                key: entry.info.key.clone(),
                title: entry.info.label.clone(),
                input_path: entry.info.input_path.clone(),
                input_interpretation: None,
                profile_id: String::new(),
                profile_name: entry.info.profile_name.clone(),
                queued_at: entry.info.queued_at,
                run_id: None,
                review_handoff_id: None,
            };
            match entry.launch.as_ref()? {
                Launch::Review(review) => {
                    let snapshot = &review.snapshot;
                    waiting.input_interpretation = review.input_interpretation.clone();
                    waiting.profile_id = snapshot.settings.active_profile.clone();
                    waiting.review_handoff_id = snapshot.review_handoff_id.clone();
                }
                Launch::Rerun { run_id, .. } => waiting.run_id = Some(run_id.clone()),
            }
            Some(waiting)
        })
        .collect()
}

fn publish() {
    waiting::update(|| waiting_reviews(&lock_queue()));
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
        .chain(queue.entries.iter().rfind(|entry| entry.batch.is_some()))
        .filter_map(|entry| entry.batch.clone())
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
            .batch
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
) -> QueuedRun {
    let entry = new_entry(kind, label, input_path, profile_name, plan, launch);
    let info = entry.info.clone();
    enqueue_all(bus, vec![entry]);
    info
}

/// Queue several reviews with one update to the window and to the list on disk.
fn enqueue_all(bus: crate::emit::EventBus, entries: Vec<Entry>) {
    {
        let mut queue = lock_queue();
        queue.bus = Some(bus);
        queue.entries.extend(entries);
    }
    publish();
    pump();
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
        launch: Some(launch),
        run: Some(crate::run_scope::ActiveScope::begin(key)),
        result: None,
        batch: None,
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
    // The next launch offers these. A slot freed while Pipeline closes must
    // not start one only to stop it again.
    if waiting::closing() {
        return;
    }
    let limit = concurrency_limit();
    loop {
        let started = {
            let mut queue = lock_queue();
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
            let scope = entry
                .run
                .as_ref()
                .map(|run| run.scope().clone())
                .expect("queued run scope missing");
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
                        run_pipeline_inner_with_snapshot(
                            &bus,
                            &review.paper_path,
                            review.input_interpretation.as_deref(),
                            review.diff,
                            review.variables,
                            review.extra_inputs,
                            Some(review.snapshot),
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

/// Only the queued review owning this parse may change its private marker.
#[tauri::command]
pub async fn set_paddle_paused(run_key: String, paused: bool) -> Result<(), String> {
    let scope = lock_queue()
        .entries
        .iter()
        .find(|entry| entry.info.key == run_key && entry.info.status == QueuedRunStatus::Running)
        .and_then(|entry| entry.run.as_ref())
        .map(|run| run.scope().clone())
        .ok_or("That review is no longer running.")?;
    tokio::task::spawn_blocking(move || scope.set_paddle_paused(paused))
        .await
        .map_err(|error| error.to_string())??;
    publish();
    Ok(())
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
                return Ok(());
            }
            _ => return Ok(()),
        }
    }
    publish();
    pump();
    Ok(())
}

/// Cancel every queued and running review.
pub(super) fn cancel_all() {
    let keys: Vec<String> = lock_queue()
        .entries
        .iter()
        .filter(|entry| !is_finished(&entry.info.status))
        .map(|entry| entry.info.key.clone())
        .collect();
    for key in keys {
        let _ = cancel(&key);
    }
}

fn label_for(path: &str, profile_name: &str) -> String {
    if path.trim().is_empty() {
        profile_name.to_string()
    } else {
        basename(path.trim_end_matches(['/', '\\']))
    }
}

/// Queue one review with the same preflight as an immediate launch. Returns
/// as soon as the run is queued; progress arrives as tagged `pipeline:*`
/// events and `runs:queue` updates.
// Tauri exposes these launch fields as separate command arguments to keep the
// frontend IPC contract explicit.
#[allow(clippy::too_many_arguments)]
#[tauri::command]
pub async fn enqueue_run(
    app: AppHandle,
    paper_path: String,
    input_interpretation: Option<String>,
    diff: bool,
    variables: Option<std::collections::HashMap<String, String>>,
    extra_inputs: Option<std::collections::HashMap<String, String>>,
    expected_profile_snapshot_id: Option<String>,
    run_parallel_overrides: Option<RunModelOverrides>,
    author_note: Option<String>,
    review_handoff_id: Option<String>,
    match_writing: Option<bool>,
) -> Result<QueuedRun, String> {
    let variables = variables.unwrap_or_default();
    let extra_inputs = extra_inputs.unwrap_or_default();
    let mut snapshot = prepare_foreground_launch(
        &paper_path,
        input_interpretation.as_deref(),
        diff,
        &variables,
        &extra_inputs,
        expected_profile_snapshot_id.as_deref(),
        run_parallel_overrides.as_ref(),
        author_note.as_deref(),
        match_writing.unwrap_or(false),
    )
    .await?;
    snapshot.review_handoff_id =
        bind_review_handoff(review_handoff_id, vec![paper_path.clone()]).await?;
    let profile_name = snapshot.profile_name.clone();
    let plan = snapshot.planned_stages();
    Ok(enqueue(
        crate::emit::from_app(app),
        "review",
        label_for(&paper_path, &profile_name),
        paper_path.clone(),
        profile_name,
        plan,
        Launch::Review(Box::new(ReviewLaunch {
            paper_path,
            input_interpretation,
            diff,
            variables,
            extra_inputs,
            snapshot,
        })),
    ))
}

async fn bind_review_handoff(
    id: Option<String>,
    paths: Vec<String>,
) -> Result<Option<String>, String> {
    let Some(id) = id else {
        return Ok(None);
    };
    crate::workbench::store::run_store(move |store| {
        crate::workbench::release::validate_handoff_inputs(&store, &id, &paths)?;
        Ok(Some(id))
    })
    .await
    .map_err(|error| error.message)
}

/// Queue one review per document, all bound to one captured snapshot (the
/// queued form of `start_batch`).
#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn enqueue_batch(
    app: AppHandle,
    paths: Vec<String>,
    variables: Option<std::collections::HashMap<String, String>>,
    extra_inputs: Option<std::collections::HashMap<String, String>>,
    expected_profile_config_snapshot_id: Option<String>,
    run_parallel_overrides: Option<RunModelOverrides>,
    author_note: Option<String>,
    review_handoff_id: Option<String>,
    expected_profile_snapshot_id: Option<String>,
    match_writing: Option<bool>,
) -> Result<Vec<QueuedRun>, String> {
    let mut launch = prepare_batch_launch(
        paths,
        variables,
        extra_inputs,
        expected_profile_config_snapshot_id,
        run_parallel_overrides,
        author_note,
        match_writing.unwrap_or(false),
        expected_profile_snapshot_id,
    )
    .await?;
    launch.snapshot.review_handoff_id =
        bind_review_handoff(review_handoff_id, launch.paths.clone()).await?;
    let bus = crate::emit::from_app(app);
    let plan = launch.snapshot.planned_stages();
    let batch = next_run_key();
    let entries: Vec<Entry> = launch
        .paths
        .iter()
        .map(|path| {
            let mut entry = new_entry(
                "review",
                label_for(path, &launch.snapshot.profile_name),
                path.clone(),
                launch.snapshot.profile_name.clone(),
                plan.clone(),
                Launch::Review(Box::new(ReviewLaunch {
                    paper_path: path.clone(),
                    input_interpretation: Some("document".into()),
                    diff: false,
                    variables: launch.variables.clone(),
                    extra_inputs: launch.extra_inputs.clone(),
                    snapshot: launch.snapshot.clone(),
                })),
            );
            entry.batch = Some(batch.clone());
            entry
        })
        .collect();
    let queued = entries.iter().map(|entry| entry.info.clone()).collect();
    enqueue_all(bus, entries);
    Ok(queued)
}

/// Queue a re-run of a past run.
#[tauri::command]
pub async fn enqueue_rerun(
    app: AppHandle,
    run_id: String,
    from_step: Option<String>,
    only_failed: bool,
    variables: Option<std::collections::HashMap<String, String>>,
    expected_fingerprint: Option<String>,
) -> Result<QueuedRun, String> {
    let parent_hold = crate::runs::hold_from_retention(&run_id);
    // The plan must match the one `rerun_requirements` showed, so the parent
    // is read as it is; the re-run recovers it when it starts. Reading the
    // manifest, Settings and saved workflow is file work, kept off the runtime.
    let parent_id = run_id.clone();
    let (parent, plan) = tokio::task::spawn_blocking(move || {
        let parent = crate::runs::load_manifest(&parent_id)?;
        let plan = super::rerun::RerunPlan::prepare(&parent, only_failed)?;
        plan.verify(expected_fingerprint.as_deref())?;
        Ok::<_, String>((parent, plan))
    })
    .await
    .map_err(|e| format!("The re-run could not be prepared: {e}"))??;
    let stages = plan.stages();
    let launch = Launch::rerun(
        run_id.clone(),
        parent_hold,
        from_step,
        only_failed,
        variables.unwrap_or_default(),
        plan,
    );
    let profile_name = parent.profile_name.clone();
    let title = if parent.title.trim().is_empty() {
        label_for(&parent.input_path, &profile_name)
    } else {
        parent.title.trim().to_string()
    };
    Ok(enqueue(
        crate::emit::from_app(app),
        "rerun",
        format!("Re-run · {title}"),
        parent.input_path.clone(),
        profile_name,
        stages,
        launch,
    ))
}

#[tauri::command]
pub async fn list_run_queue() -> Result<RunQueueSnapshot, String> {
    let limit = concurrency_limit();
    Ok(snapshot(&lock_queue(), limit))
}

/// The full result (report, markdown, extracted text, run id) of a recently
/// finished review, while the queue still retains it.
#[tauri::command]
pub async fn get_queued_run_result(key: String) -> Result<tauri::ipc::Response, String> {
    let retained = lock_queue()
        .entries
        .iter()
        .find(|entry| entry.info.key == key)
        .and_then(|entry| entry.result.clone());
    // A JSON response avoids materializing another Value tree just to send it.
    let json = match retained {
        Some(value) => tokio::task::spawn_blocking(move || value.json())
            .await
            .map_err(|e| e.to_string())??,
        None => "null".to_string(),
    };
    Ok(tauri::ipc::Response::new(json))
}

/// Remove finished reviews from the list: one by key, or all of them.
#[tauri::command]
pub async fn dismiss_queued_runs(key: Option<String>) -> Result<(), String> {
    {
        let mut queue = lock_queue();
        queue.entries.retain(|entry| {
            !is_finished(&entry.info.status)
                || key.as_deref().is_some_and(|key| key != entry.info.key)
        });
    }
    publish();
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_concurrency_limit_is_read_again_only_after_it_expires() {
        let start = std::time::Instant::now();
        let mut cache = None;
        assert_eq!(cached_limit(&mut cache, start, || 3), 3);
        let unread = || -> u32 { panic!("Settings were read again") };
        assert_eq!(cached_limit(&mut cache, start + LIMIT_TTL / 2, unread), 3);
        assert_eq!(cached_limit(&mut cache, start + LIMIT_TTL, || 9), 4);
        cache = None;
        assert_eq!(cached_limit(&mut cache, start, || 0), 1);
    }

    pub(super) fn finished(key: &str, at: u64, result: bool) -> Entry {
        Entry {
            info: QueuedRun {
                key: key.into(),
                kind: "review".into(),
                label: key.into(),
                input_path: String::new(),
                profile_name: String::new(),
                status: QueuedRunStatus::Done,
                stage: None,
                stage_label: None,
                plan: Vec::new(),
                stages: Vec::new(),
                pass_times: Default::default(),
                review_routing: None,
                paddle_paused: None,
                waiting: None,
                queued_at: at,
                started_at: Some(at),
                finished_at: Some(at),
                run_id: None,
                resumable: false,
                error: None,
                partial: false,
                result_available: result,
                result_retained: result,
            },
            launch: None,
            run: None,
            result: result.then(|| std::sync::Arc::new(Retained::new(serde_json::json!({})))),
            batch: None,
        }
    }

    #[test]
    fn the_waiting_list_names_queued_reviews_without_their_options_or_secrets() {
        let secret = "secret-value";
        let options = || std::collections::HashMap::from([("token".to_string(), secret.into())]);
        let queued = |key: &str, launch: Launch| {
            let mut entry = finished(key, 7, false);
            entry.info.status = QueuedRunStatus::Queued;
            entry.info.input_path = "/papers/draft.pdf".into();
            entry.info.profile_name = "Paper Review".into();
            entry.launch = Some(launch);
            entry
        };
        let review = Launch::Review(Box::new(ReviewLaunch {
            paper_path: "/papers/draft.pdf".into(),
            input_interpretation: Some("document".into()),
            diff: false,
            variables: options(),
            extra_inputs: options(),
            snapshot: RunSnapshot {
                review_handoff_id: Some("handoff-1".into()),
                author_note: Some(secret.into()),
                style_examples: None,
                settings: crate::settings::Settings {
                    active_profile: "auto-paper-review".into(),
                    openai_api_key: secret.into(),
                    ..Default::default()
                },
                config: serde_json::from_value(serde_json::json!({ "steps": [] })).unwrap(),
                profile_name: "Paper Review".into(),
                config_fingerprint: String::new(),
                fingerprint: String::new(),
                workflow_source: String::new(),
                workflow_fingerprint: String::new(),
                workflow_json: secret.into(),
                specialist_catalog_revision: String::new(),
                agent_overrides: None,
            },
        }));
        let rerun = Launch::rerun(
            "parent-run".into(),
            crate::runs::hold_from_retention("waiting-list-parent"),
            None,
            false,
            options(),
            super::super::rerun::RerunPlan::fixture(),
        );
        let mut running = finished("running", 1, false);
        running.info.status = QueuedRunStatus::Running;
        let queue = Queue {
            entries: vec![running, queued("new", review), queued("again", rerun)],
            ..Default::default()
        };
        let waiting = waiting_reviews(&queue);
        assert_eq!(waiting.len(), 2, "a review that started is not waiting");
        assert_eq!(waiting[0].profile_id, "auto-paper-review");
        assert_eq!(waiting[0].input_interpretation.as_deref(), Some("document"));
        assert_eq!(waiting[0].run_id, None);
        assert_eq!(waiting[0].review_handoff_id.as_deref(), Some("handoff-1"));
        assert_eq!(waiting[1].run_id.as_deref(), Some("parent-run"));
        let json = serde_json::to_string(&waiting).unwrap();
        assert!(!json.contains(secret), "{json}");
    }

    #[test]
    fn only_the_active_parse_exposes_controls_in_the_queue() {
        let mut queue = Queue::default();
        let mut entry = finished("parser-controls", 0, false);
        entry.info.status = QueuedRunStatus::Running;
        let run = crate::run_scope::ActiveScope::begin(&entry.info.key);
        let scope = run.scope().clone();
        entry.run = Some(run);
        queue.entries.push(entry);
        let paused = || snapshot(&queue, 1).runs[0].paddle_paused;
        assert_eq!(paused(), None);
        let input = tempfile::tempdir().unwrap();
        let bus: crate::emit::EventBus = std::sync::Arc::new(crate::emit::NullEvents);
        let session = scope.paddle_session(&bus, input.path().join(".pause"));
        assert_eq!(paused(), Some(false));
        scope.set_paddle_paused(true).unwrap();
        assert_eq!(paused(), Some(true));
        drop(session);
        assert_eq!(paused(), None);
    }

    #[test]
    fn queued_rerun_protects_parent_until_cancel_or_worker_finishes() {
        for start in [false, true] {
            let parent = format!("queue-retention-parent-{start}");
            let mut entry = finished("pending", 0, false);
            entry.info.status = QueuedRunStatus::Queued;
            entry.launch = Some(Launch::rerun(
                parent.clone(),
                crate::runs::hold_from_retention(&parent),
                None,
                false,
                Default::default(),
                super::super::rerun::RerunPlan::fixture(),
            ));
            let prune_parent = || crate::runs::trash_unheld(vec![parent.clone()], |_| Ok(()));
            assert_eq!(prune_parent(), 0, "queued parents survive retention");
            if start {
                let worker = entry.launch.take().unwrap();
                drop(entry);
                assert_eq!(prune_parent(), 0, "handoff keeps the same hold alive");
                drop(worker);
            } else {
                entry.launch = None; // The queued cancellation path.
            }
            assert_eq!(prune_parent(), 1, "terminal work releases its parent");
        }
    }

    #[test]
    fn prune_keeps_recent_finished_entries_and_results() {
        let mut queue = Queue::default();
        for index in 0..(MAX_FINISHED as u64 + 3) {
            queue
                .entries
                .push(finished(&format!("run-{index}"), index, true));
        }
        prune(&mut queue);
        assert_eq!(queue.entries.len(), MAX_FINISHED);
        assert_eq!(queue.entries[0].info.key, "run-3");
        let with_results: Vec<&str> = queue
            .entries
            .iter()
            .filter(|entry| entry.result.is_some())
            .map(|entry| entry.info.key.as_str())
            .collect();
        assert_eq!(with_results.len(), MAX_FINISHED);
        assert_eq!(with_results[0], "run-3");
        assert_eq!(
            queue.entries[0].result.as_ref().unwrap().json().unwrap(),
            "{}"
        );
        assert!(queue
            .entries
            .iter()
            .all(|entry| entry.result.is_some() == entry.info.result_available));
    }

    #[test]
    fn the_latest_batch_keeps_every_row_but_not_every_result() {
        let of = |batch: &str, index: u64| {
            let mut entry = finished(&format!("{batch}-{index}"), index, true);
            entry.batch = Some(batch.into());
            entry
        };
        let mut queue = Queue::default();
        queue.entries.extend((0..25).map(|index| of("old", index)));
        queue
            .entries
            .extend((100..125).map(|index| of("new", index)));
        let mut running = finished("new-running", 0, false);
        running.info.status = QueuedRunStatus::Running;
        running.batch = Some("new".into());
        queue.entries.push(running);
        for _ in 0..2 {
            prune(&mut queue);
            let rows = queue.entries.iter();
            assert_eq!(
                rows.filter(|e| e.batch.as_deref() == Some("new")).count(),
                26
            );
            assert_eq!(queue.entries.len(), 26, "an earlier batch makes room");
            let results = queue.entries.iter().filter(|e| e.result.is_some());
            assert_eq!(results.count(), MAX_FINISHED);
            // The rows stay after the last review ends too.
            queue.entries.last_mut().unwrap().info.status = QueuedRunStatus::Failed;
        }
        assert!(queue
            .entries
            .iter()
            .all(|entry| entry.result.is_some() == entry.info.result_available));
    }

    #[test]
    fn a_stopped_review_keeps_the_id_of_its_saved_run() {
        for (saved, error) in [
            (true, "The model stopped answering"),
            (false, "No such file"),
        ] {
            let key = format!("stopped-with-folder-{saved}");
            let mut entry = finished(&key, 0, false);
            entry.info.status = QueuedRunStatus::Running;
            let run = crate::run_scope::ActiveScope::begin(&key);
            if saved {
                run.scope()
                    .set_run_id(Some("0123456789abcdef_20261223-120000".into()));
            }
            entry.run = Some(run);
            lock_queue().entries.push(entry);
            finish(&key, Err(error.into()));
            let mut queue = lock_queue();
            let index = queue
                .entries
                .iter()
                .position(|e| e.info.key == key)
                .unwrap();
            let entry = queue.entries.remove(index);
            assert_eq!(entry.info.status, QueuedRunStatus::Failed);
            assert_eq!(entry.info.run_id.is_some(), saved);
            // Nothing was saved under that ID here, so nothing can resume.
            assert!(!entry.info.resumable);
        }
    }

    #[test]
    fn queued_run_events_tag_pipeline_events_only() {
        #[derive(Default)]
        struct Recorder(Mutex<Vec<(String, serde_json::Value)>>);
        impl crate::emit::Events for Recorder {
            fn emit_event(
                &self,
                event: &str,
                payload: serde_json::Value,
            ) -> Result<(), crate::emit::EmitError> {
                self.0.lock().unwrap().push((event.into(), payload));
                Ok(())
            }
        }
        let recorder = std::sync::Arc::new(Recorder::default());
        let bus = QueuedRunEvents {
            inner: recorder.clone(),
            key: "run-test-tag".into(),
        };
        use crate::emit::Events as _;
        bus.emit_event("pipeline:log", serde_json::json!({"line": "x"}))
            .unwrap();
        bus.emit_event("batch:progress", serde_json::json!({"line": "y"}))
            .unwrap();
        let events = recorder.0.lock().unwrap();
        assert_eq!(events[0].1["runKey"], "run-test-tag");
        assert!(events[1].1.get("runKey").is_none());
    }

    #[test]
    fn labels_use_the_input_name_or_workflow() {
        assert_eq!(label_for("/papers/draft.pdf", "Review"), "draft.pdf");
        assert_eq!(label_for("/papers/project/", "Review"), "project");
        assert_eq!(label_for("", "Referee report"), "Referee report");
    }
}
