//! Portable research archive format, limits, and command DTOs.
//!
//! Version 4 adds About you, the researcher's notes and past writing, which is
//! kept beside the store; see `about_you`. Version 3 adds private project edit
//! copies. Version 2 adds conversation working
//! files; version 1 archives stay readable and must list none. Version 2 and later
//! manifests may also list references the
//! researcher chose to leave out because their files were gone; see `omissions`.
//! Restore is whole-store into an empty destination and never
//! shares import policy or transactions with `.pwex`. Archives exclude external
//! project folders, Review and automation stores, Trash, the Codex home and
//! credentials.

use crate::workbench::store::{WorkbenchError, WorkbenchResult};
use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub(super) const ARCHIVE_FORMAT_VERSION: u32 = 4;
pub(super) const MAX_ARCHIVE_BYTES: u64 = 2 * 1024 * 1024 * 1024;
pub(super) const MAX_ARCHIVE_ENTRIES: usize = 20_000;
pub(super) const MAX_ENTRY_BYTES: u64 = 512 * 1024 * 1024;
pub(super) const MAX_MANIFEST_BYTES: u64 = 4 * 1024 * 1024;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct BlobManifest {
    pub(super) archive_path: String,
    pub(super) original_reference: String,
    pub(super) size_bytes: u64,
    pub(super) sha256: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct ArchiveManifest {
    pub(super) format: String,
    pub(super) format_version: u32,
    pub(super) store_schema_version: u32,
    pub(super) created_at: String,
    pub(super) original_blob_root: String,
    #[serde(default)]
    pub(super) workspace_roots: Vec<String>,
    pub(super) blobs: Vec<BlobManifest>,
    #[serde(default)]
    pub(super) conversation_files: Vec<BlobManifest>,
    #[serde(default)]
    pub(super) project_copies: Vec<super::project_copies::CopyManifest>,
    #[serde(default)]
    pub(super) about_you: Vec<BlobManifest>,
    #[serde(default)]
    pub(super) omitted_references: Vec<String>,
    pub(super) portability_note: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExportArchiveRequest {
    pub path: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportArchiveRequest {
    pub path: String,
    #[serde(default)]
    pub root_mappings: BTreeMap<String, Option<String>>,
}

/// What a finished backup doesn't hold, for one reason.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct LeftOut {
    pub reason: String,
    /// Each item by name. Empty when the reason says it all.
    pub items: Vec<String>,
}

impl LeftOut {
    /// The most items a researcher is asked to read; the rest are counted.
    const NAMED: usize = 50;

    pub(super) fn named(reason: &str, mut items: Vec<String>) -> Option<Self> {
        let more = items.len().saturating_sub(Self::NAMED);
        if more > 0 {
            items.truncate(Self::NAMED);
            items.push(format!("and {more} more"));
        }
        (!items.is_empty()).then(|| Self {
            reason: reason.into(),
            items,
        })
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ArchiveReport {
    pub path: String,
    pub workspace_count: usize,
    pub session_count: usize,
    pub blob_count: usize,
    pub bytes: u64,
    pub native_bindings_retired: usize,
    pub portability_note: String,
    /// Records whose file was gone before the backup was made.
    #[serde(default)]
    pub omitted_files: Vec<String>,
    /// Everything else an export left out.
    #[serde(default)]
    pub left_out: Vec<LeftOut>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ArchiveInspection {
    pub path: String,
    pub format_version: u32,
    pub store_schema_version: u32,
    pub workspace_roots: Vec<String>,
    pub portability_note: String,
    #[serde(default)]
    pub omitted_file_count: usize,
}

/// The one text column `sql` reads. `opening` is what is said when the query
/// cannot be prepared, and `what` names the values when they cannot be read.
pub(super) fn strings(
    connection: &Connection,
    sql: &str,
    opening: &str,
    what: &str,
) -> WorkbenchResult<Vec<String>> {
    let mut statement = connection
        .prepare(sql)
        .map_err(|error| WorkbenchError::storage(opening, error))?;
    let values = statement
        .query_map([], |row| row.get::<_, String>(0))
        .map_err(|error| WorkbenchError::storage(&format!("Failed to read {what}"), error))?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|error| WorkbenchError::storage(&format!("Failed to decode {what}"), error))?;
    Ok(values)
}
