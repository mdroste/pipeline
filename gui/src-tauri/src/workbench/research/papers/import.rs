//! Saves a captured paper as a new document or a new revision of one.
use super::capture::{capture_paper_input, CapturedPaperInput};
use super::{
    append_change, document_role, hash_file, invalidate_superseded_evidence, legacy_document_type,
    new_id, now, open_connection, paper_with_revision, validate_document_type, validate_id,
    validate_text, ImportPaperRequest, PaperWithRevision, Store, WorkbenchError, WorkbenchResult,
};
use rusqlite::{params, OptionalExtension, TransactionBehavior};
use serde_json::{json, Value};
use std::path::Path;

pub fn import_paper(
    store: &Store,
    request: ImportPaperRequest,
) -> WorkbenchResult<PaperWithRevision> {
    import_paper_checked(store, request, None)
}

pub fn import_paper_checked(
    store: &Store,
    request: ImportPaperRequest,
    expected_revision: Option<&str>,
) -> WorkbenchResult<PaperWithRevision> {
    import_paper_with_source(store, request, expected_revision, None)
}

// A discovered PDF records its working source in the same immutable capture.
pub(crate) fn import_paper_with_source(
    store: &Store,
    request: ImportPaperRequest,
    expected_revision: Option<&str>,
    output_source: Option<&Path>,
) -> WorkbenchResult<PaperWithRevision> {
    validate_id("workspace id", &request.workspace_id)?;
    if !matches!(request.role.as_str(), "manuscript" | "appendix" | "other") {
        return Err(WorkbenchError::invalid(
            "Paper role must be manuscript, appendix, or other",
        ));
    }
    let title = validate_text("Document title", &request.title, 500)?;
    if let Some(kind) = request.document_type.as_deref() {
        validate_document_type(kind)?;
    }
    let mut captured = capture_paper_input(store, &request.path)?;
    if let Some(source) = output_source {
        captured.manifest["outputSource"] = json!(source);
    }
    let text_reference = if let Some(text) = captured.text.as_ref() {
        let text_hash = crate::sha256::hex(text.as_bytes());
        let path = store
            .root_path()
            .join("blobs")
            .join(format!("{text_hash}.txt"));
        crate::workbench::desk::write_blob_atomic(&path, text.as_bytes(), &text_hash).map_err(
            |error| WorkbenchError::storage("Failed to store extracted paper text", error),
        )?;
        Some(path.to_string_lossy().into_owned())
    } else {
        None
    };
    let new_paper = request.paper_id.is_none();
    let mut paper_id = match request.paper_id {
        Some(id) => id,
        None => new_id("paper")?,
    };
    validate_id("paper id", &paper_id)?;
    // A native editor can save while text extraction is running. Keep the
    // reviewed head and the captured package from advancing independently.
    if expected_revision.is_some()
        && hash_file(Path::new(&captured.entrypoint))?.0 != captured.content_hash
    {
        return Err(WorkbenchError::conflict(
            "The Office file changed during capture. Capture the saved file again.",
        ));
    }
    let revision_id = new_id("paperrev")?;
    let artifact_id = new_id("artifact")?;
    let timestamp = now();
    let mut connection = open_connection(store)?;
    let transaction = connection
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(|error| WorkbenchError::storage("Failed to start paper import", error))?;
    if new_paper {
        // The same request sent again is about the document it made the first time.
        if let Some((paper, content)) =
            imported_by(&transaction, &request.workspace_id, &request.operation_id)?
        {
            if content != captured.content_hash {
                return Err(WorkbenchError::conflict(
                    "This file changed after it was imported. Import it again to add the new version.",
                ));
            }
            paper_id = paper;
        }
    }
    if let Some(expected) = expected_revision {
        let matches: bool = transaction.query_row(
            "SELECT EXISTS(SELECT 1 FROM papers JOIN paper_revisions r ON r.id=papers.current_revision_id WHERE papers.id=?1 AND papers.workspace_id=?2 AND r.id=?3 AND r.entrypoint=?4 AND r.input_kind IN ('docx','pptx') AND papers.title=?5 AND (COALESCE(?6, papers.document_type)=papers.document_type) AND papers.archived=0)",
            params![paper_id, request.workspace_id, expected, captured.entrypoint, title, request.document_type],
            |row| row.get(0),
        ).map_err(|e| WorkbenchError::storage("Failed to check the open document", e))?;
        if !matches {
            return Err(WorkbenchError::invalid(
                "The current document changed. Reopen its current version before capturing edits.",
            ));
        }
    }
    let existing_workspace: Option<String> = transaction
        .query_row(
            "SELECT workspace_id FROM papers WHERE id=?1",
            [&paper_id],
            |row| row.get(0),
        )
        .optional()
        .map_err(|error| WorkbenchError::storage("Failed to scope paper revision", error))?;
    if existing_workspace
        .as_deref()
        .is_some_and(|workspace| workspace != request.workspace_id)
    {
        return Err(WorkbenchError::invalid(
            "Paper belongs to another workspace",
        ));
    }
    let existing_type: Option<String> = transaction
        .query_row(
            "SELECT document_type FROM papers WHERE id=?1",
            [&paper_id],
            |row| row.get(0),
        )
        .optional()
        .map_err(|e| WorkbenchError::storage("Failed to read document type", e))?;
    let document_type = request
        .document_type
        .as_deref()
        .or(existing_type.as_deref())
        .unwrap_or_else(|| legacy_document_type(&request.role));
    let role = document_role(document_type);
    reconnect_saved_files(&transaction, &captured)?;
    let existing: Option<String> = transaction.query_row("SELECT pr.id FROM paper_revisions pr JOIN papers p ON p.id = pr.paper_id WHERE p.workspace_id = ?1 AND pr.paper_id = ?2 AND pr.content_hash = ?3", params![request.workspace_id, paper_id, captured.content_hash], |row| row.get(0)).optional().map_err(|error| WorkbenchError::storage("Failed to inspect paper revisions", error))?;
    if let Some(existing) = existing {
        let replayed: bool = transaction
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM change_log WHERE operation_id = ?1)",
                [&request.operation_id],
                |row| row.get(0),
            )
            .map_err(|error| WorkbenchError::storage("Failed to inspect paper import", error))?;
        if replayed || expected_revision == Some(&existing) {
            drop(transaction);
            return paper_with_revision(store, &request.workspace_id, &paper_id, Some(&existing));
        }
        // Importing an earlier revision again selects it, under the title and
        // role given now, and its other revisions stop being current evidence.
        transaction
            .execute(
                "UPDATE papers SET title = ?2, role = ?3, current_revision_id = ?4, updated_at = ?5, document_type = ?6, revision = revision + 1 WHERE id = ?1",
                params![paper_id, title, role, existing, timestamp, document_type],
            )
            .map_err(|error| WorkbenchError::storage("Failed to select paper revision", error))?;
        invalidate_superseded_evidence(
            &transaction,
            &request.workspace_id,
            &paper_id,
            &existing,
            &timestamp,
            "Another paper revision was selected",
        )?;
        append_change(
            &transaction,
            &request.operation_id,
            "paper_revision",
            &existing,
            (Some(&request.workspace_id), None),
            "selected",
            &json!({"paperId":paper_id,"contentHash":captured.content_hash}),
        )?;
        transaction
            .commit()
            .map_err(|error| WorkbenchError::storage("Failed to commit paper import", error))?;
        return paper_with_revision(store, &request.workspace_id, &paper_id, Some(&existing));
    }
    transaction.execute("INSERT INTO papers (id, workspace_id, title, role, created_at, updated_at, document_type) VALUES (?1, ?2, ?3, ?4, ?5, ?5, ?6) ON CONFLICT(id) DO UPDATE SET title = excluded.title, role = excluded.role, updated_at = excluded.updated_at, document_type = excluded.document_type, revision = papers.revision + 1 WHERE workspace_id = excluded.workspace_id", params![paper_id, request.workspace_id, title, role, timestamp, document_type]).map_err(|error| WorkbenchError::storage("Failed to create or update paper", error))?;
    transaction.execute("INSERT OR IGNORE INTO artifacts (id, workspace_id, content_hash, media_kind, size_bytes, origin, storage_reference, original_path, created_at) VALUES (?1, ?2, ?3, ?4, ?5, 'paper_import', ?6, ?7, ?8)", params![artifact_id, request.workspace_id, captured.content_hash, captured.kind, captured.size as i64, captured.storage_reference.to_string_lossy(), captured.entrypoint, timestamp]).map_err(|error| WorkbenchError::storage("Failed to register paper artifact", error))?;
    transaction.execute("INSERT INTO paper_revisions (id, paper_id, input_kind, entrypoint, dependency_manifest_json, content_hash, text_reference, extraction_json, capture_complete, captured_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)", params![revision_id, paper_id, captured.kind, captured.entrypoint, serde_json::to_string(&captured.manifest).unwrap_or_default(), captured.content_hash, text_reference, serde_json::to_string(&captured.extraction).unwrap_or_default(), captured.manifest.get("complete").and_then(Value::as_bool).unwrap_or(false), timestamp]).map_err(|error| WorkbenchError::storage("Failed to create paper revision", error))?;
    transaction
        .execute(
            "UPDATE papers SET current_revision_id = ?2, updated_at = ?3 WHERE id = ?1",
            params![paper_id, revision_id, timestamp],
        )
        .map_err(|error| WorkbenchError::storage("Failed to select paper revision", error))?;
    invalidate_superseded_evidence(
        &transaction,
        &request.workspace_id,
        &paper_id,
        &revision_id,
        &timestamp,
        "A newer paper revision was captured",
    )?;
    append_change(
        &transaction,
        &request.operation_id,
        "paper_revision",
        &revision_id,
        (Some(&request.workspace_id), None),
        "created",
        &json!({"paperId":paper_id,"contentHash":captured.content_hash,"extraction":captured.extraction}),
    )?;
    transaction
        .commit()
        .map_err(|error| WorkbenchError::storage("Failed to commit paper import", error))?;
    paper_with_revision(store, &request.workspace_id, &paper_id, Some(&revision_id))
}

/// The document and content that the import with this operation ID saved.
fn imported_by(
    transaction: &rusqlite::Transaction<'_>,
    workspace_id: &str,
    operation_id: &str,
) -> WorkbenchResult<Option<(String, String)>> {
    transaction
        .query_row(
            "SELECT p.id, r.content_hash FROM change_log c JOIN paper_revisions r ON r.id=c.entity_id JOIN papers p ON p.id=r.paper_id WHERE c.operation_id=?1 AND c.entity_type='paper_revision' AND p.workspace_id=?2",
            params![operation_id, workspace_id],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()
        .map_err(|error| WorkbenchError::storage("Failed to inspect paper import", error))
}

/// Points earlier records of this document at the copy just saved when theirs
/// lacks a file, as after a restore from a backup that left some out. The
/// content hash covers every name and byte, so the copies are the same.
fn reconnect_saved_files(
    transaction: &rusqlite::Transaction<'_>,
    captured: &CapturedPaperInput,
) -> WorkbenchResult<()> {
    let failed = |error| WorkbenchError::storage("Failed to reconnect a saved document", error);
    let saved = captured.storage_reference.to_string_lossy();
    let records = transaction
        .prepare("SELECT id,storage_reference FROM artifacts WHERE content_hash=?1 AND media_kind=?2 AND storage_reference<>?3")
        .map_err(failed)?
        .query_map(
            params![captured.content_hash, captured.kind, saved],
            |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?)),
        )
        .map_err(failed)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(failed)?;
    let files = captured.manifest["files"].as_array();
    for (id, reference) in records {
        let stored = Path::new(&reference);
        let whole = if captured.kind == "source_tree" {
            files.into_iter().flatten().all(|file| {
                file["path"]
                    .as_str()
                    .is_some_and(|path| stored.join(path).is_file())
            })
        } else {
            stored.is_file()
        };
        if !whole {
            transaction
                .execute(
                    "UPDATE artifacts SET storage_reference=?2 WHERE id=?1",
                    params![id, saved],
                )
                .map_err(failed)?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests;
