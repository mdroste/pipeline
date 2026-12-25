//! Captured execution plans. Fresh copies provide input identity, not host containment.
use super::blobs::Staged;
use super::execution::{
    hash_regular_file, input_manifest, launch_manifest, safe_relative_path, ExecutionProfile,
    HostExecutionPreview,
};
use super::{open_connection, Store, WorkbenchError, WorkbenchResult};
use crate::workbench::desk::{self, DeskRecord};
use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::fs;
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExecutionPlan {
    pub schema_version: u32,
    pub research_inputs: Vec<desk::ResearchObjectRef>,
    pub profile: ExecutionProfile,
    pub input_manifest: Value,
    pub captured_files: Vec<CapturedFile>,
    pub parameters: Value,
    pub random_seed: Option<String>,
    pub environment: Value,
    pub launch: Value,
    pub platform: String,
    pub toolchain_version: String,
    pub containment: String,
    pub dependency_coverage: String,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CapturedFile {
    pub path: String,
    pub artifact_id: String,
    pub hash: String,
    pub executable: bool,
}
fn plan(store: &Store, ws: &str, id: &str) -> WorkbenchResult<(DeskRecord, ExecutionPlan)> {
    let r = desk::record(store, ws, id)?;
    if r.kind != "execution_plan" {
        return Err(WorkbenchError::invalid("Select a captured execution plan"));
    }
    let p = serde_json::from_value(r.body.clone())
        .map_err(|e| WorkbenchError::storage("Invalid execution plan", e))?;
    Ok((r, p))
}
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PlanStatus {
    pub record: DeskRecord,
    pub authorized: bool,
    pub test_status: Option<String>,
}
pub fn status(store: &Store, ws: &str, id: &str) -> WorkbenchResult<PlanStatus> {
    let (record, _) = plan(store, ws, id)?;
    let (authorized,test_status)=open_connection(store)?.query_row("SELECT authorized,test_status FROM execution_plan_state WHERE plan_id=?1 AND fingerprint=?2",params![id,record.content_hash],|r|Ok((r.get(0)?,r.get(1)?))).optional().map_err(|e|WorkbenchError::storage("Plan status",e))?.unwrap_or((false,None));
    Ok(PlanStatus {
        record,
        authorized,
        test_status,
    })
}
pub fn authorize(
    store: &Store,
    ws: &str,
    id: &str,
    fingerprint: &str,
) -> WorkbenchResult<PlanStatus> {
    let (r, p) = plan(store, ws, id)?;
    if r.content_hash != fingerprint {
        return Err(WorkbenchError::conflict("Plan changed during review"));
    }
    let current = launch_manifest(&p.profile)?;
    if current["hash"] != p.launch["hash"]
        || current["shellStartupFiles"] != p.launch["shellStartupFiles"]
        || current["pythonEnvironment"] != p.launch["pythonEnvironment"]
    {
        return Err(WorkbenchError::conflict(
            "Executable or shell startup changed; capture a new plan",
        ));
    }
    open_connection(store)?.execute("INSERT INTO execution_plan_state(plan_id,fingerprint,authorized) VALUES(?1,?2,1) ON CONFLICT(plan_id) DO UPDATE SET fingerprint=?2,authorized=1",params![id,fingerprint]).map_err(|e|WorkbenchError::storage("Plan authorization",e))?;
    status(store, ws, id)
}

/// Copies a captured plan's inputs into a fresh run folder. The folder is
/// removed when the returned guard drops, so the caller publishes it only once
/// the run's receipt is committed.
pub(super) fn stage(
    store: &Store,
    ws: &str,
    id: &str,
    profile_id: &str,
    execution_id: &str,
    test_only: bool,
) -> WorkbenchResult<(ExecutionProfile, HostExecutionPreview, Value, Staged)> {
    let state = status(store, ws, id)?;
    if !state.authorized || (!test_only && state.test_status.as_deref() != Some("passed")) {
        return Err(WorkbenchError::invalid(
            "Review, authorize and successfully test this exact captured plan before running it",
        ));
    }
    let (_, p) = plan(store, ws, id)?;
    if p.profile.id != profile_id {
        return Err(WorkbenchError::invalid("Plan belongs to another profile"));
    }
    let cwd = store
        .root_path()
        .join("jobs")
        .join(format!("captured-{execution_id}"));
    fs::create_dir(&cwd).map_err(|e| WorkbenchError::storage("Fresh captured run directory", e))?;
    let folder = Staged::new(cwd.clone());
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&cwd, fs::Permissions::from_mode(0o700))
            .map_err(|e| WorkbenchError::storage("Private run directory", e))?;
    }
    for f in &p.captured_files {
        safe_relative_path("Captured input", &f.path)?;
        let source:String=open_connection(store)?.query_row("SELECT storage_reference FROM artifacts WHERE id=?1 AND workspace_id=?2 AND content_hash=?3",params![f.artifact_id,ws,f.hash],|r|r.get(0)).map_err(|e|WorkbenchError::storage("Captured input artifact",e))?;
        crate::workbench::store::require_available("This saved input", &source)?;
        let source = fs::canonicalize(source)
            .map_err(|e| WorkbenchError::storage("Captured artifact", e))?;
        if !source.starts_with(
            store
                .root_path()
                .join("blobs")
                .canonicalize()
                .map_err(|e| WorkbenchError::storage("Private blob root", e))?,
        ) {
            return Err(WorkbenchError::invalid("Capture escaped blob storage"));
        }
        let dest = cwd.join(&f.path);
        if let Some(parent) = dest.parent() {
            fs::create_dir_all(parent)
                .map_err(|e| WorkbenchError::storage("Captured directories", e))?;
        }
        fs::copy(source, &dest).map_err(|e| WorkbenchError::storage("Copy captured bytes", e))?;
        if !hash_regular_file(&dest).is_ok_and(|(hash, _)| hash == f.hash) {
            return Err(WorkbenchError::invalid("Captured input integrity failed"));
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(
                &dest,
                fs::Permissions::from_mode(if f.executable { 0o700 } else { 0o600 }),
            )
            .map_err(|e| WorkbenchError::storage("Captured input permissions", e))?;
        }
    }
    if p.profile
        .inputs
        .iter()
        .any(|f| f == "pipeline-parameters.json")
    {
        return Err(WorkbenchError::invalid(
            "pipeline-parameters.json is reserved for plan parameters",
        ));
    }
    fs::write(
        cwd.join("pipeline-parameters.json"),
        serde_json::to_vec_pretty(&p.parameters)
            .map_err(|e| WorkbenchError::storage("Plan parameters", e))?,
    )
    .map_err(|e| WorkbenchError::storage("Stage parameters", e))?;
    let mut profile = p.profile;
    profile.cwd = cwd.to_string_lossy().into_owned();
    profile.inputs.push("pipeline-parameters.json".into());
    let launch = launch_manifest(&profile)?;
    if launch["hash"] != p.launch["hash"]
        || launch["shellStartupFiles"] != p.launch["shellStartupFiles"]
        || launch["pythonEnvironment"] != p.launch["pythonEnvironment"]
    {
        return Err(WorkbenchError::conflict(
            "The executable or shell startup changed after capture",
        ));
    }
    let (mut manifest, _, _) = input_manifest(&profile)?;
    manifest["snapshotConsistency"] = json!("captured_inputs_verified");
    manifest["planId"] = json!(id);
    manifest["planFingerprint"] = json!(state.record.content_hash);
    manifest["executionContainment"] = json!(p.containment);
    manifest["environment"] = p.environment;
    manifest["researchInputs"] = json!(p.research_inputs);
    let authorization = HostExecutionPreview {
        profile_id: profile.id.clone(),
        fingerprint: state.record.content_hash,
        command: profile.argv.clone(),
        cwd: profile.cwd.clone(),
        inputs: manifest.clone(),
        launch,
        outputs: profile.outputs.clone(),
        authorized: true,
        boundary: p.containment,
    };
    Ok((profile, authorization, manifest, folder))
}

#[cfg(all(test, unix))]
mod older_capture_test_support;
#[cfg(all(test, unix))]
pub(crate) use older_capture_test_support::capture;
