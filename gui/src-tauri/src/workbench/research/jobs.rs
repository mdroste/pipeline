//! Workspace-owned local queue. No database gate or worker spans a process wait.
//!
//! Jobs in one project run one at a time, in the order they were queued, so two
//! commands never race on its files. Nothing else in the project waits for them:
//! a write is refused only if it touches a queued or running job's declared
//! inputs, outputs, or working copy, and the refusal names the job. A Files
//! interpreter session counts only while it runs a command: an idle session
//! claims no files and holds nothing, though whole-project changes still wait.
//!
//! A job is owned by its turn (it stops with the turn) or detached (stopped from
//! the job view). Each job records the process instance that started it. A queued
//! or running job whose instance has ended becomes `outcome_unknown` and never
//! restarts. Reconciling applies a completed finalization journal only after
//! re-hashing every adopted blob. Dismissing an unknown job records only that
//! the researcher has seen it (`validation.dismissedAt`); its outcome stays unknown. Shutdown cancels jobs and waits long enough for
//! a Stata launcher's 30-second cooperative stop.
//!
//! Pipeline can be open twice on one store, so another instance's job may be
//! alive. An instance holds its own lock file from before its first job row until
//! it exits; the operating system lets go of it on a crash, which is how a later
//! launch tells an ended instance from a live one. The per-project job slot can't
//! answer this: queued jobs and finalization don't hold it, and probing it could
//! refuse a real job that is starting.
use super::execution::*;
use super::{
    new_id, now, open_connection, tool_response, validate_id, Store, WorkbenchError,
    WorkbenchResult,
};
use rusqlite::{params, OptionalExtension};
use serde::Serialize;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};
use tokio::sync::{oneshot, Semaphore, SemaphorePermit};

mod claims;
mod instance;
mod logs;

use claims::ActiveJob;
pub(crate) use claims::{
    ensure_copy_free, ensure_free_for_console, ensure_paths_free, ensure_project_free,
    ensure_project_idle, execution_active, has_active, workspace_busy,
};
#[cfg(test)]
pub(crate) use claims::{hold_folder_for_test, workspace_active};
#[cfg(all(test, unix))]
pub(crate) use instance::instance_alive;
#[cfg(test)]
pub(crate) use instance::instance_lock_path;
pub(crate) use instance::{execution_live, hold_instance, process_instance};
use instance::{probe_instance, Instance, JOB_INSTANCE};
#[cfg(test)]
use logs::page_end;
use logs::JobLog;
pub(crate) use logs::{append_log, artifact_log, forget_artifact_log, start_log};
pub use logs::{execution_output, log_page, ExecutionOutput, JobLogPage};

static LIMIT: Semaphore = Semaphore::const_new(2);
static STOPPING: AtomicBool = AtomicBool::new(false);
static INSTANCE: OnceLock<String> = OnceLock::new();
static PENDING: OnceLock<Mutex<Vec<PreparedExecution>>> = OnceLock::new();
static ACTIVE: OnceLock<Mutex<HashMap<String, ActiveJob>>> = OnceLock::new();
/// The last job launched in each project; it signals by dropping its sender.
type Turns = HashMap<(PathBuf, String), oneshot::Receiver<()>>;
static TURNS: OnceLock<Mutex<Turns>> = OnceLock::new();
static LOGS: OnceLock<Mutex<HashMap<String, JobLog>>> = OnceLock::new();
/// This process's lock file in each store it has work in.
static HELD: OnceLock<Mutex<HashMap<PathBuf, fs::File>>> = OnceLock::new();
fn pending() -> &'static Mutex<Vec<PreparedExecution>> {
    PENDING.get_or_init(Mutex::default)
}
fn active() -> &'static Mutex<HashMap<String, ActiveJob>> {
    ACTIVE.get_or_init(Mutex::default)
}
pub(crate) fn reserve_artifact_slot() -> WorkbenchResult<SemaphorePermit<'static>> {
    LIMIT.try_acquire().map_err(|_| {
        WorkbenchError::conflict("Two local jobs are running. Stop one or wait for it to finish.")
    })
}

// Lets a test look at the project in the moment before the queue lets go of it.
#[cfg(test)]
thread_local! {
    pub(crate) static BEFORE_LOCK_RELEASE: std::cell::Cell<Option<Box<dyn FnOnce()>>> =
        const { std::cell::Cell::new(None) };
    /// Makes the step after the receipt's commit fail, as a busy database would.
    pub(crate) static FAIL_AFTER_PREPARE: std::cell::Cell<bool> =
        const { std::cell::Cell::new(false) };
}

pub(crate) fn queue(
    store: &Store,
    request: RunExecutionRequest,
    owner: &str,
    origin: Option<(&str, &str, &str)>,
) -> WorkbenchResult<ResearchExecution> {
    if STOPPING.load(Ordering::Acquire) {
        return Err(
            WorkbenchError::invalid("The application is stopping its local jobs").transient(),
        );
    }
    if !matches!(owner, "detached" | "turn") || (owner == "turn" && origin.is_none()) {
        return Err(WorkbenchError::invalid(
            "Turn-owned jobs require an active research-tool caller",
        ));
    }
    validate_id("operation id", &request.operation_id)?;
    hold_instance(store)?;
    let fingerprint = crate::sha256::hex(
        &serde_json::to_vec(&json!({"request":request,"owner":owner,"origin":origin}))
            .map_err(|e| WorkbenchError::storage("Failed to encode job request", e))?,
    );
    let prior: Option<(String, String)> = open_connection(store)?
        .query_row(
            "SELECT execution_id,request_hash FROM execution_jobs WHERE operation_id=?1",
            [&request.operation_id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()
        .map_err(|e| WorkbenchError::storage("Failed to inspect job receipt", e))?;
    if let Some((id, old)) = prior {
        if old != fingerprint {
            return Err(WorkbenchError::conflict(
                "Job operation ID was reused with different arguments",
            ));
        }
        return get_execution(store, &id);
    }
    if active().lock().unwrap_or_else(|e| e.into_inner()).len() >= 16 {
        return Err(WorkbenchError::invalid("The local queue is full (16 jobs)").transient());
    }
    let ownership = JobOwnership {
        request_hash: &fingerprint,
        owner,
    };
    match prepare_owned_execution(store, request.clone(), origin, Some(ownership))? {
        PreparedOrExisting::Existing(e) => Ok(*e),
        PreparedOrExisting::Prepared(p, guard) => {
            // The receipt and its job row are committed together. A step
            // after that can still fail, so the receipt is then closed rather
            // than left 'queued' with nothing to run it.
            let execution_id = p.execution_id.clone();
            let (p, receipt) = match listed_receipt(store, owner, origin, p) {
                Ok(Listed::Queued(p, receipt)) => (p, *receipt),
                Ok(Listed::Stopped(message)) => {
                    drop(guard);
                    return Err(WorkbenchError::conflict(message));
                }
                Err(error) => {
                    close_unlisted(store, &execution_id, &error);
                    drop(guard);
                    return Err(error);
                }
            };
            // A refused job was never listed. The project stays locked until
            // the job has claimed its files.
            active()
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .insert(p.execution_id.clone(), ActiveJob::new(&p.profile));
            #[cfg(test)]
            BEFORE_LOCK_RELEASE.with(|probe| {
                if let Some(check) = probe.take() {
                    check();
                }
            });
            pending().lock().unwrap_or_else(|e| e.into_inner()).push(*p);
            QUEUED.notify_one();
            drop(guard);
            // A turn can stop waiting for its blocking worker at any point.
            // Hand off here, even on Stop, so the queue finalizes the receipt
            // and releases the project without waiting for another job.
            if owner == "turn" {
                launch_pending();
            }
            Ok(receipt)
        }
    }
}

enum Listed {
    Queued(Box<PreparedExecution>, Box<ResearchExecution>),
    Stopped(&'static str),
}

/// The steps between a committed receipt and listing its job.
fn listed_receipt(
    store: &Store,
    owner: &str,
    origin: Option<(&str, &str, &str)>,
    p: Box<PreparedExecution>,
) -> WorkbenchResult<Listed> {
    #[cfg(test)]
    if FAIL_AFTER_PREPARE.with(|fail| fail.replace(false)) {
        return Err(WorkbenchError::storage(
            "Failed to read the job receipt",
            "database is locked",
        ));
    }
    // A turn stopped while the job was being prepared found nothing to
    // cancel, so the job ends here unrun.
    if owner == "turn" && origin_turn_stopped(store, origin)? {
        open_connection(store)?
            .execute(
                "UPDATE execution_jobs SET cancel_requested=1 WHERE execution_id=?1",
                [&p.execution_id],
            )
            .map_err(|e| WorkbenchError::storage("Failed to record job ownership", e))?;
        let message =
            "The turn was stopped before this job was queued, so the command did not run.";
        finalize_execution(
            store,
            *p,
            super::execution::ExecutionOutput::stopped_unstarted(message),
        )?;
        return Ok(Listed::Stopped(message));
    }
    let receipt = get_execution(store, &p.execution_id)?;
    Ok(Listed::Queued(p, Box::new(receipt)))
}

/// Best effort: a receipt whose job was never listed did not run. If this
/// write also fails, the next start reconciles the receipt.
fn close_unlisted(store: &Store, execution_id: &str, error: &WorkbenchError) {
    let Ok(connection) = open_connection(store) else {
        return;
    };
    let _ = connection.execute(
        "UPDATE research_executions SET outcome='failed', ended_at=?2, validation_json=json_set(validation_json,'$.processStarted',json('false'),'$.queueError',?3) WHERE id=?1 AND outcome='queued'",
        params![execution_id, now(), error.message],
    );
}

/// Whether the provider turn a turn-owned job came from has been stopped.
fn origin_turn_stopped(store: &Store, origin: Option<(&str, &str, &str)>) -> WorkbenchResult<bool> {
    let Some((binding, turn, _)) = origin else {
        return Ok(false);
    };
    let thread: Option<String> = open_connection(store)?
        .query_row(
            "SELECT provider_thread_id FROM session_bindings WHERE id=?1",
            [binding],
            |r| r.get(0),
        )
        .optional()
        .map_err(|e| WorkbenchError::storage("Failed to read the job's conversation", e))?;
    Ok(thread.is_some_and(|thread| turn_stopped(&thread, turn)))
}

/// Takes this job's place in its project's line: the receiver, if any, ends
/// when the job before it does.
fn join_line(p: &PreparedExecution) -> (oneshot::Sender<()>, Option<oneshot::Receiver<()>>) {
    let (done, finished) = oneshot::channel();
    let mut turns = TURNS
        .get_or_init(Mutex::default)
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    turns.retain(|_, tail| matches!(tail.try_recv(), Err(oneshot::error::TryRecvError::Empty)));
    let key = (
        p.store.root_path().to_path_buf(),
        p.profile.workspace_id.clone(),
    );
    (done, turns.insert(key, finished))
}
fn stop_requested(id: &str) -> bool {
    cancelled_executions()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .contains(id)
}
/// Waits for the job ahead, or until this one is stopped. A stopped job records
/// its receipt at once but keeps its place, so the job behind it still waits
/// for the one that is running.
async fn wait_for_turn(id: &str, ahead: &mut Option<oneshot::Receiver<()>>) {
    while let Some(finished) = ahead.as_mut() {
        tokio::select! {
            _ = finished => *ahead = None,
            _ = tokio::time::sleep(Duration::from_millis(200)) => {
                if stop_requested(id) {
                    return;
                }
            }
        }
    }
}
/// Waits for a place among the jobs that may run at once, or until this job is
/// stopped, which needs no place: a stopped job only records its receipt.
async fn wait_for_slot<'a>(id: &str, limit: &'a Semaphore) -> Option<SemaphorePermit<'a>> {
    loop {
        if stop_requested(id) {
            return None;
        }
        tokio::select! {
            slot = limit.acquire() => return Some(slot.expect("local job queue stays open")),
            _ = tokio::time::sleep(Duration::from_millis(200)) => {}
        }
    }
}

/// Starts queued jobs for as long as Pipeline is open. Whoever queues one starts
/// it too; this covers a caller that was cancelled in between.
pub(crate) async fn launch_when_queued() {
    loop {
        launch_pending();
        QUEUED.notified().await;
    }
}
static QUEUED: tokio::sync::Notify = tokio::sync::Notify::const_new();

pub(crate) fn launch_pending() {
    let work = std::mem::take(&mut *pending().lock().unwrap_or_else(|e| e.into_inner()));
    for mut p in work {
        let id = p.execution_id.clone();
        let name = p.profile.name.clone();
        let build = p.profile.is_build;
        let (turn, mut ahead) = join_line(&p);
        tokio::spawn(async move {
            wait_for_turn(&id, &mut ahead).await;
            let slot = wait_for_slot(&id, &LIMIT).await;
            let start_id = id.clone();
            let job_store = p.store.clone();
            let start_store = job_store.clone();
            let finalize_store = job_store.clone();
            let result = async {
                crate::workbench::store::run_store_owned(start_store, move |store| {
                    start_execution(&store, &start_id)
                })
                .await?;
                // Re-hashing inputs and probing the runtime hold no store gate
                // or worker; copying outputs holds only the gate.
                let (p, output, observed) = tokio::task::spawn_blocking(move || {
                    p.record_output_times();
                    let output = wait_execution(&p);
                    let observed = observe_execution(&p, &output);
                    (p, output, observed)
                })
                .await
                .map_err(|e| {
                    WorkbenchError::worker(format!("Job worker ended unexpectedly: {e}"), false)
                })?;
                crate::workbench::store::run_gated_files_then_store(
                    finalize_store,
                    move |store| {
                        let staged = stage_outputs(store, &p, &output);
                        Ok((p, output, observed, staged))
                    },
                    |store, (p, output, observed, staged)| {
                        record_execution(store, p, output, observed, staged)
                    },
                )
                .await
            }
            .await;
            if let Ok(execution) = &result {
                crate::workbench::project::events::execution_finished(execution, &name, build);
            }
            if let Err(error) = result {
                let failed_id = id.clone();
                let _=crate::workbench::store::run_store_owned(job_store,move |store| {
                    open_connection(&store)?.execute("UPDATE research_executions SET outcome='outcome_unknown',ended_at=?2,validation_json=?3 WHERE id=?1 AND outcome IN ('queued','running')",params![failed_id,now(),json!({"finalizationError":error.message,"recovery":"Inspect the job and reconcile adopted outputs; the command will not be rerun."}).to_string()]).map_err(|e|WorkbenchError::storage("Failed to record job failure",e))?; Ok(())
                }).await;
            }
            active()
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .remove(&id);
            cancelled_executions()
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .remove(&id);
            LOGS.get_or_init(Mutex::default)
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .remove(&id);
            drop(slot);
            if let Some(finished) = ahead {
                let _ = finished.await;
            }
            drop(turn);
        });
    }
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct JobStatus {
    pub execution: ResearchExecution,
    pub state: String,
    pub owner: String,
    pub duration_seconds: Option<i64>,
    pub can_reconcile: bool,
    pub resource: String,
}
/// Marks the unfinished jobs of instances that have ended. A job of this process
/// or of another open Pipeline is left alone.
pub(crate) fn reconcile_abandoned(store: &Store) -> WorkbenchResult<()> {
    let conn = open_connection(store)?;
    let rows = {
        let mut q = conn
            .prepare(&format!("SELECT e.id,{JOB_INSTANCE} FROM research_executions e LEFT JOIN execution_jobs j ON j.execution_id=e.id WHERE e.outcome IN ('queued','running')"))
            .map_err(|e| WorkbenchError::storage("Failed to read unfinished jobs", e))?;
        let rows = q
            .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))
            .map_err(|e| WorkbenchError::storage("Failed to read unfinished jobs", e))?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| WorkbenchError::storage("Failed to read unfinished jobs", e))?;
        rows
    };
    let mut owners: HashMap<String, bool> = HashMap::new();
    let mut leftovers = Vec::new();
    for (id, owner) in rows {
        let ended =
            *owners
                .entry(owner)
                .or_insert_with_key(|owner| match probe_instance(store, owner) {
                    Instance::Alive => false,
                    Instance::Ended(file) => {
                        leftovers.extend(file);
                        true
                    }
                });
        if ended {
            conn.execute("UPDATE research_executions SET outcome='outcome_unknown',validation_json=json_set(validation_json,'$.recovery','The application ended before a terminal receipt. Inspect retained evidence; no automatic restart.','$.stataCleanupRequired',CASE WHEN adapter='stata' THEN json('true') ELSE json('false') END) WHERE id=?1 AND outcome IN ('queued','running')",[&id]).map_err(|e|WorkbenchError::storage("Failed to reconcile interrupted jobs",e))?;
        }
    }
    // Nothing names these instances any more, and each file's lock is held here.
    for (path, _file) in leftovers {
        let _ = fs::remove_file(path);
    }
    Ok(())
}
pub fn list_jobs(store: &Store, ws: &str) -> WorkbenchResult<Vec<JobStatus>> {
    reconcile_abandoned(store)?;
    let conn = open_connection(store)?;
    let mut result = Vec::new();
    // One connection for the list and every ownership read, which share one
    // statement, prepared at the first execution as before.
    super::validate_id("workspace id", ws)?;
    let mut ownership: Option<rusqlite::Statement<'_>> = None;
    for execution in super::execution::list_executions_with_baseline_on(&conn, ws, None)? {
        let statement = match &mut ownership {
            Some(statement) => statement,
            slot => slot.insert(conn.prepare("SELECT owner,cancel_requested,finalization_json IS NOT NULL FROM execution_jobs WHERE execution_id=?1").map_err(|e|WorkbenchError::storage("Failed to read job ownership",e))?),
        };
        let meta: Option<(String, bool, bool)> = statement
            .query_row([&execution.id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
            .optional()
            .map_err(|e| WorkbenchError::storage("Failed to read job ownership", e))?;
        // A crash between receipt creation and ownership registration must
        // remain visible, including receipts imported from an older store.
        let (owner, cancelling, finalized) =
            meta.unwrap_or_else(|| ("unknown".into(), false, false));
        let state = match execution.outcome.as_str() {
            "queued" | "running" if cancelling => "cancelling",
            "interrupted" => "cancelled",
            "outcome_unknown" => "unknown",
            other => other,
        }
        .to_string();
        let duration_seconds = execution
            .started_at
            .as_ref()
            .and_then(|s| chrono::DateTime::parse_from_rfc3339(s).ok())
            .map(|start| {
                execution
                    .ended_at
                    .as_ref()
                    .and_then(|s| chrono::DateTime::parse_from_rfc3339(s).ok())
                    .map(|end| (end - start).num_seconds())
                    .unwrap_or_else(|| {
                        chrono::Utc::now()
                            .signed_duration_since(start)
                            .num_seconds()
                    })
                    .max(0)
            });
        result.push(JobStatus {
            can_reconcile: finalized && state == "unknown",
            resource: execution.cwd.clone(),
            execution,
            state,
            owner,
            duration_seconds,
        });
    }
    Ok(result)
}
pub fn reconcile_job(store: &Store, ws: &str, id: &str) -> WorkbenchResult<ResearchExecution> {
    let current = get_execution(store, id)?;
    if current.workspace_id != ws
        || current.outcome != "outcome_unknown"
        || active()
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .contains_key(id)
    {
        return Err(WorkbenchError::invalid(
            "Only an inactive unknown job in this project can be reconciled",
        ));
    }
    let body: Option<String> = open_connection(store)?
        .query_row(
            "SELECT finalization_json FROM execution_jobs WHERE execution_id=?1",
            [id],
            |r| r.get(0),
        )
        .optional()
        .map_err(|e| WorkbenchError::storage("Failed to read finalization journal", e))?
        .flatten();
    let v: Value = serde_json::from_str(&body.ok_or_else(|| {
        WorkbenchError::invalid("No completed adoption journal exists; the outcome remains unknown")
    })?)
    .map_err(|e| WorkbenchError::storage("Invalid finalization journal", e))?;
    if let Some(artifacts) = v["outputs"]["artifacts"].as_array() {
        if artifacts.len() > 100 {
            return Err(WorkbenchError::invalid(
                "Adoption journal exceeds its limit",
            ));
        }
        for artifact in artifacts {
            let (reference,digest):(String,String)=open_connection(store)?.query_row("SELECT storage_reference,content_hash FROM artifacts WHERE id=?1 AND workspace_id=?2",params![artifact["artifactId"].as_str(),ws],|r|Ok((r.get(0)?,r.get(1)?))).map_err(|e|WorkbenchError::storage("Adopted output is unavailable",e))?;
            let reference = fs::canonicalize(reference)
                .map_err(|e| WorkbenchError::storage("Adopted output is unavailable", e))?;
            if !reference.starts_with(
                fs::canonicalize(store.root_path().join("blobs"))
                    .map_err(|e| WorkbenchError::storage("Blob store is unavailable", e))?,
            ) || artifact["contentHash"] != digest
                || !hash_regular_file(&reference).is_ok_and(|(hash, _)| hash == digest)
            {
                return Err(WorkbenchError::invalid(
                    "Adopted output failed integrity validation; outcome remains unknown",
                ));
            }
        }
    }
    super::execution_finalization::apply(store, id, &v)?;
    get_execution(store, id)
}
/// The researcher's acknowledgement that an unknown outcome stays unknown. The
/// receipt keeps its outcome and evidence; only the activity list stops asking
/// about it. Reconciling stays possible afterwards.
pub fn dismiss_job(store: &Store, ws: &str, id: &str) -> WorkbenchResult<ResearchExecution> {
    let current = get_execution(store, id)?;
    if current.workspace_id != ws
        || current.outcome != "outcome_unknown"
        || active()
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .contains_key(id)
    {
        return Err(WorkbenchError::invalid(
            "Only an inactive job with an unknown outcome in this project can be dismissed",
        ));
    }
    open_connection(store)?
        .execute(
            "UPDATE research_executions SET validation_json=json_set(validation_json,'$.dismissedAt',?3) WHERE id=?1 AND workspace_id=?2 AND outcome='outcome_unknown' AND json_extract(validation_json,'$.dismissedAt') IS NULL",
            params![id, ws, now()],
        )
        .map_err(|e| WorkbenchError::storage("Failed to dismiss the job", e))?;
    get_execution(store, id)
}
pub async fn shutdown() {
    STOPPING.store(true, Ordering::Release);
    console::cancel_all();
    super::artifact_runs::cancel_all();
    let ids = active().lock().unwrap_or_else(|e| e.into_inner()).clone();
    cancelled_executions()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .extend(ids.into_keys());
    launch_pending();
    let start = Instant::now();
    while has_active() && start.elapsed() < Duration::from_secs(35) {
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    // A job still stopping keeps its file; the next launch finds this instance
    // ended and cleans up.
    if !has_active() {
        let held = std::mem::take(
            &mut *HELD
                .get_or_init(Mutex::default)
                .lock()
                .unwrap_or_else(|e| e.into_inner()),
        );
        for (path, file) in held {
            drop(file);
            let _ = fs::remove_file(path);
        }
    }
}

pub(crate) fn complete_tool_result(store: &Store, execution_id: &str) -> WorkbenchResult<Value> {
    reconcile_abandoned(store)?;
    let e = get_execution(store, execution_id)?;
    let response = tool_response(true, &super::execution::tool_summary(&e)?);
    open_connection(store)?.execute("UPDATE tool_receipts SET result_json=?2,ended_at=?3 WHERE (binding_id,provider_turn_id,call_id) IN (SELECT binding_id,provider_turn_id,tool_call_id FROM research_executions WHERE id=?1) AND state='completed'",params![execution_id,response.to_string(),now()]).map_err(|e|WorkbenchError::storage("Failed to finish execution tool receipt",e))?;
    Ok(response)
}

#[cfg(test)]
#[path = "jobs_tests.rs"]
mod tests;
