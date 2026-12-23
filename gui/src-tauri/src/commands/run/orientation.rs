//! Review planning over an already persisted document bundle.

use super::super::{is_cancelled, write_run_input_file};
use crate::pipeline::orient;

pub(super) struct OrientedDocument {
    pub(super) orientation: serde_json::Value,
    pub(super) orientation_path: String,
    pub(super) orientation_sampling: orient::OrientationSample,
    /// The planning stage's duration and model calls.
    pub(super) usage: Option<crate::models::StageUsage>,
    /// Absent when the run makes no overview.
    pub(super) _orient_tmp: Option<tempfile::NamedTempFile>,
}

impl OrientedDocument {
    /// A workflow of Pipeline checks reads the document itself. It gets an
    /// empty overview and no path to one.
    fn not_made(text: &str) -> Self {
        Self {
            orientation: serde_json::json!({}),
            orientation_path: String::new(),
            orientation_sampling: orient::OrientationSample::not_made(text),
            usage: None,
            _orient_tmp: None,
        }
    }
}

/// The planning stage's name in progress and usage summaries.
pub(super) fn stage_label(config: &crate::pipeline_config::PipelineConfig) -> &'static str {
    if crate::auto_review::uses_auto_review_contract(config) {
        "Choosing reviewers"
    } else {
        "Identifying content"
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) async fn prepare_orientation(
    app: &crate::emit::EventBus,
    recipe: &crate::commands::run_contract::OrientationRecipe,
    _input_mode: &str,
    config: &crate::pipeline_config::PipelineConfig,
    extraction: &crate::models::ExtractionResult,
    bundle: Option<&crate::document_bundle::DocumentBundle>,
    scoped_source_read_root: &Option<String>,
    run_input_dir: &tempfile::TempDir,
    run_writer: &mut Option<crate::runs::RunWriter>,
    author_note: Option<&str>,
    supporting_inputs: &[orient::SupportingInput],
) -> Result<OrientedDocument, String> {
    if !config.calls_model() {
        return Ok(OrientedDocument::not_made(&extraction.text));
    }
    // Every model step works from the document overview, so it comes first.
    let orientation_label = stage_label(config);
    app.emit_event(
        "pipeline:stage",
        serde_json::json!({
            "stage": "orienting",
            "id": "orienting",
            "label": orientation_label,
            "stepIds": [],
            "stepLabels": [],
        }),
    )
    .ok();
    let orient_start = std::time::Instant::now();
    let survey_template = Some(recipe.template.clone());
    let survey_schema = recipe.schema.clone();
    if let Some(preparation) = orient::document_preparation_snapshot(
        extraction,
        bundle,
        survey_schema.as_ref(),
        supporting_inputs,
    )? {
        run_writer
            .as_mut()
            .ok_or("Durable run workspace disappeared during document preparation")?
            .add_text(
                orient::PREPARATION_PATH,
                "Document preparation",
                "context",
                &preparation,
            )?;
    }
    let prepared = orient::build_paper_orientation(
        app,
        extraction,
        bundle,
        survey_template.as_deref(),
        survey_schema.as_ref(),
        scoped_source_read_root.as_deref(),
        author_note,
        run_writer.as_ref().map(|writer| writer.dir()),
        supporting_inputs,
    )
    .await?;
    let usage =
        super::report::take_stage_usage("orienting", orientation_label, orient_start.elapsed());
    let orient_secs = orient_start.elapsed().as_secs();
    app.emit_event(
        "pipeline:log",
        serde_json::json!({
            "line": format!("Review plan prepared ({}s)", orient_secs)
        }),
    )
    .ok();
    if is_cancelled() {
        return Err("Pipeline cancelled".into());
    }
    prepared.persist(
        run_writer
            .as_mut()
            .ok_or("Durable run workspace disappeared during review planning")?,
    )?;
    let orientation = prepared.orientation;

    let orientation_json = serde_json::to_string(&orientation)
        .map_err(|e| format!("Failed to serialize document overview: {e}"))?;
    let (orient_file, orientation_path) = write_run_input_file(
        run_input_dir.path(),
        "pipeline_orient_",
        ".json",
        &orientation_json,
        "orientation",
    )?;
    run_writer
        .as_mut()
        .ok_or_else(|| "Durable run workspace disappeared before orientation".to_string())?
        .add_text(
            "context/orientation.json",
            "Document overview",
            "context",
            &orientation_json,
        )
        .map_err(|error| format!("Could not save the document overview: {error}"))?;
    let orientation_sampling = orient::orientation_sample(&extraction.text);
    let sampling_json = serde_json::to_string_pretty(&orientation_sampling)
        .map_err(|error| format!("Could not serialize orientation coverage: {error}"))?;
    run_writer
        .as_mut()
        .ok_or_else(|| "Durable run workspace disappeared before orientation".to_string())?
        .add_text(
            orient::ORIENTATION_SAMPLING_PATH,
            "Document reading coverage",
            "context",
            &sampling_json,
        )
        .map_err(|error| format!("Could not save orientation sampling coverage: {error}"))?;
    let orient_bytes = orientation_json.len();
    app.emit_event(
        "pipeline:log",
        serde_json::json!({
            "line": format!("Document overview written to temp file ({orient_bytes} bytes)")
        }),
    )
    .ok();
    let _orient_tmp = Some(orient_file); // hold tempfile alive through step execution

    Ok(OrientedDocument {
        orientation,
        orientation_path,
        orientation_sampling,
        usage,
        _orient_tmp,
    })
}
