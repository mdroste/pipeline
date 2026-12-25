//! Stopping every review when the app closes, and two names that runs share.

pub(super) fn basename(path: &str) -> String {
    std::path::Path::new(path)
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_else(|| path.to_string())
}

pub(super) fn extra_input_artifact_path(index: usize, key: &str) -> String {
    let slug: String = key
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect();
    format!(
        "context/inputs/{index:02}_{}.txt",
        if slug.is_empty() { "input" } else { &slug }
    )
}

/// Stop every queued and running review and force-stop the child processes of
/// every run scope, including the shared fallback. The app is exiting, and
/// process-group children such as `llama-server` outlive it unless they are
/// signalled here: nothing else runs their drop guards.
pub(crate) fn stop_all_runs() {
    super::run_queue::cancel_all();
    crate::cancellation::stop_scopes(crate::run_scope::all());
}

#[tauri::command]
pub async fn cancel_pass(pass_key: String, run_key: Option<String>) -> Result<(), String> {
    crate::cancellation::cancel_pass(pass_key, run_key).await
}
