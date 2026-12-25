//! What one install shows and holds: its progress and log, and the lock that keeps
//! installs, repairs and use apart.
use super::{pipeline_home, EngineDownloadProgress, EngineInstallProgress};
use std::collections::{BTreeMap, VecDeque};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};

pub(super) static ENGINE_OPERATION_RUNNING: AtomicBool = AtomicBool::new(false);
/// Counts released engine guards. Installs, repairs, removals, cleanup and
/// runtime use all hold the guard, so a cached measurement of the managed
/// runtime folder taken under an older count may be stale.
pub(super) static ENGINE_GENERATION: std::sync::atomic::AtomicU64 =
    std::sync::atomic::AtomicU64::new(0);
pub(super) static INSTALL_RUNNING: AtomicBool = AtomicBool::new(false);
pub(super) static INSTALL_CANCEL: AtomicBool = AtomicBool::new(false);
pub(super) static INSTALL_CHILD_PID: Mutex<Option<u32>> = Mutex::new(None);
/// Set while the optional graphics-card step (automatic setup, or the step after
/// a parser install) holds the installer gate. Extraction asks it to yield
/// instead of failing a review over an optional download.
pub(super) static GPU_STEP_RUNNING: AtomicBool = AtomicBool::new(false);
pub(super) static INSTALL_PROGRESS: OnceLock<Mutex<InstallProgressState>> = OnceLock::new();

pub(super) const INSTALL_PROGRESS_LOG_LINES: usize = 200;

#[derive(Default)]
pub(super) struct InstallProgressState {
    engine_id: String,
    phases: BTreeMap<String, String>,
    log_lines: VecDeque<String>,
    download: Option<EngineDownloadProgress>,
}

pub(super) fn install_progress_state() -> &'static Mutex<InstallProgressState> {
    INSTALL_PROGRESS.get_or_init(|| Mutex::new(InstallProgressState::default()))
}

pub(super) fn clear_install_progress() {
    *install_progress_state()
        .lock()
        .unwrap_or_else(|error| error.into_inner()) = InstallProgressState::default();
}

pub(super) fn reset_install_progress(engine_id: &str) {
    let mut progress = install_progress_state()
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    *progress = InstallProgressState {
        engine_id: engine_id.to_string(),
        ..InstallProgressState::default()
    };
}

pub(super) fn current_install_progress() -> Option<EngineInstallProgress> {
    let progress = install_progress_state()
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    if progress.engine_id.is_empty() {
        return None;
    }
    Some(EngineInstallProgress {
        engine_id: progress.engine_id.clone(),
        phases: progress.phases.clone(),
        log_lines: progress.log_lines.iter().cloned().collect(),
        download: progress.download.clone(),
    })
}

pub(super) fn record_install_log(line: &str) {
    let mut progress = install_progress_state()
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    if progress.engine_id.is_empty() {
        return;
    }
    if progress.log_lines.len() == INSTALL_PROGRESS_LOG_LINES {
        progress.log_lines.pop_front();
    }
    progress.log_lines.push_back(line.to_string());
}

/// Returns false for a component nested inside the active install, whose work
/// is reported as a single phase of that install.
pub(super) fn record_install_phase(engine_id: &str, phase: &str, status: &str) -> bool {
    let mut progress = install_progress_state()
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    if progress.engine_id != engine_id {
        return false;
    }
    progress
        .phases
        .insert(phase.to_string(), status.to_string());
    true
}

/// Replaces the current transfer; `None` means no transfer is running.
pub(super) fn report_download(
    app: &crate::emit::EventBus,
    download: Option<EngineDownloadProgress>,
) {
    {
        let mut progress = install_progress_state()
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        if !progress.engine_id.is_empty() {
            progress.download = download.clone();
        }
    }
    app.emit_event(
        "engines:download",
        serde_json::json!({ "download": download }),
    )
    .ok();
}

/// Hard ceiling on a managed-engine download.
pub(super) const INSTALL_STEP_TIMEOUT_SECS: u64 = 3600;
pub(super) const INSTALL_LOG_BYTES_PER_STREAM: usize = 4 * 1024 * 1024;
pub(super) const INSTALL_LOG_LINE_BYTES: usize = 64 * 1024;
pub(super) const INSTALL_OUTPUT_GRACE_SECS: u64 = 2;
pub(super) const INSTALL_OUTPUT_POST_KILL_SECS: u64 = 2;

pub(crate) struct InstallGuard {
    lock_file: std::fs::File,
    installing: bool,
}

pub(super) fn acquire_engine_guard(installing: bool) -> Result<InstallGuard, String> {
    if ENGINE_OPERATION_RUNNING.swap(true, Ordering::SeqCst) {
        // "already running" is what waiting extractions look for.
        return Err(
            "PaddleOCR is already running for another review or a setup step. If a review is \
             paused while it reads a PDF, resume or cancel it, then try again."
                .to_string(),
        );
    }
    if installing {
        INSTALL_RUNNING.store(true, Ordering::SeqCst);
    }
    let result = (|| {
        let home = pipeline_home()?;
        std::fs::create_dir_all(&home).map_err(|e| format!("Failed to create ~/.pipeline: {e}"))?;
        let lock_file = std::fs::OpenOptions::new()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .open(home.join("engine.lock"))
            .map_err(|e| format!("Failed to open engine lock: {e}"))?;
        lock_file
            .try_lock()
            .map_err(|e| format!("Another Pipeline process is using managed engines ({e})"))?;
        Ok(InstallGuard {
            lock_file,
            installing,
        })
    })();
    if result.is_err() {
        ENGINE_OPERATION_RUNNING.store(false, Ordering::SeqCst);
        if installing {
            INSTALL_RUNNING.store(false, Ordering::SeqCst);
        }
    } else if installing {
        clear_install_progress();
    }
    result
}

/// True while the gate is held by something other than an install: a
/// detached runtime verification whose caller was cancelled, for example.
/// Extraction may wait for that; installs keep their fail-fast semantics.
pub(crate) fn engine_gate_busy_without_install() -> bool {
    ENGINE_OPERATION_RUNNING.load(Ordering::SeqCst) && !INSTALL_RUNNING.load(Ordering::SeqCst)
}

pub(super) fn acquire_install_guard() -> Result<InstallGuard, String> {
    acquire_engine_guard(true)
}

pub(super) fn unix_millis() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_millis() as u64)
}

fn engine_demand_path() -> Result<PathBuf, String> {
    Ok(pipeline_home()?.join("engine.demand"))
}

fn gpu_step_marker_path() -> Result<PathBuf, String> {
    Ok(pipeline_home()?.join("engine.yieldable"))
}

/// Record that a document needs the managed engine now. Every Pipeline process
/// writes this one file, so a graphics-card step in the app also yields to a
/// command-line review.
pub(crate) fn record_engine_demand() {
    if let Ok(path) = engine_demand_path() {
        let _ = std::fs::write(path, unix_millis().to_string());
    }
}

/// When a document last needed the managed engine, in Unix milliseconds.
pub(super) fn last_engine_demand() -> u64 {
    engine_demand_path()
        .ok()
        .and_then(|path| std::fs::read_to_string(path).ok())
        .and_then(|text| text.trim().parse().ok())
        .unwrap_or(0)
}

/// True when the engine gate is held by the optional graphics-card step, which
/// yields to a waiting extraction: in this process directly, in another one
/// once it sees the demand file.
pub(crate) fn gpu_step_holds_gate(error: &str) -> bool {
    (error.contains("already running") && GPU_STEP_RUNNING.load(Ordering::SeqCst))
        || (error.contains("Another Pipeline process")
            && gpu_step_marker_path().is_ok_and(|path| path.is_file()))
}

/// Held by the optional graphics-card step while it owns the installer gate.
pub(super) struct GpuStep {
    started: u64,
}

impl GpuStep {
    pub(super) fn begin() -> Self {
        GPU_STEP_RUNNING.store(true, Ordering::SeqCst);
        if let Ok(path) = gpu_step_marker_path() {
            let _ = std::fs::write(path, std::process::id().to_string());
        }
        Self {
            started: unix_millis(),
        }
    }

    /// A document asked for the engine after this step started.
    pub(super) fn yield_requested(&self) -> bool {
        last_engine_demand() > self.started
    }
}

fn clear_gpu_step_signal() {
    GPU_STEP_RUNNING.store(false, Ordering::SeqCst);
    if let Ok(path) = gpu_step_marker_path() {
        let _ = std::fs::remove_file(path);
    }
}

impl Drop for GpuStep {
    fn drop(&mut self) {
        // While an install still holds the gate, the paused step's signal
        // stays up until the gate is released: a document polling the gate
        // during the install's remaining cleanup keeps waiting instead of
        // failing as if a user's install were running.
        if !INSTALL_RUNNING.load(Ordering::SeqCst) {
            clear_gpu_step_signal();
        }
    }
}

impl Drop for InstallGuard {
    fn drop(&mut self) {
        if self.installing {
            kill_install_child();
            INSTALL_RUNNING.store(false, Ordering::SeqCst);
        }
        // Before the gate opens, so nobody sees it free under the old count.
        ENGINE_GENERATION.fetch_add(1, Ordering::SeqCst);
        ENGINE_OPERATION_RUNNING.store(false, Ordering::SeqCst);
        let _ = std::fs::File::unlock(&self.lock_file);
        // Only once the gate is free, so a waiter never sees it held by
        // neither a pausable step nor anything it may wait for.
        if self.installing {
            clear_gpu_step_signal();
        }
    }
}

/// Request cancellation of a running install.
pub fn cancel_install() {
    INSTALL_CANCEL.store(true, Ordering::Release);
    kill_install_child();
}

pub(super) fn kill_install_child() {
    let pid = INSTALL_CHILD_PID
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .take();
    if let Some(pid) = pid {
        crate::process_tree::kill_process(pid);
        crate::process_tree::unregister_engine_child_pid(pid);
    }
}

pub(super) fn log(app: &crate::emit::EventBus, line: impl Into<String>) {
    let line = line.into();
    record_install_log(&line);
    app.emit_event("engines:log", serde_json::json!({ "line": line }))
        .ok();
}

pub(super) fn emit_phase(app: &crate::emit::EventBus, engine_id: &str, phase: &str, status: &str) {
    if !record_install_phase(engine_id, phase, status) {
        return;
    }
    app.emit_event(
        "engines:phase",
        serde_json::json!({ "engine": engine_id, "phase": phase, "status": status }),
    )
    .ok();
}

/// Mark whichever phase was running when the install stopped.
pub(super) fn fail_running_phases(app: &crate::emit::EventBus, engine_id: &str) {
    let running: Vec<String> = install_progress_state()
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .phases
        .iter()
        .filter(|(_, status)| *status == "running")
        .map(|(phase, _)| phase.clone())
        .collect();
    for phase in running {
        emit_phase(app, engine_id, &phase, "failed");
    }
}

pub(super) async fn await_install_operation<F, T>(future: F) -> Result<T, String>
where
    F: std::future::Future<Output = T>,
{
    let mut operation = std::pin::pin!(future);
    loop {
        if INSTALL_CANCEL.load(Ordering::Acquire) {
            return Err("Installation cancelled".to_string());
        }
        if let Ok(value) =
            tokio::time::timeout(std::time::Duration::from_millis(200), operation.as_mut()).await
        {
            return Ok(value);
        }
    }
}

#[cfg(test)]
#[path = "lease_tests.rs"]
mod lease_tests;
