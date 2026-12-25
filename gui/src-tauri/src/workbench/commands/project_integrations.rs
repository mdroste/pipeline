//! Network adapters run outside the bounded database workers.
use super::{run_store, WorkbenchError, WorkbenchResult};
use crate::workbench::project;
use crate::workbench::{
    desk,
    project::{github, repository},
};

#[tauri::command]
pub async fn workbench_check_policy(
    workspace_id: String,
    expected_revision: i64,
    policy: project::checks::CheckPolicy,
) -> WorkbenchResult<project::ProjectRecord> {
    run_store(move |store| {
        project::checks::save_policy(&store, &workspace_id, expected_revision, policy)
    })
    .await
}
#[tauri::command]
pub async fn workbench_check_run(
    workspace_id: String,
) -> WorkbenchResult<Option<project::ProjectRecord>> {
    run_store(move |store| project::checks::run(&store, &workspace_id, None)).await
}

pub(super) fn schedule_project_check(app: tauri::AppHandle, workspace_id: String, path: String) {
    use std::collections::{BTreeMap, BTreeSet};
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::sync::{Mutex, OnceLock};
    use tauri::Emitter;
    type Pending = BTreeMap<String, (u64, BTreeSet<String>)>;
    static PENDING: OnceLock<Mutex<Pending>> = OnceLock::new();
    static GENERATION: AtomicU64 = AtomicU64::new(1);
    let pending = PENDING.get_or_init(|| Mutex::new(BTreeMap::new()));
    let generation = {
        let Ok(mut map) = pending.lock() else {
            return;
        };
        let entry = map.entry(workspace_id.clone()).or_default();
        entry.0 = GENERATION.fetch_add(1, Ordering::Relaxed);
        entry.1.insert(path);
        entry.0
    };
    tokio::spawn(async move {
        tokio::time::sleep(std::time::Duration::from_millis(500)).await;
        let paths = {
            let Ok(mut map) = pending.lock() else {
                return;
            };
            if map.get(&workspace_id).map(|entry| entry.0) != Some(generation) {
                return;
            }
            map.remove(&workspace_id)
                .unwrap()
                .1
                .into_iter()
                .collect::<Vec<_>>()
        };
        let ws = workspace_id.clone();
        match run_store(move |store| project::checks::run(&store, &ws, Some(&paths))).await {
            Ok(Some(_)) => {
                let _ = app.emit(
                    "project-check-completed",
                    serde_json::json!({"workspaceId":workspace_id}),
                );
            }
            Ok(None) => (),
            Err(error) => {
                let _ = app.emit(
                    "project-check-completed",
                    serde_json::json!({"workspaceId":workspace_id,"error":error.message}),
                );
            }
        }
    });
}

#[tauri::command]
pub async fn workbench_submission_capture(
    workspace_id: String,
    request: project::submissions::SubmissionRequest,
) -> WorkbenchResult<desk::DeskRecord> {
    run_store(move |store| project::submissions::capture(&store, &workspace_id, request)).await
}
#[tauri::command]
pub async fn workbench_submission_export(
    workspace_id: String,
    id: String,
    expected_hash: String,
    path: String,
) -> WorkbenchResult<serde_json::Value> {
    run_store(move |store| {
        project::submissions::export(&store, &workspace_id, &id, &expected_hash, &path)
    })
    .await
}

#[tauri::command]
pub async fn workbench_citations(
    workspace_id: String,
    request: project::citations::CitationRequest,
) -> WorkbenchResult<serde_json::Value> {
    run_store(move |store| project::citations::inspect(&store, &workspace_id, request)).await
}
/// The project's folder and Git are read outside the database workers and the
/// storage gate: a large folder or a slow volume must hold neither.
async fn run_folder<T, F>(operation: F) -> WorkbenchResult<T>
where
    T: Send + 'static,
    F: FnOnce() -> WorkbenchResult<T> + Send + 'static,
{
    // Waiting for a large folder should occupy neither a database worker
    // nor a blocking thread. The worker owns the permit through cancellation.
    static SCANS: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(2);
    let permit = SCANS.acquire().await.expect("the folder reader stays open");
    tokio::task::spawn_blocking(move || {
        let _permit = permit;
        operation()
    })
    .await
    .map_err(|error| WorkbenchError::worker(format!("Folder reader stopped: {error}"), true))?
}
/// The project's folder, checked as `history::since` checks it, for Git to
/// read outside the store.
async fn project_folder(workspace_id: String) -> WorkbenchResult<std::path::PathBuf> {
    run_store(move |store| project::search_folder(&store, &workspace_id, None)).await
}
/// The paper's outline, its tables and figures, and the code that writes
/// them, read from the project folder as it is now.
#[tauri::command]
pub async fn workbench_project_map(
    workspace_id: String,
    output: Option<String>,
) -> WorkbenchResult<project::map::ProjectMapView> {
    let asked = std::time::Instant::now();
    let workspace = workspace_id.clone();
    let prepared = run_store(move |store| project::map::prepare(&store, &workspace_id)).await?;
    if let Some(path) = output {
        return run_folder(move || prepared.read_output(path)).await;
    }
    let found = run_folder(move || prepared.read_map(asked)).await?;
    run_store(move |store| {
        let view = found.remember(&store);
        project::map::record_words(&store, &workspace, &view);
        Ok(view)
    })
    .await
}
/// Each project's paper word count by day, for the Dashboard. A project no
/// reading has looked at today is read once, a few at a time, outside the
/// store, the same way as its map.
#[tauri::command]
pub async fn workbench_writing_progress(
    workspace_ids: Vec<String>,
) -> WorkbenchResult<Vec<project::map::WritingProgress>> {
    const READ_AT_ONCE: usize = 6;
    let ids = workspace_ids.clone();
    let (mut progress, unread) =
        run_store(move |store| project::map::writing_progress(&store, &ids)).await?;
    for id in unread.into_iter().take(READ_AT_ONCE) {
        let ws = id.clone();
        // A project without a folder, or one that cannot be read, has no
        // count today; the others still arrive.
        let Ok(prepared) = run_store(move |store| project::map::prepare(&store, &ws)).await else {
            continue;
        };
        let Ok(found) = run_folder(move || prepared.read_map(std::time::Instant::now())).await
        else {
            continue;
        };
        let ws = id.clone();
        let fresh = run_store(move |store| {
            let view = found.remember(&store);
            project::map::record_words(&store, &ws, &view);
            project::map::writing_progress(&store, std::slice::from_ref(&ws))
        })
        .await?;
        if let (Some(entry), Some(slot)) = (
            fresh.0.into_iter().next(),
            progress.iter_mut().find(|p| p.workspace_id == id),
        ) {
            *slot = entry;
        }
    }
    Ok(progress)
}
/// What changed in the project's folder since `since`, an RFC 3339 time, read
/// from Git. Nothing reaches the remote.
#[tauri::command]
pub async fn workbench_project_since(
    workspace_id: String,
    since: String,
) -> WorkbenchResult<project::history::HistorySince> {
    let root = project_folder(workspace_id).await?;
    run_folder(move || project::history::since_at(&root, &since)).await
}
/// One page of the project's commits, newest first.
#[tauri::command]
pub async fn workbench_project_history(
    workspace_id: String,
    skip: usize,
) -> WorkbenchResult<project::history::HistoryPage> {
    let root = project_folder(workspace_id).await?;
    run_folder(move || Ok(project::history::page_at(&root, skip))).await
}
/// A file as it was before its last change, read from Git, with the copy in
/// the folder now.
#[tauri::command]
pub async fn workbench_project_earlier(
    workspace_id: String,
    path: String,
) -> WorkbenchResult<project::history::earlier::EarlierCopy> {
    let root = project_folder(workspace_id.clone()).await?;
    let mut copy = run_folder(move || project::history::earlier::earlier_at(&root, &path)).await?;
    // The map's readings of a table are kept with the store.
    run_store(move |store| {
        copy.readings = project::map::earlier_tables(&store, &workspace_id, &copy.path);
        Ok(copy)
    })
    .await
}
#[tauri::command]
pub async fn workbench_project_map_dismiss(
    workspace_id: String,
    key: String,
    dismissed: bool,
) -> WorkbenchResult<()> {
    run_store(move |store| project::map::dismiss(&store, &workspace_id, &key, dismissed)).await
}
/// The map's checks and the replication package's. Asked for with the map,
/// they share its reading of the folder.
#[tauri::command]
pub async fn workbench_project_checks(
    workspace_id: String,
) -> WorkbenchResult<project::map::ProjectChecksView> {
    let asked = std::time::Instant::now();
    let prepared = run_store(move |store| project::map::prepare(&store, &workspace_id)).await?;
    let found = run_folder(move || prepared.read_checks(asked)).await?;
    run_store(move |store| Ok(found.remember(&store))).await
}
#[tauri::command]
pub async fn workbench_zotero_preview(
    collection: Option<String>,
    start: usize,
    expected_server: Option<String>,
) -> WorkbenchResult<project::ZoteroPreview> {
    project::zotero_preview(collection, start, expected_server).await
}
/// The items added most recently to the Zotero library or one collection.
#[tauri::command]
pub async fn workbench_zotero_recent(
    collection: Option<String>,
    limit: usize,
) -> WorkbenchResult<Vec<project::ZoteroItem>> {
    project::zotero_recent(collection, limit).await
}
/// Papers waiting in each project's reading inbox, for the Dashboard.
#[tauri::command]
pub async fn workbench_reading_queue(
    workspace_ids: Vec<String>,
    limit: usize,
) -> WorkbenchResult<Vec<crate::workbench::acquisition::QueuedReading>> {
    run_store(move |store| {
        crate::workbench::acquisition::reading_queue(&store, &workspace_ids, limit)
    })
    .await
}
/// Mark a paper in the reading inbox read or excluded, through the inbox's
/// own record of states.
#[tauri::command]
pub async fn workbench_reading_state(
    workspace_id: String,
    id: String,
    state: String,
    operation_id: String,
) -> WorkbenchResult<desk::DeskRecord> {
    if !["read", "excluded"].contains(&state.as_str()) {
        return Err(WorkbenchError::invalid("Choose read or excluded"));
    }
    run_store(move |store| {
        crate::workbench::acquisition::inbox_state(
            &store,
            &workspace_id,
            &id,
            &state,
            &operation_id,
        )
    })
    .await
}
/// Adds the chosen Zotero items to a bibliography file, as an edit that can be
/// undone.
#[tauri::command]
pub async fn workbench_zotero_import(
    workspace_id: String,
    checkpoint_id: Option<String>,
    path: String,
    server_id: Option<String>,
    items: Vec<String>,
) -> WorkbenchResult<project::ZoteroImport> {
    let bibtex = project::zotero_bibtex(server_id, &items).await?;
    run_store(move |store| {
        project::add_references(
            &store,
            &workspace_id,
            checkpoint_id.as_deref(),
            &path,
            &bibtex,
        )
    })
    .await
}

#[tauri::command]
pub async fn workbench_github_inspect(workspace_id: String) -> WorkbenchResult<desk::DeskRecord> {
    let ws = workspace_id.clone();
    let root = run_store(move |store| repository::repository_root(&store, &ws))
        .await?
        .ok_or_else(|| WorkbenchError::invalid("Attach a GitHub project folder"))?;
    let body = tokio::task::spawn_blocking(move || github::inspect(&root))
        .await
        .map_err(|error| {
            WorkbenchError::worker(format!("GitHub worker stopped: {error}"), true)
        })??;
    run_store(move |store| {
        let operation = format!("github-{}", crate::sha256::hex(body.to_string().as_bytes()));
        desk::insert(
            &store,
            &workspace_id,
            "github_collaboration",
            "GitHub collaboration snapshot",
            body,
            None,
            &operation,
        )
    })
    .await
}

#[tauri::command]
pub async fn workbench_github_draft(
    workspace_id: String,
    request: github::GitHubRequest,
) -> WorkbenchResult<String> {
    let root = run_store(move |store| repository::repository_root(&store, &workspace_id))
        .await?
        .ok_or_else(|| WorkbenchError::invalid("Attach a GitHub project folder"))?;
    tokio::task::spawn_blocking(move || github::draft_pull_request(&root, request))
        .await
        .map_err(|error| WorkbenchError::worker(format!("GitHub worker stopped: {error}"), true))?
}

#[tauri::command]
pub async fn workbench_github_comment(
    workspace_id: String,
    snapshot_id: String,
    comment_id: String,
) -> WorkbenchResult<crate::workbench::project::ProjectRecord> {
    run_store(move |store| github::import_comment(&store, &workspace_id, &snapshot_id, &comment_id))
        .await
}
