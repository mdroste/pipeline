//! Managed full-parser invocation and lifetime.
use super::super::{
    atomic_write_cache, exhibits, extraction_log, paddle_diagnostic_lines, paddle_full_cache_root,
    read_utf8_capped, stage_hashed_pdf, ExtractionResult, PaddleStructure, ANSI_ESCAPE_SEQUENCE,
    PADDLE_FULL_ACTIVE_FILE, PADDLE_FULL_STRUCTURE_FILE,
};
use super::page_quality::PdfPageTextBaseline;
use super::{
    activate_paddle_full_cache, full_parser_cache_fingerprint,
    full_parser_extraction_from_structure, full_parser_page_limit, pdftotext_page_map,
    run_paddle_full_sidecar, start_paddle_server, SidecarRecognition,
};
use std::fs;
use std::path::Path;

/// Built-in recognition runs on the processor, so the time budget has to grow
/// with the document. A page took about a minute on a fast laptop. Graphics
/// card recognition gets the same floor: integrated graphics can be no faster
/// than the processor, and this limit only exists to end a stuck run.
const SLOW_RECOGNITION_SECS_PER_PAGE: u64 = 180;

fn extraction_budget_secs(
    recognition: &crate::engines::PaddleRecognition,
    pages: usize,
    configured_secs: u64,
) -> u64 {
    match recognition {
        crate::engines::PaddleRecognition::Llama(engine) if !engine.gpu => configured_secs,
        crate::engines::PaddleRecognition::Llama(_)
        | crate::engines::PaddleRecognition::BuiltIn { .. } => {
            configured_secs.max(pages as u64 * SLOW_RECOGNITION_SECS_PER_PAGE)
        }
    }
}

const GRAPHICS_CARD_HINT: &str = "Your graphics card may not have enough free memory. Close other programs, or turn off Use graphics card in Settings → Reviews → PDF reading.";

fn recognition_start_error(engine: &crate::engines::PaddleEnginePaths, error: String) -> String {
    if engine.gpu && error != "Pipeline cancelled" {
        format!("{error}. {GRAPHICS_CARD_HINT}")
    } else {
        error
    }
}

/// A parser failure while a recognition server was reading pages. The parser
/// sees only a lost connection, so the server's own account goes with it.
fn recognition_failure(
    recognition: &crate::engines::PaddleRecognition,
    reason: Option<String>,
    error: String,
) -> String {
    let crate::engines::PaddleRecognition::Llama(engine) = recognition else {
        return error;
    };
    if error == "Pipeline cancelled" {
        return error;
    }
    let error = recognition_start_error(engine, error);
    match reason {
        Some(reason) => format!("{error}\nThe recognition server reported:\n{reason}"),
        None => error,
    }
}

pub(crate) async fn extract_paddle_full(
    app: &crate::emit::EventBus,
    path: &Path,
    settings: &crate::settings::Settings,
    automatic: bool,
) -> Result<ExtractionResult, String> {
    // Stage the PDF first: the pdftotext baseline and the parser sidecar read
    // the private copy, never the original path — a child reading the
    // original can be silently denied on macOS (TCC). Counting pages before
    // waiting for the parser lets an over-length PDF fail in seconds.
    let staging_input = crate::private_temp::dir("pipeline_pdf_parser_input_")
        .map_err(|error| format!("Failed to create private PDF input directory: {error}"))?;
    let scope = crate::run_scope::current();
    let session = scope.paddle_session(app, staging_input.path().join(".pause"));
    let result = parse(
        app,
        path,
        settings,
        automatic,
        staging_input.path(),
        &session,
    )
    .await;
    session.finish(result).await
}

async fn parse(
    app: &crate::emit::EventBus,
    path: &Path,
    settings: &crate::settings::Settings,
    automatic: bool,
    staging_input: &Path,
    session: &crate::run_scope::paddle::Session<'_>,
) -> Result<ExtractionResult, String> {
    let source = path.to_path_buf();
    let input_root = staging_input.to_path_buf();
    let (staged_pdf, hash) =
        crate::run_scope::spawn_blocking(move || stage_hashed_pdf(&source, &input_root))
            .await
            .map_err(|error| format!("PDF staging task failed: {error}"))??;
    // The baseline both verifies parser completeness and enforces the page
    // cap, so it is required: without it a corrupt or encrypted PDF could
    // enter the sidecar unbounded and unverified.
    let (baseline, printed) = {
        let pdf = staged_pdf.clone();
        crate::run_scope::spawn_blocking(move || pdftotext_page_map(&pdf))
            .await
            .map_err(|error| format!("pdftotext baseline task failed: {error}"))?
    }
    .map_err(|error| {
        format!(
            "PaddleOCR-VL extraction needs the local pdftotext page map to bound and verify \
             parsing, but it could not be built: {error}"
        )
    })?;
    full_parser_page_limit(baseline.len(), automatic)?;
    session.checkpoint().await?;
    // The first resolution each session content-hashes the multi-gigabyte
    // managed runtime: announce it, keep it off the async workers, and let
    // cancellation return immediately (the detached hash finishes in the
    // background and populates the session verification cache harmlessly).
    extraction_log(app, "Verifying the PaddleOCR-VL runtime…");
    let use_gpu = settings.paddle_use_gpu;
    // A review paused before its parse starts must not hold the exclusive
    // engine gate, which other documents and Settings repairs wait on.
    let (paths, engine_lease) = session
        .acquire_unpaused(|| async {
            crate::cancellation::await_or_cancel(
                crate::engines::acquire_waiting_on_engine_gate(
                    move || crate::engines::paddle_full_parser_lease(use_gpu),
                    |message| extraction_log(app, message),
                ),
                None,
            )
            .await?
        })
        .await?;
    if use_gpu
        && !matches!(
            &paths.recognition,
            crate::engines::PaddleRecognition::Llama(engine) if engine.gpu
        )
        && crate::engines::gpu_update_pending()
    {
        extraction_log(
            app,
            "Graphics card support is updating after an app update, so this document uses the processor.",
        );
    }
    // A wait for the parser spends none of this document's extraction budget.
    session.checkpoint().await?;
    let started = crate::run_scope::paddle::Clock::start();
    let budget_secs = extraction_budget_secs(
        &paths.recognition,
        baseline.len(),
        settings.pdf_extraction_timeout_secs,
    );
    let total_timeout = std::time::Duration::from_secs(budget_secs);
    let mut baseline = Some(baseline);
    let printed = std::sync::Arc::new(printed);
    let root = paddle_full_cache_root(&hash)
        .ok_or_else(|| "Could not create PaddleOCR-VL full-parser cache path".to_string())?;
    fs::create_dir_all(&root)
        .map_err(|error| format!("Failed to create full-parser cache: {error}"))?;
    let fingerprint = full_parser_cache_fingerprint(&paths, settings);
    let target = root.join(&fingerprint);
    let structure_path = target.join(PADDLE_FULL_STRUCTURE_FILE);
    if settings.reuse_pdf_extraction_cache && structure_path.is_file() {
        // Reading and parsing a multi-MB cache stays off the async workers. The
        // baseline goes along and comes back for a fresh parse.
        let (returned, cached) = {
            let (structure_path, path, hash) =
                (structure_path.clone(), path.to_path_buf(), hash.to_string());
            let (app, printed) = (app.clone(), printed.clone());
            crate::run_scope::spawn_blocking(move || {
                let cached = cached_parse(
                    &app,
                    &structure_path,
                    &path,
                    &hash,
                    &printed,
                    baseline.as_deref(),
                );
                (baseline, cached)
            })
            .await
            .unwrap_or_else(|join| std::panic::resume_unwind(join.into_panic()))
        };
        baseline = returned;
        {
            if let Some((extraction, saved)) = cached {
                if let Some(line) = saved {
                    extraction_log(app, line);
                }
                // Cache bookkeeping must never fail a successful extraction,
                // nor leave another parse's figures recorded as this one's.
                if let Err(error) = activate_paddle_full_cache(&root, &fingerprint) {
                    extraction_log(
                        app,
                        format!("WARNING: could not record the active parser cache: {error}"),
                    );
                    let _ = fs::remove_file(root.join(PADDLE_FULL_ACTIVE_FILE));
                    let mut extraction = extraction;
                    extraction.quality_notes.push(format!(
                        "Full Parser figures are unavailable for this review: the parser cache could not be recorded ({error})."
                    ));
                    return Ok(extraction);
                }
                extraction_log(
                    app,
                    "PaddleOCR-VL Full Parser: reused a schema-validated structured cache",
                );
                return Ok(extraction);
            }
        }
    }

    extraction_log(
        app,
        format!(
            "PaddleOCR-VL Full Parser: layout={}, NMS={}, merge blocks={}, image OCR={}, cross-page tables={}, relevel titles={}",
            settings.paddle_full_layout_detection,
            settings.paddle_full_layout_nms,
            settings.paddle_full_merge_layout_blocks,
            settings.paddle_full_ocr_image_blocks,
            settings.paddle_full_merge_tables,
            settings.paddle_full_relevel_titles,
        ),
    );
    session.checkpoint().await?;
    // The server, when there is one, stays up until extraction returns.
    let (server, recognition) = match &paths.recognition {
        crate::engines::PaddleRecognition::Llama(engine) => {
            extraction_log(
                app,
                if engine.gpu {
                    "PaddleOCR-VL Full Parser: loading the recognition model on your graphics card"
                } else {
                    "PaddleOCR-VL Full Parser: loading the managed Q8 recognition server"
                },
            );
            let server = start_paddle_server(engine, settings)
                .await
                .map_err(|error| recognition_start_error(engine, error))?;
            let recognition = SidecarRecognition::Server {
                base_url: format!("{}/v1", server.base_url),
                api_key: server.api_key.clone(),
            };
            (Some(server), recognition)
        }
        crate::engines::PaddleRecognition::BuiltIn { model_dir } => {
            extraction_log(
                app,
                "PaddleOCR-VL Full Parser: reading pages on the processor, which can take a minute or more per page",
            );
            (
                None,
                SidecarRecognition::BuiltIn {
                    model_dir: model_dir.clone(),
                },
            )
        }
    };
    let staging = tempfile::Builder::new()
        .prefix(crate::engines::PADDLE_FULL_STAGING_PREFIX)
        .tempdir_in(&root)
        .map_err(|error| format!("Failed to stage full-parser output: {error}"))?;
    let staged_structure = staging.path().join(PADDLE_FULL_STRUCTURE_FILE);
    let staged_assets = staging.path().join("assets");
    let parser_paths = paths.clone();
    let parser_settings = settings.clone();
    let input = staged_pdf.clone();
    let output = staged_structure.clone();
    let assets = staged_assets.clone();
    let baselines = baseline.clone().unwrap_or_default();
    session.checkpoint().await?;
    let timeout = total_timeout
        .checked_sub(started.elapsed())
        .filter(|remaining| !remaining.is_zero())
        .ok_or_else(|| {
            format!(
                "PaddleOCR-VL Full Parser exceeded the {budget_secs}s extraction budget while loading"
            )
        })?;
    let sidecar_lease = engine_lease.clone();
    extraction_log(
        app,
        format!(
            "PaddleOCR-VL Full Parser: starting the parser for {} page(s)",
            baselines.len()
        ),
    );
    let progress_app = app.clone();
    let server_reason = || server.as_ref().and_then(|server| server.log.reason());
    let sidecar = crate::run_scope::spawn_blocking(move || {
        let _lease = sidecar_lease;
        run_paddle_full_sidecar(
            &parser_paths,
            &parser_settings,
            &input,
            &output,
            &assets,
            &recognition,
            &baselines,
            timeout,
            &mut |message| {
                extraction_log(
                    &progress_app,
                    format!("PaddleOCR-VL Full Parser: {message}"),
                );
            },
        )
    })
    .await
    .map_err(|error| format!("PaddleOCR-VL full-parser task failed: {error}"))?
    .map_err(|error| recognition_failure(&paths.recognition, server_reason(), error))?;
    session.checkpoint().await?;
    if !sidecar.status.success() {
        let stderr = String::from_utf8_lossy(&sidecar.stderr);
        let diagnostics = paddle_diagnostic_lines(&stderr, 50).join("\n");
        let diagnostics = if diagnostics.is_empty() {
            ANSI_ESCAPE_SEQUENCE
                .replace_all(stderr.trim(), "")
                .to_string()
        } else {
            diagnostics
        };
        let suffix = if sidecar.stderr_truncated {
            " (truncated)"
        } else {
            ""
        };
        return Err(recognition_failure(
            &paths.recognition,
            server_reason(),
            format!(
                "PaddleOCR-VL full parser failed: {}{suffix}",
                diagnostics.trim()
            ),
        ));
    }
    if sidecar.stdout_truncated || sidecar.stderr_truncated {
        extraction_log(
            app,
            "WARNING: PaddleOCR-VL full-parser diagnostic output was truncated",
        );
    }
    let stderr = String::from_utf8_lossy(&sidecar.stderr);
    for line in paddle_diagnostic_lines(&stderr, 50) {
        extraction_log(app, format!("PaddleOCR parser: {line}"));
    }
    // Off the async workers: the output can be many MB of JSON.
    let (mut extraction, structured_pages, saved) = {
        let (staged_structure, path, hash) = (
            staged_structure.clone(),
            path.to_path_buf(),
            hash.to_string(),
        );
        crate::run_scope::spawn_blocking(move || {
            let structure_text = read_utf8_capped(
                &staged_structure,
                crate::pipeline::cli_process::MAX_STDOUT_BYTES,
            )?;
            let mut structure: PaddleStructure = serde_json::from_str(&structure_text)
                .map_err(|error| format!("Failed to parse managed full-parser output: {error}"))?;
            let repaired = exhibits::repair(&mut structure, &printed);
            let extraction = full_parser_extraction_from_structure(
                &structure,
                &path,
                &hash,
                baseline.as_deref(),
            )?;
            let saved = save_repair(&staged_structure, &structure, repaired);
            Ok::<_, String>((extraction, structure.pages.len(), saved))
        })
        .await
        .unwrap_or_else(|join| std::panic::resume_unwind(join.into_panic()))?
    };

    if let Some(line) = saved {
        extraction_log(app, line);
    }

    // The parse is finished and verified; saving it for reuse and figures is
    // best effort and never costs the review its text.
    session.checkpoint().await?;
    let staged_path = staging.keep();
    let published = match publish_parser_cache(&root, &fingerprint, &staged_path, &target).await {
        Ok(()) => activate_paddle_full_cache(&root, &fingerprint)
            .map_err(|error| format!("could not record the active parser cache: {error}")),
        Err(error) => {
            let _ = fs::remove_dir_all(&staged_path);
            Err(error)
        }
    };
    if let Err(error) = published {
        extraction_log(app, format!("WARNING: {error}"));
        // The active record may still name another parse of this PDF, whose
        // figures must not stand in for this one's.
        let _ = fs::remove_file(root.join(PADDLE_FULL_ACTIVE_FILE));
        extraction.quality_notes.push(format!(
            "Full Parser figures are unavailable for this review: the parser cache could not be saved ({error})."
        ));
    }
    extraction_log(
        app,
        format!(
            "PaddleOCR-VL Full Parser: completed {} structured page(s) in {:.1}s",
            structured_pages,
            started.elapsed().as_secs_f64()
        ),
    );
    Ok(extraction)
}

/// What an earlier parse of this PDF saved, and the line to log when its
/// captions were repaired. None when it cannot be used: a damaged or
/// unreadable cache costs a fresh parse, which replaces it, and not the review.
fn cached_parse(
    app: &crate::emit::EventBus,
    structure_path: &Path,
    pdf: &Path,
    hash: &str,
    printed: &[Vec<String>],
    baseline: Option<&[PdfPageTextBaseline]>,
) -> Option<(ExtractionResult, Option<String>)> {
    let limit = crate::pipeline::cli_process::MAX_STDOUT_BYTES;
    let text = match read_utf8_capped(structure_path, limit) {
        Ok(text) => text,
        Err(error) => {
            extraction_log(
                app,
                format!("WARNING: the saved Full Parser result could not be read, so this PDF is parsed again: {error}"),
            );
            return None;
        }
    };
    let mut structure: PaddleStructure = serde_json::from_str(&text).ok()?;
    let repaired = exhibits::repair(&mut structure, printed);
    let extraction = full_parser_extraction_from_structure(&structure, pdf, hash, baseline).ok()?;
    let saved = save_repair(structure_path, &structure, repaired);
    Some((extraction, saved))
}

/// Save a repaired structure over the parser's own, so the figures and the
/// document bundle, which read it back, match the text. The line to log, if
/// anything was repaired. A failed save never costs the review its text.
fn save_repair(path: &Path, structure: &PaddleStructure, pages: usize) -> Option<String> {
    if pages == 0 {
        return None;
    }
    let saved = serde_json::to_vec_pretty(structure)
        .map_err(|error| error.to_string())
        .and_then(|bytes| atomic_write_cache(path, &bytes));
    Some(match saved {
        Ok(()) => format!("Restored figure and table captions or panel order on {pages} page(s)"),
        Err(error) => {
            format!("WARNING: the corrected figure captions could not be saved for reuse: {error}")
        }
    })
}

/// Move a finished parse into the cache. The prior parse for this fingerprint
/// is moved aside under the staging prefix, so one that cannot be removed now
/// (a file still held on Windows) is swept by the next staging cleanup rather
/// than blocking this or any later run. The caller holds the engine lease.
async fn publish_parser_cache(
    root: &Path,
    fingerprint: &str,
    staged: &Path,
    target: &Path,
) -> Result<(), String> {
    // Earlier versions used one fixed backup name per fingerprint.
    let legacy_backup = root.join(format!(".{fingerprint}-backup"));
    if legacy_backup.exists() {
        let _ = fs::remove_dir_all(&legacy_backup);
    }
    let mut suffix = [0u8; 8];
    getrandom::fill(&mut suffix).map_err(|error| error.to_string())?;
    let suffix: String = suffix.iter().map(|byte| format!("{byte:02x}")).collect();
    let backup = root.join(format!(
        "{}backup-{fingerprint}-{suffix}",
        crate::engines::PADDLE_FULL_STAGING_PREFIX
    ));
    let replacing = target.exists();
    if replacing {
        crate::engines::rename_when_free(target, &backup)
            .await
            .map_err(|error| format!("could not move the prior parser cache aside: {error}"))?;
    }
    if let Err(error) = crate::engines::rename_when_free(staged, target).await {
        if replacing {
            let _ = crate::engines::rename_when_free(&backup, target).await;
        }
        return Err(format!("could not save the full-parser cache: {error}"));
    }
    if replacing {
        let _ = fs::remove_dir_all(&backup);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engines::PaddleRecognition;
    use std::path::PathBuf;

    #[test]
    fn a_saved_parse_that_cannot_be_read_is_not_an_error() {
        let dir = tempfile::tempdir().unwrap();
        let saved = dir.path().join("structure.json");
        let app: crate::emit::EventBus = std::sync::Arc::new(crate::emit::NullEvents);
        let read = || cached_parse(&app, &saved, Path::new("paper.pdf"), "hash", &[], None);
        let structure = serde_json::json!({
            "schema_version": super::super::super::PADDLE_STRUCTURE_SCHEMA,
            "parser": "paddleocr-vl-full",
            "parser_version": "fixture",
            "pages": [{"number": 1, "markdown": "Wages", "source_text_chars": 5}],
        });
        fs::write(&saved, structure.to_string()).unwrap();
        assert!(read().unwrap().0.text.contains("Wages"));
        for damaged in [&b"{\"pages\": \xFF"[..], b"{"] {
            fs::write(&saved, damaged).unwrap();
            assert!(read().is_none());
        }
        fs::remove_file(&saved).unwrap();
        assert!(read().is_none());
    }

    #[test]
    fn built_in_recognition_scales_the_budget_with_the_document() {
        let built_in = PaddleRecognition::BuiltIn {
            model_dir: "model".into(),
        };
        assert_eq!(extraction_budget_secs(&built_in, 5, 1800), 1800);
        assert_eq!(extraction_budget_secs(&built_in, 100, 1800), 18_000);
        let llama = PaddleRecognition::Llama(crate::engines::PaddleEnginePaths {
            server: "server".into(),
            model: "model".into(),
            mmproj: "projector".into(),
            integrity_sha256: "fixture".into(),
            gpu: false,
        });
        assert_eq!(extraction_budget_secs(&llama, 100, 1800), 1800);
    }

    fn llama(gpu: bool) -> PaddleRecognition {
        PaddleRecognition::Llama(crate::engines::PaddleEnginePaths {
            server: "server".into(),
            model: "model".into(),
            mmproj: "projector".into(),
            integrity_sha256: "fixture".into(),
            gpu,
        })
    }

    #[test]
    fn a_graphics_card_failure_mid_run_says_what_the_server_said() {
        let message = recognition_failure(
            &llama(true),
            Some("vk::DeviceLostError".into()),
            "PaddleOCR-VL full parser failed: Connection refused".into(),
        );
        assert!(
            message.starts_with("PaddleOCR-VL full parser failed"),
            "{message}"
        );
        assert!(message.contains("turn off Use graphics card"), "{message}");
        assert!(message.ends_with("vk::DeviceLostError"), "{message}");
    }

    #[test]
    fn the_graphics_card_hint_stays_on_graphics_card_runs() {
        let message =
            recognition_failure(&llama(false), Some("slot failed".into()), "failed".into());
        assert!(!message.contains("graphics card"), "{message}");
        assert!(message.ends_with("slot failed"), "{message}");
        let built_in = PaddleRecognition::BuiltIn {
            model_dir: "model".into(),
        };
        assert_eq!(
            recognition_failure(&built_in, None, "failed".into()),
            "failed"
        );
    }

    #[test]
    fn a_stopped_run_is_not_reported_as_a_failure() {
        let message = recognition_failure(
            &llama(true),
            Some("vk::DeviceLostError".into()),
            "Pipeline cancelled".into(),
        );
        assert_eq!(message, "Pipeline cancelled");
    }

    #[test]
    fn an_over_length_pdf_names_the_remedy_and_who_chose_the_parser() {
        assert!(full_parser_page_limit(300, true).is_ok());
        let chosen = full_parser_page_limit(350, true).unwrap_err();
        assert!(chosen.contains("This PDF has 350 pages"), "{chosen}");
        assert!(
            chosen.contains("Automatic chose the Full Parser"),
            "{chosen}"
        );
        assert!(
            chosen.contains("Settings → Reviews → PDF reading"),
            "{chosen}"
        );
        let explicit = full_parser_page_limit(350, false).unwrap_err();
        assert!(!explicit.contains("Automatic"), "{explicit}");
    }

    const FINGERPRINT: &str = "0123456789abcdef";

    fn parse_folder(root: &Path, name: &str, file: &str) -> PathBuf {
        let folder = root.join(name);
        fs::create_dir(&folder).unwrap();
        fs::write(folder.join(file), file).unwrap();
        folder
    }

    #[tokio::test]
    async fn a_finished_parse_replaces_the_prior_cache_past_a_stale_backup() {
        let root = tempfile::tempdir().unwrap();
        let target = parse_folder(root.path(), FINGERPRINT, "old");
        parse_folder(root.path(), &format!(".{FINGERPRINT}-backup"), "stale");
        let staged = parse_folder(root.path(), ".full-parser-staging-run", "new");
        publish_parser_cache(root.path(), FINGERPRINT, &staged, &target)
            .await
            .unwrap();
        assert!(target.join("new").is_file());
        let left: Vec<_> = fs::read_dir(root.path())
            .unwrap()
            .map(|entry| entry.unwrap().file_name())
            .collect();
        assert_eq!(left, [std::ffi::OsString::from(FINGERPRINT)]);
    }

    #[tokio::test]
    async fn a_parse_that_cannot_be_saved_keeps_the_prior_cache() {
        let root = tempfile::tempdir().unwrap();
        let target = parse_folder(root.path(), FINGERPRINT, "old");
        let missing = root.path().join(".full-parser-staging-gone");
        let error = publish_parser_cache(root.path(), FINGERPRINT, &missing, &target)
            .await
            .unwrap_err();
        assert!(error.contains("could not save"), "{error}");
        assert!(target.join("old").is_file());
        assert_eq!(fs::read_dir(root.path()).unwrap().count(), 1);
    }

    #[test]
    fn graphics_card_recognition_scales_the_budget_with_the_document() {
        let graphics_card = PaddleRecognition::Llama(crate::engines::PaddleEnginePaths {
            server: "server".into(),
            model: "model".into(),
            mmproj: "projector".into(),
            integrity_sha256: "fixture".into(),
            gpu: true,
        });
        assert_eq!(extraction_budget_secs(&graphics_card, 5, 1800), 1800);
        assert_eq!(extraction_budget_secs(&graphics_card, 100, 1800), 18_000);
    }
}
