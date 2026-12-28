//! Tauri command handlers, grouped by lifecycle responsibility.

use crate::models::PipelineReport;
use crate::output;
use crate::pipeline::{executor, extract, orient, reconcile};
use crate::pipeline_config;
#[cfg(test)]
use crate::pipeline_config::PipelineConfig;
use tauri::AppHandle;

pub(crate) mod artifacts;
pub(crate) mod attachments;
pub(crate) mod batch;
pub(crate) mod export;
mod guard;
pub(crate) mod lifecycle;
mod local_advice;
pub(crate) mod maintenance;
pub(crate) mod model_roster;
pub(crate) mod orchestration;
mod profile_import;
pub(crate) mod profiles;
pub(crate) mod rerun;
mod reuse_artifacts;
pub(crate) mod review_pdf;
pub(crate) mod review_setup;
mod run;
mod run_context;
mod run_contract;
pub(crate) mod run_entry;
pub(crate) mod run_queue;
mod run_storage;
pub(crate) mod settings;
mod task;

pub use artifacts::{cancel_pipeline, get_run_report};
pub(crate) use artifacts::{reviewed_edits, reviewed_findings, ReviewedFinding};
use batch::prepare_batch_launch;
pub use batch::scan_input_files;
pub use export::run_pdf_helper_if_requested;
#[cfg(test)]
use export::{
    build_print_report_html, copy_export_tree, create_export_stage, enumerate_export_files,
    finalize_export_metadata, finish_export_stage, record_export_path, render_print_markdown,
    validated_recent_export, write_custom_payload, write_shareable_package,
};
pub(crate) use export::{cleanup_print_export, cleanup_stale_print_exports};
#[cfg(test)]
use export::{save_all_artifacts, ExportMode, ExportSelection};

#[cfg(test)]
use rerun::read_run_file_in;
#[cfg(test)]
use rerun::{
    collect_preloaded_outputs, failed_base_ids, incompatible_reuse_ids, resume_seed_ids,
    select_reusable_outputs,
};
use rerun::{load_run_report, read_run_file, rerun_run_inner};
pub use run_context::{ReviewLimitOverrides, ReviewModelChoice, RunModelOverrides};
pub use run_entry::{
    check_headless_plan, run_headless_batch_item, validate_headless_input, HeadlessBatchSnapshot,
    HeadlessRunOptions, HeadlessWorkflow,
};

use guard::{
    acquire_pipeline_guard, acquire_run_slot, run_exclusive, wait_for_run_slot, PipelineGuard,
};
use lifecycle::{basename, extra_input_artifact_path};
use profile_import::MAX_RUN_CONTEXT_SIZE;
use run::run_pipeline_inner_with_snapshot;
use run_context::{
    bind_author_note, bind_foreground_launch, bind_model_overrides, bind_review_limits,
    bind_runtime_snapshot, bind_style_examples, check_snapshot_dependencies, durable_variables,
    load_run_snapshot, load_run_snapshot_for_profile, load_run_snapshot_for_workflow,
    require_snapshot_dependencies, rerun_extra_input_sources, rerun_variables,
    resolved_input_interpretation, secrets_to_reenter, settings_for_snapshot_fingerprint,
    stable_content_fingerprint, stable_snapshot_fingerprint, validate_named_input_paths,
    validate_primary_input_selection, validate_runtime_bindings, RunSnapshot,
};
#[cfg(test)]
use run_context::{bind_style_examples_from, validate_primary_input_path};
#[cfg(test)]
use run_entry::{check_headless_dependencies, run_headless, run_headless_with_options};
use run_entry::{complete_run, prepare_foreground_launch, RunCompletion};
use run_storage::{
    create_run_workspace, enforce_retention, finalize_run, preflight_run_storage,
    start_preprocessing_log, write_run_input_file,
};
use task::{PipelineRequest, PipelineTask};

/// Open a native "Save file" dialog and write `bytes` to the path the user
/// chooses, returning that path (or `None` if the user cancelled).
///
/// SECURITY: the destination is chosen by the OS dialog invoked from trusted
/// backend code — the webview supplies only a suggested file name, never a
/// path. This keeps a compromised renderer from turning an export command into
/// a write-anywhere primitive (overwriting `~/.pipeline/prompts/*`, shell
/// dotfiles, the encrypted keyfile, etc.).
pub(super) async fn save_via_dialog(
    app: &AppHandle,
    suggested_name: &str,
    filter_label: &str,
    extension: &str,
    bytes: Vec<u8>,
) -> Result<Option<String>, String> {
    let Some(path) = choose_save_path(app, suggested_name, filter_label, extension).await? else {
        return Ok(None);
    };
    std::fs::write(&path, bytes).map_err(|error| format!("Failed to write file: {error}"))?;
    Ok(Some(path.to_string_lossy().to_string()))
}

/// Open the native "Save file" dialog from backend code and return the chosen
/// path, or `None` if the user cancelled. Callers that need their own write
/// policy (atomic replacement, refused folders) use this instead of
/// [`save_via_dialog`]; the same SECURITY rule applies.
pub(crate) async fn choose_save_path(
    app: &AppHandle,
    suggested_name: &str,
    filter_label: &str,
    extension: &str,
) -> Result<Option<std::path::PathBuf>, String> {
    use tauri_plugin_dialog::DialogExt;
    // A suggested name is only a dialog hint; strip any directory components so
    // it cannot pre-seed a path in the file-name field.
    let suggested = std::path::Path::new(suggested_name)
        .file_name()
        .map(|name| name.to_string_lossy().to_string())
        .filter(|name| !name.is_empty())
        .unwrap_or_else(|| format!("export.{extension}"));
    let app = app.clone();
    let filter_label = filter_label.to_string();
    let extension = extension.to_string();
    // blocking_save_file dispatches the native panel to the main thread and
    // blocks the caller; run it off the async reactor.
    let chosen = tokio::task::spawn_blocking(move || {
        app.dialog()
            .file()
            .set_file_name(suggested)
            .add_filter(filter_label, &[extension.as_str()])
            .blocking_save_file()
    })
    .await
    .map_err(|error| format!("Save dialog failed: {error}"))?;
    let Some(file) = chosen else {
        return Ok(None);
    };
    file.into_path()
        .map(Some)
        .map_err(|error| format!("Invalid save location: {error}"))
}

#[cfg(test)]
mod tests;

use crate::cancellation::{is_cancelled, is_pipeline_cancellation_error};
use crate::review_run::begin_run_state;

#[cfg(test)]
use crate::process_tree::{
    register_child_pid, register_engine_child_pid, unregister_child_pid,
    unregister_engine_child_pid,
};
