//! A captured plan as earlier versions saved one. The app still runs plans
//! that were captured, and no longer captures new ones.
use super::super::execution::{input_manifest, launch_manifest, SNAPSHOT_BUDGET};
use super::super::papers::copy_immutable_within;
use super::super::*;
use super::{CapturedFile, ExecutionPlan};
use crate::workbench::desk::{self, DeskRecord};
use serde_json::json;
use std::fs;

pub(crate) fn capture(
    store: &Store,
    profile_id: &str,
    parameters: Value,
    operation_id: &str,
) -> WorkbenchResult<DeskRecord> {
    let mut profile = get_execution_profile(store, profile_id)?;
    let root = fs::canonicalize(&profile.cwd).unwrap();
    let launch = launch_manifest(&profile)?;
    let (manifest, _, _) = input_manifest(&profile)?;
    let mut captured = Vec::new();
    for file in manifest["files"].as_array().into_iter().flatten() {
        let relative = file["path"]
            .as_str()
            .ok_or_else(|| WorkbenchError::invalid("Invalid manifest path"))?;
        safe_relative_path("Captured input", relative)?;
        let source = root.join(relative);
        let canonical =
            fs::canonicalize(&source).map_err(|e| WorkbenchError::storage("Capture path", e))?;
        if !canonical.starts_with(&root)
            || fs::symlink_metadata(&source)
                .map_err(|e| WorkbenchError::storage("Capture metadata", e))?
                .file_type()
                .is_symlink()
        {
            return Err(WorkbenchError::invalid(
                "Captured inputs must be regular files within cwd",
            ));
        }
        let hash = file["contentHash"].as_str().unwrap_or("");
        let dest = store
            .root_path()
            .join("blobs")
            .join(format!("{hash}.capture"));
        copy_immutable_within(&source, &dest, hash, SNAPSHOT_BUDGET)?;
        let artifact_id = new_id("capture")?;
        open_connection(store)?.execute("INSERT OR IGNORE INTO artifacts(id,workspace_id,content_hash,media_kind,size_bytes,origin,storage_reference,created_at) VALUES(?1,?2,?3,'capture',?4,'execution_plan',?5,?6)",params![artifact_id,profile.workspace_id,hash,file["sizeBytes"].as_u64().unwrap_or(0) as i64,dest.to_string_lossy(),now()]).map_err(|e|WorkbenchError::storage("Capture artifact",e))?;
        let artifact_id=open_connection(store)?.query_row("SELECT id FROM artifacts WHERE workspace_id=?1 AND content_hash=?2 AND media_kind='capture'",params![profile.workspace_id,hash],|r|r.get(0)).map_err(|e|WorkbenchError::storage("Capture artifact",e))?;
        #[cfg(unix)]
        let executable = {
            use std::os::unix::fs::PermissionsExt;
            fs::metadata(source)
                .map_err(|e| WorkbenchError::storage("Capture mode", e))?
                .permissions()
                .mode()
                & 0o111
                != 0
        };
        #[cfg(not(unix))]
        let executable = false;
        captured.push(CapturedFile {
            path: relative.into(),
            artifact_id,
            hash: hash.into(),
            executable,
        });
    }
    profile.environment["PIPELINE_PARAMETERS_FILE"] = json!("pipeline-parameters.json");
    let plan = ExecutionPlan {
        schema_version: 1,
        research_inputs: Vec::new(),
        environment: json!({"variables":profile.environment}),
        profile: profile.clone(),
        input_manifest: manifest,
        captured_files: captured,
        parameters,
        random_seed: None,
        launch,
        platform: std::env::consts::OS.into(),
        toolchain_version: "Fixture".into(),
        containment: "host_access; fresh captured cwd; no filesystem or network containment".into(),
        dependency_coverage: "declared_only".into(),
    };
    desk::insert(
        store,
        &profile.workspace_id,
        "execution_plan",
        &profile.name,
        json!(plan),
        None,
        operation_id,
    )
}
