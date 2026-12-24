//! Project home, immutable document selections, and reversible research tasks.
//! No Workflow state or provider DTOs cross this boundary.
use super::research;
use super::store::{Store, WorkbenchError, WorkbenchResult};
use base64::Engine as _;
use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::{Read, Write};
use std::path::{Component, Path, PathBuf};
use std::time::{Duration, Instant};

mod blobs;
pub mod checks;
pub mod citations;
pub mod connections;
pub(crate) mod events;
pub mod folder_map;
pub(crate) mod folders;
mod git_process;
pub mod github;
pub mod history;
mod home;
mod inventory;
pub mod map;
mod operations;
pub mod overview;
pub(crate) use operations::compact as compact_operations;
mod records;
pub mod submissions;

use blobs::{blob, blob_on, blob_read};
pub(super) use home::home_record;
use home::save_home;
pub use home::{
    chat_brief, excluded_notes, home, project_context, selected_manuscript, ProjectHome,
    ProjectHomeSettings,
};
pub(crate) use home::{prepare_home, project_context_on, selected_revision_on};
pub(crate) use inventory::InventoryScan;
// Only the Unix-only tests still scan with the time limit directly.
#[cfg(all(test, unix))]
use inventory::inventory_at;
use inventory::{
    capture_budget, capture_inventory_at, check_for_changes, ignored, listing_at, refresh,
    scan_limited,
};
pub(crate) use inventory::{left_out_of_captures, materialize_research_files, task_capture};
pub use inventory::{FileEntry, Inventory};
pub use records::{
    anchor_read, record, records, records_up_to, records_with_values, ProjectRecord,
    RECORD_READ_LIMIT,
};
use records::{decode, put, read_record};

pub(crate) mod assistant_files;
pub(crate) mod conversation_copy;
mod conversation_edit;
mod conversation_links;
pub use conversation_edit::{save_conversation_file, ConversationFileSave};
pub mod agent_locks;
mod discovery_files;
mod documents;
pub mod earlier_records;
mod file_browser;
mod file_formats;
mod file_open;
mod file_search;
mod file_workspace;
mod files;
mod index;
pub mod output_discovery;
pub use index::{project_index, project_index_page, ProjectIndexItem};
pub mod relations;
pub mod repository;
pub mod review_edits;
pub mod version_control;
pub use conversation_links::{conversation_file_locations, stat_conversation_files};
pub use file_browser::{
    external_target, list_conversation_directory, list_workspace_directory, reveal_target,
    scoped_folder, search_folder, stat_workspace_files, ConversationFileListing, FileListEntry,
    FileListRequest, FileListing, FileStamp, FileStatRequest,
};
pub use file_formats::{
    docx_text, file_dictionary, file_table, tiff_preview, DocumentText, FileTableRequest,
    ImagePreview,
};
pub(crate) use file_open::WorkspaceOpen;
pub use file_open::{open_workspace_file, preview_conversation_file};
pub use file_search::{search_files, FileSearchMatch, FileSearchRequest, FileSearchResult};
pub(crate) use file_workspace::{conversation_file_bytes, linked_file_bytes};
pub use file_workspace::{
    read_conversation_file, read_workspace_file, snapshot_conversation_file, FilePreview,
    FileReadRequest,
};
mod studio;
mod task_pages;
mod tasks;
pub use documents::*;
pub use studio::*;
pub use task_pages::{search_task_page, task_page, TaskCursor, TaskPage};
pub use tasks::*;
#[cfg(test)]
mod acceptance_tests;
#[cfg(test)]
mod assistant_files_tests;
#[cfg(test)]
mod concurrent_edit_tests;
#[cfg(test)]
mod folders_tests;
#[cfg(test)]
mod home_identity_tests;
#[cfg(test)]
mod home_tests;
#[cfg(test)]
mod research_workflow_tests;
#[cfg(test)]
mod review_copy_tests;
#[cfg(test)]
mod review_copy_update_tests;
#[cfg(test)]
mod test_support;
#[cfg(all(test, unix))]
// Qualification helpers are used only by the macOS-gated tests.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
mod tests;

const MAX_FILE: u64 = 32 * 1024 * 1024;
const MAX_CAPTURE: u64 = 256 * 1024 * 1024;
const MAX_FILES: usize = 5000;
const SCRATCH: &str = ".pipeline-tasks";
/// Inputs Pipeline writes for programs it generates. Reserved like `SCRATCH`, so
/// nothing in the project's file tools reads or changes them: a program reaches
/// its folder by the absolute path saved in its profile.
const GENERATED: &str = ".pipeline-workbench";
fn err(e: impl std::fmt::Display) -> WorkbenchError {
    WorkbenchError::storage("Project operation failed", e)
}
fn now() -> String {
    chrono::Utc::now().to_rfc3339()
}
fn hash(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}
fn id(prefix: &str) -> WorkbenchResult<String> {
    let mut bytes = [0; 16];
    getrandom::fill(&mut bytes).map_err(err)?;
    Ok(format!(
        "{prefix}_{}",
        bytes.iter().map(|b| format!("{b:02x}")).collect::<String>()
    ))
}
fn valid_id(value: &str) -> WorkbenchResult<()> {
    if value.is_empty()
        || value.len() > 200
        || !value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"_- .".contains(&b) && b != b' ')
    {
        return Err(WorkbenchError::invalid("Invalid project object ID"));
    }
    Ok(())
}
fn bounded(value: &str, max: usize) -> WorkbenchResult<()> {
    if value.trim().is_empty() || value.len() > max || value.contains('\0') {
        return Err(WorkbenchError::invalid(
            "Text is empty or exceeds its limit",
        ));
    }
    Ok(())
}
fn scope(store: &Store, workspace_id: &str) -> WorkbenchResult<()> {
    valid_id(workspace_id)?;
    if store.workspace(workspace_id)?.archived_at.is_some() {
        return Err(WorkbenchError::invalid("Restore this Workspace first"));
    }
    Ok(())
}
/// `scope`'s checks, then the registered folder, from one read of the Workspace.
pub(crate) fn root(store: &Store, workspace_id: &str) -> WorkbenchResult<PathBuf> {
    valid_id(workspace_id)?;
    let workspace = store.workspace(workspace_id)?;
    if workspace.archived_at.is_some() {
        return Err(WorkbenchError::invalid("Restore this Workspace first"));
    }
    store.registered_root(&workspace)
}
/// An exclusive file lock, held until this is dropped.
///
/// A program Pipeline is starting holds a copy of every open file until it has
/// loaded, and closing ours alone would leave the lock with that copy. The next
/// save or commit would then be refused for no reason, so dropping unlocks.
#[derive(Debug)]
pub struct FileLock(fs::File);

impl FileLock {
    fn try_new(file: fs::File) -> Option<Self> {
        file.try_lock().is_ok().then(|| Self(file))
    }
}

impl Drop for FileLock {
    fn drop(&mut self) {
        let _ = self.0.unlock();
    }
}

/// The project lock, refused at once while another operation holds it. For work
/// nobody asked for, which can leave a busy project alone; what a person or an
/// assistant asked for takes `lock_waiting`.
fn lock(store: &Store, workspace_id: &str) -> WorkbenchResult<FileLock> {
    valid_id(workspace_id)?;
    let file = fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(
            store
                .root_path()
                .join(format!(".project-{workspace_id}.lock")),
        )
        .map_err(err)?;
    FileLock::try_new(file).ok_or_else(|| {
        WorkbenchError::conflict("Another project operation is in progress; retry when it finishes")
            .transient()
    })
}
/// The project lock, waiting up to two seconds while another operation (a
/// folder check being saved, a Git action, a save) finishes instead of failing
/// at once. Only the lock is retried, so any other conflict still surfaces
/// immediately.
fn lock_waiting(store: &Store, workspace_id: &str) -> WorkbenchResult<FileLock> {
    let mut attempts = 0;
    loop {
        match lock(store, workspace_id) {
            Err(error) if error.code == "storage_conflict" && error.transient && attempts < 20 => {
                attempts += 1;
                std::thread::sleep(std::time::Duration::from_millis(100));
            }
            result => return result,
        }
    }
}
pub fn capabilities() -> Value {
    let tool =
        |name: &str| crate::deps::find_on_path(name).map(|p| p.to_string_lossy().into_owned());
    json!({"platform":std::env::consts::OS,"fileAcceptance":files::REPLACEMENT,"git":tool("git"),"latex":tool("pdflatex").or_else(||tool("latexmk")),"pdfPages":tool("pdftoppm"),"stataPolicy":"Pipeline runs Stata in batch mode. If you start Stata with a shell alias, use a custom launcher. Test your command profile to confirm it works. Stata has had less testing on Windows and Linux than on macOS.","qualification":"Reading project files works without a model. Conversations need a ChatGPT or Claude sign-in. Commands run only after you approve them.","record":"https://github.com/mdroste/pipeline/blob/main/.github/SUPPORT.md"})
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(
    tag = "action",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum ProjectAction {
    SaveHome {
        expected_revision: i64,
        settings: ProjectHomeSettings,
    },
    Refresh,
    /// A refresh that trusts size and modified time, for checks nobody asked for.
    CheckForChanges,
    Annotate {
        selection: DocumentSelection,
        body: String,
    },
    CreateTask {
        objective: String,
        anchor_id: Option<String>,
        expected_outputs: Vec<String>,
        expected_checks: Vec<String>,
    },
    UpdateTask {
        task_id: String,
        expected_revision: i64,
        status: String,
    },
    Checkpoint {
        task_id: String,
        paths: Vec<String>,
        backend: String,
    },
    CaptureChanges {
        checkpoint_id: String,
    },
    Apply {
        checkpoint_id: String,
        paths: Vec<String>,
        expected_revision: i64,
    },
    AcceptChanges {
        checkpoint_id: String,
        path: String,
        content: String,
        expected_revision: i64,
    },
    /// Merge files that changed in the folder since the edit started into its
    /// proposal. Answers with an `EditUpdate`, not a bare record.
    BringUpToDate {
        checkpoint_id: String,
        expected_revision: i64,
    },
    Undo {
        application_id: String,
    },
    Recover {
        application_id: String,
    },
    Reject {
        checkpoint_id: String,
    },
    RecoverCopy {
        checkpoint_id: String,
        expected_revision: i64,
    },
    DiscardCopy {
        checkpoint_id: String,
        expected_revision: i64,
    },
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectMutation {
    pub workspace_id: String,
    pub operation_id: String,
    #[serde(flatten)]
    pub action: ProjectAction,
}

pub fn mutate(store: &Store, request: ProjectMutation) -> WorkbenchResult<Value> {
    scope(store, &request.workspace_id)?;
    valid_id(&request.operation_id)?;
    let _lock = lock_waiting(store, &request.workspace_id)?;
    // A refresh only re-reads the folder, runs on every window focus, and is never
    // replayed, so it keeps no row that would hold a copy of the whole inventory.
    let journaled = !matches!(
        request.action,
        ProjectAction::Refresh | ProjectAction::CheckForChanges
    );
    let receipt = if journaled {
        match operations::begin(store, &request.operation_id, &serde_json::to_vec(&request).map_err(err)?,
            "Operation ID was reused with different arguments",
            "Refresh the project; inspect interrupted applications before retrying with a new operation ID")? {
            operations::Begin::Replay(value) => return Ok(value),
            operations::Begin::Started(receipt) => Some(receipt),
        }
    } else {
        None
    };
    let ws = &request.workspace_id;
    match &request.action {
        ProjectAction::CaptureChanges { checkpoint_id }
        | ProjectAction::Apply { checkpoint_id, .. }
        | ProjectAction::AcceptChanges { checkpoint_id, .. }
        | ProjectAction::Reject { checkpoint_id } => {
            tasks::resume_update(store, ws, checkpoint_id)?;
        }
        _ => (),
    }
    let record = match request.action {
        ProjectAction::SaveHome {
            expected_revision,
            settings,
        } => save_home(store, ws, expected_revision, settings),
        ProjectAction::Refresh => refresh(store, ws),
        ProjectAction::CheckForChanges => check_for_changes(store, ws),
        ProjectAction::Annotate { selection, body } => {
            documents::annotate(store, ws, selection, body)
        }
        ProjectAction::CreateTask {
            objective,
            anchor_id,
            expected_outputs,
            expected_checks,
        } => tasks::create_task(
            store,
            ws,
            objective,
            anchor_id,
            expected_outputs,
            expected_checks,
        ),
        ProjectAction::UpdateTask {
            task_id,
            expected_revision,
            status,
        } => tasks::update_task(store, ws, &task_id, expected_revision, &status),
        ProjectAction::Checkpoint {
            task_id,
            paths,
            backend,
        } => tasks::checkpoint(store, ws, &task_id, paths, &backend),
        ProjectAction::CaptureChanges { checkpoint_id } => {
            tasks::capture_changes(store, ws, &checkpoint_id)
        }
        ProjectAction::Apply {
            checkpoint_id,
            paths,
            expected_revision,
        } => tasks::apply(store, ws, &checkpoint_id, paths, expected_revision),
        ProjectAction::AcceptChanges {
            checkpoint_id,
            path,
            content,
            expected_revision,
        } => tasks::accept_changes(
            store,
            ws,
            &checkpoint_id,
            &path,
            &content,
            expected_revision,
        ),
        ProjectAction::BringUpToDate {
            checkpoint_id,
            expected_revision,
        } => {
            let value = serde_json::to_value(tasks::bring_up_to_date(
                store,
                ws,
                &checkpoint_id,
                expected_revision,
            )?)
            .map_err(err)?;
            if let Some(receipt) = receipt {
                receipt.complete(store, &value)?;
            }
            return Ok(value);
        }
        ProjectAction::Undo { application_id } => tasks::undo(store, ws, &application_id),
        ProjectAction::Recover { application_id } => tasks::recover(store, ws, &application_id),
        ProjectAction::Reject { checkpoint_id } => tasks::reject(store, ws, &checkpoint_id),
        ProjectAction::RecoverCopy {
            checkpoint_id,
            expected_revision,
        } => tasks::recover_copy(store, ws, &checkpoint_id, expected_revision),
        ProjectAction::DiscardCopy {
            checkpoint_id,
            expected_revision,
        } => tasks::discard_settled_copy(store, ws, &checkpoint_id, expected_revision),
    }?;
    let value = serde_json::to_value(record).map_err(err)?;
    if let Some(receipt) = receipt {
        receipt.complete(store, &value)?;
    }
    Ok(value)
}

pub(crate) fn execution_lock(store: &Store, workspace_id: &str) -> WorkbenchResult<FileLock> {
    lock_waiting(store, workspace_id)
}

/// Held for a job's whole run, apart from the short-lived mutation lock, so that
/// a second Pipeline process cannot start a job in the same project.
pub(crate) fn job_slot(store: &Store, workspace_id: &str) -> WorkbenchResult<FileLock> {
    valid_id(workspace_id)?;
    let file = fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(
            store
                .root_path()
                .join(format!(".project-{workspace_id}.job.lock")),
        )
        .map_err(err)?;
    FileLock::try_new(file).ok_or_else(|| {
        WorkbenchError::conflict("Another Pipeline window is running a job in this project")
    })
}

/// App-owned generated inputs live under the validated project root. This creates
/// inert files only; profiles and acceptance retain their existing authorization.
pub(crate) fn program_directory(
    store: &Store,
    ws: &str,
    identity: &str,
) -> WorkbenchResult<PathBuf> {
    let _guard = lock_waiting(store, ws)?;
    if identity.len() != 64 || !identity.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(WorkbenchError::invalid(
            "Invalid generated directory identity",
        ));
    }
    let mut path = root(store, ws)?;
    version_control::exclude_scratch(&path);
    for part in [GENERATED, "generated", identity] {
        path.push(part);
        if path.exists() {
            if fs::symlink_metadata(&path)
                .map_err(err)?
                .file_type()
                .is_symlink()
                || !path.is_dir()
            {
                return Err(WorkbenchError::invalid(
                    "Generated directory is not a private regular directory",
                ));
            }
        } else {
            fs::create_dir(&path).map_err(err)?;
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                fs::set_permissions(&path, fs::Permissions::from_mode(0o700)).map_err(err)?;
            }
        }
    }
    Ok(path)
}

/// Read a confined accepted file for an explicit local change check. No content
/// enters chat. The path comes from a saved record, which may predate the reserved
/// generated folder.
pub(crate) fn program_file_hash(
    store: &Store,
    ws: &str,
    path: &str,
) -> WorkbenchResult<Option<String>> {
    files::recorded(path)?;
    let source = files::SafeRoot::for_records(&root(store, ws)?)?;
    source
        .optional_read(path)
        .map(|bytes| bytes.as_deref().map(hash))
}

/// Install generated inert input without following symlinks or replacing changed material.
pub(crate) fn write_program_input(
    directory: &Path,
    path: &str,
    bytes: &[u8],
) -> WorkbenchResult<()> {
    write_program_input_with_mode(directory, path, bytes, false)
}

pub(crate) fn write_program_input_with_mode(
    directory: &Path,
    path: &str,
    bytes: &[u8],
    executable: bool,
) -> WorkbenchResult<()> {
    let root = files::SafeRoot::open(directory)?;
    if let Some(old) = root.optional_read(path)? {
        if old == bytes {
            return Ok(());
        }
        return Err(WorkbenchError::conflict(
            "Generated input changed; prepare a new operation",
        ));
    }
    let claim = id("input")?;
    root.replace(path, None, false, Some(bytes), executable, &claim)?;
    root.clear_claim(path, &claim)
}
