//! Project Tauri commands.

use super::*;
use crate::workbench::runtime::run_store_phased;
use crate::workbench::store::WorkbenchSession;

mod studio_export;

#[tauri::command]
pub async fn workbench_project_index(
    after_id: Option<String>,
) -> WorkbenchResult<Vec<crate::workbench::project::ProjectIndexItem>> {
    run_store(move |store| {
        crate::workbench::project::project_index_page(&store, after_id.as_deref())
    })
    .await
}

#[tauri::command]
pub async fn workbench_agent_locks(
    workspace_id: String,
) -> WorkbenchResult<std::collections::BTreeSet<String>> {
    run_store(move |store| crate::workbench::project::agent_locks::list(&store, &workspace_id))
        .await
}

#[tauri::command]
pub async fn workbench_set_agent_lock(
    workspace_id: String,
    path: Option<String>,
    output: Option<crate::workbench::project::agent_locks::LockPaths>,
    selection: Option<crate::workbench::project::agent_locks::LockPaths>,
    locked: bool,
) -> WorkbenchResult<std::collections::BTreeSet<String>> {
    let _hold = if locked {
        Some(hold_turns_or(
            TurnScope::Project(workspace_id.clone()),
            "Finish or stop this project's current assistant response before adding a file lock.",
        )?)
    } else {
        None
    };
    run_store(move |store| match (path, output, selection) {
        (Some(path), None, None) => {
            crate::workbench::project::agent_locks::set(&store, &workspace_id, &path, locked)
        }
        (None, Some(output), None) => crate::workbench::project::agent_locks::set_output(
            &store,
            &workspace_id,
            &output,
            locked,
        ),
        (None, None, Some(selection)) => crate::workbench::project::agent_locks::set_selection(
            &store,
            &workspace_id,
            &selection,
            locked,
        ),
        _ => Err(WorkbenchError::invalid(
            "Choose a file, a document output, or a selection from Files.",
        )),
    })
    .await
}

#[tauri::command]
pub async fn workbench_output_index(
    workspace_id: String,
) -> WorkbenchResult<crate::workbench::project::output_discovery::OutputIndex> {
    run_store(move |store| {
        crate::workbench::project::output_discovery::index(&store, &workspace_id)
    })
    .await
}

#[tauri::command]
pub async fn workbench_add_discovered_output(
    request: crate::workbench::project::output_discovery::ReviewedOutput,
) -> WorkbenchResult<()> {
    run_store(move |store| crate::workbench::project::output_discovery::add(&store, request)).await
}

#[tauri::command]
pub async fn workbench_project_home(
    workspace_id: String,
) -> WorkbenchResult<crate::workbench::project::ProjectHome> {
    run_store_phased(
        move |store| crate::workbench::project::prepare_home(store, &workspace_id),
        |snapshot| snapshot.finish(),
        |_, home| Ok(home),
    )
    .await
}
/// A display change requires no project mutation, folder check or home refresh.
#[tauri::command]
pub async fn workbench_set_overview_layout(
    workspace_id: String,
    layout: crate::workbench::project::overview::OverviewLayout,
) -> WorkbenchResult<()> {
    run_store(move |store| crate::workbench::project::overview::save(&store, &workspace_id, layout))
        .await
}

/// The assistant-only layout needs just the brief of a project without a
/// folder or captured paper. Leave inventory, tasks and ledgers unopened.
#[tauri::command]
pub async fn workbench_chat_brief(workspace_id: String) -> WorkbenchResult<Option<String>> {
    run_store(move |store| crate::workbench::project::chat_brief(&store, &workspace_id)).await
}

/// Git runs outside the database workers: a slow repository or remote must not
/// hold one of them.
async fn run_git<T, F>(operation: F) -> WorkbenchResult<T>
where
    T: Send + 'static,
    F: FnOnce() -> WorkbenchResult<T> + Send + 'static,
{
    tokio::task::spawn_blocking(operation)
        .await
        .map_err(|error| WorkbenchError::worker(format!("Git worker stopped: {error}"), true))?
}
#[tauri::command]
pub async fn workbench_repository_status(
    workspace_id: String,
) -> WorkbenchResult<Option<crate::workbench::project::repository::RepositoryStatus>> {
    use crate::workbench::project::repository;
    let root = run_store(move |store| repository::repository_root(&store, &workspace_id)).await?;
    match root {
        Some(root) => run_git(move || Ok(repository::inspect(&root))).await,
        None => Ok(None),
    }
}
#[tauri::command]
pub async fn workbench_repository_fetch(
    workspace_id: String,
) -> WorkbenchResult<crate::workbench::project::repository::RepositoryStatus> {
    use crate::workbench::project::repository;
    let project = workspace_id.clone();
    let root = run_store(move |store| repository::repository_root(&store, &workspace_id))
        .await?
        .ok_or_else(|| WorkbenchError::invalid("Attach a folder to this project first"))?;
    let (status, arrived) = run_git(move || {
        let mut arrived = None;
        let status = repository::fetch_reporting(&root, &mut arrived);
        Ok((status, arrived))
    })
    .await?;
    if let Some(arrived) = &arrived {
        crate::workbench::project::events::commits_arrived(&project, arrived);
    }
    status
}
#[tauri::command]
pub async fn workbench_project_tasks(
    workspace_id: String,
    before: Option<crate::workbench::project::TaskCursor>,
    query: Option<String>,
    status: Option<String>,
) -> WorkbenchResult<crate::workbench::project::TaskPage> {
    run_store(move |store| {
        crate::workbench::project::search_task_page(
            &store,
            &workspace_id,
            before.as_ref(),
            query.as_deref().unwrap_or(""),
            status.as_deref().unwrap_or("all"),
        )
    })
    .await
}
/// The background check for changes: the same scan and commit as
/// `workbench_project_mutate` with `checkForChanges`, returning only the
/// inventory's new revision instead of the whole inventory.
#[tauri::command]
pub async fn workbench_project_check_for_changes(
    workspace_id: String,
    operation_id: String,
) -> WorkbenchResult<i64> {
    let request = crate::workbench::project::ProjectMutation {
        workspace_id,
        operation_id,
        action: crate::workbench::project::ProjectAction::CheckForChanges,
    };
    run_store_phased(
        move |store| crate::workbench::project::InventoryScan::for_request(store, request),
        |scan| scan.scan(),
        |store, scan| scan.commit_revision(store),
    )
    .await
}
#[tauri::command]
pub async fn workbench_project_mutate(
    request: crate::workbench::project::ProjectMutation,
) -> WorkbenchResult<Value> {
    if matches!(
        request.action,
        crate::workbench::project::ProjectAction::Refresh
            | crate::workbench::project::ProjectAction::CheckForChanges
    ) {
        return run_store_phased(
            move |store| crate::workbench::project::InventoryScan::for_request(store, request),
            |scan| scan.scan(),
            |store, scan| {
                serde_json::to_value(scan.commit(store)?)
                    .map_err(|error| WorkbenchError::storage("Failed to encode inventory", error))
            },
        )
        .await;
    }
    // Hold the project's turns back across checkpoint and acceptance I/O.
    // Checking active state alone would race a turn starting immediately afterward.
    // Conversations in other projects keep running.
    let _turn_guard = if matches!(
        request.action,
        crate::workbench::project::ProjectAction::Checkpoint { .. }
            | crate::workbench::project::ProjectAction::CaptureChanges { .. }
            | crate::workbench::project::ProjectAction::Apply { .. }
            | crate::workbench::project::ProjectAction::AcceptChanges { .. }
            | crate::workbench::project::ProjectAction::BringUpToDate { .. }
            | crate::workbench::project::ProjectAction::Undo { .. }
            | crate::workbench::project::ProjectAction::Recover { .. }
            | crate::workbench::project::ProjectAction::Reject { .. }
            | crate::workbench::project::ProjectAction::RecoverCopy { .. }
            | crate::workbench::project::ProjectAction::DiscardCopy { .. }
    ) {
        Some(hold_turns_or(
            TurnScope::Project(request.workspace_id.clone()),
            "Wait for the responses running in this project to finish or stop them before changing a task's files",
        )?)
    } else {
        None
    };
    run_store(move |store| crate::workbench::project::mutate(&store, request)).await
}
#[tauri::command]
pub async fn workbench_document_read(
    workspace_id: String,
    revision_id: String,
    start: usize,
    page: Option<u32>,
) -> WorkbenchResult<crate::workbench::project::DocumentView> {
    run_store(move |store| {
        crate::workbench::project::read_document(&store, &workspace_id, &revision_id, start, page)
    })
    .await
}
#[tauri::command]
pub async fn workbench_anchor_mapping(
    workspace_id: String,
    anchor_id: String,
    revision_id: String,
) -> WorkbenchResult<crate::workbench::project::AnchorMapping> {
    run_store(move |store| {
        crate::workbench::project::map_anchor(&store, &workspace_id, &anchor_id, &revision_id)
    })
    .await
}
#[tauri::command]
pub async fn workbench_file_read(
    request: crate::workbench::project::FileReadRequest,
) -> WorkbenchResult<crate::workbench::project::FilePreview> {
    run_store(move |store| crate::workbench::project::read_workspace_file(&store, request)).await
}

#[tauri::command]
pub async fn workbench_file_external(
    app: tauri::AppHandle,
    request: crate::workbench::project::FileReadRequest,
) -> WorkbenchResult<()> {
    let path = run_store(move |store| crate::workbench::project::external_target(&store, &request))
        .await?;
    // Validated here: the plugin's JS `open` accepts only web and mail links.
    #[allow(deprecated)]
    app.shell()
        .open(path.to_string_lossy().into_owned(), None)
        .map_err(|error| WorkbenchError::storage("Failed to open file", error))
}

#[tauri::command]
pub async fn workbench_file_open(
    request: crate::workbench::project::FileReadRequest,
) -> WorkbenchResult<crate::workbench::project::FilePreview> {
    if request.revision_id.is_none() {
        return run_store_phased(
            move |store| crate::workbench::project::WorkspaceOpen::prepare(store, request),
            |prepared| prepared.read(),
            |store, opened| opened.finish(store),
        )
        .await;
    }
    run_store(move |store| crate::workbench::project::open_workspace_file(&store, request)).await
}

/// Withdraw a stream token when its viewer closes.
#[tauri::command]
pub async fn workbench_file_release(token: String) {
    crate::file_stream::revoke(&token);
}

/// Format readers run on a blocking thread: a large file must not hold a
/// database worker.
async fn run_file_reader<T, F>(
    workspace_id: String,
    checkpoint_id: Option<String>,
    path: String,
    operation: F,
) -> WorkbenchResult<T>
where
    T: Send + 'static,
    F: FnOnce(&std::path::Path, &str) -> WorkbenchResult<T> + Send + 'static,
{
    let scoped = path.clone();
    let folder = run_store(move |store| {
        crate::workbench::project::scoped_folder(
            &store,
            &workspace_id,
            checkpoint_id.as_deref(),
            &scoped,
        )
    })
    .await?;
    tokio::task::spawn_blocking(move || operation(&folder, &path))
        .await
        .map_err(|error| WorkbenchError::worker(format!("File reader stopped: {error}"), true))?
}

#[tauri::command]
pub async fn workbench_file_table(
    request: crate::workbench::project::FileTableRequest,
) -> WorkbenchResult<crate::workbench::data::FileTable> {
    let crate::workbench::project::FileTableRequest {
        workspace_id,
        path,
        checkpoint_id,
        sheet,
        start,
        resume,
    } = request;
    run_file_reader(workspace_id, checkpoint_id, path, move |folder, path| {
        crate::workbench::project::file_table(
            folder,
            path,
            sheet.as_deref(),
            start,
            resume.as_ref(),
        )
    })
    .await
}

/// The variables, labels, types and row count of a Stata or Parquet file.
#[tauri::command]
pub async fn workbench_file_dictionary(
    workspace_id: String,
    checkpoint_id: Option<String>,
    path: String,
) -> WorkbenchResult<crate::workbench::data::DataDictionary> {
    run_file_reader(
        workspace_id,
        checkpoint_id,
        path,
        crate::workbench::project::file_dictionary,
    )
    .await
}

#[tauri::command]
pub async fn workbench_file_image_preview(
    workspace_id: String,
    checkpoint_id: Option<String>,
    path: String,
) -> WorkbenchResult<crate::workbench::project::ImagePreview> {
    run_file_reader(
        workspace_id,
        checkpoint_id,
        path,
        crate::workbench::project::tiff_preview,
    )
    .await
}

#[tauri::command]
pub async fn workbench_file_document_text(
    workspace_id: String,
    checkpoint_id: Option<String>,
    path: String,
) -> WorkbenchResult<crate::workbench::project::DocumentText> {
    run_file_reader(
        workspace_id,
        checkpoint_id,
        path,
        crate::workbench::project::docx_text,
    )
    .await
}

#[tauri::command]
pub async fn workbench_file_search(
    request: crate::workbench::project::FileSearchRequest,
) -> WorkbenchResult<crate::workbench::project::FileSearchResult> {
    let crate::workbench::project::FileSearchRequest {
        workspace_id,
        checkpoint_id,
        query,
    } = request;
    let folder = run_store(move |store| {
        crate::workbench::project::search_folder(&store, &workspace_id, checkpoint_id.as_deref())
    })
    .await?;
    tokio::task::spawn_blocking(move || crate::workbench::project::search_files(&folder, &query))
        .await
        .map_err(|error| WorkbenchError::worker(format!("File search stopped: {error}"), true))?
}

/// Change checks repeat every few seconds, so on a slow volume they must not
/// hold a database worker.
async fn run_folder_walk<T, F>(
    workspace_id: String,
    checkpoint_id: Option<String>,
    operation: F,
) -> WorkbenchResult<T>
where
    T: Send + 'static,
    F: FnOnce(&std::path::Path) -> WorkbenchResult<T> + Send + 'static,
{
    let folder = run_store(move |store| {
        crate::workbench::project::search_folder(&store, &workspace_id, checkpoint_id.as_deref())
    })
    .await?;
    tokio::task::spawn_blocking(move || operation(&folder))
        .await
        .map_err(|error| WorkbenchError::worker(format!("Folder check stopped: {error}"), true))?
}

#[tauri::command]
pub async fn workbench_file_list(
    request: crate::workbench::project::FileListRequest,
) -> WorkbenchResult<crate::workbench::project::FileListing> {
    let (workspace_id, checkpoint_id) =
        (request.workspace_id.clone(), request.checkpoint_id.clone());
    run_folder_walk(workspace_id, checkpoint_id, move |folder| {
        crate::workbench::project::list_workspace_directory(folder, request)
    })
    .await
}

#[tauri::command]
pub async fn workbench_file_stat(
    request: crate::workbench::project::FileStatRequest,
) -> WorkbenchResult<Vec<crate::workbench::project::FileStamp>> {
    let (workspace_id, checkpoint_id) =
        (request.workspace_id.clone(), request.checkpoint_id.clone());
    run_folder_walk(workspace_id, checkpoint_id, move |folder| {
        crate::workbench::project::stat_workspace_files(folder, request)
    })
    .await
}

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
            crate::file_viewer::system_path(&path)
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

#[tauri::command]
pub async fn workbench_snapshot_preview(
    workspace_id: String,
    hash: String,
) -> WorkbenchResult<crate::workbench::project::SnapshotPreview> {
    run_store(move |store| {
        crate::workbench::project::preview_snapshot(&store, &workspace_id, &hash)
    })
    .await
}
#[tauri::command]
pub async fn workbench_task_session(
    workspace_id: String,
    checkpoint_id: String,
) -> WorkbenchResult<WorkbenchSession> {
    run_store(move |store| {
        crate::workbench::project::task_session(&store, &workspace_id, &checkpoint_id)
    })
    .await
}

#[tauri::command]
pub async fn workbench_preview_host_execution(
    profile_id: String,
    written_first: Option<Vec<String>>,
) -> WorkbenchResult<crate::workbench::research::HostExecutionPreview> {
    run_store(move |store| {
        crate::workbench::research::preview_planned_execution(
            &store,
            &profile_id,
            &written_first.unwrap_or_default(),
        )
    })
    .await
}
#[tauri::command]
pub async fn workbench_authorize_host_execution(
    profile_id: String,
    fingerprint: String,
) -> WorkbenchResult<crate::workbench::research::HostExecutionPreview> {
    run_store(move |store| {
        crate::workbench::research::authorize_host_execution(&store, &profile_id, &fingerprint)
    })
    .await
}
#[tauri::command]
pub async fn workbench_authorize_planned_execution(
    request: crate::workbench::research::AuthorizePlannedExecutionRequest,
) -> WorkbenchResult<crate::workbench::research::HostExecutionPreview> {
    run_store(move |store| crate::workbench::research::authorize_planned_execution(&store, request))
        .await
}

// Finding tools can wait on the login-shell probe, so this stays off the main thread.
#[tauri::command]
pub async fn workbench_project_capabilities() -> Result<Value, String> {
    tokio::task::spawn_blocking(crate::workbench::project::capabilities)
        .await
        .map_err(|error| format!("Tool check failed: {error}"))
}

#[tauri::command]
pub async fn workbench_working_file_preview(
    workspace_id: String,
    path: String,
) -> WorkbenchResult<crate::workbench::project::SnapshotPreview> {
    run_store(move |store| {
        crate::workbench::project::preview_working_file(&store, &workspace_id, &path)
    })
    .await
}

#[tauri::command]
pub async fn workbench_list_jobs(
    workspace_id: String,
) -> WorkbenchResult<Vec<crate::workbench::research::jobs::JobStatus>> {
    run_store(move |store| crate::workbench::research::jobs::list_jobs(&store, &workspace_id)).await
}
use crate::workbench::research::console as script_console;

#[tauri::command]
pub async fn workbench_script_command(
    request: script_console::Command,
) -> WorkbenchResult<script_console::Response> {
    let pending = run_store_exclusive(move |store| {
        let _hold = hold_turns_or(
            TurnScope::Project(request.workspace_id.clone()),
            "Wait for the project's responses to finish before running code.",
        )?;
        script_console::submit(&store, request)
    })
    .await?;
    tokio::task::spawn_blocking(move || script_console::finish(pending))
        .await
        .map_err(|e| WorkbenchError::worker(e.to_string(), true))?
}

#[tauri::command]
pub async fn workbench_script_status(
    workspace_id: String,
) -> WorkbenchResult<Option<script_console::Status>> {
    tokio::task::spawn_blocking(move || script_console::progress(&workspace_id))
        .await
        .map_err(|e| WorkbenchError::worker(e.to_string(), true))
}

/// Looks only in standard install folders and on PATH, and starts nothing.
#[tauri::command]
pub async fn workbench_automatic_python() -> WorkbenchResult<Option<String>> {
    tokio::task::spawn_blocking(crate::workbench::research::automatic_python)
        .await
        .map_err(|e| WorkbenchError::worker(e.to_string(), true))
}

#[tauri::command]
pub async fn workbench_script_stop(
    workspace_id: String,
    session_id: String,
) -> WorkbenchResult<()> {
    tokio::task::spawn_blocking(move || script_console::stop(&workspace_id, &session_id))
        .await
        .map_err(|e| WorkbenchError::worker(e.to_string(), true))?
}

#[tauri::command]
pub async fn workbench_execution_preview(
    workspace_id: String,
    execution_id: String,
    artifact_id: String,
) -> WorkbenchResult<String> {
    run_store(move |store| {
        crate::workbench::project::execution_preview(
            &store,
            &workspace_id,
            &execution_id,
            &artifact_id,
        )
    })
    .await
}

#[tauri::command]
pub async fn workbench_export_figure(
    app: tauri::AppHandle,
    name: String,
    data: String,
) -> Result<Option<String>, String> {
    use base64::Engine as _;
    let extension = name.rsplit('.').next().unwrap_or("").to_ascii_lowercase();
    if !matches!(
        extension.as_str(),
        "png" | "jpeg" | "jpg" | "webp" | "pdf" | "gif"
    ) || data.len() > 45 * 1024 * 1024
    {
        return Err("Choose a supported figure up to 32 MiB.".into());
    }
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(data)
        .map_err(|e| e.to_string())?;
    crate::commands::save_via_dialog(&app, &name, "Figure", &extension, bytes).await
}

#[tauri::command]
pub async fn workbench_execution_output(
    workspace_id: String,
    execution_id: String,
) -> WorkbenchResult<crate::workbench::research::jobs::ExecutionOutput> {
    run_store(move |store| {
        crate::workbench::research::jobs::execution_output(&store, &workspace_id, &execution_id)
    })
    .await
}
#[tauri::command]
pub async fn workbench_job_log(
    workspace_id: String,
    execution_id: String,
    stream: String,
    offset: usize,
) -> WorkbenchResult<crate::workbench::research::jobs::JobLogPage> {
    run_store(move |store| {
        crate::workbench::research::jobs::log_page(
            &store,
            &workspace_id,
            &execution_id,
            &stream,
            offset,
        )
    })
    .await
}
#[tauri::command]
pub async fn workbench_reconcile_job(
    workspace_id: String,
    execution_id: String,
) -> WorkbenchResult<crate::workbench::research::ResearchExecution> {
    run_store(move |store| {
        crate::workbench::research::jobs::reconcile_job(&store, &workspace_id, &execution_id)
    })
    .await
}
#[tauri::command]
pub async fn workbench_dismiss_job(
    workspace_id: String,
    execution_id: String,
) -> WorkbenchResult<crate::workbench::research::ResearchExecution> {
    run_store(move |store| {
        crate::workbench::research::jobs::dismiss_job(&store, &workspace_id, &execution_id)
    })
    .await
}

#[tauri::command]
pub async fn workbench_studio_mutate(
    app: tauri::AppHandle,
    request: crate::workbench::project::StudioMutation,
) -> WorkbenchResult<Value> {
    let saved = match &request.action {
        crate::workbench::project::StudioAction::SaveText {
            checkpoint_id: None,
            path,
            ..
        } => Some((request.workspace_id.clone(), path.clone())),
        _ => None,
    };
    let _turn_guard = if matches!(
        request.action,
        crate::workbench::project::StudioAction::SaveText { .. }
            | crate::workbench::project::StudioAction::GenerateValues { .. }
            | crate::workbench::project::StudioAction::CreateFolder { .. }
            | crate::workbench::project::StudioAction::MoveEntry { .. }
            | crate::workbench::project::StudioAction::TrashEntry { .. }
            | crate::workbench::project::StudioAction::ImportFile { .. }
            | crate::workbench::project::StudioAction::CreateFile { .. }
    ) {
        Some(hold_turns_or(
            TurnScope::Project(request.workspace_id.clone()),
            "Stop the responses running in this project before changing files",
        )?)
    } else {
        None
    };
    let result =
        run_store(move |store| crate::workbench::project::studio_mutate(&store, request)).await?;
    if let Some((ws, path)) = saved {
        super::project_integrations::schedule_project_check(app, ws, path);
    }
    Ok(result)
}
#[tauri::command]
pub async fn workbench_studio_records(
    workspace_id: String,
    kind: String,
) -> WorkbenchResult<Vec<crate::workbench::project::ProjectRecord>> {
    run_store(move |store| crate::workbench::project::studio_records(&store, &workspace_id, &kind))
        .await
}
#[tauri::command]
pub async fn workbench_studio_history(
    workspace_id: String,
    object_id: String,
) -> WorkbenchResult<Vec<Value>> {
    run_store(move |store| {
        crate::workbench::project::studio_history(&store, &workspace_id, &object_id)
    })
    .await
}
#[tauri::command]
pub async fn workbench_editor_file(
    workspace_id: String,
    checkpoint_id: Option<String>,
    path: String,
) -> WorkbenchResult<crate::workbench::project::EditorFile> {
    run_store(move |store| {
        crate::workbench::project::editor_file(
            &store,
            &workspace_id,
            checkpoint_id.as_deref(),
            &path,
        )
    })
    .await
}
#[tauri::command]
pub async fn workbench_editor_external(
    app: tauri::AppHandle,
    workspace_id: String,
    checkpoint_id: Option<String>,
    path: String,
) -> WorkbenchResult<()> {
    let path = run_store(move |store| {
        crate::workbench::project::editor_external_path(
            &store,
            &workspace_id,
            checkpoint_id.as_deref(),
            &path,
        )
    })
    .await?;
    #[allow(deprecated)]
    app.shell()
        .open(
            crate::file_viewer::system_path(std::path::Path::new(&path))
                .to_string_lossy()
                .into_owned(),
            None,
        )
        .map_err(|e| WorkbenchError::storage("Failed to open external editor", e))
}
#[tauri::command]
pub async fn workbench_build_sync(
    request: crate::workbench::project::SyncRequest,
) -> WorkbenchResult<Value> {
    run_store(move |store| crate::workbench::project::synchronize(&store, request)).await
}
#[tauri::command]
pub async fn workbench_workflow_finding_preview(run_id: String) -> WorkbenchResult<Value> {
    let report = crate::commands::get_run_report(run_id.clone())
        .await
        .map_err(WorkbenchError::invalid)?;
    let findings = crate::findings::canonical_findings(&report).ok_or_else(|| {
        WorkbenchError::invalid("The selected Workflow run has no canonical findings")
    })?;
    crate::workbench::project::preview_findings(&crate::workbench::project::FindingPackage {
        version: 1,
        run_id,
        source_step_id: findings.source_step_id,
        findings: findings.findings,
    })
}
#[tauri::command]
pub async fn workbench_finding_package_preview(
    package: crate::workbench::project::FindingPackage,
) -> WorkbenchResult<Value> {
    crate::workbench::project::preview_findings(&package)
}
#[tauri::command]
pub async fn workbench_report_preview(
    workspace_id: String,
    revision_id: String,
) -> WorkbenchResult<crate::workbench::project::ReportPreview> {
    run_store(move |store| {
        crate::workbench::project::preview_report(&store, &workspace_id, &revision_id)
    })
    .await
}
#[tauri::command]
pub async fn workbench_response_export(
    workspace_id: String,
    selected: Vec<String>,
    format: String,
) -> WorkbenchResult<Value> {
    run_store(move |store| {
        crate::workbench::project::export_responses(&store, &workspace_id, &selected, &format)
    })
    .await
}
#[tauri::command]
pub async fn workbench_focus_review(
    request: crate::workbench::project::FocusReviewRequest,
) -> WorkbenchResult<crate::workbench::release::ReviewHandoff> {
    run_store(move |store| crate::workbench::project::focus_review(&store, request)).await
}
/// Saves a studio text export where the researcher chooses in a save dialog
/// opened here; the webview supplies only a suggested file name. Returns the
/// saved path, or `None` when the dialog is cancelled. See `studio_export`.
#[tauri::command]
pub async fn workbench_studio_export_file(
    app: tauri::AppHandle,
    suggested_name: String,
    content: String,
) -> WorkbenchResult<Option<String>> {
    let (label, extension) = studio_export::kind(&suggested_name)?;
    if content.len() > studio_export::MAX_EXPORT_BYTES {
        return Err(WorkbenchError::invalid(
            "This export is larger than 8 MiB and cannot be saved.",
        ));
    }
    let Some(destination) =
        crate::commands::choose_save_path(&app, &suggested_name, label, extension)
            .await
            .map_err(WorkbenchError::invalid)?
    else {
        return Ok(None);
    };
    run_store(move |store| {
        let protected = studio_export::protected_roots(store.root_path());
        studio_export::write(&destination, extension, &protected, content.as_bytes())?;
        Ok(Some(destination.to_string_lossy().into_owned()))
    })
    .await
}
#[tauri::command]
pub async fn workbench_earlier_records(
    workspace_id: String,
) -> WorkbenchResult<crate::workbench::project::earlier_records::EarlierRecords> {
    run_store(move |store| {
        crate::workbench::project::earlier_records::earlier_records(&store, &workspace_id)
    })
    .await
}
#[tauri::command]
pub async fn workbench_export_earlier_records(
    workspace_id: String,
    destination: String,
) -> WorkbenchResult<crate::workbench::project::earlier_records::EarlierRecordsExport> {
    run_store(move |store| {
        crate::workbench::project::earlier_records::export(
            &store,
            &workspace_id,
            std::path::Path::new(&destination),
        )
    })
    .await
}

#[tauri::command]
pub async fn workbench_file_reveal(
    request: crate::workbench::project::FileReadRequest,
) -> WorkbenchResult<()> {
    run_store(move |store| {
        let path = crate::workbench::project::reveal_target(&store, &request)?;
        crate::file_viewer::reveal(&path).map_err(WorkbenchError::invalid)
    })
    .await
}
