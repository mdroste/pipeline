//! Reads a paper the researcher chose: its text, or a LaTeX project's files in
//! reading order.
use super::{
    copy_immutable, hash_file, new_id, Staged, Store, WorkbenchError, WorkbenchResult,
    MAX_IMPORT_BYTES, MAX_TEXT_BYTES,
};
use serde_json::{json, Value};
use std::fs;
use std::path::{Path, PathBuf};

pub(in crate::workbench::research) fn extension_kind(path: &Path) -> WorkbenchResult<&'static str> {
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

pub(in crate::workbench::research) fn extract_import_text(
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

pub(super) struct CapturedPaperInput {
    pub(super) kind: String,
    pub(super) content_hash: String,
    pub(super) size: u64,
    pub(super) storage_reference: PathBuf,
    pub(super) entrypoint: String,
    pub(super) text: Option<String>,
    pub(super) extraction: Value,
    pub(super) manifest: Value,
}

pub(super) fn capture_paper_input(
    store: &Store,
    requested: &str,
) -> WorkbenchResult<CapturedPaperInput> {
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
    let mut identity = crate::sha256::Hasher::new();
    for (relative, _, hash, size) in &files {
        identity.update(relative.to_string_lossy().as_bytes());
        identity.update([0]);
        identity.update(hash.as_bytes());
        identity.update(size.to_le_bytes());
    }
    let content_hash = identity.hex();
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
