//! Captures what the researcher chose and reads its text: the first stage of a
//! new review. A slide deck is also rendered to PDF here, so that later stages
//! can show its pages.

use super::super::reuse_artifacts;
use super::{extract, is_cancelled, report, visuals};
use crate::models::{ExtractionResult, StageUsage};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

/// The input as chosen, and how the workflow reads it.
pub(super) struct Selection<'a> {
    pub config: &'a crate::pipeline_config::PipelineConfig,
    pub settings: &'a crate::settings::Settings,
    pub paper_path: &'a str,
    pub input_mode: &'a str,
    /// The stage's name on screen.
    pub stage_label: &'a str,
    pub named_inputs: &'a HashMap<String, String>,
    pub preprocessing_log: Option<&'a Path>,
}

/// The captured copy of the input and the text read from it.
pub(super) struct Captured {
    pub extraction: ExtractionResult,
    pub scoped_source: extract::ScopedSourceContext,
    pub folder_files: usize,
    /// The PDF whose pages later stages may show.
    pub visual_pdf: Option<PathBuf>,
    /// The captured copy that was read; `extraction` names the original.
    pub document_path: PathBuf,
    pub slide_render: Option<extract::slides::SlideRender>,
    /// Why a limit ended the stage early.
    pub stopped: Option<String>,
    pub usage: Option<StageUsage>,
}

pub(super) async fn capture_and_extract(
    app: &crate::emit::EventBus,
    selection: Selection<'_>,
    run_input_dir: &Path,
) -> Result<Captured, String> {
    let Selection {
        config,
        settings,
        paper_path,
        input_mode,
        stage_label,
        named_inputs,
        preprocessing_log,
    } = selection;
    let paper = Path::new(paper_path);
    let staged = extract::stage_selected_source(paper, input_mode, run_input_dir)?;
    let folder_files =
        reuse_artifacts::folder_file_limit(config, settings, input_mode == "folder", named_inputs);
    let scoped_source =
        reuse_artifacts::capture_source(staged, input_mode, run_input_dir, folder_files).await?;
    let captured_path = scoped_source.source_path.as_deref().unwrap_or(paper);
    let captured_path_text = captured_path.to_string_lossy();
    let mut captured_visual_pdf = if captured_path
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("pdf"))
    {
        Some(captured_path.to_path_buf())
    } else {
        None
    };

    // Extract paper text
    app.emit_event(
        "pipeline:stage",
        serde_json::json!({
            "stage": "extracting",
            "id": "extracting",
            "label": stage_label,
            "stepIds": [],
            "stepLabels": [],
        }),
    )
    .ok();
    let extract_start = std::time::Instant::now();
    let result = match input_mode {
        "folder" => extract::ingest_folder_async(&captured_path_text).await,
        "none" => Ok(extract::ingest_none()),
        _ => extract::extract(app, &captured_path_text, &config.extraction).await,
    };
    if is_cancelled() {
        return Err("Pipeline cancelled".into());
    }
    let mut preparation_stop = None;
    let mut extraction = match result {
        Ok(value) => value,
        Err(error) if crate::pipeline::budget::review::stopped(&error) => {
            preparation_stop = Some(error.clone());
            crate::models::ExtractionResult {
                text: String::new(),
                method: "incomplete".into(),
                source_path: captured_path_text.to_string(),
                paper_hash: extract::compute_hash(captured_path)?,
                quality_notes: vec![format!(
                    "Extraction stopped before a complete transcription was available: {error}"
                )],
            }
        }
        Err(error) => {
            crate::pipeline::logging::emit(
                app,
                format!("ERROR: document preparation failed: {error}"),
            );
            if let Some(path) = preprocessing_log {
                crate::pipeline::logging::emit(
                    app,
                    format!(
                        "Preprocessing log retained at {}",
                        crate::external_path::display_path(path)
                    ),
                );
            }
            return Err(error);
        }
    };
    let extraction_usage =
        report::take_stage_usage("extracting", stage_label, extract_start.elapsed());
    let slide_render = if preparation_stop.is_none()
        && input_mode == "document"
        && extract::slides::is_slide_source(&extraction)
    {
        crate::pipeline::logging::emit(app, "Rendering slide deck to PDF".into());
        let source = extraction.clone();
        let workspace = run_input_dir.join("slide-render");
        let rendered = crate::run_scope::spawn_blocking(move || {
            extract::slides::render_slide_pdf(&source, &workspace)
        })
        .await
        .map_err(|error| format!("Slide rendering task failed: {error}"))?;
        match rendered {
            Ok(rendered) => {
                captured_visual_pdf = rendered.pdf.clone();
                visuals::apply_slide_render_note(&mut extraction, &rendered);
                Some(rendered)
            }
            Err(error) if crate::pipeline::budget::review::stopped(&error) => {
                preparation_stop = Some(error);
                None
            }
            Err(error) => return Err(error),
        }
    } else {
        // Only document runs render page images from the companion PDF.
        if captured_visual_pdf.is_none() && input_mode == "document" {
            captured_visual_pdf = visuals::capture_companion_pdf(
                paper_path,
                &run_input_dir.join("visual-companion.pdf"),
                &mut extraction.quality_notes,
            );
        }
        None
    };
    let captured_document_path = std::path::PathBuf::from(&extraction.source_path);
    extraction.source_path = paper_path.to_string();
    let extract_secs = extract_start.elapsed().as_secs();
    crate::pipeline::logging::emit(
        app,
        format!(
            "Extracted via {} ({} chars, {}s)",
            extraction.method,
            extraction.text.len(),
            extract_secs
        ),
    );
    for note in &extraction.quality_notes {
        crate::pipeline::logging::emit(app, format!("WARNING: {note}"));
    }
    Ok(Captured {
        extraction,
        scoped_source,
        folder_files,
        visual_pdf: captured_visual_pdf,
        document_path: captured_document_path,
        slide_render,
        stopped: preparation_stop,
        usage: extraction_usage,
    })
}
