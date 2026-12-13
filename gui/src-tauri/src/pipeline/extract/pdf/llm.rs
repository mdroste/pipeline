//! Chunked LLM PDF transcription, verification, and targeted repair.

use super::super::core::{extraction_log, read_utf8_capped, stage_hashed_pdf};
use super::super::document::scan_math_quality;
use super::super::structured::atomic_write_cache;
use super::cache::llm_extraction_cache_path;
use super::native::pdftotext_page_baseline;
use super::page_quality::{
    find_suspect_pages, group_into_ranges, llm_initial_ranges, parse_page_sections,
    rebuild_from_sections, split_ranges,
};
use super::range_calls::{run_ranges, RangeBudget};
use crate::models::ExtractionResult;
use std::path::{Path, PathBuf};

/// Max output tokens for extraction calls on direct-API paths. Analysis
/// steps keep the smaller default; transcribing a whole paper needs more.
pub(in crate::pipeline::extract) const EXTRACTION_MAX_OUTPUT_TOKENS: u32 = 32_768;

/// Bound individual LLM transcription calls so the response cap cannot
/// silently cut off a long economics paper. Two ranges run concurrently;
/// the document-level timeout remains the hard cost/latency ceiling.
pub(in crate::pipeline::extract) const LLM_CHUNK_MAX_PAGES: usize = 8;
pub(in crate::pipeline::extract) const LLM_CHUNK_TARGET_BASELINE_CHARS: usize = 50_000;
pub(in crate::pipeline::extract) const LLM_EXTRACTION_CONCURRENCY: usize = 2;

/// Cloud API connections attach the PDF to the request. Subscription and
/// local connections read it through the Read tool.
pub(in crate::pipeline::extract) fn provider_uses_direct_api(
    settings: &crate::settings::Settings,
) -> bool {
    crate::connections::ConnectionId::for_review(&settings.preferred_provider, settings)
        .ok()
        .and_then(|connection| connection.api())
        .is_some_and(|provider| provider != crate::connections::ApiProvider::Local)
}

/// The shared requirements block for extraction and repair prompts.
pub(in crate::pipeline::extract) fn extraction_requirements() -> &'static str {
    "- Start each page's content with the marker <!-- PAGE n --> (1-based page number)\n\
     - Reproduce ALL text content, including abstract, all sections, footnotes, references, and appendices\n\
     - Preserve spelling, wording, and typographical errors verbatim; do not silently correct the paper\n\
     - Preserve mathematical notation using LaTeX syntax (inline $...$ and display $$...$$)\n\
     - Format tables using markdown table syntax\n\
     - Note figure/table captions and their numbers\n\
     - Preserve section numbering and hierarchy\n\
     - Drop running headers, footers, and page numbers unless they are the only text on the page\n\
     - For a page with no text, return its page marker alone\n\
     - Do not summarize or skip any content — output the complete text\n\
     - Do not add commentary, analysis, or annotations — just the extracted text"
}

/// How the prompt tells the model where the document is, depending on
/// whether it will be attached to the request or read via the Read tool.
pub(in crate::pipeline::extract) fn source_line(attach: bool, prompt_path: &str) -> String {
    if attach {
        "The document is attached to this message as a PDF.".to_string()
    } else {
        format!("Read the PDF file at {prompt_path}.")
    }
}

/// `source` parsed at most once per `run_llm_ranges` call and shared by its
/// range calls, each of which splits its own copy. Holds None when the file
/// isn't a readable PDF.
type ParsedSource = std::sync::Arc<std::sync::OnceLock<Option<lopdf::Document>>>;

/// A PDF holding only pages `start..=end` of `source`, written beside it, so
/// a direct-API call sends the pages it transcribes rather than the whole
/// document. None when the file can't be split (for example, encrypted);
/// the caller then attaches the whole PDF.
#[cfg(test)]
fn page_excerpt(source: &Path, start: u32, end: u32) -> Option<tempfile::TempPath> {
    page_excerpt_from(source, &ParsedSource::default(), start, end)
}

/// `page_excerpt`, splitting a copy of `parsed`, which is filled from
/// `source` on first use. A copy equals a fresh parse of the same file.
fn page_excerpt_from(
    source: &Path,
    parsed: &ParsedSource,
    start: u32,
    end: u32,
) -> Option<tempfile::TempPath> {
    let mut document = parsed
        .get_or_init(|| lopdf::Document::load(source).ok())
        .clone()?;
    if document.is_encrypted() {
        return None;
    }
    let pages = document.get_pages();
    if !(start..=end).all(|page| pages.contains_key(&page)) {
        return None;
    }
    let outside = pages
        .keys()
        .copied()
        .filter(|page| !(start..=end).contains(page))
        .collect::<Vec<_>>();
    document.delete_pages(&outside);
    document.prune_objects();
    document.compress();
    let file = tempfile::Builder::new()
        .prefix(&format!("pages_{start}_{end}_"))
        .suffix(".pdf")
        .tempfile_in(source.parent()?)
        .ok()?;
    let path = file.into_temp_path();
    document.save(&path).ok()?;
    let written = lopdf::Document::load(&path).ok()?.get_pages().len();
    (written == (end - start + 1) as usize).then_some(path)
}

/// Request one bounded, explicit page range. Every requested page marker is
/// mandatory, including blank/figure-only pages, because page completeness is
/// a contract rather than a best-effort quality note.
#[allow(clippy::too_many_arguments)]
pub(in crate::pipeline::extract) async fn request_llm_pages(
    app: crate::emit::EventBus,
    path: PathBuf,
    prompt_path: String,
    start: u32,
    end: u32,
    attach: bool,
    timeout_secs: u64,
    read_dirs: Vec<String>,
    settings: std::sync::Arc<crate::settings::Settings>,
    parsed: ParsedSource,
) -> Result<std::collections::BTreeMap<u32, String>, String> {
    // Attach only this range's pages when the PDF can be split. The model
    // then numbers the excerpt's pages from 1, and they are mapped back.
    let excerpt = if attach && start > 0 && end >= start {
        let source = path.clone();
        crate::run_scope::spawn_blocking(move || page_excerpt_from(&source, &parsed, start, end))
            .await
            .ok()
            .flatten()
    } else {
        None
    };
    let offset = if excerpt.is_some() { start - 1 } else { 0 };
    let span = if start == end {
        format!("page {start}")
    } else {
        format!("pages {start} through {end}")
    };
    let instruction = match &excerpt {
        Some(_) => {
            let count = end - start + 1;
            format!(
                "The attached PDF is an excerpt holding {span} of the document as its pages 1 to {count}. \
                 Transcribe all {count} of its pages to well-formatted Markdown, numbering the page \
                 markers by the excerpt's own pages, 1 to {count}."
            )
        }
        None => format!(
            "{} Transcribe ONLY {span} to well-formatted Markdown.",
            source_line(attach, &prompt_path)
        ),
    };
    let prompt = format!(
        "{instruction}\n\nRequirements:\n{}\n\n{}",
        extraction_requirements(),
        crate::output::text_artifact_output_format(None, "Markdown transcription")
    );
    let label = format!("LLM PDF extraction (pages {start}-{end})");
    let mut request = crate::pipeline::call::OwnedRequest::new(
        &app,
        format!("extraction-pages-{start}-{end}"),
        label,
        prompt,
        timeout_secs,
    );
    if !attach {
        request.tools = vec!["Read".to_string()];
        request.read_dirs = read_dirs;
    }
    request.pdf_attachment = attach.then(|| {
        excerpt
            .as_ref()
            .map(|excerpt| excerpt.to_path_buf())
            .unwrap_or(path)
    });
    request.max_output_tokens = Some(EXTRACTION_MAX_OUTPUT_TOKENS);
    request.output_schema = Some(crate::output::text_artifact_schema());
    // Extraction runs on the default (review) model, at its thinking level.
    let effort = settings.model_effort(&settings.preferred_provider);
    request.effort = (!effort.trim().is_empty()).then(|| effort.to_string());
    request.settings = settings;
    let raw = crate::pipeline::call::execute_text(request).await?;
    drop(excerpt);
    let text = crate::output::extract_text_artifact(&raw)?;
    let (_, sections) = parse_page_sections(&text)
        .ok_or_else(|| format!("LLM response for pages {start}-{end} contained no page markers"))?;
    let sections = sections
        .into_iter()
        .map(|(page, content)| (page + offset, content))
        .collect::<std::collections::BTreeMap<_, _>>();
    let missing: Vec<u32> = (start..=end)
        .filter(|page| !sections.contains_key(page))
        .collect();
    if !missing.is_empty() {
        return Err(format!(
            "LLM response for pages {start}-{end} omitted page marker(s): {}",
            missing
                .iter()
                .map(u32::to_string)
                .collect::<Vec<_>>()
                .join(", ")
        ));
    }
    Ok(sections
        .into_iter()
        .filter(|(page, _)| *page >= start && *page <= end)
        .collect())
}

/// Run the chunked extraction calls. A failed range does not abort the pass:
/// its error is collected and its pages stay absent from the returned map,
/// which makes them suspects for the caller's targeted retry. Only
/// cancellation aborts outright.
#[allow(clippy::too_many_arguments)]
pub(super) async fn run_llm_ranges(
    app: &crate::emit::EventBus,
    path: &Path,
    prompt_path: &str,
    ranges: &[(u32, u32)],
    attach: bool,
    budget: RangeBudget,
    read_dirs: &[String],
    settings: std::sync::Arc<crate::settings::Settings>,
) -> Result<(std::collections::BTreeMap<u32, String>, Vec<String>), String> {
    // Parsed on the first range that splits the PDF, then dropped on return.
    let parsed = ParsedSource::default();
    run_ranges(app, ranges, budget, |start, end, timeout| {
        request_llm_pages(
            app.clone(),
            path.to_path_buf(),
            prompt_path.to_string(),
            start,
            end,
            attach,
            timeout,
            read_dirs.to_vec(),
            settings.clone(),
            parsed.clone(),
        )
    })
    .await
}

/// Extract from a PDF using an LLM (Claude, Codex, or Antigravity).
///
/// Direct-API providers get the PDF attached to the request; CLI providers
/// read it with their multimodal Read tool. The output is verified against
/// a local per-page text-layer map. Calls are proactively chunked, suspicious
/// pages are retried in smaller ranges, and any remaining gap fails before
/// orientation.
pub(in crate::pipeline::extract) async fn extract_llm(
    app: &crate::emit::EventBus,
    path: &Path,
    deadline: tokio::time::Instant,
) -> Result<ExtractionResult, String> {
    let path_str = path
        .to_str()
        .ok_or_else(|| format!("Path contains invalid UTF-8: {}", path.display()))?;
    let original_source_path = path_str.to_string();

    let settings = crate::settings::load();
    let attach = provider_uses_direct_api(&settings);
    if settings.preferred_provider == "local" {
        return Err(
            "LLM PDF extraction is not supported by local OpenAI-compatible servers. \
             Use PaddleOCR-VL or pdftotext extraction instead."
                .to_string(),
        );
    }
    let settings = std::sync::Arc::new(settings);

    // Stage the PDF first: every helper child (pdftotext for the baseline,
    // provider CLIs) reads the private copy, never the original path. The
    // in-process copy is covered by the user's file-picker grant, while a
    // child reading the original can be silently denied on macOS (TCC).
    let provider_input = tempfile::Builder::new()
        .prefix("pipeline_pdf_provider_input_")
        .tempdir()
        .map_err(|error| format!("Failed to create private PDF input directory: {error}"))?;
    let source = path.to_path_buf();
    let input_root = provider_input.path().to_path_buf();
    let (staged_path, hash) =
        crate::run_scope::spawn_blocking(move || stage_hashed_pdf(&source, &input_root))
            .await
            .map_err(|error| format!("PDF staging task failed: {error}"))??;

    // Completeness baseline (poppler is bundled so this is normally
    // available; the error carries pdftotext's own diagnosis, e.g. an
    // encrypted PDF's "Incorrect password").
    let baseline = {
        let p = staged_path.clone();
        crate::run_scope::spawn_blocking(move || pdftotext_page_baseline(&p))
            .await
            .map_err(|error| format!("pdftotext baseline task failed: {error}"))?
    }
    .map_err(|error| {
        format!(
            "LLM extraction could not build the local page-completeness map ({error}); \
             refusing to run an unverified whole-document transcription"
        )
    })?;
    let cache_path = settings
        .reuse_pdf_extraction_cache
        .then(|| llm_extraction_cache_path(&hash, &settings))
        .flatten();
    if let Some(path) = &cache_path {
        if let Ok(cached) = read_utf8_capped(path, crate::pipeline::claude::MAX_STDOUT_BYTES) {
            if let Some((_, sections)) = parse_page_sections(&cached) {
                if find_suspect_pages(&sections, &baseline).is_empty() {
                    extraction_log(
                        app,
                        format!(
                            "LLM extraction: reused a verified cached transcription for {hash}"
                        ),
                    );
                    let mut quality_notes = scan_math_quality(&cached);
                    quality_notes.sort();
                    quality_notes.dedup();
                    return Ok(ExtractionResult {
                        text: cached,
                        method: "llm".to_string(),
                        source_path: original_source_path,
                        paper_hash: hash.to_string(),
                        quality_notes,
                    });
                }
            }
        }
    }

    // Anthropic and OpenAI cap PDF inputs at 100 pages per request, and the
    // attach path sends the whole file with every chunk call; base64 also
    // inflates the body by 4/3, so bound the raw size well under their 32 MB
    // request limit. Fail before the first model call with the actual
    // constraint instead of a raw provider HTTP error mid-run.
    if attach && matches!(settings.preferred_provider.as_str(), "claude" | "codex") {
        const MAX_ATTACH_PAGES: usize = 100;
        const MAX_ATTACH_RAW_BYTES: u64 = 24 * 1024 * 1024;
        let bytes = std::fs::metadata(&staged_path)
            .map(|meta| meta.len())
            .unwrap_or(0);
        if baseline.len() > MAX_ATTACH_PAGES || bytes > MAX_ATTACH_RAW_BYTES {
            return Err(format!(
                "This PDF ({} pages, {} MB) is over the direct-API attachment limits for LLM \
                 extraction ({MAX_ATTACH_PAGES} pages, {} MB). Use a CLI provider, or \
                 PaddleOCR-VL / pdftotext extraction instead.",
                baseline.len(),
                bytes / 1024 / 1024,
                MAX_ATTACH_RAW_BYTES / 1024 / 1024
            ));
        }
    }

    let prompt_path = staged_path.to_string_lossy().replace('\\', "/");
    // Direct APIs receive the selected PDF as an attachment and need no file
    // tool. CLI transports receive exactly one private read root.
    let read_dirs = (!attach)
        .then(|| provider_input.path().to_string_lossy().replace('\\', "/"))
        .into_iter()
        .collect::<Vec<_>>();

    let ranges = llm_initial_ranges(&baseline);
    extraction_log(
        app,
        format!(
            "LLM extraction: {} pages in {} bounded range(s), up to {} concurrent",
            baseline.len(),
            ranges.len(),
            LLM_EXTRACTION_CONCURRENCY
        ),
    );
    let (mut sections, mut range_errors) = run_llm_ranges(
        app,
        &staged_path,
        &prompt_path,
        &ranges,
        attach,
        RangeBudget::initial(deadline),
        &read_dirs,
        settings.clone(),
    )
    .await?;

    // Failed ranges left their pages out of `sections`, so they surface here
    // as suspects alongside implausibly short pages, and the targeted retry
    // pass re-requests both in smaller ranges.
    let suspects = find_suspect_pages(&sections, &baseline);
    if !suspects.is_empty() {
        let retry_ranges = split_ranges(&group_into_ranges(&suspects), 2);
        extraction_log(
            app,
            format!(
                "Extraction verification: retrying {} suspect page(s) in {} smaller range(s)",
                suspects.len(),
                retry_ranges.len()
            ),
        );
        let (retried, retry_errors) = run_llm_ranges(
            app,
            &staged_path,
            &prompt_path,
            &retry_ranges,
            attach,
            RangeBudget::remaining(deadline),
            &read_dirs,
            settings,
        )
        .await?;
        sections.extend(retried);
        range_errors.extend(retry_errors);
    }

    let still_suspect = find_suspect_pages(&sections, &baseline);
    if !still_suspect.is_empty() {
        let detail = range_errors
            .last()
            .map(|error| format!(" (last range error: {error})"))
            .unwrap_or_default();
        return Err(format!(
            "LLM extraction remained incomplete after targeted retry on page(s): {}{detail}",
            still_suspect
                .iter()
                .map(u32::to_string)
                .collect::<Vec<_>>()
                .join(", ")
        ));
    }
    let final_text = rebuild_from_sections("", &sections);
    let mut quality_notes = Vec::new();
    quality_notes.extend(scan_math_quality(&final_text));
    if let Some(path) = cache_path {
        if let Err(error) = atomic_write_cache(&path, final_text.as_bytes()) {
            extraction_log(
                app,
                format!("WARNING: could not save verified LLM extraction cache: {error}"),
            );
        }
    }

    Ok(ExtractionResult {
        text: final_text,
        method: "llm".to_string(),
        source_path: original_source_path,
        paper_hash: hash.to_string(),
        quality_notes,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::run_scope::fixtures::{hanging_provider, until_called};

    /// A PDF whose page n shows the text "Page n".
    fn numbered_pdf(pages: u32) -> Vec<u8> {
        use lopdf::{dictionary, Document, Object, Stream};
        let mut document = Document::with_version("1.5");
        let pages_id = document.new_object_id();
        let font = document.add_object(dictionary! {
            "Type" => "Font", "Subtype" => "Type1", "BaseFont" => "Helvetica",
        });
        let kids = (1..=pages)
            .map(|page| {
                let content = format!("BT /F1 18 Tf 72 720 Td (Page {page}) Tj ET");
                let contents =
                    document.add_object(Stream::new(dictionary! {}, content.into_bytes()));
                Object::Reference(document.add_object(dictionary! {
                    "Type" => "Page",
                    "Parent" => pages_id,
                    "MediaBox" => vec![0.into(), 0.into(), 612.into(), 792.into()],
                    "Contents" => contents,
                    "Resources" => dictionary! { "Font" => dictionary! { "F1" => font } },
                }))
            })
            .collect::<Vec<_>>();
        document.objects.insert(
            pages_id,
            Object::Dictionary(dictionary! {
                "Type" => "Pages", "Kids" => kids, "Count" => pages,
            }),
        );
        let catalog = document.add_object(dictionary! { "Type" => "Catalog", "Pages" => pages_id });
        document.trailer.set("Root", catalog);
        let mut bytes = Vec::new();
        document.save_to(&mut bytes).unwrap();
        bytes
    }

    #[test]
    fn a_range_call_attaches_only_its_own_pages() {
        let dir = tempfile::tempdir().unwrap();
        let source = dir.path().join("input.pdf");
        std::fs::write(&source, numbered_pdf(20)).unwrap();
        let excerpt = page_excerpt(&source, 9, 12).unwrap();
        let mut document = lopdf::Document::load(&excerpt).unwrap();
        document.decompress();
        let pages = document.get_pages();
        assert_eq!(pages.len(), 4);
        let first = document.get_page_content(pages[&1]);
        assert!(String::from_utf8_lossy(&first).contains("Page 9"));
        let last = document.get_page_content(pages[&4]);
        assert!(String::from_utf8_lossy(&last).contains("Page 12"));
        assert!(
            std::fs::metadata(&excerpt).unwrap().len() < std::fs::metadata(&source).unwrap().len()
        );
        // Ranges outside the document, and files that aren't PDFs, fall back
        // to attaching the whole file.
        assert!(page_excerpt(&source, 19, 21).is_none());
        std::fs::write(&source, b"not a pdf").unwrap();
        assert!(page_excerpt(&source, 1, 1).is_none());
        // The excerpt is removed when the call is done with it.
        let path = excerpt.to_path_buf();
        drop(excerpt);
        assert!(!path.exists());
    }

    #[test]
    fn ranges_split_copies_of_one_shared_parse() {
        let dir = tempfile::tempdir().unwrap();
        let source = dir.path().join("input.pdf");
        std::fs::write(&source, numbered_pdf(20)).unwrap();
        let parsed = ParsedSource::default();
        let read = |path: tempfile::TempPath| std::fs::read(&path).unwrap();
        for (start, end) in [(9, 12), (1, 8), (9, 12), (19, 21), (17, 20)] {
            let shared = page_excerpt_from(&source, &parsed, start, end).map(read);
            let fresh = page_excerpt(&source, start, end).map(read);
            assert_eq!(shared, fresh, "pages {start}-{end}");
        }
        // Later ranges split the first parse rather than reading the file again.
        std::fs::write(&source, b"not a pdf").unwrap();
        assert!(page_excerpt_from(&source, &parsed, 1, 1).is_some());
        assert!(page_excerpt(&source, 1, 1).is_none());
    }

    #[tokio::test]
    async fn range_limits_stop_new_chunks_and_allow_started_chunks_to_finish() {
        use std::sync::{
            atomic::{AtomicUsize, Ordering},
            Arc,
        };
        use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
        for cap in [1, 2] {
            let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
            let url = format!("http://{}/v1", listener.local_addr().unwrap());
            let calls = Arc::new(AtomicUsize::new(0));
            let count = calls.clone();
            let server = tokio::spawn(async move {
                loop {
                    let (stream, _) = listener.accept().await.unwrap();
                    let mut reader = BufReader::new(stream);
                    let mut first = String::new();
                    reader.read_line(&mut first).await.unwrap();
                    let mut length = 0;
                    loop {
                        let mut line = String::new();
                        reader.read_line(&mut line).await.unwrap();
                        if line == "\r\n" {
                            break;
                        }
                        if let Some(value) =
                            line.to_ascii_lowercase().strip_prefix("content-length:")
                        {
                            length = value.trim().parse::<usize>().unwrap();
                        }
                    }
                    reader.read_exact(&mut vec![0; length]).await.unwrap();
                    let reply = if first.starts_with("GET") {
                        serde_json::json!({"data":[{"id":"fixture"}]})
                    } else {
                        count.fetch_add(1, Ordering::SeqCst);
                        let content = serde_json::json!({"text":"## Page 1\nFirst page.\n## Page 2\nSecond page.\n## Page 3\nThird page."}).to_string();
                        serde_json::json!({"model":"fixture", "choices":[{"message":{"role":"assistant","content":content},"finish_reason":"stop"}],"usage":{"prompt_tokens":10,"completion_tokens":20}})
                    }.to_string();
                    reader.get_mut().write_all(format!("HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{reply}", reply.len()).as_bytes()).await.unwrap();
                }
            });
            let settings = crate::settings::Settings {
                preferred_provider: "local".into(),
                local_base_url: url,
                local_model: "fixture".into(),
                review_max_calls: cap,
                ..Default::default()
            };
            let run = crate::run_scope::ActiveScope::begin(format!("extraction-budget-{cap}"));
            let bus: crate::emit::EventBus = Arc::new(crate::emit::NullEvents);
            let result = crate::run_scope::scoped(run.scope().clone(), async {
                let _budget =
                    crate::pipeline::review_budget::begin(&settings, std::time::Instant::now());
                run_llm_ranges(
                    &bus,
                    Path::new("paper.pdf"),
                    "paper.pdf",
                    &[(1, 1), (2, 2), (3, 3)],
                    false,
                    RangeBudget::remaining(
                        tokio::time::Instant::now() + std::time::Duration::from_secs(20),
                    ),
                    &[],
                    Arc::new(settings),
                )
                .await
            })
            .await;
            server.abort();
            let _ = server.await;
            assert!(crate::pipeline::review_budget::stopped(
                &result.unwrap_err()
            ));
            assert_eq!(calls.load(Ordering::SeqCst), cap as usize);
            assert_eq!(run.scope().usage().provider_attempts, u64::from(cap));
            assert_eq!(
                run.scope().usage().output_tokens,
                20 * u64::from(cap),
                "in-flight results must finish"
            );
        }
    }

    #[tokio::test]
    async fn stopping_a_review_stops_its_extraction_ranges_and_keeps_their_usage() {
        let (url, calls) = hanging_provider();
        let settings = crate::settings::Settings {
            preferred_provider: "local".into(),
            local_base_url: url,
            local_model: "fixture".into(),
            ..Default::default()
        };
        let bus: crate::emit::EventBus = std::sync::Arc::new(crate::emit::NullEvents);
        let run = crate::run_scope::ActiveScope::begin("extraction-range-stop-test");

        let ranges = crate::run_scope::scoped(
            run.scope().clone(),
            run_llm_ranges(
                &bus,
                Path::new("paper.pdf"),
                "paper.pdf",
                &[(1, 1), (2, 2)],
                false,
                RangeBudget::remaining(
                    tokio::time::Instant::now() + std::time::Duration::from_secs(300),
                ),
                &[],
                std::sync::Arc::new(settings),
            ),
        );
        let stop = async {
            until_called(&calls, 2).await;
            run.scope().cancel();
        };
        let (result, ()) = tokio::time::timeout(std::time::Duration::from_secs(40), async {
            tokio::join!(ranges, stop)
        })
        .await
        .expect("stopped extraction must return");

        assert!(crate::cancellation::is_pipeline_cancellation_error(
            &result.unwrap_err()
        ));
        assert_eq!(run.scope().usage().provider_attempts, 2);
    }
}
