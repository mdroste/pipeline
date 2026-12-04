use super::*;

// --- Batch queue ---

/// A validated batch: the input paths and the snapshot every job shares.
pub(super) struct BatchLaunch {
    pub(super) paths: Vec<String>,
    pub(super) variables: std::collections::HashMap<String, String>,
    pub(super) extra_inputs: std::collections::HashMap<String, String>,
    pub(super) snapshot: RunSnapshot,
}

/// Capture and validate the complete run definition once for every document.
/// Later profile, provider, or prompt edits apply only to a subsequent batch.
#[allow(clippy::too_many_arguments)]
pub(super) async fn prepare_batch_launch(
    paths: Vec<String>,
    variables: Option<std::collections::HashMap<String, String>>,
    extra_inputs: Option<std::collections::HashMap<String, String>>,
    expected_profile_config_snapshot_id: Option<String>,
    run_parallel_overrides: Option<RunModelOverrides>,
    author_note: Option<String>,
    match_writing: bool,
    expected_profile_snapshot_id: Option<String>,
) -> Result<BatchLaunch, String> {
    let paths: Vec<String> = paths.into_iter().filter(|p| !p.trim().is_empty()).collect();
    if paths.is_empty() {
        return Err("No inputs to run".into());
    }
    let snapshot = load_run_snapshot()?;
    let expected_profile_config_snapshot_id = expected_profile_config_snapshot_id
        .as_deref()
        .filter(|expected| !expected.is_empty())
        .ok_or("Batch setup has not been prepared. Reload the active workflow before starting.")?;
    if expected_profile_config_snapshot_id != snapshot.config_fingerprint {
        return Err(
            "The active profile or settings changed while batch inputs were being collected. Reload the batch setup and try again."
                .to_string(),
        );
    }
    let snapshot = bind_model_overrides(snapshot, run_parallel_overrides.as_ref())?;
    if snapshot.config.extraction.input_mode.trim() == "none" {
        return Err("Batch processing requires a workflow that accepts input".to_string());
    }
    for path in &paths {
        validate_primary_input_selection(&snapshot.config, Some(path), Some("document"))?;
    }
    let vars = variables.unwrap_or_default();
    let inputs = extra_inputs.unwrap_or_default();
    crate::safety::validate_runtime_context(&vars, "Batch variables")?;
    crate::safety::validate_runtime_context(&inputs, "Batch named input paths")?;
    validate_runtime_bindings(&snapshot.config, &vars, &inputs, true)?;
    validate_named_input_paths(&snapshot.config, &inputs, true)?;
    let dependencies =
        check_snapshot_dependencies(&snapshot, false, dependency_input(&paths), &inputs).await?;
    require_snapshot_dependencies(&dependencies)?;
    let snapshot = bind_runtime_snapshot(snapshot, &vars, &inputs)?;
    let snapshot = bind_author_note(snapshot, author_note.as_deref())?;
    let snapshot = bind_style_examples(snapshot, match_writing)?;
    if let Some(expected) = expected_profile_snapshot_id {
        let planned = bind_foreground_launch(snapshot.clone(), &paths[0], Some("document"), false)?;
        if expected != planned.fingerprint {
            return Err("The batch options changed after the preview was prepared. Review the updated plan and try again.".into());
        }
    }
    Ok(BatchLaunch {
        paths,
        variables: vars,
        extra_inputs: inputs,
        snapshot,
    })
}

/// Start a batch: run each input path through the pipeline sequentially with
/// the active profile and (optionally) shared variable values. Returns
/// immediately; progress arrives via `batch:progress` events and
/// `get_batch_status`. Fails if any run (single or batch) is already active.
#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn start_batch(
    app: AppHandle,
    paths: Vec<String>,
    variables: Option<std::collections::HashMap<String, String>>,
    extra_inputs: Option<std::collections::HashMap<String, String>>,
    expected_profile_config_snapshot_id: Option<String>,
    run_parallel_overrides: Option<RunModelOverrides>,
    author_note: Option<String>,
    match_writing: Option<bool>,
    expected_profile_snapshot_id: Option<String>,
) -> Result<(), String> {
    let BatchLaunch {
        paths,
        variables: vars,
        extra_inputs: inputs,
        snapshot,
    } = prepare_batch_launch(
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
    let guard = acquire_pipeline_guard()?;
    let batch_profile_id = snapshot.settings.active_profile.clone();
    let batch_snapshot_id = snapshot.fingerprint.clone();
    BATCH_CANCEL.store(false, std::sync::atomic::Ordering::SeqCst);
    {
        let mut jobs = BATCH.lock().unwrap_or_else(|e| e.into_inner());
        *jobs = paths
            .iter()
            .map(|p| BatchJob {
                path: p.clone(),
                name: basename(p),
                status: "pending".to_string(),
                run_id: None,
                error: None,
                duration_secs: 0,
                profile_id: batch_profile_id.clone(),
                profile_snapshot_id: batch_snapshot_id.clone(),
            })
            .collect();
    }
    let bus = crate::emit::from_app(app);
    let run_bus = crate::emit::background(&bus);
    let _ = bus.emit_event(
        "pipeline:log",
        serde_json::json!({"line": format!(
            "Batch snapshot: profile '{}' ({})",
            batch_profile_id, batch_snapshot_id
        )}),
    );
    emit_batch(&bus);

    // Every job runs in the batch's scope, so `cancel_batch` reaches the job
    // in flight and the cancellation persists for any job that is starting.
    let run = crate::run_scope::ActiveScope::begin(BATCH_SCOPE_KEY);
    let scope = run.scope().clone();
    tauri::async_runtime::spawn(crate::run_scope::scoped(scope, async move {
        let _run = run;
        // RAII guard releases the run lock and per-run state even on panic.
        let _guard = guard;
        // Clear the batch-stop flag on every exit path (normal, error, panic)
        // so it can never leak into a later batch.
        struct BatchCancelReset;
        impl Drop for BatchCancelReset {
            fn drop(&mut self) {
                BATCH_CANCEL.store(false, std::sync::atomic::Ordering::Release);
            }
        }
        let _batch_cancel_reset = BatchCancelReset;
        for (i, path) in paths.iter().enumerate() {
            if BATCH_CANCEL.load(std::sync::atomic::Ordering::Acquire) {
                mark_remaining_cancelled(i);
                break;
            }
            set_job(i, |j| j.status = "running".to_string());
            emit_batch(&bus);

            let started = std::time::Instant::now();
            let result = run_pipeline_inner_with_snapshot(
                &run_bus,
                path,
                Some("document"),
                false,
                vars.clone(),
                inputs.clone(),
                Some(snapshot.clone()),
            )
            .await;
            let secs = started.elapsed().as_secs();

            match result {
                Ok(v) => {
                    let run_id = v
                        .get("run_id")
                        .and_then(|r| r.as_str())
                        .map(|s| s.to_string());
                    let failed = run_has_failures(&v);
                    set_job(i, |j| {
                        j.status = if failed { "failed" } else { "done" }.to_string();
                        j.run_id = run_id.clone();
                        if failed {
                            j.error = Some("One or more pipeline steps failed".to_string());
                        }
                        j.duration_secs = secs;
                    });
                }
                Err(e) => {
                    let cancelled = is_pipeline_cancellation_error(&e);
                    set_job(i, |j| {
                        j.status = if cancelled { "cancelled" } else { "failed" }.to_string();
                        j.error = Some(e.clone());
                        j.duration_secs = secs;
                    });
                }
            }
            emit_batch(&bus);
        }
        let _ = bus.emit_event("batch:done", serde_json::Value::Null);
    }));

    Ok(())
}

/// A run can return normally with every step failed, so "the call succeeded"
/// says nothing about the document. Any failed step fails its batch job.
/// The batch input whose dependency check covers the others: the first that
/// may go through PDF extraction, which needs the most tools. Text, LaTeX
/// and Office files never do.
fn dependency_input(paths: &[String]) -> Option<&str> {
    paths
        .iter()
        .find(|path| {
            !std::path::Path::new(path)
                .extension()
                .and_then(|extension| extension.to_str())
                .is_some_and(|extension| {
                    ["tex", "docx", "pptx", "md", "markdown", "txt"]
                        .iter()
                        .any(|kind| extension.eq_ignore_ascii_case(kind))
                })
        })
        .or_else(|| paths.first())
        .map(String::as_str)
}

fn run_has_failures(result: &serde_json::Value) -> bool {
    matches!(
        result.get("status").and_then(|status| status.as_str()),
        Some("partial" | "failed")
    ) || result
        .pointer("/report/failed_steps")
        .and_then(|failed| failed.as_array())
        .is_some_and(|failed| !failed.is_empty())
}

pub(super) fn set_job(i: usize, f: impl FnOnce(&mut BatchJob)) {
    let mut jobs = BATCH.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(j) = jobs.get_mut(i) {
        f(j);
    }
}

pub(super) fn mark_remaining_cancelled(from: usize) {
    let mut jobs = BATCH.lock().unwrap_or_else(|e| e.into_inner());
    for j in jobs.iter_mut().skip(from) {
        if j.status == "pending" || j.status == "running" {
            j.status = "cancelled".to_string();
        }
    }
}

/// Current batch job list (empty if no batch has run this session).
#[tauri::command]
pub async fn get_batch_status() -> Result<Vec<BatchJob>, String> {
    Ok(BATCH.lock().unwrap_or_else(|e| e.into_inner()).clone())
}

/// Cancel a running batch: stop the current run and skip the rest.
#[tauri::command]
pub async fn cancel_batch() -> Result<(), String> {
    BATCH_CANCEL.store(true, std::sync::atomic::Ordering::Release);
    if let Some(scope) = crate::run_scope::find(BATCH_SCOPE_KEY) {
        scope.cancel();
    }
    Ok(())
}

const BATCH_SCOPE_KEY: &str = "batch";

/// Input files (PDF/LaTeX/Word/PowerPoint) directly under `dir`, non-recursive and sorted;
/// hidden files skipped. Used by "queue this folder".
pub fn scan_input_files(dir: &str) -> Result<Vec<String>, String> {
    let entries = std::fs::read_dir(dir).map_err(|e| format!("Cannot read folder: {e}"))?;
    let mut files: Vec<String> = Vec::new();
    let mut walk = crate::safety::WalkBudget::new("Input folder scan");
    for entry in entries.flatten() {
        walk.entry()?;
        let path = entry.path();
        if !entry
            .file_type()
            .map(|kind| kind.is_file())
            .unwrap_or(false)
        {
            continue;
        }
        let name = entry.file_name().to_string_lossy().to_string();
        if name.starts_with('.') {
            continue;
        }
        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| e.to_ascii_lowercase())
            .unwrap_or_default();
        if matches!(ext.as_str(), "pdf" | "tex" | "docx" | "pptx") {
            files.push(path.to_string_lossy().replace('\\', "/"));
        }
    }
    files.sort();
    Ok(files)
}

/// List input files (PDF/LaTeX/Word/PowerPoint) directly under `dir`, for "queue this folder".
#[tauri::command]
pub async fn list_input_files(dir: String) -> Result<Vec<String>, String> {
    tokio::task::spawn_blocking(move || scan_input_files(&dir))
        .await
        .map_err(|e| format!("Folder scan failed: {e}"))?
}

#[cfg(test)]
mod run_failure_tests {
    use super::{dependency_input, run_has_failures};
    use serde_json::json;

    #[test]
    fn the_dependency_check_samples_a_pdf_over_text_inputs() {
        let paths = |names: &[&str]| {
            names
                .iter()
                .map(|name| name.to_string())
                .collect::<Vec<_>>()
        };
        assert_eq!(
            dependency_input(&paths(&[
                "intro-notes.md",
                "a.TXT",
                "paper1.pdf",
                "paper2.pdf"
            ])),
            Some("paper1.pdf")
        );
        assert_eq!(
            dependency_input(&paths(&["talk.pptx", "notes.markdown"])),
            Some("talk.pptx")
        );
        assert_eq!(dependency_input(&[]), None);
    }

    #[test]
    fn a_run_that_returned_with_failed_steps_is_a_failed_job() {
        assert!(run_has_failures(&json!({"status": "failed"})));
        assert!(run_has_failures(&json!({"status": "partial"})));
        assert!(run_has_failures(&json!({
            "status": "degraded",
            "report": {"failed_steps": [{"step_id": "final"}]},
        })));
        assert!(!run_has_failures(&json!({
            "status": "done",
            "report": {"failed_steps": []},
        })));
        assert!(!run_has_failures(&json!({"status": "degraded"})));
    }
}
