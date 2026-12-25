//! What a review keeps with its run: token totals, model calls made outside
//! workflow steps until the run assigns them a stage, the frozen settings
//! snapshot, its budgets, and its API write quota.
//!
//! The run itself (cancellation and child processes) is a
//! [`run_scope::RunScope`], which tools use without knowing about reviews. This
//! state is attached to that scope, so there is one record per run and it
//! follows the run onto every task and thread that keeps the scope.

use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

use crate::models::StepCallRecord;
use crate::pipeline::budget::dispatch::DispatchBudget;
use crate::pipeline::budget::RunBudget;
use crate::pipeline::logging::CallUsage;
use crate::run_scope::{self, paddle, RunScope};
use crate::settings::Settings;

#[derive(Default)]
pub(crate) struct ReviewState {
    pub(crate) allowance: OnceLock<crate::usage_allowance::Allowance>,
    pub(crate) dispatch_budget: Mutex<DispatchBudget>,
    usage: Mutex<CallUsage>,
    /// Model calls made outside workflow steps (reading the document with a
    /// model, planning the review) that the run has not yet given a stage.
    stage_calls: Mutex<Vec<StepCallRecord>>,
    pub(crate) review_budget: Mutex<Option<Arc<Mutex<crate::pipeline::budget::review::State>>>>,
    settings: Mutex<Option<(u64, Settings)>>,
    pub(crate) write_count: AtomicUsize,
    pub(crate) write_bytes: AtomicUsize,
    /// The Claude Code executable whose subscription sign-in this run verified
    /// on its first Claude call. Later calls in the run reuse it.
    claude_command: tokio::sync::OnceCell<crate::deps::ResolvedCommand>,
}

static SETTINGS_SEQUENCE: AtomicU64 = AtomicU64::new(1);
/// Upper bound on held stage calls. Planning makes at most five calls, and
/// model extraction one per page range plus repairs.
const MAX_STAGE_CALLS: usize = 256;

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|e| e.into_inner())
}

/// The review state of a run scope.
pub(crate) trait ReviewRun {
    fn review(&self) -> &ReviewState;

    fn reset_usage(&self) {
        *lock(&self.review().usage) = CallUsage::default();
    }

    fn add_usage(&self, usage: CallUsage) {
        lock(&self.review().usage).add_usage(usage);
    }

    fn usage(&self) -> CallUsage {
        *lock(&self.review().usage)
    }

    /// Hold one model call made outside a workflow step until the run assigns
    /// it to a stage. Calls outside any run are not kept, and the list is
    /// bounded; the run's usage total still counts every call.
    fn record_stage_call(&self, record: StepCallRecord);

    /// The held stage calls in the order they finished, leaving none behind.
    fn take_stage_calls(&self) -> Vec<StepCallRecord> {
        std::mem::take(&mut *lock(&self.review().stage_calls))
    }

    /// Drops held stage calls. A batch runs several jobs in one scope, and a
    /// job that failed during preparation must not charge them to the next.
    fn reset_stage_calls(&self) {
        lock(&self.review().stage_calls).clear();
    }

    /// Freeze `settings` as this run's snapshot; returns the token that
    /// releases exactly this snapshot.
    fn freeze_settings(&self, settings: Settings) -> u64;

    fn release_settings(&self, token: u64) {
        let mut snapshot = lock(&self.review().settings);
        if snapshot.as_ref().map(|(t, _)| *t) == Some(token) {
            *snapshot = None;
            *lock(&self.review().dispatch_budget) = Default::default();
        }
    }

    fn frozen_settings(&self) -> Option<Settings> {
        lock(&self.review().settings)
            .as_ref()
            .map(|(_, s)| s.clone())
    }

    /// One value read from the frozen settings, without cloning them all.
    fn read_frozen_settings<T>(&self, read: impl FnOnce(&Settings) -> T) -> Option<T> {
        lock(&self.review().settings).as_ref().map(|(_, s)| read(s))
    }

    fn reset_write_budget(&self) {
        self.review().write_count.store(0, Ordering::SeqCst);
        self.review().write_bytes.store(0, Ordering::SeqCst);
    }

    /// Only caches the executable for a run. Authentication must be checked
    /// before every process; the shared fallback does not cache even the path.
    fn claude_command(&self) -> &tokio::sync::OnceCell<crate::deps::ResolvedCommand> {
        &self.review().claude_command
    }
}

impl ReviewRun for RunScope {
    fn review(&self) -> &ReviewState {
        self.attached()
    }

    fn record_stage_call(&self, record: StepCallRecord) {
        if self.is_fallback() {
            return;
        }
        let mut calls = lock(&self.review().stage_calls);
        if calls.len() < MAX_STAGE_CALLS {
            calls.push(record);
        }
    }

    fn freeze_settings(&self, settings: Settings) -> u64 {
        let token = SETTINGS_SEQUENCE.fetch_add(1, Ordering::Relaxed);
        let started = paddle::Clock::of(std::time::Instant::now(), self);
        *lock(&self.review().dispatch_budget) =
            DispatchBudget::new(RunBudget::from_settings(&settings), token, started);
        *lock(&self.review().settings) = Some((token, settings));
        token
    }
}

/// Per-run cleanup. A batch holds `PipelineGuard` across several jobs, so each
/// job must close its own log sink and API read/write windows on every return
/// path, including extraction or provider failures.
pub(crate) struct RunStateGuard {
    scope: Arc<run_scope::RunScope>,
}

/// Reset per-job state in the current run scope. Cancellation is not reset: a
/// run scope stays cancelled once cancelled, so a stop that lands before the
/// job starts cannot be erased here.
pub(crate) fn begin_run_state() -> RunStateGuard {
    let scope = run_scope::current();
    if scope.is_fallback() {
        scope.reset_cancel();
    }
    scope.reset_pass_cancels();
    scope.reset_usage();
    scope.reset_stage_calls();
    scope.set_log_sink(None);
    scope.set_run_id(None);
    scope.reset_write_budget();
    RunStateGuard { scope }
}

impl Drop for RunStateGuard {
    fn drop(&mut self) {
        self.scope.set_log_sink(None);
        self.scope.reset_pass_cancels();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::run_scope::paddle::Clock;
    use crate::run_scope::{scoped, ActiveScope};
    use std::time::{Duration, Instant};

    #[tokio::test]
    async fn usage_stays_with_its_run() {
        let a = ActiveScope::begin("review-usage-a");
        let b = ActiveScope::begin("review-usage-b");
        scoped(a.scope().clone(), async {
            run_scope::current().add_usage(CallUsage {
                input_tokens: 5,
                ..Default::default()
            });
        })
        .await;
        assert_eq!(a.scope().usage().input_tokens, 5);
        assert_eq!(b.scope().usage().input_tokens, 0);
    }

    /// A batch runs every job in one scope. Calls a failed job left behind
    /// must not appear in the next job's report.
    #[test]
    fn each_job_starts_without_the_previous_jobs_stage_calls() {
        let run = run_scope::ActiveScope::begin("batch-stage-calls");
        let scope = run.scope().clone();
        scope.record_stage_call(StepCallRecord {
            model: "previous paper".into(),
            ..Default::default()
        });
        run_scope::enter_blocking(scope.clone(), || {
            let _job = begin_run_state();
        });
        assert!(scope.take_stage_calls().is_empty());
    }

    #[tokio::test]
    async fn paused_time_does_not_consume_parser_or_review_limits() {
        let run = ActiveScope::begin("paused-time");
        scoped(run.scope().clone(), async {
            let scope = run.scope();
            let bus: crate::emit::EventBus = Arc::new(crate::emit::NullEvents);
            let input = tempfile::tempdir().unwrap();
            let settings = crate::settings::Settings {
                review_max_minutes: 1,
                ..Default::default()
            };
            let started = Instant::now() - Duration::from_secs(70);
            let _budget = crate::pipeline::budget::review::begin(&settings, started);
            scope.freeze_settings(settings.clone());
            lock(&scope.review().dispatch_budget).started = Some(Clock::from_start(started));
            let first_call = || crate::pipeline::budget::dispatch::reserve(None, true).map(|_| ());
            let clock = Clock::from_start(started);
            let session = scope.paddle_session(&bus, input.path().join(".pause"));
            scope.set_paddle_paused(true).unwrap();
            scope.paddle.began(started + Duration::from_secs(5));
            assert!(clock.elapsed() < Duration::from_secs(10));
            crate::pipeline::budget::review::check().unwrap();
            scope.set_paddle_paused(false).unwrap();
            session.finish(Ok(())).await.unwrap();
            assert!(clock.elapsed() < Duration::from_secs(10));
            crate::pipeline::budget::review::check().unwrap();
            first_call().unwrap();
            // Time that was not paused still counts.
            lock(&scope.review().dispatch_budget).started =
                Some(Clock::from_start(started - Duration::from_secs(60)));
            assert!(first_call().unwrap_err().contains("time limit"));
            assert!(Clock::start().adjusted_start() <= Instant::now());
        })
        .await;
    }

    /// Every spawn site under these folders either re-enters the run scope or
    /// is named here with the reason it owns no run state. Reviews lost Stop,
    /// usage, and process ownership to a raw `JoinSet::spawn` once already.
    #[test]
    fn review_runtime_spawns_keep_the_run_scope() {
        const RAW_SPAWNS: &[&str] = &[
            "tokio::spawn(",
            "tokio::task::spawn(",
            "tokio::task::spawn_blocking(",
            "tauri::async_runtime::spawn(",
            "tauri::async_runtime::spawn_blocking(",
            "tasks.spawn(",
            "tasks.spawn_blocking(",
            ".spawn(async",
        ];
        // Each entry is one Review-reachable site outside any single run.
        const OWNED_OUTSIDE_A_RUN: &[(&str, usize)] = &[
            // The launch preview runs before a run exists.
            ("pipeline/executor/estimate.rs", 1),
            // The shared ChatGPT connection outlives every run that uses it:
            // its launch, its startup thread cleanup and that cleanup's journal
            // write, the watch that stops it when unused, the Settings status
            // read, a recovery action's journal write, and showing a saved
            // receipt in its folder all run outside any Review and read no run
            // state.
            ("pipeline/codex_server/connection.rs", 7),
            // Interrupting a dropped turn, or deleting the thread of a settled
            // call that was cut short or left open for a correction that never
            // came, outlives its run; none of them reads a scope.
            ("pipeline/codex_server/attempt.rs", 3),
            // Shared History scans outlive callers and read no per-run state.
            ("runs/history_reads.rs", 2),
        ];
        fn visit(dir: &std::path::Path, found: &mut Vec<(String, usize)>, root: &std::path::Path) {
            for entry in std::fs::read_dir(dir).unwrap().flatten() {
                let path = entry.path();
                if path.is_dir() {
                    if path.file_name().is_some_and(|name| name != "tests") {
                        visit(&path, found, root);
                    }
                    continue;
                }
                let name = path.file_name().unwrap().to_string_lossy();
                if !name.ends_with(".rs") || name.ends_with("tests.rs") {
                    continue;
                }
                let source = std::fs::read_to_string(&path).unwrap();
                // Test modules sit at the end of each file and may spawn freely.
                let production = source.split("#[cfg(test)]\nmod ").next().unwrap();
                let raw = production
                    .lines()
                    .filter(|line| !line.trim_start().starts_with("//"))
                    .filter(|line| RAW_SPAWNS.iter().any(|spawn| line.contains(spawn)))
                    .count();
                if raw > 0 {
                    let relative = path.strip_prefix(root).unwrap();
                    found.push((relative.to_string_lossy().replace('\\', "/"), raw));
                }
            }
        }
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        let mut found = Vec::new();
        for module in ["pipeline", "commands/run", "runs", "document_bundle"] {
            visit(&root.join(module), &mut found, &root);
        }
        found.sort();
        let mut expected: Vec<(String, usize)> = OWNED_OUTSIDE_A_RUN
            .iter()
            .map(|(path, count)| (path.to_string(), *count))
            .collect();
        expected.sort();
        assert_eq!(found, expected);
    }

    #[tokio::test]
    async fn stage_calls_stay_with_their_run_and_are_taken_once() {
        let call = |model: &str| StepCallRecord {
            model: model.into(),
            ..Default::default()
        };
        let run = ActiveScope::begin("scope-test-stage-calls");
        let other = ActiveScope::begin("scope-test-stage-calls-other");
        let fallback = run_scope::current();
        assert!(fallback.is_fallback());
        fallback.record_stage_call(call("outside a run"));
        scoped(run.scope().clone(), async move {
            run_scope::current().record_stage_call(call("planning"));
            // Range calls run in spawned tasks that keep the run's scope.
            run_scope::spawn(
                async move { run_scope::current().record_stage_call(call("extraction")) },
            )
            .await
            .unwrap();
        })
        .await;
        let held: Vec<String> = run
            .scope()
            .take_stage_calls()
            .into_iter()
            .map(|call| call.model)
            .collect();
        assert_eq!(held, ["planning", "extraction"]);
        assert!(run.scope().take_stage_calls().is_empty());
        assert!(other.scope().take_stage_calls().is_empty());
        assert!(fallback.take_stage_calls().is_empty());

        for _ in 0..MAX_STAGE_CALLS + 3 {
            run.scope().record_stage_call(call("repair"));
        }
        assert_eq!(run.scope().take_stage_calls().len(), MAX_STAGE_CALLS);
    }
}
