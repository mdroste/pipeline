//! Execution preparation, waiting, finalization, and cancellation ownership.
//!
//! Finalization has three phases so large inputs never hold a database worker:
//! `observe_execution` re-hashes inputs and probes the runtime with nothing
//! held, `stage_outputs` copies outputs into private storage under the storage
//! gate, and `record_execution` writes rows, the journal and the receipt.
//! A run that exits normally but fails Pipeline's own checks (a missing output,
//! a Stata error code, inputs changed mid-run) is recorded as failed, with the
//! reasons in `validation.failureReasons`.

use super::authorization::authorized_preview;
use super::file_identity::{hash_regular_file, SNAPSHOT_BUDGET};
use super::outputs::{
    failure_reasons, observed_dependencies, snapshot_execution_inputs, stage_execution_outputs,
    StagedFiles,
};
use super::profiles::{get_execution_profile, NOT_APPROVED};
use super::types::{
    CancelExecutionRequest, ExecutionProfile, HostExecutionPreview, RunExecutionRequest,
};
use super::{adapters, toolchains};
use super::{
    cancelled_executions, get_execution, input_manifest, run_profile_process,
    validate_execution_outputs, ExecutionOutput, ResearchExecution,
};
use crate::workbench::research::{
    append_change, new_id, now, open_connection, provider_identifier, validate_id,
};
use crate::workbench::store::{Store, WorkbenchError, WorkbenchResult};
use rusqlite::{params, OptionalExtension as _, TransactionBehavior};
use serde_json::{json, Value};
use std::collections::{HashMap, VecDeque};
use std::fs;
use std::path::Path;
use std::sync::{Mutex, OnceLock};

pub(crate) struct PreparedExecution {
    pub store: Store,
    pub request: RunExecutionRequest,
    pub profile: ExecutionProfile,
    pub authorization: HostExecutionPreview,
    pub manifest: Value,
    pub before_outputs: HashMap<String, Option<OutputStamp>>,
    pub execution_id: String,
}
impl PreparedExecution {
    /// A job can wait in line behind another that writes the same outputs, so
    /// what counts as newly produced is measured when it starts.
    pub(crate) fn record_output_times(&mut self) {
        self.before_outputs = output_times(&self.profile);
    }
}
fn output_times(profile: &ExecutionProfile) -> HashMap<String, Option<OutputStamp>> {
    profile
        .outputs
        .iter()
        .map(|p| (p.clone(), OutputStamp::of(&Path::new(&profile.cwd).join(p))))
        .collect()
}

/// Outputs up to this size are also compared by content.
const STAMP_HASH_LIMIT: u64 = 1024 * 1024;

#[derive(Debug, Clone, PartialEq)]
struct OutputMetadata {
    modified: std::time::SystemTime,
    size: u64,
    created: Option<std::time::SystemTime>,
    /// Device, inode and status-change time. A replaced file gets a new inode.
    #[cfg(unix)]
    node: (u64, u64, i64, i64),
}

impl OutputMetadata {
    fn of(path: &Path) -> Option<Self> {
        #[cfg(unix)]
        use std::os::unix::fs::MetadataExt as _;
        let metadata = fs::metadata(path).ok()?;
        Some(Self {
            modified: metadata.modified().ok()?,
            size: metadata.len(),
            created: metadata.created().ok(),
            #[cfg(unix)]
            node: (
                metadata.dev(),
                metadata.ino(),
                metadata.ctime(),
                metadata.ctime_nsec(),
            ),
        })
    }

    /// Only a small regular file is read; a link or FIFO has no hash.
    fn small_file_hash(&self, path: &Path) -> Option<String> {
        (self.size <= STAMP_HASH_LIMIT)
            .then(|| hash_regular_file(path).ok())
            .flatten()
            .map(|(hash, _)| hash)
    }
}

/// What a declared output looked like when its job started. Some volumes keep
/// modified times to the second or coarser, so a rewrite soon after an earlier
/// job's can leave the time as it was. Size, file identity and status-change
/// time are compared too, and a small file's bytes; a large file is not re-read.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct OutputStamp {
    metadata: OutputMetadata,
    hash: Option<String>,
}

impl OutputStamp {
    fn of(path: &Path) -> Option<Self> {
        let metadata = OutputMetadata::of(path)?;
        let hash = metadata.small_file_hash(path);
        Some(Self { metadata, hash })
    }

    /// Whether nothing rewrote the output since it was stamped.
    fn unchanged_at(&self, path: &Path) -> bool {
        OutputMetadata::of(path)
            .is_some_and(|after| after == self.metadata && after.small_file_hash(path) == self.hash)
    }
}
pub(crate) enum PreparedOrExisting {
    /// The file is the project lock. The queue keeps it until the job is listed
    /// as active, so no writer can slip between preparing and listing.
    Prepared(Box<PreparedExecution>, crate::workbench::project::FileLock),
    Existing(Box<ResearchExecution>),
}

/// The queue's ownership row for a job, written with its receipt so a
/// receipt is never left 'queued' without a job that owns it.
pub(crate) struct JobOwnership<'a> {
    pub request_hash: &'a str,
    pub owner: &'a str,
}

#[cfg(test)]
pub(crate) fn prepare_execution(
    store: &Store,
    request: RunExecutionRequest,
    tool_origin: Option<(&str, &str, &str)>,
) -> WorkbenchResult<PreparedOrExisting> {
    prepare_owned_execution(store, request, tool_origin, None)
}

pub(crate) fn prepare_owned_execution(
    store: &Store,
    request: RunExecutionRequest,
    tool_origin: Option<(&str, &str, &str)>,
    job: Option<JobOwnership<'_>>,
) -> WorkbenchResult<PreparedOrExisting> {
    validate_id("execution profile id", &request.profile_id)?;
    let mut profile = get_execution_profile(store, &request.profile_id)?;
    // Held while the job is prepared. Its place in line is taken when it launches.
    let guard = crate::workbench::project::execution_lock(store, &profile.workspace_id)?;
    if super::artifact::active_in_project(&profile.workspace_id).is_some() {
        return Err(WorkbenchError::conflict(
            "A script from Artifacts is running in this project.",
        ));
    }
    // A running command holds the job slot; an idle session holds nothing.
    if super::console::project_use(&profile.workspace_id).is_some_and(|(_, busy)| busy) {
        return Err(WorkbenchError::conflict("The Files interpreter session in this project is running a command. Wait for it to finish, or stop it in Files, then try again.").transient());
    }
    let mut authorization = if request.plan_id.is_none() {
        // The profile read above is the revision that runs, so the preview
        // must cover that revision rather than read the profile again.
        Some(authorized_preview(store, &profile)?)
    } else {
        None
    };
    if authorization.as_ref().is_some_and(|a| !a.authorized) {
        return Err(WorkbenchError::invalid(NOT_APPROVED));
    }
    if let Some(session_id) = &request.session_id {
        let snapshot = store.session_snapshot(session_id)?;
        if crate::workbench::project::conversation_copy::live_copy(store, &snapshot)?.is_some() {
            return Err(WorkbenchError::invalid("This conversation's edits are in a review copy, and checks run on your project folder. Accept or discard the edits in Assistant edits, then run the check."));
        }
    }
    if request.plan_id.is_none()
        && !request.test_only
        && profile.test_status.as_deref() != Some("passed")
    {
        return Err(WorkbenchError::invalid(
            "Run the profile test successfully before using it for research execution",
        ));
    }
    if let Some(session_id) = request.session_id.as_deref() {
        validate_id("session id", session_id)?;
        let belongs: bool = open_connection(store)?
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM sessions WHERE id=?1 AND workspace_id=?2)",
                params![session_id, profile.workspace_id],
                |row| row.get(0),
            )
            .map_err(|error| WorkbenchError::storage("Failed to scope execution session", error))?;
        if !belongs {
            return Err(WorkbenchError::invalid(
                "Execution session belongs to another workspace",
            ));
        }
    }
    let previous_operation: Option<(String, String)> = open_connection(store)?.query_row("SELECT entity_id,details_json FROM change_log WHERE operation_id=?1 AND entity_type='research_execution'", [&request.operation_id], |r|Ok((r.get(0)?,r.get(1)?))).optional().map_err(|e|WorkbenchError::storage("Failed to inspect prior execution",e))?;
    if let Some((id, details)) = previous_operation {
        let details: Value = serde_json::from_str(&details)
            .map_err(|e| WorkbenchError::storage("Invalid prior execution receipt", e))?;
        if details["request"]
            != serde_json::to_value(&request)
                .map_err(|e| WorkbenchError::storage("Failed to encode execution request", e))?
        {
            return Err(WorkbenchError::conflict("Execution operation ID was reused with different arguments or has an older incomplete receipt"));
        }
        return Ok(PreparedOrExisting::Existing(Box::new(get_execution(
            store, &id,
        )?)));
    }
    let execution_id = new_id("execution")?;
    // A captured run's fresh folder is removed if anything below fails before
    // its receipt is committed.
    let mut staged_folder = None;
    let (mut manifest, dependency_hash, consistency) = if let Some(plan_id) = &request.plan_id {
        let (captured, grant, manifest, folder) =
            crate::workbench::research::execution_plan::stage(
                store,
                &profile.workspace_id,
                plan_id,
                &request.profile_id,
                &execution_id,
                request.test_only,
            )?;
        staged_folder = Some(folder);
        profile = captured;
        authorization = Some(grant);
        let dependency = crate::sha256::hex(
            &serde_json::to_vec(&manifest)
                .map_err(|e| WorkbenchError::storage("Plan manifest", e))?,
        );
        (manifest, dependency, "uncertain".to_string())
    } else {
        // The preview already hashed every declared input, and those are the
        // bytes the authorization covers. Hashing again under the project
        // lock doubles the work and could record bytes nobody authorized.
        let inputs = authorization
            .as_ref()
            .map(|preview| preview.inputs.clone())
            .ok_or_else(|| WorkbenchError::invalid("Missing execution authorization"))?;
        let dependency = crate::sha256::hex(
            &serde_json::to_vec(&json!({"profile": profile, "manifest": inputs})).map_err(|e| {
                WorkbenchError::storage("Failed to encode execution dependency manifest", e)
            })?,
        );
        (inputs, dependency, "uncertain".to_string())
    };
    let authorization =
        authorization.ok_or_else(|| WorkbenchError::invalid("Missing execution authorization"))?;
    // Existing outputs cannot count as newly produced artifacts. Record their
    // metadata before launch; unchanged outputs remain explicitly unverified.
    let before_outputs = output_times(&profile);
    let input_size = manifest["files"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|f| f["sizeBytes"].as_u64().unwrap_or(0))
        .sum::<u64>();
    if input_size <= SNAPSHOT_BUDGET {
        let snapshots =
            snapshot_execution_inputs(store, &profile, &execution_id, &manifest, SNAPSHOT_BUDGET);
        // Nothing has run yet, so a promised snapshot can still stop the run.
        if let Some(failed) = snapshots["notRetained"].get(0) {
            return Err(WorkbenchError::invalid(format!(
                "Declared input {} could not be saved: {}",
                failed["path"].as_str().unwrap_or_default(),
                failed["reason"].as_str().unwrap_or_default()
            )));
        }
        manifest["snapshots"] = snapshots;
    } else {
        manifest["snapshotCapture"] =
            json!("Declared inputs exceed the 256 MiB snapshot budget; hashes only");
    }
    let created = now();
    let command_json = serde_json::to_string(&profile.argv)
        .map_err(|error| WorkbenchError::storage("Failed to encode execution command", error))?;
    let (binding_id, provider_turn_id, tool_call_id) = tool_origin
        .map(|(binding, turn, call)| (Some(binding), Some(turn), Some(call)))
        .unwrap_or((None, None, None));
    let mut queue_connection = open_connection(store)?;
    let queue = queue_connection
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(|error| {
            WorkbenchError::storage("Failed to start research execution receipt", error)
        })?;
    queue.execute("INSERT INTO research_executions (id, workspace_id, session_id, binding_id, provider_turn_id, tool_call_id, profile_id, adapter, command_json, cwd, input_manifest_json, dependency_hash, outcome, output_manifest_json, validation_json, snapshot_consistency, created_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, 'queued', '{}', ?15, ?13, ?14)", params![execution_id, profile.workspace_id, request.session_id, binding_id, provider_turn_id, tool_call_id, profile.id, profile.adapter, command_json, profile.cwd, serde_json::to_string(&manifest).unwrap_or_default(), dependency_hash, consistency, created, json!({"processInstance":crate::workbench::research::jobs::process_instance()}).to_string()]).map_err(|error| WorkbenchError::storage("Failed to queue research execution", error))?;
    append_change(
        &queue,
        &request.operation_id,
        "research_execution",
        &execution_id,
        (Some(&profile.workspace_id), request.session_id.as_deref()),
        "queued",
        &json!({"profileId":profile.id,"testOnly":request.test_only,"request":request}),
    )?;
    if let Some(job) = job {
        queue
            .execute(
                "INSERT INTO execution_jobs(execution_id,operation_id,request_hash,owner,process_instance,created_at,cancel_requested) VALUES(?1,?2,?3,?4,?5,?6,0)",
                params![
                    execution_id,
                    request.operation_id,
                    job.request_hash,
                    job.owner,
                    crate::workbench::research::jobs::process_instance(),
                    created
                ],
            )
            .map_err(|e| WorkbenchError::storage("Failed to record job ownership", e))?;
    }
    queue.commit().map_err(|error| {
        WorkbenchError::storage("Failed to commit research execution receipt", error)
    })?;
    if let Some(folder) = staged_folder {
        folder.published();
    }
    Ok(PreparedOrExisting::Prepared(
        Box::new(PreparedExecution {
            store: store.clone(),
            request,
            profile,
            authorization,
            manifest,
            before_outputs,
            execution_id,
        }),
        guard,
    ))
}

impl ExecutionOutput {
    /// A job stopped before it was ever listed to run: no process started.
    pub(crate) fn stopped_unstarted(message: &str) -> Self {
        Self {
            outcome: "interrupted".into(),
            status: None,
            stdout: Vec::new(),
            stderr: message.as_bytes().to_vec(),
            stdout_truncated: false,
            stderr_truncated: false,
            wrapper_completed_after_stop: true,
            process_started: false,
            refused_before_launch: true,
        }
    }
}

pub(crate) fn start_execution(store: &Store, execution_id: &str) -> WorkbenchResult<()> {
    open_connection(store)?.execute("UPDATE research_executions SET outcome='running',started_at=?2 WHERE id=?1 AND outcome='queued'", params![execution_id,now()]).map_err(|e|WorkbenchError::storage("Failed to start execution",e))?;
    Ok(())
}
pub(crate) fn wait_execution(prepared: &PreparedExecution) -> ExecutionOutput {
    if cancelled_executions()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .contains(&prepared.execution_id)
    {
        return ExecutionOutput {
            outcome: "interrupted".into(),
            status: None,
            stdout: vec![],
            stderr: vec![],
            stdout_truncated: false,
            stderr_truncated: false,
            wrapper_completed_after_stop: true,
            process_started: false,
            refused_before_launch: true,
        };
    }
    let _slot = match crate::workbench::project::job_slot(
        &prepared.store,
        &prepared.profile.workspace_id,
    ) {
        Ok(slot) => slot,
        Err(error) => {
            return ExecutionOutput {
                outcome: "failed".into(),
                status: None,
                stdout: vec![],
                stderr: error.message.into_bytes(),
                stdout_truncated: false,
                stderr_truncated: false,
                wrapper_completed_after_stop: false,
                process_started: false,
                refused_before_launch: true,
            }
        }
    };
    if input_manifest(&prepared.profile)
        .map(|(m, _, _)| m["files"] != prepared.manifest["files"])
        .unwrap_or(true)
    {
        return ExecutionOutput { outcome:"failed".into(),status:None,stdout:vec![],stderr:b"Input files changed while the command waited, so it did not run. Review and approve it again.".to_vec(),stdout_truncated:false,stderr_truncated:false,wrapper_completed_after_stop:false,process_started:false,refused_before_launch:true };
    }
    run_profile_process(
        &prepared.execution_id,
        &prepared.profile,
        &prepared.authorization.launch,
    )
    // Every error here comes before a process exists, so nothing can have run.
    .unwrap_or_else(|error| ExecutionOutput {
        outcome: "failed".into(),
        status: None,
        stdout: Vec::new(),
        stderr: error.into_bytes(),
        stdout_truncated: false,
        stderr_truncated: false,
        wrapper_completed_after_stop: false,
        process_started: false,
        refused_before_launch: false,
    })
}
/// Tools such as latexmk rightly leave outputs alone when nothing changed. That
/// is only provable against the last successful run of this profile: the same
/// command and folder, the same declared inputs, and the same output bytes. Any
/// other unchanged output may be one a real change should have rewritten.
fn outputs_up_to_date(
    store: &Store,
    profile: &ExecutionProfile,
    manifest: &Value,
    outputs: &Value,
    unchanged: &[String],
    fingerprint: &str,
) -> bool {
    let inputs = manifest["files"].as_array();
    if unchanged.is_empty() || manifest["complete"] != true || inputs.is_none_or(Vec::is_empty) {
        return false;
    }
    let connection = match open_connection(store) {
        Ok(connection) => connection,
        Err(_) => return false,
    };
    let prior: Option<(String, String, String, String)> = connection
        .query_row(
            "SELECT command_json,cwd,input_manifest_json,output_manifest_json FROM research_executions WHERE rowid=(SELECT rowid FROM research_executions WHERE profile_id=?1 AND outcome='completed' ORDER BY ended_at DESC,rowid DESC LIMIT 1) AND json_extract(validation_json,'$.authorizationFingerprint')=?2",
            params![profile.id,fingerprint],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        )
        .optional()
        .ok()
        .flatten();
    let Some((command, cwd, prior_inputs, prior_outputs)) = prior else {
        return false;
    };
    let parsed = |text: &str| serde_json::from_str::<Value>(text).unwrap_or(Value::Null);
    let output_hash = |manifest: &Value, path: &str| {
        ["artifacts", "notRetained"]
            .iter()
            .filter_map(|list| manifest[*list].as_array())
            .flatten()
            .find(|entry| entry["path"] == path)
            .and_then(|entry| entry["contentHash"].as_str().map(str::to_owned))
    };
    let prior_outputs = parsed(&prior_outputs);
    serde_json::to_string(&profile.argv).is_ok_and(|argv| argv == command)
        && cwd == profile.cwd
        && parsed(&prior_inputs)["files"] == manifest["files"]
        && unchanged.iter().all(|path| {
            output_hash(outputs, path).is_some_and(|hash| {
                output_hash(&prior_outputs, path).as_deref() == Some(hash.as_str())
            })
        })
}
/// What a finished run left, read from the project folder alone. No database
/// or storage gate is held: re-hashing inputs and probing the runtime can take
/// as long as the inputs are large.
pub(in crate::workbench::research) struct Observed {
    checks: Value,
    valid: bool,
    inputs_changed: bool,
    unchanged_outputs: Vec<String>,
    dependencies: Value,
    runtime_identity: Value,
}

pub(in crate::workbench::research) fn observe_execution(
    prepared: &PreparedExecution,
    output: &ExecutionOutput,
) -> Observed {
    let profile = &prepared.profile;
    // Files already present in the project are not evidence from a process that
    // never started (queued cancellation, changed inputs, or a spawn failure).
    if !output.process_started {
        return Observed {
            checks: json!({"notExecuted":true}),
            valid: false,
            inputs_changed: false,
            unchanged_outputs: Vec::new(),
            dependencies: Value::Null,
            runtime_identity: Value::Null,
        };
    }
    let (checks, valid) = validate_execution_outputs(profile, &output.outcome);
    let inputs_changed = input_manifest(profile)
        .map(|(after, _, _)| prepared.manifest["files"] != after["files"])
        .unwrap_or(true);
    let unchanged_outputs = profile
        .outputs
        .iter()
        .filter(|p| {
            prepared
                .before_outputs
                .get(*p)
                .and_then(Option::as_ref)
                .is_some_and(|before| before.unchanged_at(&Path::new(&profile.cwd).join(p)))
        })
        .cloned()
        .collect::<Vec<_>>();
    Observed {
        checks,
        valid,
        inputs_changed,
        unchanged_outputs,
        dependencies: observed_dependencies(profile),
        runtime_identity: toolchains::runtime_identity(profile, &prepared.authorization.launch),
    }
}

/// Copies a started run's outputs into private storage: storage gate only.
pub(in crate::workbench::research) fn stage_outputs(
    store: &Store,
    prepared: &PreparedExecution,
    output: &ExecutionOutput,
) -> Option<StagedFiles> {
    output
        .process_started
        .then(|| stage_execution_outputs(store, &prepared.profile))
}

pub(crate) fn finalize_execution(
    store: &Store,
    prepared: PreparedExecution,
    output: ExecutionOutput,
) -> WorkbenchResult<ResearchExecution> {
    let observed = observe_execution(&prepared, &output);
    let staged = stage_outputs(store, &prepared, &output);
    record_execution(store, prepared, output, observed, staged)
}

/// The database phase of finalization: artifact rows, the journal, and the
/// terminal receipt. Every slow read happened before it.
pub(in crate::workbench::research) fn record_execution(
    store: &Store,
    prepared: PreparedExecution,
    output: ExecutionOutput,
    observed: Observed,
    staged: Option<StagedFiles>,
) -> WorkbenchResult<ResearchExecution> {
    let PreparedExecution {
        request,
        profile,
        authorization,
        manifest,
        before_outputs: _,
        execution_id,
        store: _,
    } = prepared;
    let Observed {
        checks: validation,
        valid,
        inputs_changed,
        unchanged_outputs,
        dependencies: observed,
        runtime_identity,
    } = observed;
    let outputs = match staged {
        Some(staged) => staged.record(store, &profile.workspace_id, &execution_id),
        None => json!({"artifacts":[],"notExecuted":true}),
    };
    let (up_to_date_outputs, stale_outputs) = if outputs_up_to_date(
        store,
        &profile,
        &manifest,
        &outputs,
        &unchanged_outputs,
        &authorization.fingerprint,
    ) {
        (unchanged_outputs, Vec::new())
    } else {
        (Vec::new(), unchanged_outputs)
    };
    let valid = valid && stale_outputs.is_empty() && !inputs_changed;
    // A run that exited normally but failed these checks has nothing in its
    // error stream to explain it; the receipt says why in plain words.
    let reasons = if output.outcome == "completed" && !valid {
        failure_reasons(&validation, inputs_changed, &stale_outputs)
    } else {
        Vec::new()
    };
    let outcome = if output.outcome == "completed" && !valid {
        "failed".to_string()
    } else {
        output.outcome
    };
    let stdout = String::from_utf8_lossy(&output.stdout).into_owned();
    let stderr = String::from_utf8_lossy(&output.stderr).into_owned();
    // Direct Stata is stopped with its whole process group; only a custom
    // launcher can leave machine state that needs checking after a forced stop.
    let waits_for_launcher = adapters::waits_for_stata_launcher(&profile.adapter, &profile.argv);
    let validation = json!({"observedDependencies":observed,"adapter":validation,"stdoutTruncated":output.stdout_truncated,"stderrTruncated":output.stderr_truncated,"executionBoundary":"explicitly_authorized_host","executionContainment":"host_access","capturedInputIdentity":manifest["snapshotConsistency"],"planId":request.plan_id,"authorizationFingerprint":authorization.fingerprint,"authorizedLaunch":authorization.launch,"dependencyCoverage":"declared_only","inputsChanged":inputs_changed,"unchangedPreexistingOutputs":stale_outputs,"upToDateOutputs":up_to_date_outputs,"stataWrapperReturnedAfterStop":output.wrapper_completed_after_stop,"processStarted":output.process_started,"refusedBeforeLaunch":output.refused_before_launch,"stataLaunchMode":adapters::stata_mode_label(&profile.adapter, &profile.argv),"stataCleanupRequired":waits_for_launcher && output.process_started && outcome!="completed" && !output.wrapper_completed_after_stop,"runtimeIdentity":runtime_identity,"failureReasons":reasons});
    let ended = now();
    let journal = json!({"outcome":outcome,"endedAt":ended,"exitStatus":output.status,"stdout":stdout,"stderr":stderr,"outputs":outputs,"validation":validation,"testOnly":request.test_only,"profileId":profile.id,"profileRevision":profile.revision});
    open_connection(store)?
        .execute(
            "UPDATE execution_jobs SET finalization_json=?2 WHERE execution_id=?1",
            params![execution_id, journal.to_string()],
        )
        .map_err(|e| WorkbenchError::storage("Failed to journal adopted execution", e))?;
    crate::workbench::research::execution_finalization::apply(store, &execution_id, &journal)?;
    get_execution(store, &execution_id)
}

#[cfg(all(test, unix))]
pub fn run_execution(
    store: &Store,
    request: RunExecutionRequest,
) -> WorkbenchResult<ResearchExecution> {
    match prepare_execution(store, request, None)? {
        PreparedOrExisting::Existing(e) => Ok(*e),
        PreparedOrExisting::Prepared(p, guard) => {
            drop(guard);
            start_execution(store, &p.execution_id)?;
            let output = wait_execution(&p);
            finalize_execution(store, *p, output)
        }
    }
}

/// Turns whose host work has been stopped, newest last. A turn-owned job can
/// still be preparing when its turn stops; the queue checks this list after
/// the job's receipt is committed, and the stop marks the turn before it looks
/// for receipts, so one of the two always sees the other.
fn stopped_turns() -> &'static Mutex<VecDeque<(String, String)>> {
    static STOPPED: OnceLock<Mutex<VecDeque<(String, String)>>> = OnceLock::new();
    STOPPED.get_or_init(Mutex::default)
}
const STOPPED_TURNS_KEPT: usize = 512;

pub(crate) fn turn_stopped(provider_thread_id: &str, provider_turn_id: &str) -> bool {
    stopped_turns()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .iter()
        .any(|(thread, turn)| thread == provider_thread_id && turn == provider_turn_id)
}

pub fn cancel_executions_for_provider_turn(
    store: &Store,
    provider_thread_id: &str,
    provider_turn_id: &str,
) -> WorkbenchResult<usize> {
    provider_identifier("provider thread id", provider_thread_id)?;
    provider_identifier("provider turn id", provider_turn_id)?;
    {
        let mut stopped = stopped_turns().lock().unwrap_or_else(|e| e.into_inner());
        let key = (provider_thread_id.to_owned(), provider_turn_id.to_owned());
        if !stopped.contains(&key) {
            if stopped.len() >= STOPPED_TURNS_KEPT {
                stopped.pop_front();
            }
            stopped.push_back(key);
        }
    }
    let connection = open_connection(store)?;
    let mut statement = connection.prepare("SELECT e.id FROM research_executions e JOIN session_bindings b ON b.id=e.binding_id WHERE b.provider_thread_id=?1 AND e.provider_turn_id=?2 AND e.outcome IN ('queued','running')").map_err(|error| WorkbenchError::storage("Failed to prepare turn execution cancellation", error))?;
    let ids = statement
        .query_map(params![provider_thread_id, provider_turn_id], |row| {
            row.get::<_, String>(0)
        })
        .map_err(|error| WorkbenchError::storage("Failed to find turn executions", error))?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|error| WorkbenchError::storage("Failed to decode turn executions", error))?;
    drop(statement);
    drop(connection);
    let mut cancelled = 0;
    for id in ids {
        if cancel_execution(store, CancelExecutionRequest { execution_id: id }).is_ok() {
            cancelled += 1;
        }
    }
    Ok(cancelled)
}

pub fn cancel_execution(store: &Store, request: CancelExecutionRequest) -> WorkbenchResult<()> {
    validate_id("execution id", &request.execution_id)?;
    let active = get_execution(store, &request.execution_id)?;
    if !matches!(active.outcome.as_str(), "queued" | "running") {
        return Err(WorkbenchError::invalid("Research execution is not active"));
    }
    // The owner polls only its own process's stop set, so a stop recorded
    // here for another open Pipeline's job would never reach it and would
    // leave the job shown as stopping while it keeps running.
    if !crate::workbench::research::jobs::execution_active(&request.execution_id)
        && crate::workbench::research::jobs::execution_live(store, &request.execution_id)?
    {
        return Err(WorkbenchError::conflict(
            "This job runs in another Pipeline window. Stop it there.",
        ));
    }
    open_connection(store)?
        .execute(
            "UPDATE execution_jobs SET cancel_requested=1 WHERE execution_id=?1",
            [&request.execution_id],
        )
        .map_err(|e| WorkbenchError::storage("Failed to request cancellation", e))?;
    // The job's owner takes its ID out again when it ends. One that is shown as
    // running but has no owner, as after a crash, would leave it here for good.
    if active.outcome == "queued"
        || crate::workbench::research::jobs::execution_active(&request.execution_id)
    {
        cancelled_executions()
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .insert(request.execution_id.clone());
    }
    Ok(())
}
