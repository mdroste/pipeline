//! Generated slide PDFs, page images, and full-parser figures for a fresh run.

use crate::runs::RunWriter;

pub(super) async fn collect_visual_artifacts(
    app: &crate::emit::EventBus,
    input_mode: &str,
    captured_visual_pdf: Option<std::path::PathBuf>,
    extraction: &mut crate::models::ExtractionResult,
    run_writer: &mut Option<RunWriter>,
) {
    let log = |line: String| {
        let _ = app.emit_event("pipeline:log", serde_json::json!({ "line": line }));
    };
    let max_pages = crate::pipeline::extract::MAX_RENDERED_PDF_PAGES;
    // Render page images for PDF inputs, and for LaTeX projects that have a
    // compiled companion PDF. The semantic LaTeX source remains primary, but
    // the page renders preserve the visual evidence needed to inspect figures,
    // tables, equation layout, and extraction quality.
    let figure_pdf = captured_visual_pdf.clone();
    if input_mode == "document" {
        if let Some(pdf) = captured_visual_pdf {
            let rendered = with_writer_blocking(run_writer, move |w| {
                let out_dir = w.dir().join("artifacts").join("pages");
                let rendered =
                    crate::pipeline::extract::render_pdf_pages(&pdf, &out_dir, max_pages)?;
                let warnings = register_pages(w, &rendered.names);
                Ok::<_, String>((rendered.names.len(), rendered.truncated, warnings))
            })
            .await;
            match rendered {
                None => {}
                Some(Ok(Ok((count, truncated, warnings)))) => {
                    warnings.into_iter().for_each(&log);
                    log(format!(
                        "Rendered {count} page images into the run artifacts"
                    ));
                    if truncated {
                        extraction.quality_notes.push(format!("Visual page images stop at page {max_pages}; inspect the retained PDF for later pages."));
                        log(format!(
                            "WARNING: page image rendering reached the {max_pages}-page cap; a longer PDF is truncated in the artifact view"
                        ));
                    }
                }
                Some(Ok(Err(e))) => {
                    extraction.quality_notes.push(format!("Page images could not be rendered: {e}. Use the retained PDF for visual evidence."));
                    log(format!("WARNING: page image rendering skipped: {e}"));
                }
                Some(Err(e)) => {
                    extraction.quality_notes.push(format!("Page image rendering task failed: {e}. Use the retained PDF for visual evidence."));
                    log(format!("WARNING: page image rendering task failed: {e}"));
                }
            }
        }
    }

    if extraction.method == "paddleocr-vl-full" {
        let paper_hash = extraction.paper_hash.clone();
        let collect =
            move |w: &mut RunWriter| collect_figures(w, &paper_hash, figure_pdf.as_deref());
        match with_writer_blocking(run_writer, collect).await {
            None => {}
            Some(Ok(lines)) => lines.into_iter().for_each(&log),
            Some(Err(e)) => log(format!("WARNING: full-parser image collection failed: {e}")),
        }
    }
}

/// Runs artifact file work (rendering, copying, hashing each file) on a
/// blocking worker, which a few hundred page images would otherwise hold up the
/// async runtime with. The writer goes with the work and comes back even if the
/// work panics. `None` means there is no writer to register with.
pub(super) async fn with_writer_blocking<T: Send + 'static>(
    run_writer: &mut Option<RunWriter>,
    work: impl FnOnce(&mut RunWriter) -> T + Send + 'static,
) -> Option<Result<T, String>> {
    let mut writer = run_writer.take()?;
    let joined = crate::run_scope::spawn_blocking(move || {
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| work(&mut writer)));
        (writer, result)
    })
    .await;
    Some(match joined {
        Ok((writer, result)) => {
            *run_writer = Some(writer);
            result.map_err(|_| "it stopped unexpectedly".to_string())
        }
        Err(error) => Err(error.to_string()),
    })
}

/// Registers each rendered page image. A page that can't be registered is a
/// warning, not a failure.
fn register_pages(w: &mut RunWriter, names: &[String]) -> Vec<String> {
    names
        .iter()
        .filter_map(|name| {
            let page_num = std::path::Path::new(name)
                .file_stem()
                .and_then(|stem| stem.to_str())
                .unwrap_or(name)
                .rsplit('-')
                .next()
                .and_then(|n| n.parse::<u32>().ok());
            let label = match page_num {
                Some(n) => format!("Page {n}"),
                None => name.clone(),
            };
            w.register_existing(&format!("artifacts/pages/{name}"), &label, "pages")
                .err()
                .map(|e| format!("WARNING: {e}"))
        })
        .collect()
}

/// The most exhibits one document gets whole images for.
const MAX_WHOLE_EXHIBITS: usize = 300;

/// Saves each figure and table whole, cropped from the PDF, then the parser's
/// own images, which the readable text links to. Returns the log lines to show.
fn collect_figures(
    w: &mut RunWriter,
    paper_hash: &str,
    pdf: Option<&std::path::Path>,
) -> Vec<String> {
    let visuals = match crate::pipeline::extract::paddle_full_visuals(paper_hash) {
        Ok(visuals) => visuals,
        Err(error) => {
            return vec![format!(
                "WARNING: full-parser image discovery stopped: {error}"
            )]
        }
    };
    if visuals.images.is_empty() && visuals.exhibits.is_empty() {
        return Vec::new();
    }
    let figures_dir = w.dir().join("artifacts").join("figures");
    if let Err(error) = std::fs::create_dir_all(&figures_dir) {
        return vec![format!(
            "WARNING: could not create full-parser figures directory: {error}"
        )];
    }
    let mut lines = Vec::new();
    if let Some(pdf) = pdf {
        lines.extend(save_whole_exhibits(w, &visuals.exhibits, pdf, &figures_dir));
    }
    let mut copied = 0usize;
    for image in &visuals.images {
        let Some(name) = image.source_path.file_name().and_then(|name| name.to_str()) else {
            continue;
        };
        if std::fs::copy(&image.source_path, figures_dir.join(name)).is_ok()
            && w.register_existing(
                &format!("artifacts/figures/{name}"),
                &image.display_name,
                "figures",
            )
            .is_ok()
        {
            copied += 1;
        }
    }
    lines.push(format!(
        "Collected {copied} image artifact(s) from PaddleOCR-VL Full Parser"
    ));
    lines
}

fn save_whole_exhibits(
    w: &mut RunWriter,
    exhibits: &[crate::pipeline::extract::exhibits::Exhibit],
    pdf: &std::path::Path,
    figures_dir: &std::path::Path,
) -> Vec<String> {
    let mut titles = Vec::new();
    let mut regions = Vec::new();
    for exhibit in exhibits {
        for (index, part) in exhibit.parts.iter().enumerate() {
            let Some(region) = part.region else { continue };
            titles.push(if index == 0 {
                exhibit.full_title()
            } else {
                format!("{} (page {})", exhibit.full_title(), part.page)
            });
            regions.push((exhibit.image_stem(index), part.page, region));
        }
    }
    regions.truncate(MAX_WHOLE_EXHIBITS);
    let rendered = crate::pipeline::extract::render_pdf_regions(pdf, figures_dir, &regions);
    let (mut saved, mut failed, mut problem) = (0usize, 0usize, None);
    for (title, image) in titles.iter().zip(rendered) {
        let registered = image.and_then(|image| {
            let Some(image) = image else {
                return Ok(false);
            };
            let name = image
                .file_name()
                .and_then(|name| name.to_str())
                .ok_or("an exhibit image has no name")?;
            w.register_existing(&format!("artifacts/figures/{name}"), title, "figures")?;
            Ok(true)
        });
        match registered {
            Ok(true) => saved += 1,
            Ok(false) => {}
            Err(error) => {
                failed += 1;
                problem = problem.or(Some(error));
            }
        }
    }
    let mut lines = Vec::new();
    if saved > 0 {
        lines.push(format!("Saved {saved} figure and table image(s)"));
    }
    if let Some(error) = problem {
        lines.push(format!(
            "WARNING: {failed} figure or table image(s) could not be saved: {error}"
        ));
    }
    lines
}

/// Only a successfully produced PDF supersedes the native extraction's visual
/// limitation. A failed attempt must not imply that a stale companion was used.
pub(super) fn apply_slide_render_note(
    extraction: &mut crate::models::ExtractionResult,
    rendered: &crate::pipeline::extract::slides::SlideRender,
) {
    if rendered.pdf.is_some() {
        extraction.quality_notes.retain(|note| {
            !note.starts_with("PowerPoint text and speaker notes extracted")
                && !note.starts_with("Beamer source review:")
        });
    }
    extraction.quality_notes.push(rendered.note.clone());
}

/// Copy the compiled PDF beside a LaTeX source to `destination`, for page
/// images. The copy is best-effort: when it fails, the review goes on from
/// the source text and a quality note says why the PDF was not used.
pub(super) fn capture_companion_pdf(
    paper_path: &str,
    destination: &std::path::Path,
    quality_notes: &mut Vec<String>,
) -> Option<std::path::PathBuf> {
    let companion = crate::document_bundle::companion_pdf(paper_path)?;
    match super::super::reuse_artifacts::copy_tree(&companion, destination) {
        Ok(()) => Some(destination.to_path_buf()),
        Err(error) => {
            let _ = std::fs::remove_file(destination);
            quality_notes.push(format!(
                "The compiled PDF {} was not used for page images: {error}",
                crate::file_viewer::display_path(&companion)
            ));
            None
        }
    }
}

pub(super) fn retain_slide_render(
    writer: &mut crate::runs::RunWriter,
    rendered: &crate::pipeline::extract::slides::SlideRender,
) -> Result<(), String> {
    use crate::pipeline::extract::slides::{SLIDE_LOG_PATH, SLIDE_PDF_PATH};
    for (source, relative, label, group) in [
        (
            Some(&rendered.log),
            SLIDE_LOG_PATH,
            "Slide rendering log",
            "context",
        ),
        (
            rendered.pdf.as_ref(),
            SLIDE_PDF_PATH,
            "Rendered slide deck",
            "document",
        ),
    ] {
        if let Some(source) = source {
            super::super::reuse_artifacts::copy_tree(source, &writer.dir().join(relative))?;
            writer.register_existing(relative, label, group)?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pipeline::extract::slides::{SlideRender, SLIDE_LOG_PATH, SLIDE_PDF_PATH};

    #[tokio::test]
    async fn page_images_register_off_the_runtime_and_the_writer_comes_back() {
        let temp = tempfile::tempdir().unwrap();
        let mut run_writer = Some(RunWriter::create_in(temp.path(), "pages").unwrap());
        let pages = run_writer.as_ref().unwrap().dir().join("artifacts/pages");
        std::fs::create_dir_all(&pages).unwrap();
        std::fs::write(pages.join("page-007.png"), b"\x89PNG\r\n\x1a\nfixture").unwrap();
        let names = vec!["page-007.png".to_string(), "missing-2.png".to_string()];
        let warnings = with_writer_blocking(&mut run_writer, move |w| register_pages(w, &names))
            .await
            .unwrap()
            .unwrap();
        assert_eq!(warnings.len(), 1);
        assert!(warnings[0].contains("missing-2.png"));
        let writer = run_writer.as_ref().expect("the writer is returned");
        assert!(writer
            .artifact_digest("artifacts/pages/page-007.png")
            .is_some());

        // Work that panics still hands the writer back.
        let failed = with_writer_blocking(&mut run_writer, |_| -> () { panic!("render failed") })
            .await
            .unwrap();
        assert!(failed.is_err());
        assert!(run_writer.is_some());

        // With no writer there is nothing to register with, and no work runs.
        let mut none: Option<RunWriter> = None;
        assert!(with_writer_blocking(&mut none, |_| unreachable!())
            .await
            .is_none());
    }

    #[test]
    fn a_companion_pdf_that_cannot_be_copied_leaves_a_note_instead_of_failing() {
        let temp = tempfile::tempdir().unwrap();
        let source = temp.path().join("main.tex");
        std::fs::write(&source, "\\documentclass{article}").unwrap();
        std::fs::write(temp.path().join("main.pdf"), b"%PDF-1.7\ncompanion").unwrap();
        let source = source.to_string_lossy().into_owned();

        let inputs = temp.path().join("inputs");
        std::fs::create_dir(&inputs).unwrap();
        let destination = inputs.join("visual-companion.pdf");
        let mut notes = Vec::new();
        assert_eq!(
            capture_companion_pdf(&source, &destination, &mut notes),
            Some(destination.clone())
        );
        assert!(destination.is_file());
        assert!(notes.is_empty());

        // A destination under a regular file cannot be written.
        let blocked = temp.path().join("not-a-folder");
        std::fs::write(&blocked, "file").unwrap();
        let mut notes = Vec::new();
        assert_eq!(
            capture_companion_pdf(&source, &blocked.join("visual-companion.pdf"), &mut notes),
            None
        );
        assert_eq!(notes.len(), 1);
        assert!(notes[0].contains("was not used for page images"));
    }

    #[test]
    fn rendered_pdf_and_log_are_retained_and_linked_in_the_bundle() {
        let temp = tempfile::tempdir().unwrap();
        let source = temp.path().join("talk.tex");
        std::fs::write(&source, "\\documentclass{beamer}").unwrap();
        let pdf = temp.path().join("generated.pdf");
        let log = temp.path().join("render.log");
        std::fs::write(&pdf, b"%PDF-1.7\nretention fixture").unwrap();
        std::fs::write(&log, "compiled").unwrap();
        let rendered = SlideRender {
            pdf: Some(pdf),
            log,
            note: "Rendered visual evidence is available".into(),
        };
        let mut extraction = crate::models::ExtractionResult {
            text: "\\documentclass{beamer}".into(),
            method: "latex".into(),
            source_path: source.to_string_lossy().into_owned(),
            paper_hash: "test".into(),
            quality_notes: vec![
                "Beamer source review: TeX is not compiled".into(),
                "A figure was omitted".into(),
            ],
        };
        apply_slide_render_note(&mut extraction, &rendered);
        assert_eq!(
            extraction.quality_notes,
            vec![
                "A figure was omitted",
                "Rendered visual evidence is available"
            ]
        );
        let mut writer = crate::runs::RunWriter::create_in(temp.path(), "slides").unwrap();
        retain_slide_render(&mut writer, &rendered).unwrap();
        assert!(writer.dir().join(SLIDE_PDF_PATH).is_file());
        assert!(writer.dir().join(SLIDE_LOG_PATH).is_file());
        let build = crate::document_bundle::build(&extraction, writer.dir()).unwrap();
        assert!(build
            .bundle
            .assets
            .iter()
            .any(|asset| asset.rel_path == SLIDE_PDF_PATH && asset.kind == "document"));
        assert!(build
            .bundle
            .origins
            .iter()
            .any(|origin| origin.id == "origin-rendered-slides" && origin.sha256.is_some()));
        let failed = SlideRender {
            pdf: None,
            log: rendered.log,
            note: "Rendering failed; source only".into(),
        };
        extraction.quality_notes = vec!["Beamer source review: TeX is not compiled".into()];
        apply_slide_render_note(&mut extraction, &failed);
        assert_eq!(extraction.quality_notes.len(), 2);
    }
}
