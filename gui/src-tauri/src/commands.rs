//! Tauri command handlers, grouped by lifecycle responsibility.

use crate::models::PipelineReport;
use crate::output;
use crate::pipeline::{executor, extract, orient, reconcile};
use crate::pipeline_config;
#[cfg(test)]
use crate::pipeline_config::PipelineConfig;
use std::io::Write;
use tauri::AppHandle;

pub(crate) mod artifacts;
pub(crate) mod batch;
pub(crate) mod export;
mod guard;
pub(crate) mod lifecycle;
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

pub use artifacts::*;
pub use batch::*;
pub use export::*;

pub use rerun::*;
pub use run_context::{ReviewLimitOverrides, ReviewModelChoice, RunModelOverrides};
pub use run_entry::{
    check_headless_plan, run_headless_batch_item, validate_headless_input, HeadlessBatchSnapshot,
    HeadlessRunOptions, HeadlessWorkflow,
};

use guard::*;
pub use guard::{pipeline_is_running, try_enter_maintenance};
use lifecycle::*;
use profile_import::*;
use run::*;
use run_context::*;
use run_entry::*;
use run_storage::*;
use task::*;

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

use crate::cancellation::{begin_run_state, is_cancelled, is_pipeline_cancellation_error};

#[cfg(test)]
use crate::process_tree::{
    register_child_pid, register_engine_child_pid, unregister_child_pid,
    unregister_engine_child_pid,
};
