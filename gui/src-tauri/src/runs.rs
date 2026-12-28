//! Run directories: every pipeline run persists its outputs under
//! `~/.pipeline/runs/{run_id}/`:
//!
//! ```text
//! runs/{run_id}/
//! ├── manifest.json          # inputs, profile, artifact index
//! ├── report.md              # final rendered report
//! ├── context/               # document.md, orientation.json
//! └── artifacts/{step}/      # per-step outputs
//! ```
//!
//! The manifest is the frontend's source of truth: the artifact explorer
//! never walks the filesystem. Source bytes flow through path-validated,
//! size-capped Tauri commands; PDF artifacts cross the boundary only as
//! derived page images. No viewer uses file:// URLs, keeping behavior
//! consistent across WKWebView / WebView2 / WebKitGTK.

/// Text artifacts larger than this are truncated when read for display.
const MAX_TEXT_BYTES: usize = 1_000_000;
const MAX_DOCUMENT_BUNDLE_BYTES: usize = 16 * 1024 * 1024;
/// Images larger than this are not inlined (metadata only).
const MAX_IMAGE_BYTES: u64 = 10_000_000;
const MAX_MANIFEST_BYTES: usize = 4 * 1024 * 1024;
const MAX_MANIFEST_ARTIFACTS: usize = 5_000;
/// Manifest entries a run's folder copies and step outputs may fill. The rest
/// holds what every run keeps: pages, figures, products, and the report.
pub(crate) const MAX_RUN_PLANNED_ARTIFACTS: usize = MAX_MANIFEST_ARTIFACTS - 1_000;

pub(crate) const MAX_REPORT_BYTES: usize = crate::safety::MAX_RUN_OUTPUT_BYTES;
const MAX_RECOVERY_CONTEXT_BYTES: usize = 64 * 1024 * 1024;
const MAX_ANNOTATION_BYTES: usize = 1_000_000;
const MAX_SOURCE_EVIDENCE_FILES: usize = 200;
const MAX_SOURCE_EVIDENCE_FILE_BYTES: usize = 5 * 1024 * 1024;
const MAX_SOURCE_EVIDENCE_TOTAL_BYTES: usize = 50 * 1024 * 1024;
const CURRENT_ARTIFACT_SCHEMA_VERSION: u32 = 1;
/// The workflow a run executed, as saved.
pub(crate) const WORKFLOW_SNAPSHOT_PATH: &str = "context/workflow.json";
pub(crate) const DOCUMENT_TEXT_PATH: &str = "context/document.md";
pub(crate) const ORIENTATION_INDEX_PATH: &str = "context/orientation_index.json";
const LEGACY_EXTRACTED_TEXT_PATH: &str = "context/extracted_text.md";

mod artifacts;
mod compaction;
mod exhibits;
mod history;
pub(crate) mod history_reads;
mod identity;
mod inspection;
mod known;
mod persistence;
pub(crate) mod receipts;
mod records;
mod recovery;
mod retention;
pub(crate) mod run_lock;
mod step_paths;
mod stored;
mod trash;
mod unlisted;
mod visuals;
pub(crate) mod waves;
mod writer;

pub use artifacts::{
    open_artifact_stream, openable_artifact_path, read_artifact, read_artifact_with,
    read_page_artifact, read_pdf_artifact_bytes, read_pdf_artifact_page, read_pdf_artifact_raw,
    stored_artifact_path,
};
pub use compaction::enable_background_compaction;
pub use exhibits::{list_exhibits, read_page_region, PageRegionImage, RunExhibit};
pub use history::{created_before, list_runs, update_run_meta};
pub(crate) use history::{creation_order, load_prior_report, PriorReport, WorkflowIdentity};
pub use identity::{input_identity, new_run_id, runs_dir, validate_run_id};
pub use inspection::detect_kind;
pub(crate) use inspection::sync_run_file;
pub use persistence::load_manifest;
pub(crate) use persistence::serialize_report;
pub use records::{
    ArtifactContent, ArtifactEntry, InputIdentity, PageArtifactIndex, PdfArtifactPage,
    PrefetchedPdfArtifactPage, RunFinishMeta, RunManifest, RunPurgePreview, RunSummary,
    RunsDiskUsage,
};
pub(crate) use recovery::captured_document_rel_path;
pub use recovery::{can_resume, close_stopped_run, recover_resumable_runs, recover_stopped_run};
pub use retention::{
    disk_usage, hold_from_retention, preview_purge_runs_with_limits,
    purge_runs_with_expected_preview, purge_runs_with_limits, read_annotations, write_annotations,
    RetentionHold,
};
pub use run_lock::{open_run_lock, pipeline_is_running, run_lock_path};
pub(crate) use step_paths::step_slug;
pub(crate) use stored::{
    exists as run_file_exists, expand_copy as expand_compressed_copy, locate as locate_run_file,
    read_run_file_bytes, restore_pages_in_copy, RebuiltPages, StoredFile, GZIP_SUFFIX,
    RECORD_PATH as COMPACTION_RECORD_PATH,
};
pub use trash::{
    delete_run, empty_expired_trash, is_in_trash, list_trashed_runs,
    permanently_delete_trashed_run, restore_trashed_run, TrashedRun, TRASH_RETENTION_DAYS,
};
pub use writer::RunWriter;

#[cfg(test)]
use crate::external_path::normalize_external_path;
#[cfg(test)]
use history::sort_newest_first;
use inspection::{agent_response_label, inspect_file, read_at_most, read_utf8_at_most};
use persistence::{
    recovery_failure, register_recovered_artifact, register_recovered_directory, write_manifest,
    write_text_atomic,
};
#[cfg(test)]
use records::input_basename;
#[cfg(test)]
use recovery::{
    close_stopped_run_dir, manifest_is_foreign_but_valid, recover_orphan_manifest,
    recover_resumable_run_dir, recover_resumable_runs_at, recover_runs_in, recover_stopped_run_dir,
    run_has_resume_files, store_walk, DELETE_TOMBSTONE,
};
#[cfg(test)]
pub(crate) use retention::trash_unheld;
#[cfg(test)]
use retention::{
    apply_retention_holds, retention_plan_from_state, run_folders_usage,
    validate_annotation_content,
};
#[cfg(test)]
use trash::{
    empty_expired_trash_at, is_in_trash_at, list_trashed_runs_in, record_trashed_at,
    restore_trashed_run_at,
};
#[cfg(test)]
mod tests;
