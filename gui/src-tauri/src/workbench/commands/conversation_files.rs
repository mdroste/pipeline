//! Commands for the files a conversation can open, save and run.

use super::{
    conversation_files_scope, hold_turns_or, run_store, run_store_exclusive, TurnHold,
    WorkbenchError, WorkbenchResult,
};
use tauri_plugin_shell::ShellExt;

#[tauri::command]
pub async fn workbench_conversation_file_open(
    app: tauri::AppHandle,
    session_id: String,
    path: String,
) -> WorkbenchResult<()> {
    let path = run_store(move |store| {
        crate::workbench::project::snapshot_conversation_file(&store, &session_id, &path)
    })
    .await?;
    #[allow(deprecated)]
    app.shell()
        .open(
            crate::external_path::system_path(&path)
                .to_string_lossy()
                .into_owned(),
            None,
        )
        .map_err(|error| WorkbenchError::storage("Failed to open conversation file", error))
}

#[tauri::command]
pub async fn workbench_conversation_file_open_with(
    window: tauri::WebviewWindow,
    session_id: String,
    path: String,
) -> WorkbenchResult<()> {
    use tauri_plugin_dialog::DialogExt as _;
    let (name, bytes) = run_store(move |store| {
        crate::workbench::project::linked_file_bytes(&store, &session_id, &path)
    })
    .await?;
    tokio::task::spawn_blocking(move || {
        let picker = window
            .dialog()
            .file()
            .set_parent(&window)
            .set_title("Choose an editor or runner for the copy");
        #[cfg(target_os = "macos")]
        let picker = picker
            .set_directory("/Applications")
            .add_filter("Applications", &["app"]);
        #[cfg(windows)]
        let picker = picker.add_filter("Applications", &["exe"]);
        #[cfg(target_os = "linux")]
        let picker = picker.set_directory("/usr/bin");
        let Some(chosen) = picker.blocking_pick_file() else {
            return Ok(());
        };
        let application = chosen
            .into_path()
            .map_err(|error| WorkbenchError::invalid(format!("Invalid application: {error}")))?;
        crate::file_viewer::open_copy_with(&application, std::path::Path::new(&name), &bytes)
            .map_err(|error| WorkbenchError::storage("Could not open the artifact copy", error))
    })
    .await
    .map_err(|error| WorkbenchError::worker(format!("Open with stopped: {error}"), true))?
}

#[tauri::command]
pub async fn workbench_conversation_folder_reveal(session_id: String) -> WorkbenchResult<()> {
    run_store(move |store| {
        let effective = crate::workbench::research::resolve_harness(&store, &session_id)?;
        if !effective.capabilities.private_folder {
            return Err(WorkbenchError::invalid(
                "This conversation works in its project folder",
            ));
        }
        let folder = store.runtime_root(&session_id)?;
        crate::file_viewer::reveal(&folder).map_err(WorkbenchError::invalid)
    })
    .await
}

#[tauri::command]
pub async fn workbench_conversation_file_read(
    session_id: String,
    path: String,
) -> WorkbenchResult<crate::workbench::project::FilePreview> {
    run_store(move |store| {
        crate::workbench::project::read_conversation_file(&store, &session_id, &path)
    })
    .await
}

#[tauri::command]
pub async fn workbench_conversation_file_preview(
    session_id: String,
    path: String,
) -> WorkbenchResult<crate::workbench::project::FilePreview> {
    run_store(move |store| {
        crate::workbench::project::preview_conversation_file(&store, &session_id, &path)
    })
    .await
}

/// Change checks for the files the Artifacts pane has open, and its folder list.
#[tauri::command]
pub async fn workbench_conversation_file_stat(
    session_id: String,
    paths: Vec<String>,
) -> WorkbenchResult<Vec<crate::workbench::project::FileStamp>> {
    if paths.len() > 64 {
        return Err(WorkbenchError::invalid("Too many paths in one check"));
    }
    let locations = run_store(move |store| {
        crate::workbench::project::conversation_file_locations(&store, &session_id, paths)
    })
    .await?;
    tokio::task::spawn_blocking(move || {
        crate::workbench::project::stat_conversation_files(locations)
    })
    .await
    .map_err(|error| WorkbenchError::worker(format!("File check stopped: {error}"), true))
}

#[tauri::command]
pub async fn workbench_conversation_file_save(
    request: crate::workbench::project::ConversationFileSave,
) -> WorkbenchResult<String> {
    // Keep the resolved conversation and project roots stable through the
    // save, including when a caller drops its IPC request.
    run_store_exclusive(move |store| {
        let _hold = conversation_files_hold(&store, &request.session_id)?;
        crate::workbench::project::save_conversation_file(&store, request)
    })
    .await
}

#[tauri::command]
pub async fn workbench_conversation_file_run(
    request: crate::workbench::research::artifact_runs::ArtifactRunRequest,
) -> WorkbenchResult<crate::workbench::research::artifact_runs::ArtifactRun> {
    run_store_exclusive(move |store| {
        let _hold = conversation_files_hold(&store, &request.target.session_id)?;
        crate::workbench::research::artifact_runs::start(&store, request)
    })
    .await
}

/// A conversation's files may be its project's own, so a save or run waits for
/// the responses running in that project, and only those.
fn conversation_files_hold(
    store: &crate::workbench::store::Store,
    session_id: &str,
) -> WorkbenchResult<TurnHold> {
    let workspace_id = store.session_snapshot(session_id)?.session.workspace_id;
    hold_turns_or(
        conversation_files_scope(session_id, workspace_id),
        "A response is still running. Wait for it to finish or stop it, then try again.",
    )
}

/// The output panel polls this every 750 ms while a run is open. It waits on the
/// output pump's locks and may read a Stata log from disk, so it runs on a
/// blocking worker rather than the main thread.
#[tauri::command]
pub async fn workbench_conversation_file_run_status(
    target: crate::workbench::research::artifact_runs::ArtifactTarget,
) -> WorkbenchResult<Option<crate::workbench::research::artifact_runs::ArtifactRun>> {
    tokio::task::spawn_blocking(move || crate::workbench::research::artifact_runs::status(&target))
        .await
        .map_err(|error| {
            WorkbenchError::worker(format!("Run status worker stopped: {error}"), true)
        })
}

#[tauri::command]
pub fn workbench_conversation_file_run_stop(
    target: crate::workbench::research::artifact_runs::ArtifactTarget,
    run_id: String,
) {
    crate::workbench::research::artifact_runs::stop(&target, &run_id);
}

#[tauri::command]
pub async fn workbench_conversation_file_list(
    session_id: String,
    directory: String,
) -> WorkbenchResult<crate::workbench::project::ConversationFileListing> {
    run_store(move |store| {
        crate::workbench::project::list_conversation_directory(&store, &session_id, directory)
    })
    .await
}
