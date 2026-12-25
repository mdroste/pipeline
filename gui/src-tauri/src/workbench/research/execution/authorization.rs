//! Declared input identities and exact host-execution authorization.
//!
//! Inputs can run to many gigabytes, so each byte is hashed as few times as
//! the guarantees allow: authorizing returns the preview it computed, and the
//! queue reuses those input hashes once for the run it authorized. Everything
//! else in the fingerprint is checked again, and the queue re-hashes inputs
//! before launch, so a change in between still stops the run.

use super::file_identity::{hash_regular_file, FileProblem, SNAPSHOT_BUDGET};
use super::get_execution;
use super::launch::launch_manifest;
use super::profiles::get_execution_profile;
use super::types::{
    AuthorizePlannedExecutionRequest, ExecutionProfile, HostExecutionPreview, PlannedInput,
};
use crate::workbench::research::{now, open_connection};
use crate::workbench::store::{Store, WorkbenchError, WorkbenchResult};
use rusqlite::params;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

pub(crate) fn input_manifest(
    profile: &ExecutionProfile,
) -> WorkbenchResult<(Value, String, String)> {
    let cwd = Path::new(&profile.cwd);
    let mut files = Vec::new();
    let mut complete = true;
    for relative in &profile.inputs {
        let path = cwd.join(relative);
        match hash_regular_file(&path) {
            // Usable and authorizable: its identity is the hash either way.
            Ok((hash, size)) if size > SNAPSHOT_BUDGET => files.push(
                json!({"path":relative,"contentHash":hash,"sizeBytes":size,"snapshot":"Hash only: larger than the 256 MiB snapshot budget"}),
            ),
            Ok((hash, size)) => {
                files.push(json!({"path":relative,"contentHash":hash,"sizeBytes":size}))
            }
            Err(FileProblem::Absent) => {
                complete = false;
                files.push(json!({"path":relative,"missing":true}));
            }
            Err(problem) => {
                complete = false;
                files.push(json!({"path":relative,"unavailable":problem.reason()}));
            }
        }
    }
    let manifest = json!({"complete":complete,"declarationComplete":complete,"dependencyCoverage":"declared_only","snapshotConsistency":"unverified_live_files","files":files});
    let encoded =
        serde_json::to_vec(&json!({"profile":profile,"manifest":manifest})).map_err(|error| {
            WorkbenchError::storage("Failed to encode execution dependency manifest", error)
        })?;
    Ok((
        manifest,
        crate::sha256::hex(&encoded),
        if complete { "uncertain" } else { "partial" }.to_string(),
    ))
}

/// Names each unusable input, because "unavailable" alone sends a researcher
/// looking for a file that may be right there.
fn input_problems(inputs: &Value) -> String {
    let problems = inputs["files"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|file| {
            let path = file["path"].as_str()?;
            let reason = file["unavailable"]
                .as_str()
                .map(str::to_owned)
                .or_else(|| (file["missing"] == true).then(|| FileProblem::Absent.reason()))?;
            Some(format!("{path} {reason}"))
        })
        .collect::<Vec<_>>();
    format!(
        "Fix these declared inputs before authorizing this command: {}.",
        problems.join("; ")
    )
}

pub fn preview_host_execution(
    store: &Store,
    profile_id: &str,
) -> WorkbenchResult<HostExecutionPreview> {
    preview_for_profile(store, &get_execution_profile(store, profile_id)?)
}

/// The preview of one step in a plan of runs. An input that an earlier step
/// writes may still be missing: the preview says so, and only
/// `authorize_planned_execution` can authorize the step once the file is there.
pub fn preview_planned_execution(
    store: &Store,
    profile_id: &str,
    written_first: &[String],
) -> WorkbenchResult<HostExecutionPreview> {
    let profile = get_execution_profile(store, profile_id)?;
    preview_with_inputs(store, &profile, None, written_first)
}

/// Previews the profile revision the caller already holds, so a run can be
/// checked against the authorization for exactly the revision it launches.
pub(crate) fn preview_for_profile(
    store: &Store,
    profile: &ExecutionProfile,
) -> WorkbenchResult<HostExecutionPreview> {
    preview_with_inputs(store, profile, None, &[])
}

/// Input hashes an authorization just computed, keyed by store and profile.
type Handoff = HashMap<(PathBuf, String), (String, Instant, Value)>;
fn authorized_inputs() -> &'static Mutex<Handoff> {
    static HANDOFF: OnceLock<Mutex<Handoff>> = OnceLock::new();
    HANDOFF.get_or_init(Mutex::default)
}
/// How long an authorization's input hashes stay reusable for its run.
const HANDOFF_TTL: Duration = Duration::from_secs(10 * 60);

/// The preview a run is queued under. Right after the researcher authorized
/// this profile, the authorization's input hashes are reused once instead of
/// reading every input again; the rest of the preview is recomputed, and the
/// result must still be authorized under the same fingerprint.
pub(crate) fn authorized_preview(
    store: &Store,
    profile: &ExecutionProfile,
) -> WorkbenchResult<HostExecutionPreview> {
    let key = (store.root_path().to_path_buf(), profile.id.clone());
    let handed = {
        let mut handoff = authorized_inputs()
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        handoff.retain(|_, (_, at, _)| at.elapsed() < HANDOFF_TTL);
        handoff.remove(&key)
    };
    if let Some((fingerprint, _, inputs)) = handed {
        let preview = preview_with_inputs(store, profile, Some(inputs), &[])?;
        if preview.authorized && preview.fingerprint == fingerprint {
            return Ok(preview);
        }
    }
    preview_for_profile(store, profile)
}

fn preview_with_inputs(
    store: &Store,
    profile: &ExecutionProfile,
    known_inputs: Option<Value>,
    written_first: &[String],
) -> WorkbenchResult<HostExecutionPreview> {
    let profile = profile.clone();
    let root = store
        .workspace(&profile.workspace_id)?
        .root
        .ok_or_else(|| {
            WorkbenchError::invalid("Attach a folder to this project before approving this command")
        })?;
    let root = fs::canonicalize(root)
        .map_err(|e| WorkbenchError::storage("Failed to resolve execution root", e))?;
    let cwd = fs::canonicalize(&profile.cwd)
        .map_err(|e| WorkbenchError::storage("Failed to resolve execution directory", e))?;
    if !super::profiles::workspace_owns_cwd(store, &profile.workspace_id, &root, &cwd) {
        return Err(WorkbenchError::invalid(
            "Execution directory no longer belongs to this Workspace",
        ));
    }
    let inputs = match known_inputs {
        Some(inputs) => inputs,
        None => input_manifest(&profile)?.0,
    };
    let expected = |file: &Value| {
        file["missing"] == true
            && written_first
                .iter()
                .any(|path| file["path"].as_str() == Some(path.as_str()))
    };
    let usable = inputs["files"].as_array().is_some_and(|files| {
        files
            .iter()
            .all(|file| file["contentHash"].is_string() || expected(file))
    });
    if inputs["complete"] != true && !usable {
        return Err(WorkbenchError::invalid(input_problems(&inputs)));
    }
    let launch = launch_manifest(&profile)?;
    let root_identity = crate::workbench::store::root_identity(&root)?;
    let fingerprint_of = |launch: &Value| -> WorkbenchResult<String> {
        Ok(crate::sha256::hex(&serde_json::to_vec(&json!({"profileId":profile.id,"revision":profile.revision,"argv":profile.argv,"cwd":cwd,"rootIdentity":root_identity,"environment":profile.environment,"launch":launch,"inputs":inputs,"outputs":profile.outputs,"timeout":profile.timeout_seconds})).map_err(|e|WorkbenchError::storage("Failed to fingerprint host execution",e))?))
    };
    let fingerprint = fingerprint_of(&launch)?;
    let connection = open_connection(store)?;
    let is_authorized = |fingerprint: &str| -> WorkbenchResult<bool> {
        connection.query_row("SELECT EXISTS(SELECT 1 FROM execution_authorizations WHERE profile_id=?1 AND fingerprint=?2)",params![profile.id,fingerprint],|r|r.get(0)).map_err(|e|WorkbenchError::storage("Failed to read execution authorization",e))
    };
    let mut authorized = is_authorized(&fingerprint)?;
    // Authorizations made before the PATH identity fingerprinted the raw
    // PATH. One that still matches it moves to the new fingerprint once.
    let raw_path = super::launch::effective_path(&profile);
    if !authorized && launch["path"].as_str() != Some(raw_path.as_str()) {
        let mut legacy = launch.clone();
        legacy["path"] = Value::String(raw_path);
        let legacy = fingerprint_of(&legacy)?;
        if is_authorized(&legacy)? {
            connection.execute("UPDATE execution_authorizations SET fingerprint=?3 WHERE profile_id=?1 AND fingerprint=?2",params![profile.id,legacy,fingerprint]).map_err(|e|WorkbenchError::storage("Failed to update execution authorization",e))?;
            authorized = true;
        }
    }
    drop(connection);
    Ok(HostExecutionPreview{profile_id:profile.id,fingerprint,command:profile.argv,cwd:profile.cwd,inputs,launch,outputs:profile.outputs,authorized,boundary:"Host execution: this command runs with your operating-system access, outside the conversation sandbox. It may read/write other files or use the network. Authorization covers this exact profile, resolved executable, known shell startup files, and current declared input bytes. Changes require a new review. Other sourced scripts and transitive dependencies remain unverified. Dependency coverage remains declared-only.".into()})
}

// UI-only capability grant. This operation is deliberately not a dynamic tool.
pub fn authorize_host_execution(
    store: &Store,
    profile_id: &str,
    fingerprint: &str,
) -> WorkbenchResult<HostExecutionPreview> {
    let preview = preview_host_execution(store, profile_id)?;
    if preview.fingerprint != fingerprint {
        return Err(WorkbenchError::conflict(
            "The command or its inputs changed during review; preview it again",
        ));
    }
    record_authorization(store, preview)
}

/// Authorizes one step of a plan of runs just before it starts. Its inputs may
/// differ from what the researcher reviewed only where a finished step of the
/// same plan wrote them; everything else must be exactly what they reviewed.
pub fn authorize_planned_execution(
    store: &Store,
    request: AuthorizePlannedExecutionRequest,
) -> WorkbenchResult<HostExecutionPreview> {
    let changed = || {
        WorkbenchError::conflict("Its command or files changed after you reviewed this plan. Close it and open it again to review them.")
    };
    let profile = get_execution_profile(store, &request.profile_id)?;
    // The reviewed inputs give the reviewed fingerprint again only if the
    // command, folder, program and environment are all as they were.
    let paths: Vec<_> = request
        .written_first
        .iter()
        .map(|input| input.path.clone())
        .collect();
    let reviewed = preview_with_inputs(store, &profile, Some(request.inputs), &paths)?;
    if reviewed.fingerprint != request.fingerprint {
        return Err(changed());
    }
    let now = preview_for_profile(store, &profile)?;
    let (before, after) = match (
        reviewed.inputs["files"].as_array(),
        now.inputs["files"].as_array(),
    ) {
        (Some(before), Some(after)) if before.len() == after.len() => (before, after),
        _ => return Err(changed()),
    };
    for (_, file) in before.iter().zip(after).filter(|(old, new)| old != new) {
        let writers = request
            .written_first
            .iter()
            .find(|input| file["path"].as_str() == Some(input.path.as_str()));
        match writers {
            Some(input) if written_by_plan(store, &profile, input, file)? => {}
            _ => return Err(changed()),
        }
    }
    record_authorization(store, now)
}

/// Whether one of the plan's finished runs left the file as it is now. A run's
/// receipt has the hash of every output its setup lists. A file that only the
/// script's code names must have been written while that script ran.
fn written_by_plan(
    store: &Store,
    profile: &ExecutionProfile,
    input: &PlannedInput,
    file: &Value,
) -> WorkbenchResult<bool> {
    let path = Path::new(&profile.cwd).join(&input.path);
    let Ok(target) = fs::canonicalize(&path) else {
        return Ok(false);
    };
    let modified = fs::metadata(&target)
        .and_then(|metadata| metadata.modified())
        .ok()
        .map(chrono::DateTime::<chrono::Utc>::from);
    for id in &input.written_by {
        let run = get_execution(store, id)?;
        if run.outcome != "completed" {
            continue;
        }
        let receipt = ["artifacts", "notRetained"]
            .iter()
            .filter_map(|kind| run.output_manifest[kind].as_array())
            .flatten()
            .find(|output| {
                output["path"].as_str().is_some_and(|output| {
                    fs::canonicalize(Path::new(&run.cwd).join(output))
                        .is_ok_and(|output| output == target)
                })
            });
        let wrote = match receipt.and_then(|output| output["contentHash"].as_str()) {
            Some(hash) => file["contentHash"].as_str() == Some(hash),
            None => {
                let time = |value: &Option<String>| {
                    chrono::DateTime::parse_from_rfc3339(value.as_deref()?).ok()
                };
                // Some volumes round a file's time down to two seconds.
                let rounding = chrono::Duration::seconds(2);
                matches!(
                    (modified, time(&run.started_at), time(&run.ended_at)),
                    (Some(at), Some(start), Some(end)) if at >= start - rounding && at <= end
                )
            }
        };
        if wrote {
            return Ok(true);
        }
    }
    Ok(false)
}

fn record_authorization(
    store: &Store,
    mut preview: HostExecutionPreview,
) -> WorkbenchResult<HostExecutionPreview> {
    open_connection(store)?.execute("INSERT INTO execution_authorizations(profile_id,fingerprint,authorized_at) VALUES(?1,?2,?3) ON CONFLICT(profile_id) DO UPDATE SET fingerprint=excluded.fingerprint,authorized_at=excluded.authorized_at",params![preview.profile_id,preview.fingerprint,now()]).map_err(|e|WorkbenchError::storage("Failed to authorize host execution",e))?;
    // The preview just computed is the one now authorized; hashing every
    // input again here would only repeat it.
    preview.authorized = true;
    authorized_inputs()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .insert(
            (store.root_path().to_path_buf(), preview.profile_id.clone()),
            (
                preview.fingerprint.clone(),
                Instant::now(),
                preview.inputs.clone(),
            ),
        );
    Ok(preview)
}
