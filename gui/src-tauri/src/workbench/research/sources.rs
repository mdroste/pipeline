//! Sources owned by the Workspace research service.

use super::{open_connection, validate_id, Store, WorkbenchError, WorkbenchResult};
use crate::workbench::store::outside_folder_error;
use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::path::PathBuf;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct SourceRecord {
    pub id: String,
    pub workspace_id: String,
    pub title: String,
    pub citation_key: Option<String>,
    pub identifiers: Value,
    pub version_id: String,
    pub version_label: Option<String>,
    pub locator: Option<String>,
    pub access_state: String,
    pub acquired_via: String,
    pub accessed_at: Option<String>,
    pub content_hash: Option<String>,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SourceReadResult {
    pub source_version_id: String,
    pub content_hash: String,
    pub access_state: String,
    pub acquired_via: String,
    pub start: usize,
    pub end: usize,
    pub text: String,
}

pub fn source_read(
    store: &Store,
    workspace_id: &str,
    source_version_id: &str,
    start: usize,
    length: usize,
) -> WorkbenchResult<SourceReadResult> {
    validate_id("workspace id", workspace_id)?;
    validate_id("source version id", source_version_id)?;
    let connection = open_connection(store)?;
    let (content_hash, access_state, acquired_via, reference): (Option<String>, String, String, Option<String>) = connection.query_row("SELECT v.content_hash, v.access_state, v.acquired_via, v.text_reference FROM source_versions v JOIN sources s ON s.id=v.source_id WHERE v.id=?1 AND s.workspace_id=?2", params![source_version_id, workspace_id], |row| Ok((row.get(0)?,row.get(1)?,row.get(2)?,row.get(3)?))).optional().map_err(|error| WorkbenchError::storage("Failed to resolve source version", error))?.ok_or_else(|| WorkbenchError::invalid("Source version was not found in this workspace"))?;
    let reference = reference.ok_or_else(|| {
        WorkbenchError::invalid("This source version has no captured readable text")
    })?;
    let path = PathBuf::from(reference);
    // A lexical prefix check would accept `<blobs>/../x` from a tampered archive.
    if !crate::workbench::store::is_immutable_blob(store.root_path(), &path) {
        return Err(outside_folder_error(
            "This source's text",
            &path,
            "Source text reference escaped Workspace storage",
        ));
    }
    let span = super::papers::read_stored_text_span(
        &path,
        "source",
        start,
        length.min(64 * 1024),
        "Source read start must be a UTF-8 boundary",
    )?;
    Ok(SourceReadResult {
        source_version_id: source_version_id.to_string(),
        content_hash: content_hash.ok_or_else(|| {
            WorkbenchError::invalid("Captured source version has no dependency hash")
        })?,
        access_state,
        acquired_via,
        start: span.start,
        end: span.end,
        text: span.text,
    })
}

pub(super) fn source_from_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<SourceRecord> {
    let identifiers: String = row.get(4)?;
    Ok(SourceRecord {
        id: row.get(0)?,
        workspace_id: row.get(1)?,
        title: row.get(2)?,
        citation_key: row.get(3)?,
        identifiers: serde_json::from_str(&identifiers).unwrap_or_else(|_| json!({})),
        version_id: row.get(5)?,
        version_label: row.get(6)?,
        locator: row.get(7)?,
        access_state: row.get(8)?,
        acquired_via: row.get(9)?,
        accessed_at: row.get(10)?,
        content_hash: row.get(11)?,
        created_at: row.get(12)?,
        updated_at: row.get(13)?,
    })
}

pub(super) const SOURCE_SELECT: &str = "SELECT s.id, s.workspace_id, s.title, s.citation_key, s.identifiers_json, v.id, v.version_label, v.locator, v.access_state, v.acquired_via, v.accessed_at, v.content_hash, s.created_at, s.updated_at FROM sources s JOIN source_versions v ON v.id = (SELECT id FROM source_versions WHERE source_id=s.id ORDER BY created_at DESC, id DESC LIMIT 1)";

pub(crate) fn source_by_id(store: &Store, ws: &str, id: &str) -> WorkbenchResult<SourceRecord> {
    open_connection(store)?
        .query_row(
            &format!("{SOURCE_SELECT} WHERE s.id=?1 AND s.workspace_id=?2"),
            params![id, ws],
            source_from_row,
        )
        .optional()
        .map_err(|e| WorkbenchError::storage("Source identity", e))?
        .ok_or_else(|| WorkbenchError::invalid("Source is unavailable in this project"))
}
