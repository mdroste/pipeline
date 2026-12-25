//! Project home, immutable document selections, and reversible research tasks.
//! No Workflow state or provider DTOs cross this boundary.
use super::research;
use super::store::{Store, WorkbenchError, WorkbenchResult};
use crate::sha256::hex as hash;
#[cfg(test)]
pub use home::home;
#[cfg(test)]
pub use home::selected_manuscript;
#[cfg(test)]
pub use index::project_index;
use serde_json::{json, Value};
use std::path::PathBuf;

mod actions;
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
mod locks;
pub mod map;
mod operations;
pub(crate) use operations::compact as compact_operations;
mod records;
pub mod submissions;

pub use actions::{mutate, ProjectAction, ProjectMutation};
use blobs::{blob, blob_on, blob_read};
pub(super) use home::home_record;
use home::save_home;
pub use home::{excluded_notes, project_context, ProjectHome, ProjectHomeSettings};
pub(crate) use home::{prepare_home, project_context_on, selected_revision_on};
pub(crate) use inventory::InventoryScan;
pub use locks::FileLock;
pub(crate) use locks::{execution_lock, job_slot};
use locks::{lock, lock_waiting};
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
pub use index::{project_index_page, ProjectIndexItem};
pub mod repository;
pub mod review_edits;
pub mod version_control;
pub use conversation_links::{conversation_file_locations, stat_conversation_files};
pub use file_browser::{
    external_target, list_conversation_directory, list_workspace_directory, reveal_target,
    scoped_folder, search_folder, stat_workspace_files, ConversationFileListing, FileListRequest,
    FileListing, FileStamp, FileStatRequest,
};
pub use file_formats::{
    docx_text, file_dictionary, file_table, tiff_preview, DocumentText, FileTableRequest,
    ImagePreview,
};
pub(crate) use file_open::WorkspaceOpen;
pub use file_open::{open_workspace_file, preview_conversation_file};
pub use file_search::{search_files, FileSearchRequest, FileSearchResult};
pub(crate) use file_workspace::{conversation_file_bytes, linked_file_bytes};
pub use file_workspace::{
    read_conversation_file, read_workspace_file, snapshot_conversation_file, FilePreview,
    FileReadRequest,
};
mod studio;
mod task_pages;
mod tasks;
#[cfg(test)]
use documents::annotate;
pub use documents::{
    map_anchor, preview_snapshot, preview_working_file, read_document, AnchorMapping,
    DocumentSelection, DocumentView, SnapshotPreview,
};
#[cfg(test)]
pub(crate) use records::put_older_record;
pub use studio::{
    add_references, editor_external_path, editor_file, export_responses, focus_review,
    passage_build, preview_findings, preview_report, studio_history, studio_mutate, studio_records,
    synchronize, zotero_bibtex, zotero_preview, zotero_recent, EditorFile, FindingPackage,
    FocusReviewRequest, ReportPreview, StudioAction, StudioMutation, SyncRequest, TheoryNote,
    ZoteroImport, ZoteroItem, ZoteroPreview,
};
#[cfg(test)]
pub use studio::{capture_context, SourceContextRequest};
pub(crate) use studio::{execution_preview, refresh_manuscript_inputs};
pub use task_pages::{search_task_page, TaskCursor, TaskPage};
pub(in crate::workbench) use tasks::is_settled;
pub(crate) use tasks::reopen_partly_accepted;
pub use tasks::{session_task_root, task_session, Author, Checkpoint, ResearchTask};
#[cfg(test)]
pub use tasks::{Application, AppliedFile};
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

pub fn capabilities() -> Value {
    let tool =
        |name: &str| crate::env::find_on_path(name).map(|p| p.to_string_lossy().into_owned());
    json!({"platform":std::env::consts::OS,"fileAcceptance":files::REPLACEMENT,"git":tool("git"),"latex":tool("pdflatex").or_else(||tool("latexmk")),"pdfPages":tool("pdftoppm"),"stataPolicy":"Pipeline runs Stata in batch mode. If you start Stata with a shell alias, use a custom launcher. Test your command profile to confirm it works. Stata has had less testing on Windows and Linux than on macOS.","qualification":"Reading project files works without a model. Conversations need a ChatGPT or Claude sign-in. Commands run only after you approve them.","record":"https://github.com/mdroste/pipeline/blob/main/.github/SUPPORT.md"})
}
