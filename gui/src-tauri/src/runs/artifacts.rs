//! Reading and opening the files of a run. A path must stay inside the run's
//! folder, and a file that other runs share opens as a private copy.

use super::{
    detect_kind, load_manifest, read_at_most, runs_dir, validate_run_id, ArtifactContent,
    PdfArtifactPage, PrefetchedPdfArtifactPage, MAX_DOCUMENT_BUNDLE_BYTES, MAX_IMAGE_BYTES,
    MAX_TEXT_BYTES,
};
use std::fs;
use std::path::{Path, PathBuf};

fn resolve_artifact_path(run_id: &str, rel_path: &str) -> Result<PathBuf, String> {
    validate_run_id(run_id)?;
    if rel_path.is_empty()
        || Path::new(rel_path).is_absolute()
        || rel_path.split(['/', '\\']).any(|part| part == "..")
    {
        return Err("Invalid artifact path".into());
    }
    let run_dir = runs_dir()?
        .join(run_id)
        .canonicalize()
        .map_err(|_| "Run not found".to_string())?;
    let path = run_dir
        .join(rel_path)
        .canonicalize()
        .map_err(|_| "Artifact not found".to_string())?;
    if !path.starts_with(&run_dir) {
        return Err("Invalid artifact path".into());
    }
    Ok(path)
}

/// One retained artifact behind a stream token. Each request repeats the
/// run-directory containment check, so a later swap cannot widen the token.
struct ArtifactSource {
    run_id: String,
    rel_path: String,
}
impl crate::file_stream::FileSource for ArtifactSource {
    fn open(&self) -> Result<Option<crate::file_stream::OpenedSource>, String> {
        let Ok(path) = resolve_artifact_path(&self.run_id, &self.rel_path) else {
            return Ok(None);
        };
        let file = crate::safety::open_regular_file(&path).map_err(|e| e.to_string())?;
        let metadata = file.metadata().map_err(|e| e.to_string())?;
        let modified = metadata
            .modified()
            .ok()
            .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
            .map_or(0, |time| time.as_millis());
        Ok(Some(crate::file_stream::OpenedSource {
            stamp: format!("{}:{modified}", metadata.len()),
            size: metadata.len(),
            file,
        }))
    }
}
/// Authorize a retained PDF or image for the file viewers. Unlike `read_artifact`,
/// this checks the manifest here, because a token outlives the frontend's list.
pub fn open_artifact_stream(run_id: &str, rel_path: &str) -> Result<String, String> {
    let manifest = load_manifest(run_id)?;
    if !manifest.artifacts.iter().any(|a| a.rel_path == rel_path) {
        return Err("File is not in the retained artifact manifest".into());
    }
    let extension = Path::new(rel_path)
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    let mime = match extension.as_str() {
        "pdf" => "application/pdf",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "svg" => "image/svg+xml",
        _ => return Err("This artifact type is not streamed".into()),
    };
    let source = ArtifactSource {
        run_id: run_id.to_string(),
        rel_path: rel_path.to_string(),
    };
    use crate::file_stream::FileSource as _;
    let opened = source.open()?.ok_or("Artifact not found")?;
    crate::file_stream::issue(
        std::sync::Arc::new(source),
        mime,
        opened.stamp,
        opened.size,
        crate::file_stream::Presentation::Bytes,
    )
}

/// Where a run file keeps its bytes: itself, a compressed copy, or the PDF a
/// removed page image is rendered from.
fn locate_artifact(run_id: &str, rel_path: &str) -> Result<super::stored::StoredFile, String> {
    validate_run_id(run_id)?;
    if rel_path.is_empty()
        || Path::new(rel_path).is_absolute()
        || rel_path.split(['/', '\\']).any(|part| part == "..")
    {
        return Err("Invalid artifact path".into());
    }
    let run_dir = runs_dir()?
        .join(run_id)
        .canonicalize()
        .map_err(|_| "Run not found".to_string())?;
    super::stored::locate(&run_dir, rel_path).ok_or_else(|| {
        if rel_path == "report.md" && run_dir.join("report.json").exists() {
            "The Markdown report is missing. Refresh History after all Reviews finish to retry recovery. If the saved report cannot be read, restore the run from a backup.".to_string()
        } else {
            "Artifact not found".to_string()
        }
    })
}

/// The file on disk behind an artifact, for revealing it in the file manager.
/// A compressed file is its `.gz`, and a removed page image is its PDF.
pub fn stored_artifact_path(run_id: &str, rel_path: &str) -> Result<PathBuf, String> {
    locate_artifact(run_id, rel_path).map(|stored| stored.path().to_path_buf())
}

/// A file another app may open for an artifact. A compressed file, a removed
/// page image, or a file hard-linked into other runs is opened as a private
/// copy, so an app that saves in place cannot change any run.
pub fn openable_artifact_path(run_id: &str, rel_path: &str) -> Result<PathBuf, String> {
    use super::stored::StoredFile;
    let stored = locate_artifact(run_id, rel_path)?;
    if let StoredFile::Plain(path) = &stored {
        if super::stored::file_identity(path).is_none_or(|(_, links)| links <= 1) {
            return Ok(path.clone());
        }
    }
    let root = crate::storage::local_root()?.join("cache").join("opened");
    static SWEPT: std::sync::Once = std::sync::Once::new();
    SWEPT.call_once(|| {
        let now = std::time::SystemTime::now();
        sweep_opened_copies(&root, now);
        // Earlier releases left one temp folder per open.
        sweep_legacy_opened_copies(&std::env::temp_dir(), now);
    });
    let expected = super::load_manifest(run_id).ok().and_then(|manifest| {
        manifest
            .artifacts
            .into_iter()
            .find(|entry| entry.rel_path == rel_path)
            .map(|entry| entry.bytes)
    });
    open_copy_in(&root, run_id, rel_path, &stored, expected)
}

/// Copies opened this long ago are removed when the app next opens one.
const OPENED_COPY_AGE: std::time::Duration = std::time::Duration::from_secs(24 * 60 * 60);

/// The private copy of an artifact under `root`. Each artifact has one place
/// there, reused while it still holds the artifact's size, so opening the
/// same file again does not leave another copy.
fn open_copy_in(
    root: &Path,
    run_id: &str,
    rel_path: &str,
    stored: &super::stored::StoredFile,
    expected_bytes: Option<u64>,
) -> Result<PathBuf, String> {
    let name = Path::new(rel_path)
        .file_name()
        .ok_or("Artifact has no file name")?;
    let run_root = root.join(run_id);
    let mut copy = run_root
        .join(crate::sha256::short(rel_path.as_bytes()))
        .join(name);
    match fs::symlink_metadata(&copy) {
        Ok(metadata) if metadata.is_file() && Some(metadata.len()) == expected_bytes => {
            return Ok(copy);
        }
        Ok(_) => {
            // An app may still have the old copy open; then use a new place.
            clear_readonly(&copy);
            if fs::remove_file(&copy).is_err() {
                fs::create_dir_all(&run_root)
                    .map_err(|error| format!("Cannot prepare a copy to open: {error}"))?;
                let directory = tempfile::Builder::new()
                    .prefix("copy-")
                    .tempdir_in(&run_root)
                    .map_err(|error| format!("Cannot prepare a copy to open: {error}"))?
                    .keep();
                copy = directory.join(name);
            }
        }
        Err(_) => {}
    }
    super::stored::write_original(stored, &copy)?;
    if let Ok(metadata) = fs::metadata(&copy) {
        let mut permissions = metadata.permissions();
        permissions.set_readonly(true);
        let _ = fs::set_permissions(&copy, permissions);
    }
    Ok(copy)
}

/// Make a copy removable. It is removed or replaced at once, so the wider
/// write access this gives on Unix never lasts.
#[allow(clippy::permissions_set_readonly_false)]
fn clear_readonly(path: &Path) {
    if let Ok(metadata) = fs::symlink_metadata(path) {
        if metadata.is_file() {
            let mut permissions = metadata.permissions();
            permissions.set_readonly(false);
            let _ = fs::set_permissions(path, permissions);
        }
    }
}

fn is_older(path: &Path, now: std::time::SystemTime) -> bool {
    fs::symlink_metadata(path)
        .and_then(|metadata| metadata.modified())
        .is_ok_and(|modified| {
            now.duration_since(modified)
                .is_ok_and(|age| age >= OPENED_COPY_AGE)
        })
}

/// Remove a folder of opened copies, which are read-only.
fn remove_copy_folder(directory: &Path) {
    if let Ok(entries) = fs::read_dir(directory) {
        for entry in entries.flatten() {
            clear_readonly(&entry.path());
        }
    }
    let _ = fs::remove_dir_all(directory);
}

/// Remove copies opened a day or more ago, and run folders left empty.
fn sweep_opened_copies(root: &Path, now: std::time::SystemTime) {
    let Ok(runs) = fs::read_dir(root) else {
        return;
    };
    for run in runs.flatten() {
        let Ok(copies) = fs::read_dir(run.path()) else {
            continue;
        };
        for copy in copies.flatten() {
            if is_older(&copy.path(), now) {
                remove_copy_folder(&copy.path());
            }
        }
        let _ = fs::remove_dir(run.path());
    }
}

fn sweep_legacy_opened_copies(temp: &Path, now: std::time::SystemTime) {
    let Ok(entries) = fs::read_dir(temp) else {
        return;
    };
    for entry in entries.flatten() {
        let legacy = entry
            .file_name()
            .to_str()
            .is_some_and(|name| name.starts_with("pipeline-opened-"));
        if legacy
            && entry.file_type().is_ok_and(|kind| kind.is_dir())
            && is_older(&entry.path(), now)
        {
            remove_copy_folder(&entry.path());
        }
    }
}

#[cfg(test)]
mod opened_copy_tests {
    use super::*;
    use crate::runs::stored::StoredFile;

    #[test]
    fn opening_an_artifact_again_reuses_its_copy() {
        let temp = tempfile::tempdir().unwrap();
        let source = temp.path().join("data.csv");
        fs::write(&source, b"a,b\n1,2\n").unwrap();
        let stored = StoredFile::Plain(source.clone());
        let root = temp.path().join("opened");
        let first = open_copy_in(&root, "run_1", "source/data.csv", &stored, Some(8)).unwrap();
        let again = open_copy_in(&root, "run_1", "source/data.csv", &stored, Some(8)).unwrap();
        assert_eq!(first, again);
        assert_eq!(fs::read(&again).unwrap(), b"a,b\n1,2\n");
        assert!(fs::metadata(&again).unwrap().permissions().readonly());

        // A copy that no longer has the artifact's size is written again.
        clear_readonly(&first);
        fs::write(&first, b"edited").unwrap();
        let rewritten = open_copy_in(&root, "run_1", "source/data.csv", &stored, Some(8)).unwrap();
        assert_eq!(fs::read(&rewritten).unwrap(), b"a,b\n1,2\n");
        let run_root = root.join("run_1");
        assert_eq!(fs::read_dir(&run_root).unwrap().count(), 1);

        // Copies a day old are swept, with the run folder they leave empty.
        let later = std::time::SystemTime::now() + OPENED_COPY_AGE;
        sweep_opened_copies(&root, std::time::SystemTime::now());
        assert!(rewritten.is_file());
        sweep_opened_copies(&root, later);
        assert!(!run_root.exists());

        let legacy = temp.path().join("pipeline-opened-abc");
        fs::create_dir(&legacy).unwrap();
        fs::write(legacy.join("x.pdf"), b"x").unwrap();
        let mut permissions = fs::metadata(legacy.join("x.pdf")).unwrap().permissions();
        permissions.set_readonly(true);
        fs::set_permissions(legacy.join("x.pdf"), permissions).unwrap();
        sweep_legacy_opened_copies(temp.path(), std::time::SystemTime::now());
        assert!(legacy.exists());
        let later = std::time::SystemTime::now() + OPENED_COPY_AGE;
        sweep_legacy_opened_copies(temp.path(), later);
        assert!(!legacy.exists());
        assert!(source.is_file());
    }
}

/// Read an artifact for display. The single choke point for file bytes
/// reaching the webview: validates the path stays inside the run dir,
/// applies size caps, and never returns raw binary.
pub fn read_artifact(run_id: &str, rel_path: &str) -> Result<ArtifactContent, String> {
    read_artifact_with(run_id, rel_path, true)
}

/// [`read_artifact`], where `inline: false` leaves an image file's bytes out
/// of the reply because its viewer streams them. Images kept compressed or as
/// a page of the retained PDF cannot be streamed and are always inline.
pub fn read_artifact_with(
    run_id: &str,
    rel_path: &str,
    inline: bool,
) -> Result<ArtifactContent, String> {
    super::stored::read_found(
        locate_artifact(run_id, rel_path)?,
        || locate_artifact(run_id, rel_path).ok(),
        |stored| read_located_artifact(rel_path, stored.clone(), inline),
    )
}

fn read_located_artifact(
    rel_path: &str,
    stored: super::stored::StoredFile,
    inline: bool,
) -> Result<ArtifactContent, String> {
    let abs_path = crate::external_path::normalize_external_path(&stored.path().to_string_lossy());
    let super::stored::StoredFile::Plain(path) = stored else {
        return read_stored_artifact(rel_path, &stored, abs_path);
    };

    // Sniff a small head for kind detection of extensionless files.
    let (head, size) = {
        use std::io::Read as _;
        let mut buf = vec![0u8; 512];
        let mut f = crate::safety::open_regular_file(&path)
            .map_err(|e| format!("Cannot open artifact: {e}"))?;
        let size = f
            .metadata()
            .map_err(|e| format!("Cannot stat artifact: {e}"))?
            .len();
        let n = f
            .read(&mut buf)
            .map_err(|e| format!("Cannot read artifact: {e}"))?;
        buf.truncate(n);
        (buf, size)
    };
    let kind = detect_kind(rel_path, &head);

    match kind {
        "image" => {
            if size > MAX_IMAGE_BYTES || !inline {
                return Ok(ArtifactContent {
                    kind: kind.into(),
                    bytes: size,
                    text: None,
                    base64: None,
                    truncated: false,
                    abs_path,
                });
            }
            let (bytes, grew_too_large) = read_at_most(&path, MAX_IMAGE_BYTES as usize)?;
            if grew_too_large {
                return Ok(ArtifactContent {
                    kind: kind.into(),
                    bytes: size,
                    text: None,
                    base64: None,
                    truncated: false,
                    abs_path,
                });
            }
            use base64::Engine as _;
            Ok(ArtifactContent {
                kind: kind.into(),
                bytes: size,
                text: None,
                base64: Some(base64::engine::general_purpose::STANDARD.encode(&bytes)),
                truncated: false,
                abs_path,
            })
        }
        "binary" | "executable" | "pdf" => Ok(ArtifactContent {
            kind: kind.into(),
            bytes: size,
            text: None,
            base64: None,
            truncated: false,
            abs_path,
        }),
        _ => {
            let limit = if rel_path == "context/document_bundle.json" {
                MAX_DOCUMENT_BUNDLE_BYTES
            } else {
                MAX_TEXT_BYTES
            };
            let (bytes, truncated) = read_at_most(&path, limit)?;
            Ok(ArtifactContent {
                kind: kind.into(),
                bytes: size,
                text: Some(String::from_utf8_lossy(&bytes).into_owned()),
                base64: None,
                truncated,
                abs_path,
            })
        }
    }
}

/// [`read_artifact`] for a compressed file or a removed page image. These are
/// always named by type, so the name alone picks the viewer.
fn read_stored_artifact(
    rel_path: &str,
    stored: &super::stored::StoredFile,
    abs_path: String,
) -> Result<ArtifactContent, String> {
    let kind = detect_kind(rel_path, &[]);
    let metadata_only = |bytes: u64| ArtifactContent {
        kind: kind.into(),
        bytes,
        text: None,
        base64: None,
        truncated: false,
        abs_path: abs_path.clone(),
    };
    match kind {
        "image" => {
            let (bytes, too_large) = stored.read_at_most(MAX_IMAGE_BYTES as usize)?;
            if too_large {
                return Ok(metadata_only(
                    stored.logical_len()?.unwrap_or(MAX_IMAGE_BYTES),
                ));
            }
            use base64::Engine as _;
            Ok(ArtifactContent {
                kind: kind.into(),
                bytes: bytes.len() as u64,
                text: None,
                base64: Some(base64::engine::general_purpose::STANDARD.encode(&bytes)),
                truncated: false,
                abs_path,
            })
        }
        "binary" | "executable" | "pdf" => Ok(metadata_only(stored.logical_len()?.unwrap_or(0))),
        _ => {
            let limit = if rel_path == "context/document_bundle.json" {
                MAX_DOCUMENT_BUNDLE_BYTES
            } else {
                MAX_TEXT_BYTES
            };
            let (bytes, truncated) = stored.read_at_most(limit)?;
            let size = stored.logical_len()?.unwrap_or(bytes.len() as u64);
            Ok(ArtifactContent {
                kind: kind.into(),
                bytes: size,
                text: Some(String::from_utf8_lossy(&bytes).into_owned()),
                base64: None,
                truncated,
                abs_path,
            })
        }
    }
}

/// Full PDF bytes, checked against the retained artifact identity.
pub fn read_pdf_artifact_bytes(run_id: &str, rel_path: &str) -> Result<String, String> {
    let bytes = read_pdf_artifact_raw(run_id, rel_path)?;
    use base64::Engine as _;
    Ok(base64::engine::general_purpose::STANDARD.encode(bytes))
}

/// The same checked PDF bytes, unencoded, for a raw IPC response.
pub fn read_pdf_artifact_raw(run_id: &str, rel_path: &str) -> Result<Vec<u8>, String> {
    let manifest = load_manifest(run_id)?;
    let entry = manifest
        .artifacts
        .iter()
        .find(|entry| entry.rel_path == rel_path)
        .ok_or("PDF is not in this run's artifact manifest")?;
    if detect_kind(rel_path, &[]) != "pdf" {
        return Err("This artifact is not a PDF".into());
    }
    let (bytes, truncated) =
        read_at_most(&resolve_artifact_path(run_id, rel_path)?, 32 * 1024 * 1024)?;
    if truncated {
        return Err("PDF exceeds the 32 MiB interactive viewer limit; use page previews".into());
    }
    verify_pdf_identity(&bytes, &entry.sha256)?;
    Ok(bytes)
}

fn verify_pdf_identity(bytes: &[u8], identity: &str) -> Result<(), String> {
    let digest = crate::sha256::hex(bytes);
    let expected = match identity.len() {
        16 => &digest[..16],
        64 => &digest,
        _ => "",
    };
    if expected.is_empty() || expected != identity {
        return Err("PDF bytes no longer match the retained artifact".into());
    }
    Ok(())
}

/// Render one page of a PDF artifact through the same bundled Poppler path
/// used for document-page previews. The source path remains run-scoped and
/// only the bounded JPEG result crosses the IPC boundary.
pub fn read_pdf_artifact_page(
    run_id: &str,
    rel_path: &str,
    page: u32,
) -> Result<PdfArtifactPage, String> {
    let path = resolve_artifact_path(run_id, rel_path)?;
    if detect_kind(rel_path, &[]) != "pdf" {
        return Err("This artifact is not a PDF".to_string());
    }
    // Reopen with the shared no-follow guard before handing the canonical path
    // to Poppler. This also rejects directories and other special files.
    crate::safety::open_regular_file(&path)
        .map_err(|error| format!("Cannot open PDF artifact: {error}"))?;
    let temp = tempfile::Builder::new()
        .prefix("pipeline-pdf-preview-")
        .tempdir()
        .map_err(|error| format!("Could not create PDF preview directory: {error}"))?;
    let rendered = crate::pipeline::extract::render_pdf_page_span(
        &path,
        temp.path(),
        page,
        crate::pipeline::extract::PreviewSpan::WithNext,
        None,
    )?;
    use base64::Engine as _;
    let encode_page = |name: &str| -> Result<String, String> {
        let rendered_path = temp.path().join(name);
        let (bytes, grew_too_large) = read_at_most(&rendered_path, MAX_IMAGE_BYTES as usize)?;
        if grew_too_large {
            return Err(format!(
                "Rendered PDF page exceeds the {} MB inline preview limit",
                MAX_IMAGE_BYTES / 1_000_000
            ));
        }
        Ok(base64::engine::general_purpose::STANDARD.encode(bytes))
    };
    let base64 = encode_page(&rendered.name)?;
    // A look-ahead failure must not make the requested page unreadable. The
    // frontend simply falls back to a normal request for the next page.
    let prefetched_next = rendered.next_name.as_deref().and_then(|name| {
        encode_page(name)
            .ok()
            .zip(page.checked_add(1))
            .map(|(base64, next_page)| PrefetchedPdfArtifactPage {
                page: next_page,
                has_previous: true,
                has_next: rendered.next_has_next,
                base64,
            })
    });
    Ok(PdfArtifactPage {
        page,
        has_previous: page > 1,
        has_next: rendered.has_next,
        base64,
        prefetched_next,
    })
}

/// Read one image from a completed run's compact page index. Only the selected
/// page reaches the webview; the other page files are never opened.
pub fn read_page_artifact(run_id: &str, page: u32) -> Result<ArtifactContent, String> {
    let manifest = load_manifest(run_id)?;
    let index = manifest
        .page_artifacts
        .ok_or_else(|| "This run does not have a compact page index".to_string())?;
    let rel_path = index.rel_path(page)?;
    read_artifact(run_id, &rel_path)
}

#[cfg(test)]
mod viewer_tests {
    use super::super::RunWriter;
    use super::*;

    #[test]
    fn a_streamed_image_read_returns_metadata_without_bytes() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("figure.png");
        let png = b"\x89PNG\r\n\x1a\nfixture";
        fs::write(&path, png).unwrap();
        let plain = || super::super::stored::StoredFile::Plain(path.clone());

        let inline = read_located_artifact("artifacts/figure.png", plain(), true).unwrap();
        use base64::Engine as _;
        assert_eq!(
            inline.base64.as_deref(),
            Some(
                base64::engine::general_purpose::STANDARD
                    .encode(png)
                    .as_str()
            )
        );

        let streamed = read_located_artifact("artifacts/figure.png", plain(), false).unwrap();
        assert_eq!(streamed.kind, "image");
        assert_eq!(streamed.bytes, png.len() as u64);
        assert_eq!(streamed.base64, None);
        assert_eq!(streamed.text, None);
        assert!(!streamed.truncated);
        assert_eq!(streamed.abs_path, inline.abs_path);

        // Only images change: text is inline either way.
        let notes = root.path().join("notes.md");
        fs::write(&notes, "# Notes").unwrap();
        let text = read_located_artifact(
            "notes.md",
            super::super::stored::StoredFile::Plain(notes),
            false,
        )
        .unwrap();
        assert_eq!(text.text.as_deref(), Some("# Notes"));
    }
    #[test]
    fn pdf_viewer_accepts_the_manifest_digest_and_rejects_changed_bytes() {
        let root = tempfile::tempdir().unwrap();
        let mut run = RunWriter::create_in(root.path(), "pdf-viewer-test").unwrap();
        let bytes = b"%PDF-1.4 test fixture";
        run.add_bytes("artifacts/paper.pdf", "Paper", "product", bytes)
            .unwrap();
        let identity = &run.current_manifest().artifacts[0].sha256;
        assert_eq!(identity.len(), 16);
        assert!(verify_pdf_identity(bytes, identity).is_ok());
        assert!(verify_pdf_identity(b"changed", identity).is_err());
        assert!(verify_pdf_identity(bytes, "").is_err());
    }
}
