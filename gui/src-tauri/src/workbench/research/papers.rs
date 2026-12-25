//! Papers owned by the Workspace research service.

use super::{
    append_change, document_role, invalidate_superseded_evidence, legacy_document_type, new_id,
    now, open_connection, validate_document_type, validate_id, validate_text, Store,
    WorkbenchError, WorkbenchResult, MAX_IMPORT_BYTES, MAX_SEARCH_RESULTS, MAX_TEXT_BYTES,
};
use crate::pipeline::analyzers::fold::{fold, Fold};
use crate::workbench::store::outside_folder_error;
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

mod capture;
mod import;
mod read;

#[cfg(test)]
pub(super) use capture::{extension_kind, extract_import_text};
pub(crate) use import::import_paper_with_source;
pub use import::{import_paper, import_paper_checked};
#[cfg(test)]
use read::read_stored_text;
pub(super) use read::read_stored_text_span;
pub use read::{paper_read, paper_search};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Paper {
    pub id: String,
    pub workspace_id: String,
    pub title: String,
    pub role: String,
    pub document_type: String,
    pub pinned: bool,
    pub archived: bool,
    pub current_revision_id: Option<String>,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct PaperRevision {
    pub id: String,
    pub paper_id: String,
    pub input_kind: String,
    pub entrypoint: String,
    pub dependency_manifest: Value,
    pub content_hash: String,
    pub text_reference: Option<String>,
    pub compiled_artifact_id: Option<String>,
    pub extraction: Value,
    pub capture_complete: bool,
    pub captured_at: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PaperWithRevision {
    pub paper: Paper,
    pub revision: Option<PaperRevision>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportPaperRequest {
    pub workspace_id: String,
    pub paper_id: Option<String>,
    pub title: String,
    pub role: String,
    #[serde(default)]
    pub document_type: Option<String>,
    pub path: String,
    pub operation_id: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PaperReadRequest {
    pub workspace_id: String,
    pub revision_id: String,
    pub start: Option<usize>,
    pub length: Option<usize>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PaperReadResult {
    pub revision_id: String,
    pub content_hash: String,
    pub start: usize,
    pub end: usize,
    pub text: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PaperSearchHit {
    pub revision_id: String,
    pub content_hash: String,
    pub start: usize,
    pub end: usize,
    pub line: usize,
    pub page: Option<usize>,
    pub excerpt: String,
}

fn ensure_safe_regular_file(path: &Path) -> WorkbenchResult<u64> {
    if !path.is_absolute() {
        return Err(WorkbenchError::invalid("Paper path must be absolute"));
    }
    let metadata = fs::symlink_metadata(path)
        .map_err(|error| WorkbenchError::storage("Failed to inspect paper input", error))?;
    if !metadata.file_type().is_file() || metadata.len() > MAX_IMPORT_BYTES {
        return Err(WorkbenchError::invalid(
            "Paper input must be a regular file no larger than 200 MiB",
        ));
    }
    Ok(metadata.len())
}

pub(super) fn hash_file(path: &Path) -> WorkbenchResult<(String, u64)> {
    let size = ensure_safe_regular_file(path)?;
    // Opened without following a link or blocking on a FIFO swapped in since
    // the check above.
    let file = crate::safety::open_regular_file(path)
        .map_err(|error| WorkbenchError::storage("Failed to open paper input", error))?;
    let (hash, read) = crate::sha256::reader(file.take(MAX_IMPORT_BYTES + 1))
        .map_err(|error| WorkbenchError::storage("Failed to hash paper input", error))?;
    if read > MAX_IMPORT_BYTES {
        return Err(WorkbenchError::invalid(
            "Paper input changed beyond the 200 MiB limit while reading",
        ));
    }
    Ok((hash, size))
}

pub(super) fn copy_immutable(
    source: &Path,
    destination: &Path,
    expected_hash: &str,
) -> WorkbenchResult<()> {
    copy_immutable_within(source, destination, expected_hash, MAX_IMPORT_BYTES)
}

/// A staged copy or folder that is removed unless it was published. Staged
/// copies keep their `.pending` suffix, which storage cleanup reports as staging.
pub(super) struct Staged(Option<PathBuf>);

impl Staged {
    pub(super) fn new(path: PathBuf) -> Self {
        Self(Some(path))
    }

    pub(super) fn published(mut self) {
        self.0 = None;
    }
}

impl Drop for Staged {
    fn drop(&mut self) {
        let Some(path) = self.0.take() else {
            return;
        };
        match fs::symlink_metadata(&path) {
            Ok(metadata) if metadata.is_dir() => {
                let _ = fs::remove_dir_all(&path);
            }
            Ok(_) => {
                let _ = fs::remove_file(&path);
            }
            Err(_) => {}
        }
    }
}

#[cfg(test)]
thread_local! {
    /// Makes the next staged copy fail after it has written its bytes.
    pub(super) static FAIL_NEXT_COPY: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Paper and source imports cap at their import limit. Host execution brings its
/// own limits, because a run's inputs and outputs are not imports.
pub(super) fn copy_immutable_within(
    source: &Path,
    destination: &Path,
    expected_hash: &str,
    limit: u64,
) -> WorkbenchResult<()> {
    if destination.exists() {
        return Ok(());
    }
    let pending = destination.with_extension(format!("{}.pending", new_id("capture")?));
    // The caller checked the source; it is reopened without following a link
    // or blocking on a FIFO swapped in since, and its hash is checked below.
    let mut input = crate::safety::open_regular_file(source)
        .map_err(|error| WorkbenchError::storage("Failed to open snapshot source", error))?;
    // Declared before the file, so the handle is closed before any removal.
    let staged = Staged(Some(pending.clone()));
    let mut output = fs::File::create(&pending)
        .map_err(|error| WorkbenchError::storage("Failed to create snapshot", error))?;
    let mut hasher = crate::sha256::Hasher::new();
    let mut total = 0u64;
    let mut buffer = [0u8; 64 * 1024];
    loop {
        let count = input
            .read(&mut buffer)
            .map_err(|error| WorkbenchError::storage("Failed to read snapshot", error))?;
        if count == 0 {
            break;
        }
        total += count as u64;
        if total > limit {
            return Err(WorkbenchError::invalid(format!(
                "The file grew beyond the {} MiB limit while it was being saved",
                limit / (1024 * 1024)
            )));
        }
        hasher.update(&buffer[..count]);
        output
            .write_all(&buffer[..count])
            .map_err(|error| WorkbenchError::storage("Failed to write snapshot", error))?;
    }
    crate::safety::sync_file(&output)
        .map_err(|error| WorkbenchError::storage("Failed to sync snapshot", error))?;
    #[cfg(test)]
    if FAIL_NEXT_COPY.with(|fail| fail.replace(false)) {
        return Err(WorkbenchError::invalid(
            "The file changed while it was being saved; try again",
        ));
    }
    let actual: String = hasher.hex();
    if actual != expected_hash {
        return Err(WorkbenchError::invalid(
            "The file changed while it was being saved; try again",
        ));
    }
    // Windows renames only a closed file.
    drop(output);
    match fs::rename(&pending, destination) {
        Ok(()) => {
            staged.published();
            Ok(())
        }
        // Another capture of the same bytes published first.
        Err(_) if destination.exists() => Ok(()),
        Err(error) => Err(WorkbenchError::storage("Failed to publish snapshot", error)),
    }
}

fn paper_from_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<Paper> {
    Ok(Paper {
        id: row.get(0)?,
        workspace_id: row.get(1)?,
        title: row.get(2)?,
        role: row.get(3)?,
        current_revision_id: row.get(4)?,
        created_at: row.get(5)?,
        updated_at: row.get(6)?,
        document_type: row.get(7)?,
        pinned: row.get(8)?,
        archived: row.get(9)?,
    })
}

pub(crate) fn revision_from_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<PaperRevision> {
    revision_from_columns(row, 0)
}

fn revision_from_columns(row: &rusqlite::Row<'_>, start: usize) -> rusqlite::Result<PaperRevision> {
    let manifest: String = row.get(start + 4)?;
    let extraction: String = row.get(start + 8)?;
    Ok(PaperRevision {
        id: row.get(start)?,
        paper_id: row.get(start + 1)?,
        input_kind: row.get(start + 2)?,
        entrypoint: row.get(start + 3)?,
        dependency_manifest: serde_json::from_str(&manifest).unwrap_or(Value::Null),
        content_hash: row.get(start + 5)?,
        text_reference: row.get(start + 6)?,
        compiled_artifact_id: row.get(start + 7)?,
        extraction: serde_json::from_str(&extraction).unwrap_or(Value::Null),
        capture_complete: row.get(start + 9)?,
        captured_at: row.get(start + 10)?,
    })
}

pub(super) fn paper_with_revision(
    store: &Store,
    workspace_id: &str,
    paper_id: &str,
    revision_id: Option<&str>,
) -> WorkbenchResult<PaperWithRevision> {
    let connection = open_connection(store)?;
    let paper = connection.query_row("SELECT id, workspace_id, title, role, current_revision_id, created_at, updated_at, document_type, pinned, archived FROM papers WHERE id = ?1 AND workspace_id = ?2", params![paper_id, workspace_id], paper_from_row).optional().map_err(|error| WorkbenchError::storage("Failed to read paper", error))?.ok_or_else(|| WorkbenchError::invalid("Paper was not found in this workspace"))?;
    let selected = revision_id.or(paper.current_revision_id.as_deref());
    let revision = selected.map(|id| connection.query_row("SELECT id, paper_id, input_kind, entrypoint, dependency_manifest_json, content_hash, text_reference, compiled_artifact_id, extraction_json, capture_complete, captured_at FROM paper_revisions WHERE id = ?1 AND paper_id = ?2", params![id, paper_id], revision_from_row).optional()).transpose().map_err(|error| WorkbenchError::storage("Failed to read paper revision", error))?.flatten();
    Ok(PaperWithRevision { paper, revision })
}

/// One paper by id, regardless of list limits (exchange export).
pub(crate) fn paper_by_id(
    store: &Store,
    workspace_id: &str,
    id: &str,
) -> WorkbenchResult<Option<Paper>> {
    open_connection(store)?
        .query_row(
            "SELECT id, workspace_id, title, role, current_revision_id, created_at, updated_at, document_type, pinned, archived FROM papers WHERE id = ?1 AND workspace_id = ?2",
            params![id, workspace_id],
            paper_from_row,
        )
        .optional()
        .map_err(|error| WorkbenchError::storage("Failed to read paper", error))
}

pub fn list_papers(store: &Store, workspace_id: &str) -> WorkbenchResult<Vec<PaperWithRevision>> {
    validate_id("workspace id", workspace_id)?;
    list_papers_on(&*open_connection(store)?, workspace_id)
}

pub(crate) fn list_papers_on(
    connection: &Connection,
    workspace_id: &str,
) -> WorkbenchResult<Vec<PaperWithRevision>> {
    // Keep the bounded paper page and its optional current revisions in one
    // statement/snapshot, rather than reopening the store twice per paper.
    let mut statement = connection.prepare(
        "SELECT p.id,p.workspace_id,p.title,p.role,p.current_revision_id,p.created_at,p.updated_at,p.document_type,p.pinned,p.archived,
                r.id,r.paper_id,r.input_kind,r.entrypoint,r.dependency_manifest_json,r.content_hash,r.text_reference,r.compiled_artifact_id,r.extraction_json,r.capture_complete,r.captured_at
         FROM (SELECT * FROM papers WHERE workspace_id=?1 ORDER BY updated_at DESC LIMIT 500) p
         LEFT JOIN paper_revisions r ON r.id=p.current_revision_id AND r.paper_id=p.id
         ORDER BY p.updated_at DESC"
    ).map_err(|error| WorkbenchError::storage("Failed to prepare paper list", error))?;
    let papers = statement
        .query_map([workspace_id], |row| {
            Ok(PaperWithRevision {
                paper: paper_from_row(row)?,
                revision: if row.get::<_, Option<String>>(10)?.is_some() {
                    Some(revision_from_columns(row, 10)?)
                } else {
                    None
                },
            })
        })
        .map_err(|error| WorkbenchError::storage("Failed to list papers", error))?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|error| WorkbenchError::storage("Failed to decode papers", error))?;
    Ok(papers)
}

#[cfg(test)]
mod span_tests;
