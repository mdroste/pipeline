//! Recovery from retained responses and durable logical-step receipts.
#[cfg(test)]
use super::open_run_lock;
use super::{
    read_utf8_at_most, recovery_failure, register_recovered_artifact, register_recovered_directory,
    runs_dir, validate_run_id, write_manifest, write_text_atomic, RunManifest,
    CURRENT_ARTIFACT_SCHEMA_VERSION, DOCUMENT_TEXT_PATH, LEGACY_EXTRACTED_TEXT_PATH,
    MAX_MANIFEST_BYTES, MAX_RECOVERY_CONTEXT_BYTES, MAX_REPORT_BYTES,
};
use std::fs;
use std::path::Path;

/// Legacy identity marker for a run whose permanent deletion started in an
/// older Pipeline release. Current user and retention deletion moves the whole
/// run to recoverable Trash; startup recovery still honors old tombstones.
pub(super) const DELETE_TOMBSTONE: &str = "manifest.deleting.json";

pub(super) fn resumable_status(status: &str) -> bool {
    matches!(status, "partial" | "failed" | "cancelled" | "interrupted")
}

fn captured_workflow_config(dir: &Path) -> Option<crate::pipeline_config::PipelineConfig> {
    let json = read_utf8_at_most(
        &dir.join("context").join("workflow.json"),
        MAX_RECOVERY_CONTEXT_BYTES,
        "Workflow snapshot",
    )
    .ok()?;
    crate::pipeline_config::parse_saved_workflow_document(&json)
        .ok()
        .map(|workflow| workflow.config)
}

/// The workflow the run executed. The snapshot is saved before an adaptive
/// Paper Review adds the reviewers its plan chose, so add them again from the
/// saved plan; otherwise their comments cannot be matched to the checked
/// report. A snapshot the plan cannot complete is used as saved.
fn execution_config(
    config: crate::pipeline_config::PipelineConfig,
    orientation: &serde_json::Value,
) -> crate::pipeline_config::PipelineConfig {
    crate::auto_review::materialize_config(&config, orientation).unwrap_or(config)
}

/// Resolve the exact document text used to restart a run. Current manifests
/// require the canonical `document.md`; version-0 manifests require the old
/// raw extraction because their `document.md` may contain a bundle preamble.
pub(crate) fn captured_document_rel_path(
    dir: &Path,
    manifest: &RunManifest,
) -> Result<&'static str, String> {
    let (path, missing) = if manifest.artifact_schema_version >= CURRENT_ARTIFACT_SCHEMA_VERSION {
        (
            DOCUMENT_TEXT_PATH,
            "Incomplete run has no canonical document to resume from",
        )
    } else {
        (
            LEGACY_EXTRACTED_TEXT_PATH,
            "Legacy run has no exact captured extraction to resume from",
        )
    };
    let file =
        crate::safety::open_regular_file(&dir.join(path)).map_err(|_| missing.to_string())?;
    // A budget stop during extraction writes a partial report and an empty
    // placeholder. Only an input-free review can restart without any text.
    if manifest.input_mode != "none"
        && manifest.input_interpretation != "none"
        && file.metadata().map_err(|e| e.to_string())?.len() == 0
    {
        return Err("The review stopped before the document was extracted. Start a new review from the original document.".into());
    }
    Ok(path)
}

/// Listing and retention ask this of every run, so it looks at the report file
/// rather than parsing it. Resume reports a report it cannot read.
pub(super) fn run_has_resume_files(dir: &Path, manifest: &RunManifest) -> bool {
    if !resumable_status(&manifest.status) || captured_document_rel_path(dir, manifest).is_err() {
        return false;
    }
    crate::safety::open_regular_file(&dir.join("report.json"))
        .ok()
        .and_then(|file| file.metadata().ok())
        .is_some_and(|metadata| metadata.len() > 0 && metadata.len() <= MAX_REPORT_BYTES as u64)
}

struct RecoveredSteps {
    checkpoints: Vec<std::path::PathBuf>,
    outputs: Vec<crate::models::StepOutput>,
    checkpoint_failures: Vec<crate::models::StepFailure>,
    damaged: usize,
}

fn checkpoint_paths(dir: &Path) -> Result<Vec<std::path::PathBuf>, String> {
    let checkpoint_dir = dir.join("artifacts").join("checkpoints");
    let mut checkpoints = Vec::new();
    if let Ok(entries) = fs::read_dir(&checkpoint_dir) {
        let mut walk = crate::safety::WalkBudget::new("Incomplete-run checkpoint recovery")
            .without_time_limit();
        for entry in entries.flatten() {
            walk.entry()?;
            let path = entry.path();
            let is_regular = entry
                .file_type()
                .map(|kind| kind.is_file() && !kind.is_symlink())
                .unwrap_or(false);
            if !is_regular || path.extension().and_then(|value| value.to_str()) != Some("json") {
                continue;
            }
            #[cfg(unix)]
            {
                use std::os::unix::fs::MetadataExt as _;
                if entry
                    .metadata()
                    .map(|metadata| metadata.nlink() > 1)
                    .unwrap_or(true)
                {
                    continue;
                }
            }
            checkpoints.push(path);
        }
    }
    checkpoints.sort();
    Ok(checkpoints)
}

fn recover_checkpoints(dir: &Path) -> Result<RecoveredSteps, String> {
    let checkpoints = checkpoint_paths(dir)?;
    let mut outputs = Vec::new();
    let mut checkpoint_failures = Vec::new();
    let mut completed = std::collections::HashSet::<String>::new();
    // Read published waves first so provisional outputs never duplicate an
    // entire wave in memory. Only a successfully verified wave proves completion.
    let mut remaining = super::waves::RECOVERY_BYTES;
    let mut damaged = 0;
    let is_wave = |path: &&std::path::PathBuf| {
        path.file_name()
            .is_some_and(|name| name.to_string_lossy().starts_with("wave_"))
    };
    for path in checkpoints.iter().filter(is_wave) {
        match super::waves::read(path, &mut remaining) {
            Ok((steps, wave)) => {
                completed.extend(steps);
                outputs.extend(wave);
            }
            Err(_) => damaged += 1,
        }
    }
    let mut provisional = Vec::new();
    for path in checkpoints.iter().filter(|path| !is_wave(path)) {
        let Ok(json) = read_utf8_at_most(path, MAX_RECOVERY_CONTEXT_BYTES, "Step checkpoint")
        else {
            continue;
        };
        #[derive(serde::Deserialize)]
        struct Failure {
            failure: crate::models::StepFailure,
        }
        if let Ok(record) = serde_json::from_str::<Failure>(&json) {
            checkpoint_failures.push(record.failure);
        } else if let Ok(output) = serde_json::from_str::<crate::models::StepOutput>(&json) {
            if !completed.contains(output.step_id.split('/').next().unwrap_or_default())
                && json.len() as u64 <= remaining
            {
                remaining -= json.len() as u64;
                provisional.push(output);
            }
        }
    }
    provisional.append(&mut outputs);
    let outputs = provisional;

    // Legacy and provisional checkpoints are valuable evidence, but cannot
    // prove a logical step completed. Rerun that entire step conservatively.
    let incomplete: std::collections::BTreeSet<_> = outputs
        .iter()
        .map(|o| {
            o.step_id
                .split('/')
                .next()
                .unwrap_or(&o.step_id)
                .to_string()
        })
        .filter(|id| !completed.contains(id))
        .collect();
    for id in incomplete {
        checkpoint_failures.push(crate::models::StepFailure {
            step_label: id.clone(),
            step_id: id,
            phase: "recovery".into(),
            error: "Interrupted before logical-step completion was durably recorded".into(),
            ..Default::default()
        });
    }

    Ok(RecoveredSteps {
        checkpoints,
        outputs,
        checkpoint_failures,
        damaged,
    })
}

/// Turn the durable pieces of an unfinished run into the same structured
/// report consumed by the normal resume path. An interrupted publication may
/// already have either report file. Never replace an existing publication.
pub(super) fn recover_resumable_run_dir(
    dir: &Path,
    manifest: &mut RunManifest,
) -> Result<bool, String> {
    if !matches!(
        manifest.status.as_str(),
        "running" | "partial" | "failed" | "cancelled" | "interrupted" | "done" | "degraded"
    ) {
        return Ok(false);
    }
    let artifact_count_before = manifest.artifacts.len();
    register_recovered_directory(manifest, dir, "artifacts/agent-responses", "agent_response");
    let recovered_response_index = manifest.artifacts.len() > artifact_count_before;
    let published = match fs::symlink_metadata(dir.join("report.json")) {
        Ok(metadata) => Some(metadata),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
        Err(error) => return Err(format!("Cannot inspect published report: {error}")),
    };
    if matches!(manifest.status.as_str(), "done" | "degraded") {
        if recovered_response_index {
            write_manifest(dir, manifest)?;
        }
        return Ok(recovered_response_index);
    }
    if let Some(publication) = published {
        let interrupted = manifest.status == "running";
        if interrupted {
            manifest.status = "interrupted".into();
        }
        let mut repair = || -> Result<bool, String> {
            let indexed = |name: &str| manifest.artifacts.iter().any(|item| item.rel_path == name);
            if !interrupted && indexed("report.json") && indexed("report.md") && has_markdown(dir)?
            {
                return Ok(false);
            }
            if !publication.is_file() || publication.len() > MAX_REPORT_BYTES as u64 {
                return Err("The saved report cannot be read within the report size limit".into());
            }
            let json =
                read_utf8_at_most(&dir.join("report.json"), MAX_REPORT_BYTES, "Saved report")?;
            let report = serde_json::from_str(&json)
                .map_err(|error| format!("Cannot read the saved report: {error}"))?;
            drop(json);
            let checkpoints = checkpoint_paths(dir)?;
            publish_recovered(dir, manifest, &report, checkpoints)?;
            Ok(true)
        };
        // Even an unreadable report must not leave a dead run marked active.
        let result = repair();
        if !matches!(result, Ok(true)) && (interrupted || recovered_response_index) {
            write_manifest(dir, manifest)?;
        }
        return result.map(|changed| changed || recovered_response_index).map_err(|error| {
            format!("{error}. The saved report was preserved. Check the run files or restore a backup, then refresh History.")
        });
    }
    // A re-run always starts from the captured document. If it was never
    // written, this job stopped before there was a safe restart point. It
    // still stopped: History must not keep showing it as running.
    if let Err(error) = captured_document_rel_path(dir, manifest) {
        if manifest.status == "running" {
            manifest.status = "interrupted".to_string();
            write_manifest(dir, manifest)?;
        }
        return Err(error);
    }

    let RecoveredSteps {
        checkpoints,
        outputs,
        checkpoint_failures,
        damaged,
    } = recover_checkpoints(dir)?;
    let orientation = read_utf8_at_most(
        &dir.join("context").join("orientation.json"),
        MAX_RECOVERY_CONTEXT_BYTES,
        "Orientation map",
    )
    .ok()
    .and_then(|json| serde_json::from_str(&json).ok())
    .unwrap_or(serde_json::Value::Null);
    let failed_steps = if checkpoint_failures.is_empty() {
        recovery_failure(manifest)
    } else if manifest.status == "cancelled" || manifest.failure.is_some() {
        // Preserve why the run stopped alongside incomplete logical-step IDs.
        let mut failures = recovery_failure(manifest);
        failures.extend(checkpoint_failures);
        failures
    } else {
        checkpoint_failures
    };
    let mut report = crate::models::PipelineReport {
        orientation,
        step_outputs: outputs,
        stage_usage: Vec::new(),
        failed_steps,
        products: Default::default(),
        quality: crate::models::ReportQuality {
            schema_version: 1,
            status: "partial".to_string(),
            limitations: vec![
                "This report was reconstructed from durable checkpoints after an interrupted run."
                    .to_string(),
            ],
            ..Default::default()
        },
        referee_reports: Vec::new(),
        editor: None,
        report_date: chrono::DateTime::parse_from_rfc3339(&manifest.created)
            .map(|date| date.date_naive())
            .unwrap_or_else(|_| chrono::Local::now().date_naive()),
        paper_hash: manifest
            .run_id
            .split('_')
            .next()
            .unwrap_or_default()
            .to_string(),
    };
    if damaged > 0 {
        report.quality.limitations.push(format!("{damaged} completion checkpoint(s) were unreadable, incomplete or over the recovery limit. Their work may need to run again."));
    }
    if let Some(config) = captured_workflow_config(dir) {
        let config = execution_config(config, &report.orientation);
        crate::pipeline_config::order::order_recovered_outputs(&config, &mut report.step_outputs);
        report.products = crate::findings::build_run_products(&config, &report.step_outputs);
    } else {
        crate::findings::ensure_legacy_products(&mut report);
    }
    report.products.edits = crate::pipeline::editorial::product::from_outputs(
        &report.step_outputs,
        &report.orientation,
        || {
            read_utf8_at_most(
                &dir.join("context").join("document.md"),
                MAX_RECOVERY_CONTEXT_BYTES,
                "Readable document",
            )
            .ok()
        },
    );
    let report_json = super::serialize_report(&report)?;
    write_text_atomic(dir, "report.json", &report_json)?;
    manifest
        .artifacts
        .retain(|item| item.rel_path != "report.json");
    publish_recovered(dir, manifest, &report, checkpoints)?;
    Ok(true)
}

fn has_markdown(dir: &Path) -> Result<bool, String> {
    match fs::symlink_metadata(dir.join("report.md")) {
        Ok(metadata) if metadata.is_file() => Ok(true),
        Ok(_) => Err("The saved Markdown report is not a regular file".into()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(format!("Cannot inspect published Markdown: {error}")),
    }
}

/// Finish only the writes that are missing. The manifest is the last one,
/// so a later recovery can retry any part of this publication.
fn publish_recovered(
    dir: &Path,
    manifest: &mut RunManifest,
    report: &crate::models::PipelineReport,
    checkpoints: Vec<std::path::PathBuf>,
) -> Result<(), String> {
    if !has_markdown(dir)? {
        let settings = crate::review_run::settings::load();
        let markdown = crate::output::render_recovered_markdown(
            report,
            &manifest.profile_name,
            std::time::Duration::from_secs(manifest.duration_secs),
            &settings,
            &manifest.usage,
        );
        write_text_atomic(dir, "report.md", markdown.as_bytes())?;
        // A removed Markdown file may have been indexed by an earlier run.
        manifest
            .artifacts
            .retain(|item| item.rel_path != "report.md");
    }
    register_recovered_artifact(manifest, dir, "report.md", "Recovered report", "report");
    register_recovered_artifact(
        manifest,
        dir,
        "report.json",
        "Recovered report data",
        "context",
    );
    register_recovered_artifact(
        manifest,
        dir,
        "context/document_bundle.json",
        "Document bundle",
        "document",
    );
    register_recovered_artifact(
        manifest,
        dir,
        "context/document.md",
        "Readable document",
        "document",
    );
    register_recovered_artifact(
        manifest,
        dir,
        "context/blocks.jsonl",
        "Document blocks",
        "document",
    );
    register_recovered_directory(manifest, dir, "artifacts/pages", "pages");
    register_recovered_directory(manifest, dir, "artifacts/figures", "figures");
    register_recovered_directory(manifest, dir, "artifacts/document/figures", "figures");
    register_recovered_directory(manifest, dir, "artifacts/agent-responses", "agent_response");
    register_recovered_artifact(
        manifest,
        dir,
        "context/orientation.json",
        "Orientation map",
        "context",
    );
    register_recovered_artifact(
        manifest,
        dir,
        super::ORIENTATION_INDEX_PATH,
        "Orientation document index",
        "context",
    );
    register_recovered_artifact(
        manifest,
        dir,
        super::WORKFLOW_SNAPSHOT_PATH,
        "Workflow snapshot",
        "context",
    );
    register_run_log(manifest, dir);
    for path in checkpoints {
        let Ok(relative) = path.strip_prefix(dir) else {
            continue;
        };
        let relative = relative.to_string_lossy().replace('\\', "/");
        let label = path
            .file_stem()
            .and_then(|value| value.to_str())
            .unwrap_or("Step checkpoint");
        register_recovered_artifact(manifest, dir, &relative, label, "checkpoint");
    }

    if manifest.status == "running" {
        manifest.status = "interrupted".to_string();
    }
    manifest.step_count = report.output_count() as u32;
    for failure in &report.failed_steps {
        if !manifest
            .failed_steps
            .iter()
            .any(|label| label == &failure.step_label)
        {
            manifest.failed_steps.push(failure.step_label.clone());
        }
    }
    write_manifest(dir, manifest)
}

/// Recover one run that has already stopped, so it can be re-run while other
/// reviews are running. The store-wide pass below must wait for them, because
/// it cannot tell their runs from a dead one; here the manifest can. Only a
/// `running` run can still have a writer, and that status is left alone. The
/// caller holds a run slot, which keeps other Pipeline processes out.
pub fn recover_stopped_run(run_id: &str) -> Result<bool, String> {
    validate_run_id(run_id)?;
    recover_stopped_run_dir(&runs_dir()?.join(run_id))
}

pub(super) fn recover_stopped_run_dir(dir: &Path) -> Result<bool, String> {
    match stopped_manifest(dir)? {
        Some(mut manifest) => recover_resumable_run_dir(dir, &mut manifest),
        None => Ok(false),
    }
}

fn stopped_manifest(dir: &Path) -> Result<Option<RunManifest>, String> {
    let json = read_utf8_at_most(
        &dir.join("manifest.json"),
        MAX_MANIFEST_BYTES,
        "Run manifest",
    )?;
    let manifest = serde_json::from_str::<RunManifest>(&json)
        .map_err(|error| format!("Invalid run manifest: {error}"))?;
    Ok(resumable_status(&manifest.status).then_some(manifest))
}

/// Longest reason a manifest keeps. The log has the rest.
const MAX_FAILURE_CHARS: usize = 2_000;

/// Close the record of a run that ended without a report, once its writer is
/// gone and while the caller still holds the run slot: the reason, the time it
/// took, its log, and a report of its finished steps. A run that has a report
/// is final and left alone.
pub fn close_stopped_run(
    run_id: &str,
    reason: &str,
    elapsed: std::time::Duration,
) -> Result<(), String> {
    validate_run_id(run_id)?;
    close_stopped_run_dir(&runs_dir()?.join(run_id), reason, elapsed)
}

pub(super) fn close_stopped_run_dir(
    dir: &Path,
    reason: &str,
    elapsed: std::time::Duration,
) -> Result<(), String> {
    if fs::symlink_metadata(dir.join("report.json")).is_ok() {
        return Ok(());
    }
    let Some(mut manifest) = stopped_manifest(dir)? else {
        return Ok(());
    };
    if manifest.status == "failed" {
        manifest.failure = Some(reason.trim().chars().take(MAX_FAILURE_CHARS).collect());
    }
    manifest.duration_secs = elapsed.as_secs();
    register_run_log(&mut manifest, dir);
    write_manifest(dir, &manifest)?;
    // A run that stopped before its document was saved has nothing to continue.
    if captured_document_rel_path(dir, &manifest).is_ok() {
        recover_resumable_run_dir(dir, &mut manifest)?;
    }
    Ok(())
}

/// Whether Resume can continue this run.
pub fn can_resume(run_id: &str) -> bool {
    let Ok(dir) = runs_dir().map(|root| root.join(run_id)) else {
        return false;
    };
    super::load_manifest(run_id).is_ok_and(|manifest| run_has_resume_files(&dir, &manifest))
}

fn register_run_log(manifest: &mut RunManifest, dir: &Path) {
    register_recovered_artifact(manifest, dir, "logs/run.log", "Console log", "context");
}

/// Recover runs stopped by an abort, cancellation, provider failure, or a
/// report-persistence failure. The global run lock is acquired first, so a
/// second Pipeline process can never rewrite a genuinely active run.
/// Completed step checkpoints become a partial `report.json`, allowing the
/// normal re-run path to reuse them.
pub fn recover_resumable_runs() -> Result<usize, String> {
    // Through this process's run lock: never while it executes a run itself
    // (the OS lock is per file, not per process), and a run that starts
    // during the scan is told History is busy rather than another process.
    let Some(_maintenance) = super::run_lock::try_enter_maintenance() else {
        return Ok(0);
    };
    recover_runs_in(&runs_dir()?, store_walk())
}

/// Recovery over an explicit runs directory and lock file.
#[cfg(test)]
pub(super) fn recover_resumable_runs_at(root: &Path, lock_path: &Path) -> Result<usize, String> {
    let lock = open_run_lock(lock_path)
        .map_err(|error| format!("Failed to open Pipeline recovery lock: {error}"))?;
    if lock.try_lock().is_err() {
        return Ok(0);
    }

    let recovered = recover_runs_in(root, store_walk());
    let _ = std::fs::File::unlock(&lock);
    recovered
}

/// The walk over the run store. Its entries are app-owned and it must reach
/// every run however long the store has grown, so only the entry limits apply;
/// the work done for one run is bounded separately.
pub(super) fn store_walk() -> crate::safety::WalkBudget {
    crate::safety::WalkBudget::new("Incomplete-run recovery").without_time_limit()
}

pub(super) fn recover_runs_in(
    root: &Path,
    mut walk: crate::safety::WalkBudget,
) -> Result<usize, String> {
    let mut recovered = 0usize;
    for entry in fs::read_dir(root)
        .map_err(|error| format!("Failed to list runs for recovery: {error}"))?
        .flatten()
    {
        walk.entry()?;
        if !entry.file_type().map(|kind| kind.is_dir()).unwrap_or(false) {
            continue;
        }
        // Startup runs under the exclusive run lock: the safe point to finish
        // deletions that failed partway (see `delete_run`).
        if entry.path().join(DELETE_TOMBSTONE).exists() {
            let _ = fs::remove_dir_all(entry.path());
            continue;
        }
        let manifest_path = entry.path().join("manifest.json");
        let Ok(json) = read_utf8_at_most(&manifest_path, MAX_MANIFEST_BYTES, "Run manifest") else {
            // Under the exclusive lock a missing manifest cannot be a writer's
            // transient replace window, so this is the safe place to make
            // manifest-less directories visible again (list_runs deliberately
            // skips them to avoid destructive races).
            if !manifest_path.exists() {
                let _ = recover_orphan_manifest(&entry.path());
            }
            continue;
        };
        let Ok(mut manifest) = serde_json::from_str::<RunManifest>(&json) else {
            continue;
        };
        if recover_resumable_run_dir(&entry.path(), &mut manifest).unwrap_or(false) {
            recovered += 1;
        }
    }
    Ok(recovered)
}

/// Make a manifest-less run visible and eligible for normal retention.
/// The artifacts are left untouched; users can inspect the directory externally
/// or delete it from history.
pub(super) fn recover_orphan_manifest(dir: &Path) -> Option<RunManifest> {
    // A tombstone marks a deletion that failed partway. Finish deleting the
    // remnant instead of resurrecting it as a synthetic failed run.
    if dir.join(DELETE_TOMBSTONE).exists() {
        let _ = fs::remove_dir_all(dir);
        return None;
    }
    let run_id = dir.file_name()?.to_str()?.to_string();
    validate_run_id(&run_id).ok()?;
    let created = dir
        .metadata()
        .ok()
        .and_then(|m| m.modified().ok())
        .map(chrono::DateTime::<chrono::Local>::from)
        .unwrap_or_else(chrono::Local::now)
        .to_rfc3339();
    // A current run always captures only document.md; legacy writers always
    // captured extracted_text.md first. This narrow inference keeps current
    // crash recovery working when manifest.json itself is lost or corrupt.
    let artifact_schema_version = if crate::safety::open_regular_file(&dir.join(DOCUMENT_TEXT_PATH))
        .is_ok()
        && crate::safety::open_regular_file(&dir.join(LEGACY_EXTRACTED_TEXT_PATH)).is_err()
    {
        CURRENT_ARTIFACT_SCHEMA_VERSION
    } else {
        0
    };
    let mut manifest = RunManifest {
        author_note: None,
        artifact_schema_version,
        run_id,
        created,
        input_path: String::new(),
        input_mode: String::new(),
        input_interpretation: String::new(),
        input_identity: Default::default(),
        profile_id: String::new(),
        profile_name: String::new(),
        workflow_source: String::new(),
        workflow_fingerprint: String::new(),
        specialist_catalog_revision: String::new(),
        provider: String::new(),
        artifacts: Vec::new(),
        page_artifacts: None,
        status: "failed".to_string(),
        failure: None,
        duration_secs: 0,
        usage: Default::default(),
        step_count: 0,
        failed_steps: vec!["Run ended before manifest finalization".to_string()],
        title: String::new(),
        tags: Vec::new(),
        variables: Default::default(),
        extra_inputs: Default::default(),
        extra_input_sources: Default::default(),
        parent_run_id: None,
    };
    register_recovered_artifact(
        &mut manifest,
        dir,
        super::WORKFLOW_SNAPSHOT_PATH,
        "Workflow snapshot",
        "context",
    );
    register_recovered_directory(
        &mut manifest,
        dir,
        "artifacts/agent-responses",
        "agent_response",
    );
    write_manifest(dir, &manifest).ok()?;
    Some(manifest)
}

/// True when a manifest that failed `RunManifest` deserialization should be
/// left on disk untouched rather than quarantined: the file exists and its
/// bytes are still valid JSON, which points to a version skew (foreign but
/// intact) rather than corruption. Preserving it prevents a downgrade or
/// side-by-side install from silently rewriting healthy runs as "failed".
pub(super) fn manifest_is_foreign_but_valid(content: Option<&str>, manifest_exists: bool) -> bool {
    manifest_exists
        && content.is_some_and(|content| serde_json::from_str::<serde_json::Value>(content).is_ok())
}

pub(super) fn recover_broken_manifest(dir: &Path, existed: bool) -> Option<RunManifest> {
    if existed {
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .ok()
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let source = dir.join("manifest.json");
        let backup = dir.join(format!("manifest.corrupt-{stamp}.json"));
        // Preserve the bytes for support/recovery. If the rename loses a race
        // with a writer, leave the new manifest alone and try again next list.
        if fs::rename(source, backup).is_err() {
            return None;
        }
    }
    recover_orphan_manifest(dir)
}
