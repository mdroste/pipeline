//! Chooses how a file or folder is read, from its kind and the chosen method.
use super::{
    ext_eq, extract_docx, extract_latex, extract_llm, extract_paddle_full, extract_pdf_native,
    extract_pptx, extraction_log, find_docx_in_dir, find_pdf_in_dir, select_main_tex, staged,
    ExtractionResult, LLM_EXTRACTION_CONCURRENCY,
};
use std::path::{Path, PathBuf};

/// Extract text from a paper file or directory.
/// When `app` is provided and the pdf_extractor setting is "llm", uses the
/// configured LLM provider to read and extract the PDF to Markdown.
pub async fn extract(
    app: &crate::emit::EventBus,
    paper_path: &str,
    extraction_cfg: &crate::pipeline_config::ExtractionConfig,
) -> Result<ExtractionResult, String> {
    let path = PathBuf::from(paper_path);

    if !path.exists() {
        return Err(format!("File not found: {paper_path}"));
    }

    // Resolve the effective extraction method: profile override beats global.
    // An explicit profile "auto" or empty string inherits the global policy;
    // global "auto" selects an installed Full Parser, then LLM otherwise.
    let settings = crate::review_run::settings::load();
    let cfg_method = extraction_cfg.method.trim();
    let configured_method = if cfg_method.is_empty() || cfg_method == "auto" {
        settings.pdf_extractor.as_str()
    } else {
        cfg_method
    };
    let effective_method = crate::engines::resolve_pdf_extractor(configured_method).to_string();
    // Find the main LaTeX file once, off the async workers: a captured
    // project's search reads and parses its whole source map.
    // A folder that could mean several documents fails rather than falling
    // through to a PDF beside it.
    let main_tex = if path.is_dir() {
        let directory = path.clone();
        crate::run_scope::spawn_blocking(move || select_main_tex(&directory))
            .await
            .map_err(|error| format!("LaTeX project search failed: {error}"))?
            .chosen()?
    } else {
        None
    };
    if let Some(choice) = &main_tex {
        extraction_log(app, choice.note());
    }
    if ext_eq(&path, "pdf") || (path.is_dir() && main_tex.is_none()) {
        let source = if cfg_method.is_empty() || cfg_method == "auto" {
            "global setting"
        } else {
            "profile override"
        };
        extraction_log(
            app,
            format!("PDF extractor resolved to {effective_method} ({source})"),
        );
    }
    // All providers can extract PDFs now: direct APIs get the PDF attached
    // to the request, CLIs read it with their multimodal Read tool.
    let use_llm = effective_method == "llm";
    let use_paddle_full = effective_method == "paddleocr-vl-full";

    if use_paddle_full {
        let pdf_path = if path.is_dir() {
            if main_tex.is_some() {
                None
            } else {
                find_pdf_in_dir(&path)
            }
        } else if ext_eq(&path, "pdf") {
            Some(path.clone())
        } else {
            None
        };
        if let Some(pdf) = pdf_path {
            // The sidecar's bounded subprocess runner owns the wall-clock
            // timeout. Avoid dropping its blocking task one instant earlier
            // than its process-tree cleanup.
            let automatic = configured_method == "auto";
            return extract_paddle_full(app, &pdf, &settings, automatic).await;
        }
    }

    // For LLM PDF extraction, identify the PDF path and run async
    if use_llm {
        let pdf_path = if path.is_dir() {
            // Check for LaTeX first — always prefer native extraction
            if main_tex.is_some() {
                None // will fall through to blocking LaTeX extraction
            } else {
                find_pdf_in_dir(&path)
            }
        } else if ext_eq(&path, "pdf") {
            Some(path.clone())
        } else {
            None // .tex or other — fall through to blocking extraction
        };

        if let Some(pdf) = pdf_path {
            // The whole document shares one deadline, so its calls' slots are
            // taken before it starts: waiting for other calls costs no time.
            let _slots = crate::cancellation::await_or_cancel(
                crate::model_calls::take(LLM_EXTRACTION_CONCURRENCY as u32),
                None,
            )
            .await?;
            let deadline = tokio::time::Instant::now()
                + std::time::Duration::from_secs(settings.pdf_extraction_timeout_secs);
            return tokio::time::timeout_at(deadline, extract_llm(app, &pdf, deadline))
                .await
                .map_err(|_| {
                    format!(
                        "LLM PDF extraction exceeded the {} second document budget",
                        settings.pdf_extraction_timeout_secs
                    )
                })?;
        }
    }

    let blocking_method = effective_method.clone();
    let native_app = app.clone();

    // Non-LLM paths: run blocking I/O on a separate thread
    let native_result = crate::run_scope::spawn_blocking(move || {
        if path.is_dir() {
            if let Some(choice) = main_tex {
                let tex_path = choice.main.clone();
                // Must be canonical: extract_latex compares it against canonicalized
                // include paths via starts_with. A non-canonical root silently defeats
                // the path-traversal check.
                let root_dir = path.canonicalize().map_err(|e| {
                    format!(
                        "Failed to canonicalize project dir {}: {e}",
                        crate::external_path::display_path(&path)
                    )
                })?;
                // The report names the file it reviewed.
                let mut warnings = vec![choice.note()];
                warnings.extend(staged::notes(&root_dir));
                let text = extract_latex(&tex_path, &root_dir, &mut warnings)?;
                if text.trim().is_empty() {
                    return Err("LaTeX extraction produced empty output".to_string());
                }
                let hash = crate::sha256::short(text.as_bytes());
                return Ok(ExtractionResult {
                    text,
                    method: "latex".to_string(),
                    source_path: tex_path.to_string_lossy().to_string(),
                    paper_hash: hash,
                    quality_notes: warnings,
                });
            }

            if let Some(pdf) = find_pdf_in_dir(&path) {
                return extract_pdf_native(&native_app, &pdf, &blocking_method);
            }

            if let Some(docx) = find_docx_in_dir(&path) {
                return extract_docx(&docx);
            }

            return Err(format!(
                "No .tex, .pdf, or .docx files found in {}",
                crate::external_path::display_path(&path)
            ));
        }

        if ext_eq(&path, "tex") {
            // Must be canonical: extract_latex compares it against canonicalized
            // include paths via starts_with. A non-canonical root silently defeats
            // the path-traversal check.
            let parent = path.parent().unwrap_or(Path::new("."));
            let root_dir = parent.canonicalize().map_err(|e| {
                format!(
                    "Failed to canonicalize parent dir {}: {e}",
                    crate::external_path::display_path(parent)
                )
            })?;
            let mut warnings = Vec::new();
            let text = extract_latex(&path, &root_dir, &mut warnings)?;
            if text.trim().is_empty() {
                return Err("LaTeX extraction produced empty output".to_string());
            }
            let hash = crate::sha256::short(text.as_bytes());
            Ok(ExtractionResult {
                text,
                method: "latex".to_string(),
                source_path: path.to_string_lossy().to_string(),
                paper_hash: hash,
                quality_notes: warnings,
            })
        } else if ext_eq(&path, "pdf") {
            extract_pdf_native(&native_app, &path, &blocking_method)
        } else if ["md", "markdown", "txt"]
            .iter()
            .any(|ext| ext_eq(&path, ext))
        {
            read_text_document(&path)
        } else if ext_eq(&path, "pptx") {
            extract_pptx(&path)
        } else if ext_eq(&path, "docx") {
            extract_docx(&path)
        } else {
            let ext = path
                .extension()
                .and_then(|e| e.to_str())
                .unwrap_or("(none)");
            Err(format!("Unsupported file type: .{ext}"))
        }
    })
    .await
    .map_err(|e| format!("Extraction task failed: {e}"))?;

    native_result
}

/// Plain text documents and standalone code or data files share the same
/// size and encoding checks. The caller selects the accepted extensions.
pub(crate) fn read_text_document(path: &Path) -> Result<ExtractionResult, String> {
    use std::io::Read as _;
    let file = crate::safety::open_regular_file(path)?;
    let mut bytes = Vec::new();
    file.take(crate::safety::MAX_RUNTIME_CONTEXT_BYTES as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| format!("Cannot read document: {e}"))?;
    if bytes.len() > crate::safety::MAX_RUNTIME_CONTEXT_BYTES {
        return Err("Text document exceeds the 8 MiB extraction limit".into());
    }
    let hash = crate::sha256::short(&bytes);
    let text = String::from_utf8(bytes).map_err(|e| format!("Text document must be UTF-8: {e}"))?;
    if text.trim().is_empty() || text.contains('\0') {
        return Err("Text document is empty or contains binary NUL bytes".into());
    }
    Ok(ExtractionResult {
        text,
        method: "text".into(),
        source_path: path.to_string_lossy().into_owned(),
        paper_hash: hash,
        quality_notes: vec![],
    })
}
