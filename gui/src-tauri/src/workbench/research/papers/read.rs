//! Reads a saved paper's text by span, and searches it.
use super::{
    fold, open_connection, outside_folder_error, revision_from_row, validate_id, validate_text,
    Fold, PaperReadRequest, PaperReadResult, PaperRevision, PaperSearchHit, Store, WorkbenchError,
    WorkbenchResult, MAX_SEARCH_RESULTS, MAX_TEXT_BYTES,
};
use rusqlite::{params, OptionalExtension};
use std::io::Read;
use std::path::{Path, PathBuf};

fn revision_text(
    store: &Store,
    workspace_id: &str,
    revision_id: &str,
) -> WorkbenchResult<(PaperRevision, String)> {
    let (revision, path) = revision_text_path(store, workspace_id, revision_id)?;
    let text = read_stored_text(&path, "paper")?;
    Ok((revision, text))
}

/// The scoped revision and its checked immutable text blob, not yet read.
fn revision_text_path(
    store: &Store,
    workspace_id: &str,
    revision_id: &str,
) -> WorkbenchResult<(PaperRevision, PathBuf)> {
    validate_id("revision id", revision_id)?;
    let connection = open_connection(store)?;
    let revision = connection.query_row("SELECT pr.id, pr.paper_id, pr.input_kind, pr.entrypoint, pr.dependency_manifest_json, pr.content_hash, pr.text_reference, pr.compiled_artifact_id, pr.extraction_json, pr.capture_complete, pr.captured_at FROM paper_revisions pr JOIN papers p ON p.id = pr.paper_id WHERE pr.id = ?1 AND p.workspace_id = ?2", params![revision_id, workspace_id], revision_from_row).optional().map_err(|error| WorkbenchError::storage("Failed to read scoped paper revision", error))?.ok_or_else(|| WorkbenchError::invalid("Paper revision was not found in this workspace"))?;
    let reference = revision.text_reference.as_ref().ok_or_else(|| {
        WorkbenchError::invalid(
            "This paper revision has no extracted text; inspect its extraction failure",
        )
    })?;
    let path = PathBuf::from(reference);
    // Immutable text lives under blobs/ (or blobs/synced/ when it arrived by
    // sync); a lexical prefix check would accept `<blobs>/../x` from a tampered archive.
    if !crate::workbench::store::is_immutable_blob(store.root_path(), &path) {
        return Err(outside_folder_error(
            "This paper's text",
            &path,
            "Paper text reference escaped Workspace storage",
        ));
    }
    Ok((revision, path))
}

/// Reads a stored text blob without following a link and without reading
/// past the text limit, so a replaced or oversized file is refused early.
pub(in crate::workbench::research) fn read_stored_text(
    path: &Path,
    what: &str,
) -> WorkbenchResult<String> {
    let mut bytes = Vec::new();
    crate::safety::open_regular_file(path)
        .map_err(|error| {
            WorkbenchError::storage(&format!("Failed to open stored {what} text"), error)
        })?
        .take(MAX_TEXT_BYTES as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|error| {
            WorkbenchError::storage(&format!("Failed to read stored {what} text"), error)
        })?;
    if bytes.len() > MAX_TEXT_BYTES {
        return Err(WorkbenchError::invalid(format!(
            "Stored {what} text exceeds the read limit"
        )));
    }
    String::from_utf8(bytes).map_err(|error| {
        WorkbenchError::storage(&format!("Stored {what} text is not UTF-8"), error)
    })
}

/// One window of a stored text blob, read without loading the rest.
pub(in crate::workbench::research) struct StoredTextSpan {
    pub start: usize,
    pub end: usize,
    pub text: String,
}

/// Read at most `requested` bytes of a stored text blob from `start`, clamped
/// to its length. The blob is opened without following a link and refused
/// above the text limit, like [`read_stored_text`]. `start` must be a UTF-8
/// boundary (otherwise `boundary_error`); the end moves back to one. Only the
/// window is checked as UTF-8: Pipeline writes these blobs from strings.
pub(in crate::workbench::research) fn read_stored_text_span(
    path: &Path,
    what: &str,
    start: usize,
    requested: usize,
    boundary_error: &str,
) -> WorkbenchResult<StoredTextSpan> {
    use std::io::{Seek as _, SeekFrom};
    let read_error = |error: std::io::Error| {
        WorkbenchError::storage(&format!("Failed to read stored {what} text"), error)
    };
    let mut file = crate::safety::open_regular_file(path).map_err(|error| {
        WorkbenchError::storage(&format!("Failed to open stored {what} text"), error)
    })?;
    let total = file.metadata().map_err(read_error)?.len();
    if total > MAX_TEXT_BYTES as u64 {
        return Err(WorkbenchError::invalid(format!(
            "Stored {what} text exceeds the read limit"
        )));
    }
    let total = total as usize;
    let start = start.min(total);
    let wanted = requested.min(total - start);
    // One byte past the window says whether its end is a character boundary.
    let lookahead = usize::from(start + wanted < total);
    let mut bytes = Vec::with_capacity(wanted + lookahead);
    file.seek(SeekFrom::Start(start as u64))
        .map_err(read_error)?;
    file.take((wanted + lookahead) as u64)
        .read_to_end(&mut bytes)
        .map_err(read_error)?;
    if bytes.len() < wanted + lookahead {
        return Err(read_error(std::io::ErrorKind::UnexpectedEof.into()));
    }
    let continues_char = |index: usize| bytes.get(index).is_some_and(|byte| (byte & 0xc0) == 0x80);
    if continues_char(0) {
        return Err(WorkbenchError::invalid(boundary_error));
    }
    let mut end = wanted;
    while end > 0 && continues_char(end) {
        end -= 1;
    }
    bytes.truncate(end);
    let text = String::from_utf8(bytes).map_err(|error| {
        WorkbenchError::storage(&format!("Stored {what} text is not UTF-8"), error)
    })?;
    Ok(StoredTextSpan {
        start,
        end: start + end,
        text,
    })
}

pub fn paper_read(store: &Store, request: PaperReadRequest) -> WorkbenchResult<PaperReadResult> {
    validate_id("workspace id", &request.workspace_id)?;
    let (revision, path) = revision_text_path(store, &request.workspace_id, &request.revision_id)?;
    let span = read_stored_text_span(
        &path,
        "paper",
        request.start.unwrap_or(0),
        request.length.unwrap_or(32 * 1024).min(64 * 1024),
        "Paper read start must be a UTF-8 boundary",
    )?;
    Ok(PaperReadResult {
        revision_id: revision.id,
        content_hash: revision.content_hash,
        start: span.start,
        end: span.end,
        text: span.text,
    })
}

/// Upper bound on the excerpt bytes one search call returns.
const MAX_SEARCH_EXCERPT_BYTES: usize = 64 * 1024;

pub fn paper_search(
    store: &Store,
    workspace_id: &str,
    revision_id: &str,
    query: &str,
    limit: usize,
) -> WorkbenchResult<Vec<PaperSearchHit>> {
    let query = validate_text("Paper search query", query, 1_000)?;
    let (revision, text) = revision_text(store, workspace_id, revision_id)?;
    // Text from a PDF breaks lines and words where the page did, so a phrase
    // is found by its words, whatever space or line-end hyphen is in it.
    let haystack = fold(&text, Fold::Typographic);
    let needle = fold(&query, Fold::Typographic).text;
    if needle.is_empty() {
        return Ok(Vec::new());
    }
    let mut hits: Vec<PaperSearchHit> = Vec::new();
    let mut cursor = 0;
    let limit = limit.clamp(1, MAX_SEARCH_RESULTS);
    let mut excerpt_bytes = 0usize;
    // Lines and pages are counted once, from the previous hit onward, so a
    // common term costs one pass over the text rather than one per hit.
    let mut counted = 0;
    let (mut line, mut pages) = (1, 0);
    let mut line_start = 0;
    while hits.len() < limit {
        // Tool results and receipts carry every excerpt; keep one call bounded.
        if excerpt_bytes > MAX_SEARCH_EXCERPT_BYTES {
            break;
        }
        let Some(relative) = haystack.text[cursor..].find(&needle) else {
            break;
        };
        let found = cursor + relative;
        cursor = found + needle.len();
        let start = haystack.map[found];
        let last = haystack.map[cursor - 1];
        let end = last + text[last..].chars().next().map_or(0, char::len_utf8);
        // Clamp the window inside the line: a minified single-line file would
        // otherwise return the whole line for every hit.
        for (offset, byte) in text.as_bytes()[counted..start].iter().enumerate() {
            match byte {
                b'\n' => {
                    line += 1;
                    line_start = counted + offset + 1;
                }
                0x0c => pages += 1,
                _ => {}
            }
        }
        counted = start;
        // Only the excerpt's reach is searched for the line's end.
        let reach = (end + 160).min(text.len());
        let mut excerpt_end = text.as_bytes()[end..reach]
            .iter()
            .position(|byte| *byte == b'\n')
            .map_or(reach, |v| end + v);
        let excerpt_start = text.ceil_char_boundary(line_start.max(start.saturating_sub(160)));
        while !text.is_char_boundary(excerpt_end) {
            excerpt_end -= 1;
        }
        let excerpt = text[excerpt_start..excerpt_end].trim().to_string();
        excerpt_bytes += excerpt.len();
        hits.push(PaperSearchHit {
            revision_id: revision.id.clone(),
            content_hash: revision.content_hash.clone(),
            start,
            end,
            line,
            page: (revision.input_kind == "pdf").then_some(pages + 1),
            excerpt,
        });
    }
    Ok(hits)
}
