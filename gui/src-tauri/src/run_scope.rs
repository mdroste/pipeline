//! Per-run execution scope.
//!
//! A run owns its cancellation state, the child processes it spawned, its
//! console transcript sink, its token totals, the model calls it made outside
//! workflow steps until it assigns them a stage, its frozen settings snapshot, and
//! its API write quota. These used to be process globals, which limited
//! Pipeline to one run at a time. Each run now executes inside a [`RunScope`]
//! carried as a tokio task-local, and as a thread-local inside blocking work
//! started with [`spawn_blocking`], so several runs can share the process.
//!
//! Task-locals do not propagate across `tokio::spawn`, `JoinSet::spawn`, or onto
//! blocking threads. Run code therefore spawns through [`spawn`], [`spawn_in`],
//! and [`spawn_blocking`], which re-enter the caller's scope. Code outside any
//! run (UI commands, model discovery, maintenance under the exclusive pipeline
//! guard) resolves to one shared fallback scope that behaves like the former
//! globals.

pub(crate) mod paddle;

use std::cell::RefCell;
use std::future::Future;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, LazyLock, Mutex};

use crate::pipeline::logging::CallUsage;
use crate::settings::Settings;

pub struct RunScope {
    key: String,
    cancelled: AtomicBool,
    pub(crate) paddle: paddle::PaddlePause,
    /// Advances on every run or pass cancellation, so waiters never miss a
    /// wakeup that races with their subscription.
    epoch: AtomicU64,
    signal: tokio::sync::watch::Sender<u64>,
    /// One registry keeps run and pass cancellation in sync. Each entry owns
    /// one process lifetime, including its captured Windows job handle.
    children: Mutex<Vec<(Option<String>, Arc<crate::process_tree::ScopedChild>)>>,
    /// Pass keys the user cancelled in this run. The executor's retry loop
    /// checks them so a cancelled pass fails instead of retrying.
    cancelled_passes: Mutex<Vec<String>>,
    pub(crate) allowance: std::sync::OnceLock<crate::usage_allowance::Allowance>,
    pub(crate) dispatch_budget: Mutex<crate::pipeline::executor::budget_dispatch::DispatchBudget>,
    usage: Mutex<CallUsage>,
    /// Model calls made outside workflow steps (reading the document with a
    /// model, planning the review) that the run has not yet given a stage.
    stage_calls: Mutex<Vec<crate::models::StepCallRecord>>,
    pub(crate) review_budget: Mutex<Option<Arc<Mutex<crate::pipeline::review_budget::State>>>>,
    log_sink: Mutex<Option<std::fs::File>>,
    /// The saved run this scope writes, once its folder exists.
    run_id: Mutex<Option<String>>,
    settings: Mutex<Option<(u64, Settings)>>,
    pub(crate) write_count: AtomicUsize,
    pub(crate) write_bytes: AtomicUsize,
    /// The Claude Code executable whose subscription sign-in this run verified
    /// on its first Claude call. Later calls in the run reuse it.
    claude_command: tokio::sync::OnceCell<crate::deps::ResolvedCommand>,
}

tokio::task_local! {
    static SCOPE: Arc<RunScope>;
}

thread_local! {
    static BLOCKING_SCOPE: RefCell<Option<Arc<RunScope>>> = const { RefCell::new(None) };
}

static FALLBACK: LazyLock<Arc<RunScope>> = LazyLock::new(|| Arc::new(RunScope::new("shared")));
static ACTIVE: Mutex<Vec<Arc<RunScope>>> = Mutex::new(Vec::new());
static SETTINGS_SEQUENCE: AtomicU64 = AtomicU64::new(1);
/// Upper bound on held stage calls. Planning makes at most five calls, and
/// model extraction one per page range plus repairs.
const MAX_STAGE_CALLS: usize = 256;

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|e| e.into_inner())
}

/// The scope of the run executing on this task or blocking thread, or the
/// shared fallback outside any run.
pub fn current() -> Arc<RunScope> {
    SCOPE
        .try_with(Arc::clone)
        .ok()
        .or_else(|| BLOCKING_SCOPE.with(|cell| cell.borrow().clone()))
        .unwrap_or_else(|| FALLBACK.clone())
}

/// Every registered run scope plus the shared fallback.
pub fn all() -> Vec<Arc<RunScope>> {
    let mut scopes = lock(&ACTIVE).clone();
    scopes.push(FALLBACK.clone());
    scopes
}

/// The registered run scope with this key, if it is still active.
pub fn find(key: &str) -> Option<Arc<RunScope>> {
    lock(&ACTIVE).iter().find(|scope| scope.key == key).cloned()
}

/// Run `fut` inside `scope`.
pub async fn scoped<F: Future>(scope: Arc<RunScope>, fut: F) -> F::Output {
    SCOPE.scope(scope, fut).await
}

/// `tokio::spawn` that keeps the caller's run scope.
pub fn spawn<F>(fut: F) -> tokio::task::JoinHandle<F::Output>
where
    F: Future + Send + 'static,
    F::Output: Send + 'static,
{
    tokio::spawn(SCOPE.scope(current(), fut))
}

/// `JoinSet::spawn` that keeps the caller's run scope.
pub fn spawn_in<T, F>(tasks: &mut tokio::task::JoinSet<T>, fut: F) -> tokio::task::AbortHandle
where
    T: Send + 'static,
    F: Future<Output = T> + Send + 'static,
{
    tasks.spawn(SCOPE.scope(current(), fut))
}

/// The next finished unit of a `JoinSet`, or `None` when none remain. Once the
/// run is cancelled, units have `grace` to stop on their own and report what
/// they spent, counted from the first wait that sees the cancellation (held in
/// `stop_by`). `Err` means a unit outlasted it: a unit that ignores
/// cancellation must not hold the run open, so the caller stops the rest.
pub async fn join_next_until_stopped<T: 'static>(
    tasks: &mut tokio::task::JoinSet<T>,
    stop_by: &mut Option<tokio::time::Instant>,
    grace: std::time::Duration,
) -> Result<Option<Result<T, tokio::task::JoinError>>, String> {
    let deadline = match *stop_by {
        Some(deadline) => deadline,
        None => match crate::cancellation::await_or_cancel(tasks.join_next(), None).await {
            Ok(next) => return Ok(next),
            Err(_) => *stop_by.insert(tokio::time::Instant::now() + grace),
        },
    };
    tokio::time::timeout_at(deadline, tasks.join_next())
        .await
        .map_err(|_| "Pipeline cancelled".to_string())
}

/// `spawn_blocking` that keeps the caller's run scope, so cancellation checks,
/// child registration, and settings reads inside the closure see this run.
pub fn spawn_blocking<F, R>(f: F) -> tokio::task::JoinHandle<R>
where
    F: FnOnce() -> R + Send + 'static,
    R: Send + 'static,
{
    let scope = current();
    tokio::task::spawn_blocking(move || enter_blocking(scope, f))
}

/// Run blocking work on the blocking pool in the caller's run scope and wait
/// for it, so an async command never holds a runtime worker on file I/O or a
/// lock wait. A panic in `f` resumes here, as if `f` had run inline.
pub async fn blocking<F, R>(f: F) -> R
where
    F: FnOnce() -> R + Send + 'static,
    R: Send + 'static,
{
    spawn_blocking(f)
        .await
        .unwrap_or_else(|join| std::panic::resume_unwind(join.into_panic()))
}

/// Run blocking work on this thread inside `scope`, restoring the previous
/// thread scope afterwards (including on panic).
pub fn enter_blocking<R>(scope: Arc<RunScope>, f: impl FnOnce() -> R) -> R {
    struct Restore(Option<Arc<RunScope>>);
    impl Drop for Restore {
        fn drop(&mut self) {
            let previous = self.0.take();
            BLOCKING_SCOPE.with(|cell| *cell.borrow_mut() = previous);
        }
    }
    let previous = BLOCKING_SCOPE.with(|cell| cell.borrow_mut().replace(scope));
    let _restore = Restore(previous);
    f()
}

/// A registered scope. Dropping it removes the scope from the registry; the
/// scope itself lives on while running work still holds it.
pub struct ActiveScope(Arc<RunScope>);

impl ActiveScope {
    pub fn begin(key: impl Into<String>) -> Self {
        let scope = Arc::new(RunScope::new(key));
        lock(&ACTIVE).push(scope.clone());
        Self(scope)
    }

    pub fn scope(&self) -> &Arc<RunScope> {
        &self.0
    }
}

impl Drop for ActiveScope {
    fn drop(&mut self) {
        lock(&ACTIVE).retain(|scope| !Arc::ptr_eq(scope, &self.0));
    }
}

/// Stop tracking a child process after it exits. A PID belongs to exactly one
/// scope, but the exit can be observed from code running outside it.
pub fn forget_child_everywhere(pid: u32) {
    for scope in all() {
        scope.forget_child(pid);
    }
}

impl RunScope {
    fn new(key: impl Into<String>) -> Self {
        Self {
            key: key.into(),
            cancelled: AtomicBool::new(false),
            paddle: Default::default(),
            epoch: AtomicU64::new(0),
            signal: tokio::sync::watch::channel(0).0,
            children: Mutex::new(Vec::new()),
            cancelled_passes: Mutex::new(Vec::new()),
            allowance: Default::default(),
            dispatch_budget: Mutex::default(),
            usage: Mutex::new(CallUsage::default()),
            stage_calls: Mutex::new(Vec::new()),
            review_budget: Mutex::new(None),
            log_sink: Mutex::new(None),
            run_id: Mutex::new(None),
            settings: Mutex::new(None),
            write_count: AtomicUsize::new(0),
            write_bytes: AtomicUsize::new(0),
            claude_command: tokio::sync::OnceCell::new(),
        }
    }

    pub fn key(&self) -> &str {
        &self.key
    }

    pub fn is_fallback(&self) -> bool {
        std::ptr::eq(self, Arc::as_ptr(&FALLBACK))
    }

    pub fn run_id(&self) -> Option<String> {
        lock(&self.run_id).clone()
    }

    pub fn set_run_id(&self, run_id: Option<String>) {
        *lock(&self.run_id) = run_id;
    }

    // --- Cancellation ---

    pub fn is_cancelled(&self) -> bool {
        self.cancelled.load(Ordering::Acquire)
    }

    pub fn epoch(&self) -> u64 {
        self.epoch.load(Ordering::Acquire)
    }

    pub fn subscribe(&self) -> tokio::sync::watch::Receiver<u64> {
        self.signal.subscribe()
    }

    /// Wake every waiter so it re-checks run and pass cancellation.
    pub fn signal(&self) {
        let epoch = self.epoch.fetch_add(1, Ordering::AcqRel) + 1;
        self.signal.send_replace(epoch);
    }

    /// Mark the run cancelled and wake its waiters without killing children.
    pub fn request_cancel(&self) {
        self.cancelled.store(true, Ordering::Release);
        self.signal();
    }

    /// Cancel the run: stop its waiters and force-stop its child processes.
    pub fn cancel(&self) {
        self.request_cancel();
        self.kill_children();
    }

    /// Clear run cancellation. Only the shared fallback is reused across
    /// operations; a run scope stays cancelled once cancelled.
    pub fn reset_cancel(&self) {
        self.cancelled.store(false, Ordering::Release);
    }

    pub fn is_pass_cancelled(&self, pass_key: &str) -> bool {
        lock(&self.cancelled_passes).iter().any(|k| k == pass_key)
    }

    /// Cancel one pass: mark it (so it won't retry), wake waiters, and kill
    /// its subprocesses. Other passes in the wave keep running.
    pub fn cancel_pass(&self, pass_key: &str) {
        lock(&self.cancelled_passes).push(pass_key.to_string());
        self.signal();
        self.kill_pass_children(pass_key);
    }

    pub fn reset_pass_cancels(&self) {
        lock(&self.cancelled_passes).clear();
    }

    // --- Child processes ---

    pub(crate) fn register_child(
        &self,
        pid: u32,
        pass: Option<String>,
    ) -> Arc<crate::process_tree::ScopedChild> {
        let child = crate::process_tree::ScopedChild::new(pid);
        lock(&self.children).push((pass.clone(), child.clone()));
        // Close registration races with both run and pass cancellation.
        if self.is_cancelled()
            || pass
                .as_ref()
                .is_some_and(|pass| self.is_pass_cancelled(pass))
        {
            self.release_child(&child, true);
        }
        child
    }

    pub fn forget_child(&self, pid: u32) {
        for child in self.take_children(|_, child| child.pid == pid) {
            child.finish();
        }
    }

    pub fn has_child(&self, pid: u32) -> bool {
        lock(&self.children)
            .iter()
            .any(|(_, child)| child.pid == pid)
    }

    pub fn kill_children(&self) {
        for child in self.take_children(|_, _| true) {
            child.terminate();
        }
    }

    pub fn kill_pass_children(&self, pass_key: &str) {
        for child in self.take_children(|pass, _| pass.as_deref() == Some(pass_key)) {
            child.terminate();
        }
    }

    fn take_children(
        &self,
        matches: impl Fn(&Option<String>, &crate::process_tree::ScopedChild) -> bool,
    ) -> Vec<Arc<crate::process_tree::ScopedChild>> {
        let mut taken = Vec::new();
        lock(&self.children).retain(|(pass, child)| {
            if !matches(pass, child) {
                return true;
            }
            taken.push(child.clone());
            false
        });
        taken
    }

    pub(crate) fn terminate_child(&self, pid: u32) -> bool {
        let children = self.take_children(|_, child| child.pid == pid);
        let found = !children.is_empty();
        for child in children {
            child.terminate();
        }
        found
    }

    pub(crate) fn release_child(
        &self,
        child: &Arc<crate::process_tree::ScopedChild>,
        terminate: bool,
    ) {
        lock(&self.children).retain(|(_, registered)| !Arc::ptr_eq(registered, child));
        if terminate {
            child.terminate();
        } else {
            child.finish();
        }
    }

    // --- Usage and transcript ---

    pub fn reset_usage(&self) {
        *lock(&self.usage) = CallUsage::default();
    }

    pub fn add_usage(&self, usage: CallUsage) {
        lock(&self.usage).add_usage(usage);
    }

    pub fn usage(&self) -> CallUsage {
        *lock(&self.usage)
    }

    /// Hold one model call made outside a workflow step until the run assigns
    /// it to a stage. Calls outside any run are not kept, and the list is
    /// bounded; the run's usage total still counts every call.
    pub fn record_stage_call(&self, record: crate::models::StepCallRecord) {
        if self.is_fallback() {
            return;
        }
        let mut calls = lock(&self.stage_calls);
        if calls.len() < MAX_STAGE_CALLS {
            calls.push(record);
        }
    }

    /// The held stage calls in the order they finished, leaving none behind.
    pub fn take_stage_calls(&self) -> Vec<crate::models::StepCallRecord> {
        std::mem::take(&mut *lock(&self.stage_calls))
    }

    /// Drops held stage calls. A batch runs several jobs in one scope, and a
    /// job that failed during preparation must not charge them to the next.
    pub fn reset_stage_calls(&self) {
        lock(&self.stage_calls).clear();
    }

    pub fn set_log_sink(&self, file: Option<std::fs::File>) {
        *lock(&self.log_sink) = file;
    }

    pub fn with_log_sink(&self, write: impl FnOnce(&mut std::fs::File)) {
        if let Some(file) = lock(&self.log_sink).as_mut() {
            write(file);
        }
    }

    // --- Settings snapshot and write quota ---

    /// Freeze `settings` as this run's snapshot; returns the token that
    /// releases exactly this snapshot.
    pub fn freeze_settings(&self, settings: Settings) -> u64 {
        let token = SETTINGS_SEQUENCE.fetch_add(1, Ordering::Relaxed);
        let started = paddle::Clock::of(std::time::Instant::now(), self);
        *lock(&self.dispatch_budget) =
            crate::pipeline::executor::budget_dispatch::DispatchBudget::new(
                crate::pipeline::executor::budget::RunBudget::from_settings(&settings),
                token,
                started,
            );
        *lock(&self.settings) = Some((token, settings));
        token
    }

    pub fn release_settings(&self, token: u64) {
        let mut snapshot = lock(&self.settings);
        if snapshot.as_ref().map(|(t, _)| *t) == Some(token) {
            *snapshot = None;
            *lock(&self.dispatch_budget) = Default::default();
        }
    }

    pub fn frozen_settings(&self) -> Option<Settings> {
        lock(&self.settings).as_ref().map(|(_, s)| s.clone())
    }

    /// One value read from the frozen settings, without cloning them all.
    pub fn read_frozen_settings<T>(&self, read: impl FnOnce(&Settings) -> T) -> Option<T> {
        lock(&self.settings).as_ref().map(|(_, s)| read(s))
    }

    pub fn reset_write_budget(&self) {
        self.write_count.store(0, Ordering::SeqCst);
        self.write_bytes.store(0, Ordering::SeqCst);
    }

    // --- Provider executable ---

    /// Only caches the executable for a run. Authentication must be checked
    /// before every process; the shared fallback does not cache even the path.
    pub(crate) fn claude_command(&self) -> &tokio::sync::OnceCell<crate::deps::ResolvedCommand> {
        &self.claude_command
    }
}

#[cfg(test)]
pub(crate) mod fixtures {
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Arc;

    /// A local OpenAI-compatible server that lists one model, then accepts
    /// every model call and never answers it. Returns its URL and the number
    /// of model calls received.
    pub(crate) fn hanging_provider() -> (String, Arc<AtomicUsize>) {
        use std::io::{BufRead, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let calls = Arc::new(AtomicUsize::new(0));
        let counter = calls.clone();
        std::thread::spawn(move || {
            let mut unanswered = Vec::new();
            for stream in listener.incoming() {
                let Ok(stream) = stream else { continue };
                let mut reader = std::io::BufReader::new(stream);
                let mut request = String::new();
                if reader.read_line(&mut request).is_err() {
                    continue;
                }
                loop {
                    let mut line = String::new();
                    if reader.read_line(&mut line).unwrap_or(0) == 0 || line == "\r\n" {
                        break;
                    }
                }
                if request.starts_with("GET") {
                    // vLLM is given several calls at once, as other providers are.
                    let reply = r#"{"data":[{"id":"fixture","owned_by":"vllm"}]}"#;
                    let _ = write!(
                        reader.into_inner(),
                        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{reply}",
                        reply.len()
                    );
                } else {
                    counter.fetch_add(1, Ordering::SeqCst);
                    unanswered.push(reader);
                }
            }
        });
        (format!("http://{address}/v1"), calls)
    }

    /// Waits until `calls` reaches `count` on the given provider.
    pub(crate) async fn until_called(calls: &AtomicUsize, count: usize) {
        let started = std::time::Instant::now();
        while calls.load(Ordering::SeqCst) < count {
            assert!(
                started.elapsed() < std::time::Duration::from_secs(20),
                "the provider never received the call"
            );
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn block_on<F: Future>(fut: F) -> F::Output {
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap()
            .block_on(fut)
    }

    #[test]
    fn scopes_isolate_cancellation_children_and_usage() {
        let a = ActiveScope::begin("scope-test-a");
        let b = ActiveScope::begin("scope-test-b");
        // PIDs above i32::MAX are never signalled.
        let pid = u32::MAX - 7;
        block_on(scoped(a.scope().clone(), async {
            current().register_child(pid, Some("technical/claude".into()));
            current().add_usage(CallUsage {
                input_tokens: 5,
                ..Default::default()
            });
        }));
        assert!(a.scope().has_child(pid));
        assert!(!b.scope().has_child(pid));
        assert_eq!(a.scope().usage().input_tokens, 5);
        assert_eq!(b.scope().usage().input_tokens, 0);

        a.scope().cancel_pass("technical/claude");
        assert!(a.scope().is_pass_cancelled("technical/claude"));
        assert!(!b.scope().is_pass_cancelled("technical/claude"));

        a.scope().request_cancel();
        assert!(a.scope().is_cancelled());
        assert!(!b.scope().is_cancelled());

        forget_child_everywhere(pid);
        assert!(!a.scope().has_child(pid));
    }

    #[test]
    fn spawned_and_blocking_work_inherit_the_scope() {
        let run = ActiveScope::begin("scope-test-inherit");
        let key = run.scope().key().to_string();
        let (spawned, blocking) = block_on(scoped(run.scope().clone(), async {
            let spawned = spawn(async { current().key().to_string() }).await.unwrap();
            let blocking = spawn_blocking(|| current().key().to_string())
                .await
                .unwrap();
            (spawned, blocking)
        }));
        assert_eq!(spawned, key);
        assert_eq!(blocking, key);
        assert!(current().is_fallback());
    }

    #[test]
    fn join_set_work_inherits_the_scope() {
        let run = ActiveScope::begin("scope-test-join-set");
        let key = run.scope().key().to_string();
        let joined = block_on(scoped(run.scope().clone(), async {
            let mut tasks = tokio::task::JoinSet::new();
            spawn_in(&mut tasks, async { current().key().to_string() });
            tasks.join_next().await.unwrap().unwrap()
        }));
        assert_eq!(joined, key);
    }

    #[test]
    fn a_unit_that_ignores_cancellation_cannot_hold_the_run_open() {
        let run = ActiveScope::begin("scope-test-stubborn-unit");
        let grace = std::time::Duration::from_millis(50);
        block_on(scoped(run.scope().clone(), async {
            let mut tasks = tokio::task::JoinSet::new();
            spawn_in(&mut tasks, async { "finished" });
            spawn_in(&mut tasks, std::future::pending::<&str>());
            let mut stop_by = None;
            // Nothing stops a unit before the run is cancelled.
            let first = join_next_until_stopped(&mut tasks, &mut stop_by, grace)
                .await
                .unwrap();
            assert_eq!(first.unwrap().unwrap(), "finished");
            assert!(stop_by.is_none());

            current().request_cancel();
            let stopped = tokio::time::timeout(
                std::time::Duration::from_secs(5),
                join_next_until_stopped(&mut tasks, &mut stop_by, grace),
            )
            .await
            .expect("the wait must end with the grace period");
            assert_eq!(stopped.unwrap_err(), "Pipeline cancelled");
            assert_eq!(tasks.len(), 1);
        }));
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
            ("pipeline/executor/budget_estimate.rs", 1),
            // The shared ChatGPT connection outlives every run that uses it:
            // its launch, its startup thread cleanup and that cleanup's journal
            // write, the Settings status read, a recovery action's journal
            // write, and showing a saved receipt in its folder all run outside
            // any Review and read no run state.
            ("pipeline/codex_server/connection.rs", 6),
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

    #[test]
    fn registry_tracks_active_scopes() {
        let run = ActiveScope::begin("scope-test-registry");
        assert!(find("scope-test-registry").is_some());
        drop(run);
        assert!(find("scope-test-registry").is_none());
    }

    #[test]
    fn stage_calls_stay_with_their_run_and_are_taken_once() {
        let call = |model: &str| crate::models::StepCallRecord {
            model: model.into(),
            ..Default::default()
        };
        let run = ActiveScope::begin("scope-test-stage-calls");
        let other = ActiveScope::begin("scope-test-stage-calls-other");
        FALLBACK.record_stage_call(call("outside a run"));
        block_on(scoped(run.scope().clone(), async move {
            current().record_stage_call(call("planning"));
            // Range calls run in spawned tasks that keep the run's scope.
            spawn(async move { current().record_stage_call(call("extraction")) })
                .await
                .unwrap();
        }));
        let held: Vec<String> = run
            .scope()
            .take_stage_calls()
            .into_iter()
            .map(|call| call.model)
            .collect();
        assert_eq!(held, ["planning", "extraction"]);
        assert!(run.scope().take_stage_calls().is_empty());
        assert!(other.scope().take_stage_calls().is_empty());
        assert!(FALLBACK.take_stage_calls().is_empty());

        for _ in 0..MAX_STAGE_CALLS + 3 {
            run.scope().record_stage_call(call("repair"));
        }
        assert_eq!(run.scope().take_stage_calls().len(), MAX_STAGE_CALLS);
    }
}
