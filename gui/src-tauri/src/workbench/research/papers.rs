//! Papers owned by the Workspace research service.

use super::*;
use crate::pipeline::analyzers::fold::{fold, Fold};
use crate::workbench::store::outside_folder_error;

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
    let mut file = crate::safety::open_regular_file(path)
        .map_err(|error| WorkbenchError::storage("Failed to open paper input", error))?;
    let mut hasher = Sha256::new();
    let mut buffer = [0u8; 64 * 1024];
    let mut read = 0u64;
    loop {
        let count = file
            .read(&mut buffer)
            .map_err(|error| WorkbenchError::storage("Failed to hash paper input", error))?;
        if count == 0 {
            break;
        }
        read += count as u64;
        if read > MAX_IMPORT_BYTES {
            return Err(WorkbenchError::invalid(
                "Paper input changed beyond the 200 MiB limit while reading",
            ));
        }
        hasher.update(&buffer[..count]);
    }
    Ok((
        hasher
            .finalize()
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect(),
        size,
    ))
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
    let mut hasher = Sha256::new();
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
    let actual: String = hasher
        .finalize()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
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

pub(super) fn extension_kind(path: &Path) -> WorkbenchResult<&'static str> {
    match path
        .extension()
        .and_then(|value| value.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase()
        .as_str()
    {
        "pdf" => Ok("pdf"),
        "tex" => Ok("tex"),
        "docx" => Ok("docx"),
        "pptx" => Ok("pptx"),
        "qmd" | "rmd" | "typ" | "txt" | "md" | "bib" | "py" | "r" | "jl" | "do" | "json" | "csv" | "tsv" => Ok("text"),
        _ => Err(WorkbenchError::invalid(
            "Supported documents are PDF, TeX, DOCX, PowerPoint, Markdown, text, BibTeX, research code, JSON, CSV, and TSV",
        )),
    }
}

/// A text file's characters, and whether it had to be read as Latin-1. Older TeX
/// sources often are, and each byte is then one character. A NUL byte means this
/// is not such a text file at all.
fn decode_text(bytes: Vec<u8>) -> Option<(String, bool)> {
    match String::from_utf8(bytes) {
        Ok(text) => Some((text, false)),
        Err(error) if !error.as_bytes().contains(&0) => Some((
            error.as_bytes().iter().map(|&b| char::from(b)).collect(),
            true,
        )),
        Err(_) => None,
    }
}

pub(super) fn extract_import_text(
    path: &Path,
    kind: &str,
) -> WorkbenchResult<(Option<String>, Value)> {
    let mut latin1 = false;
    let result = match kind {
        "pdf" => crate::pipeline::extract::extract_pdftotext(path),
        "docx" => crate::document_bundle::extract_docx_text(path),
        "pptx" => crate::document_bundle::extract_pptx_text(path),
        _ => fs::read(path)
            .map_err(|error| error.to_string())
            .and_then(|bytes| {
                let (text, was_latin1) = decode_text(bytes)
                    .ok_or_else(|| "This file is not text in a known encoding.".to_string())?;
                latin1 = was_latin1;
                Ok(text)
            }),
    };
    match result {
        Ok(text) if text.len() <= MAX_TEXT_BYTES => {
            let method = match kind {
                "pdf" => "pdftotext",
                "docx" => "docx-local",
                "pptx" => "pptx-local",
                _ if latin1 => "latin1",
                _ => "utf8",
            };
            let notes: &[&str] = match method {
                "pdftotext" => &["Text extracted deterministically with pdftotext; equation layout may be lossy."],
                "latin1" => &["Read as Latin-1 because the file is not UTF-8."],
                _ => &[],
            };
            Ok((
                Some(text),
                json!({"status":"complete", "method":method, "qualityNotes":notes}),
            ))
        }
        Ok(_) => Ok((
            None,
            json!({"status":"failed","error":"Extracted text exceeded the 16 MiB Workspace limit","fallbackUsed":false}),
        )),
        Err(error) => Ok((
            None,
            json!({"status":"failed","error":error,"fallbackUsed":false}),
        )),
    }
}

struct CapturedPaperInput {
    kind: String,
    content_hash: String,
    size: u64,
    storage_reference: PathBuf,
    entrypoint: String,
    text: Option<String>,
    extraction: Value,
    manifest: Value,
}

fn capture_paper_input(store: &Store, requested: &str) -> WorkbenchResult<CapturedPaperInput> {
    let source = fs::canonicalize(requested)
        .map_err(|error| WorkbenchError::storage("Failed to resolve paper input", error))?;
    if source.is_file() {
        let kind = extension_kind(&source)?;
        let (content_hash, size) = hash_file(&source)?;
        let suffix = source
            .extension()
            .and_then(|value| value.to_str())
            .unwrap_or("bin");
        let storage_reference = store
            .root_path()
            .join("blobs")
            .join(format!("{content_hash}.{suffix}"));
        copy_immutable(&source, &storage_reference, &content_hash)?;
        let (text, extraction) = extract_import_text(&storage_reference, kind)?;
        let manifest = json!({"complete":true,"files":[{"path":source,"contentHash":content_hash,"sizeBytes":size}],"unresolved":[]});
        return Ok(CapturedPaperInput {
            kind: kind.to_string(),
            content_hash,
            size,
            storage_reference,
            entrypoint: source.to_string_lossy().into_owned(),
            text,
            extraction,
            manifest,
        });
    }
    if !source.is_dir() {
        return Err(WorkbenchError::invalid(
            "Paper input must be a regular file or explicit source-tree directory",
        ));
    }
    let mut pending = vec![source.clone()];
    let mut files = Vec::<(PathBuf, PathBuf, String, u64)>::new();
    let mut unresolved = Vec::new();
    let mut total = 0u64;
    while let Some(directory) = pending.pop() {
        for item in fs::read_dir(&directory)
            .map_err(|error| WorkbenchError::storage("Failed to read source tree", error))?
        {
            let item = item
                .map_err(|error| WorkbenchError::storage("Failed to inspect source tree", error))?;
            let path = item.path();
            let name = item.file_name();
            let name = name.to_string_lossy();
            if matches!(
                name.as_ref(),
                ".git" | ".pipeline-tasks" | ".pipeline-workbench"
            ) || name.starts_with(".pipeline-apply-")
            {
                continue;
            }
            let metadata = fs::symlink_metadata(&path).map_err(|error| {
                WorkbenchError::storage("Failed to inspect source-tree entry", error)
            })?;
            if metadata.file_type().is_symlink() {
                unresolved.push(json!({"path":path,"reason":"symlink not followed"}));
                continue;
            }
            if metadata.is_dir() {
                pending.push(path);
                continue;
            }
            if !metadata.is_file() {
                unresolved.push(json!({"path":path,"reason":"non-regular entry"}));
                continue;
            }
            let relative = path
                .strip_prefix(&source)
                .map_err(|_| WorkbenchError::invalid("Source-tree path escaped its root"))?
                .to_path_buf();
            let (hash, size) = hash_file(&path)?;
            total = total.saturating_add(size);
            if total > MAX_IMPORT_BYTES || files.len() >= 1_000 {
                return Err(WorkbenchError::invalid(
                    "Source tree exceeds 1,000 files or 200 MiB",
                ));
            }
            files.push((relative, path, hash, size));
        }
    }
    files.sort_by(|left, right| left.0.cmp(&right.0));
    if files.is_empty() {
        return Err(WorkbenchError::invalid(
            "Source tree contains no regular files",
        ));
    }
    let mut identity = Sha256::new();
    for (relative, _, hash, size) in &files {
        identity.update(relative.to_string_lossy().as_bytes());
        identity.update([0]);
        identity.update(hash.as_bytes());
        identity.update(size.to_le_bytes());
    }
    let content_hash = identity
        .finalize()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect::<String>();
    let storage_reference = store
        .root_path()
        .join("blobs")
        .join(format!("source-tree-{content_hash}"));
    if !storage_reference.exists() {
        let staged = store
            .root_path()
            .join("blobs")
            .join(format!("source-tree-{}.pending", new_id("capture")?));
        fs::create_dir(&staged)
            .map_err(|error| WorkbenchError::storage("Failed to stage source tree", error))?;
        let guard = Staged(Some(staged.clone()));
        for (relative, path, hash, _) in &files {
            let target = staged.join(relative);
            if let Some(parent) = target.parent() {
                fs::create_dir_all(parent).map_err(|error| {
                    WorkbenchError::storage("Failed to stage source-tree folder", error)
                })?;
            }
            copy_immutable(path, &target, hash)?;
        }
        match fs::rename(&staged, &storage_reference) {
            Ok(()) => guard.published(),
            // Another import of the same tree published first; this copy goes.
            Err(_) if storage_reference.exists() => {}
            Err(error) => {
                return Err(WorkbenchError::storage(
                    "Failed to publish source-tree snapshot",
                    error,
                ))
            }
        }
    } else {
        // A research backup can leave files out of a saved folder. The same
        // folder, added again, has them.
        for (relative, path, hash, _) in &files {
            let target = storage_reference.join(relative);
            if let Some(parent) = target.parent() {
                fs::create_dir_all(parent).map_err(|error| {
                    WorkbenchError::storage("Failed to complete source-tree folder", error)
                })?;
            }
            copy_immutable(path, &target, hash)?;
        }
    }
    let mut text = String::new();
    let (mut latin1, mut skipped) = (Vec::new(), Vec::new());
    let documents = crate::pipeline::extract::select_main_tex(&storage_reference).likeliest();
    for relative in reading_order(
        &storage_reference,
        &documents,
        files.iter().map(|(relative, ..)| relative.as_path()),
    ) {
        let name = relative.to_string_lossy();
        let Ok(bytes) = fs::read(storage_reference.join(relative)) else {
            skipped.push(format!("{name} (unreadable)"));
            continue;
        };
        let Some((body, was_latin1)) = decode_text(bytes) else {
            skipped.push(format!("{name} (not text)"));
            continue;
        };
        if was_latin1 {
            latin1.push(name.to_string());
        }
        let addition = format!("\n\n===== {name} =====\n{body}");
        if text.len() + addition.len() > MAX_TEXT_BYTES {
            skipped.push(format!("{name} (over the 16 MiB text limit)"));
            continue;
        }
        text.push_str(&addition);
    }
    let named = |paths: &[String]| {
        let shown = paths
            .iter()
            .take(20)
            .cloned()
            .collect::<Vec<_>>()
            .join(", ");
        match paths.len().saturating_sub(20) {
            0 => shown,
            more => format!("{shown}, and {more} more"),
        }
    };
    let start = documents.first().map_or_else(String::new, |main| {
        format!(", starting with {main} and the files it reads")
    });
    let mut quality_notes = vec![format!("TeX, BibTeX, Markdown, and text files were joined{start}; generated and binary files remain available only through the immutable manifest.")];
    if documents.len() > 1 {
        quality_notes.push(format!(
            "More than one TeX file could be the paper: {}.",
            named(&documents)
        ));
    }
    if !latin1.is_empty() {
        quality_notes.push(format!(
            "Read as Latin-1 because they are not UTF-8: {}.",
            named(&latin1)
        ));
    }
    if !skipped.is_empty() {
        quality_notes.push(format!("Left out of this text: {}.", named(&skipped)));
    }
    let extraction = if text.is_empty() {
        json!({"status":"failed","error":"No supported UTF-8 text files were found in the captured source tree","fallbackUsed":false})
    } else {
        json!({"status":if skipped.is_empty() {"complete"} else {"partial"},"method":"source-tree-utf8","qualityNotes":quality_notes})
    };
    let manifest_files = files.iter().map(|(relative, _, hash, size)| json!({"path":relative,"contentHash":hash,"sizeBytes":size})).collect::<Vec<_>>();
    Ok(CapturedPaperInput {
        kind: "source_tree".into(),
        content_hash,
        size: total,
        storage_reference,
        entrypoint: source.to_string_lossy().into_owned(),
        text: (!text.is_empty()).then_some(text),
        extraction,
        manifest: json!({"complete":unresolved.is_empty(),"files":manifest_files,"unresolved":unresolved}),
    })
}

/// The text files of a captured folder as someone would read them: each of its
/// `documents` and what it reads, then other TeX files, notes, and
/// bibliographies. A conversation gets the start of this text, which has to be
/// the paper.
fn reading_order<'a>(
    root: &Path,
    documents: &[String],
    files: impl Iterator<Item = &'a Path>,
) -> Vec<&'a Path> {
    let paper: Vec<PathBuf> = documents
        .iter()
        .flat_map(|name| crate::pipeline::extract::latex_reading_order(&root.join(name)))
        .collect();
    let root = root.canonicalize().unwrap_or_else(|_| root.to_path_buf());
    let mut ranked: Vec<_> = files
        .filter_map(|file| {
            let kind = match file.extension()?.to_str()?.to_ascii_lowercase().as_str() {
                "tex" => 0,
                "md" | "txt" => 1,
                "bib" => 2,
                _ => return None,
            };
            let read = paper.iter().position(|path| *path == root.join(file));
            Some((read.unwrap_or(usize::MAX), kind, file))
        })
        .collect();
    ranked.sort();
    ranked.into_iter().map(|(_, _, file)| file).collect()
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
        let text_hash = hash_bytes(text.as_bytes());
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
    let paper_id = match request.paper_id {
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
                "UPDATE papers SET title = ?2, role = ?3, current_revision_id = ?4, updated_at = ?5, document_type = ?6 WHERE id = ?1",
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
    transaction.execute("INSERT INTO papers (id, workspace_id, title, role, created_at, updated_at, document_type) VALUES (?1, ?2, ?3, ?4, ?5, ?5, ?6) ON CONFLICT(id) DO UPDATE SET title = excluded.title, role = excluded.role, updated_at = excluded.updated_at, document_type = excluded.document_type WHERE workspace_id = excluded.workspace_id", params![paper_id, request.workspace_id, title, role, timestamp, document_type]).map_err(|error| WorkbenchError::storage("Failed to create or update paper", error))?;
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
pub(super) fn read_stored_text(path: &Path, what: &str) -> WorkbenchResult<String> {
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
pub(super) struct StoredTextSpan {
    pub start: usize,
    pub end: usize,
    pub text: String,
}

/// Read at most `requested` bytes of a stored text blob from `start`, clamped
/// to its length. The blob is opened without following a link and refused
/// above the text limit, like [`read_stored_text`]. `start` must be a UTF-8
/// boundary (otherwise `boundary_error`); the end moves back to one. Only the
/// window is checked as UTF-8: Pipeline writes these blobs from strings.
pub(super) fn read_stored_text_span(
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

#[cfg(test)]
mod span_tests;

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
        let mut excerpt_start = line_start.max(start.saturating_sub(160));
        while !text.is_char_boundary(excerpt_start) {
            excerpt_start += 1;
        }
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
