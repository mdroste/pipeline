//! A page of a source as an image, for the screen and for a model.
use super::{
    copy_immutable, hash_file, new_id, now, open_connection, validate_id, Store, WorkbenchError,
    WorkbenchResult,
};
use base64::Engine;
use rusqlite::{params, OptionalExtension};
use serde_json::{json, Value};
use std::fs;
use std::path::Path;

/// The largest page image shown to the researcher.
const VIEW_PAGE_IMAGE_BYTES: u64 = 8 * 1024 * 1024;

/// The largest page image a tool returns. Base64 adds a third, which leaves the
/// reply inside the 8 MiB frame that Claude and ChatGPT conversations carry.
pub(crate) const TOOL_PAGE_IMAGE_BYTES: u64 = 11 * 512 * 1024;

pub(in crate::workbench) fn paper_page_image(
    store: &Store,
    workspace_id: &str,
    revision_id: &str,
    page: u32,
) -> WorkbenchResult<Value> {
    render_page_image(
        store,
        workspace_id,
        revision_id,
        page,
        VIEW_PAGE_IMAGE_BYTES,
    )
}

pub(in crate::workbench) fn paper_page_tool_image(
    store: &Store,
    workspace_id: &str,
    revision_id: &str,
    page: u32,
) -> WorkbenchResult<Value> {
    render_page_image(
        store,
        workspace_id,
        revision_id,
        page,
        TOOL_PAGE_IMAGE_BYTES,
    )
}

fn render_page_image(
    store: &Store,
    workspace_id: &str,
    revision_id: &str,
    page: u32,
    limit: u64,
) -> WorkbenchResult<Value> {
    if page == 0 || page > crate::pipeline::extract::MAX_RENDERED_PDF_PAGES {
        return Err(WorkbenchError::invalid(
            "PDF page must be between 1 and 10000",
        ));
    }
    validate_id("revision id", revision_id)?;
    let connection = open_connection(store)?;
    let (content_hash, pdf_reference): (String, String) = connection.query_row("SELECT pr.content_hash, a.storage_reference FROM paper_revisions pr JOIN papers p ON p.id=pr.paper_id JOIN artifacts a ON a.workspace_id=p.workspace_id AND a.content_hash=pr.content_hash AND a.media_kind='pdf' WHERE pr.id=?1 AND p.workspace_id=?2 AND pr.input_kind='pdf'", params![revision_id, workspace_id], |row| Ok((row.get(0)?,row.get(1)?))).optional().map_err(|error| WorkbenchError::storage("Failed to resolve PDF revision page", error))?.ok_or_else(|| WorkbenchError::invalid("The requested revision is not an immutable PDF in this workspace"))?;
    drop(connection);
    crate::workbench::store::require_available("This PDF", &pdf_reference)?;
    let rendered = crate::private_temp::dir("pipeline-page-")
        .map_err(|error| WorkbenchError::storage("Failed to stage PDF page render", error))?;
    let preview = crate::pipeline::extract::render_pdf_page_span(
        Path::new(&pdf_reference),
        rendered.path(),
        page,
        crate::pipeline::extract::PreviewSpan::Single,
        None,
    )
    .map_err(WorkbenchError::invalid)?;
    let generated = rendered.path().join(preview.name);
    let (image_hash, size) = hash_file(&generated)?;
    if size > limit {
        return Err(WorkbenchError::invalid(format!(
            "This page's image is too large to return ({:.1} MiB). Read the page's text instead.",
            size as f64 / (1024.0 * 1024.0)
        )));
    }
    let stored = store
        .root_path()
        .join("blobs")
        .join(format!("{image_hash}.jpg"));
    copy_immutable(&generated, &stored, &image_hash)?;
    let artifact_id = new_id("artifact")?;
    open_connection(store)?.execute("INSERT OR IGNORE INTO artifacts (id, workspace_id, content_hash, media_kind, size_bytes, origin, storage_reference, original_path, created_at) VALUES (?1, ?2, ?3, 'page_image', ?4, 'paper_page_render', ?5, NULL, ?6)", params![artifact_id, workspace_id, image_hash, size as i64, stored.to_string_lossy(), now()]).map_err(|error| WorkbenchError::storage("Failed to adopt PDF page image", error))?;
    let persisted_id: String = open_connection(store)?.query_row("SELECT id FROM artifacts WHERE workspace_id=?1 AND content_hash=?2 AND media_kind='page_image'", params![workspace_id, image_hash], |row| row.get(0)).map_err(|error| WorkbenchError::storage("Failed to read PDF page artifact", error))?;
    let bytes = fs::read(stored)
        .map_err(|error| WorkbenchError::storage("Failed to read PDF page image", error))?;
    let image_url = format!(
        "data:image/jpeg;base64,{}",
        base64::engine::general_purpose::STANDARD.encode(bytes)
    );
    let locator = json!({"revisionId":revision_id,"revisionHash":content_hash,"page":page,"artifactId":persisted_id,"imageHash":image_hash});
    Ok(
        json!({"_contentItems":[{"type":"inputText","text":serde_json::to_string(&locator).unwrap_or_default()},{"type":"inputImage","imageUrl":image_url}]}),
    )
}
