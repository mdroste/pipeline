//! Commands that read a project's documents and files.

use super::{run_store, WorkbenchError, WorkbenchResult};
use crate::workbench::store::run_store_phased;
use tauri_plugin_shell::ShellExt;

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
pub(super) async fn run_folder_walk<T, F>(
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
pub async fn workbench_file_reveal(
    request: crate::workbench::project::FileReadRequest,
) -> WorkbenchResult<()> {
    run_store(move |store| {
        let path = crate::workbench::project::reveal_target(&store, &request)?;
        crate::file_viewer::reveal(&path).map_err(WorkbenchError::invalid)
    })
    .await
}
