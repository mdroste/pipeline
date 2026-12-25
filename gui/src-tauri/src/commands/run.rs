//! The first half of a new Review: capture and read the input, then plan.
//! [`execute`] runs the plan and saves the report, for re-runs as well.

use super::{
    begin_run_state, create_run_workspace, durable_variables, executor, extract, is_cancelled,
    load_run_snapshot, pipeline_config, preflight_run_storage, resolved_input_interpretation,
    start_preprocessing_log, validate_named_input_paths, validate_primary_input_selection,
    validate_runtime_bindings, RunCompletion, RunSnapshot,
};

mod document;
pub(super) mod execute;
mod inputs;
pub(super) mod orientation;
pub(super) mod preparation;
pub(super) mod report;
mod visuals;

// This orchestration boundary carries the immutable launch snapshot together
// with the user-supplied input maps and cancellation generation.
#[allow(clippy::too_many_arguments)]
pub(super) async fn run_pipeline_inner_with_snapshot(
    app: &crate::emit::EventBus,
    paper_path: &str,
    requested_input_interpretation: Option<&str>,
    diff: bool,
    provided_vars: std::collections::HashMap<String, String>,
    provided_inputs: std::collections::HashMap<String, String>,
    snapshot: Option<RunSnapshot>,
) -> Result<serde_json::Value, String> {
    super::run_storage::closing_stopped_run(run_new_review(
        app,
        paper_path,
        requested_input_interpretation,
        diff,
        provided_vars,
        provided_inputs,
        snapshot,
    ))
    .await
}

async fn run_new_review(
    app: &crate::emit::EventBus,
    paper_path: &str,
    requested_input_interpretation: Option<&str>,
    diff: bool,
    provided_vars: std::collections::HashMap<String, String>,
    provided_inputs: std::collections::HashMap<String, String>,
    snapshot: Option<RunSnapshot>,
) -> Result<serde_json::Value, String> {
    // A stop that landed before this point (during launch preflight, or while
    // queued) is already recorded in the run scope, which begin_run_state never
    // clears, so the run aborts at its first cancellation checkpoint.
    let _run_state = begin_run_state();
    let pipeline_start = std::time::Instant::now();
    // One immutable settings/profile snapshot defines the entire run. UI
    // edits made while providers are working take effect only on the next run.
    let snapshot = match snapshot {
        Some(snapshot) => snapshot,
        None => load_run_snapshot()?,
    };
    validate_primary_input_selection(
        &snapshot.config,
        Some(paper_path),
        requested_input_interpretation,
    )?;
    validate_named_input_paths(&snapshot.config, &provided_inputs, true)?;
    let RunSnapshot {
        review_handoff_id,
        author_note,
        style_examples,
        settings,
        mut config,
        profile_name,
        workflow_source,
        workflow_fingerprint,
        workflow_json,
        specialist_catalog_revision,
        agent_overrides,
        ..
    } = snapshot;
    pipeline_config::apply_agent_defaults(&mut config, &settings);
    let _settings_snapshot = crate::review_run::settings::freeze_for_run(settings.clone());
    let _budget = crate::pipeline::budget::review::begin(&settings, pipeline_start);

    let paper = std::path::Path::new(paper_path);

    // Effective run-time variables: the profile's declared defaults, overlaid
    // with whatever the caller provided. Unknown provided keys are kept (a
    // prompt may reference an ad-hoc var).
    let mut variables: std::collections::HashMap<String, String> = config
        .variables
        .iter()
        .map(|v| (v.key.clone(), v.default.clone()))
        .collect();
    variables.extend(provided_vars);
    validate_runtime_bindings(&config, &variables, &provided_inputs, true)?;
    let durable_variables = durable_variables(&config, &variables);
    crate::safety::validate_runtime_context(&variables, "Run variables")?;
    crate::safety::validate_runtime_context(&provided_inputs, "Named input paths")?;
    crate::pipeline_config::run_limits::validate_run_budget(&config, &settings)?;
    // A design runs as bound here: refuse an invalid one after the input checks
    // but before extraction or orientation spend anything. Adaptive reviews are
    // checked once orientation has assembled their steps.
    if !crate::auto_review::uses_auto_review_contract(&config) {
        crate::pipeline_config::validate_runtime_config(&config)?;
    }
    crate::pangram::require_approval(&config)?;
    let input_interpretation = resolved_input_interpretation(
        &config.extraction.input_mode,
        paper_path,
        requested_input_interpretation,
    );
    // Legacy callers omit the interpretation, so a folder resolves to
    // source_tree here without passing through the explicit-interpretation
    // validation above; re-apply the auto-contract rule on the resolved value.
    if input_interpretation == "source_tree"
        && crate::auto_review::uses_auto_review_contract(&config)
    {
        return Err(
            "This review reads a single document, not a browsable source tree. Select the \
             folder as a LaTeX project (if it contains the paper's TeX source), pick the paper \
             file directly, or switch to a folder-oriented workflow."
                .to_string(),
        );
    }
    let input_mode = match input_interpretation {
        "source_tree" => "folder",
        "none" => "none",
        _ => "document",
    };
    preflight_run_storage(paper)?;
    let input_processing_label = executor::input_processing_label(input_interpretation);
    let preprocessing_log = start_preprocessing_log();
    let preprocessing_message = if input_mode == "none" {
        input_processing_label.to_string()
    } else {
        format!("{input_processing_label} from {paper_path}")
    };
    crate::pipeline::logging::emit(app, preprocessing_message);

    let run_input_dir = tempfile::Builder::new()
        .prefix("pipeline_run_inputs_")
        .tempdir()
        .map_err(|e| format!("Failed to create run input directory: {e}"))?;
    let staged = extract::stage_selected_source(paper, input_mode, run_input_dir.path())?;
    let folder_files = super::reuse_artifacts::folder_file_limit(
        &config,
        &settings,
        input_mode == "folder",
        &provided_inputs,
    );
    let scoped_source = super::reuse_artifacts::capture_source(
        staged,
        input_mode,
        run_input_dir.path(),
        folder_files,
    )
    .await?;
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
            "label": input_processing_label,
            "stepIds": [],
            "stepLabels": [],
        }),
    )
    .ok();
    let extract_start = std::time::Instant::now();
    let extraction_result = match input_mode {
        "folder" => extract::ingest_folder_async(&captured_path_text).await,
        "none" => Ok(extract::ingest_none()),
        _ => extract::extract(app, &captured_path_text, &config.extraction).await,
    };
    if is_cancelled() {
        return Err("Pipeline cancelled".into());
    }
    let mut preparation_stop = None;
    let mut extraction = match extraction_result {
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
            if let Some(path) = preprocessing_log.as_ref() {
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
    let extraction_usage = report::take_stage_usage(
        "extracting",
        input_processing_label,
        extract_start.elapsed(),
    );
    let slide_render = if preparation_stop.is_none()
        && input_mode == "document"
        && extract::slides::is_slide_source(&extraction)
    {
        crate::pipeline::logging::emit(app, "Rendering slide deck to PDF".into());
        let source = extraction.clone();
        let workspace = run_input_dir.path().join("slide-render");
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
                &run_input_dir.path().join("visual-companion.pdf"),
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
    let mut input_identity = crate::runs::input_identity(
        paper_path,
        input_interpretation,
        &extraction.paper_hash,
        None,
    );

    input_identity.review_handoff_id = review_handoff_id;

    // Close/flush the preprocessing sink before copying it into the newly
    // addressable run directory.
    crate::pipeline::logging::set_log_sink(None);
    let (mut writer, artifact_write_dir) = create_run_workspace(
        app,
        &extraction.paper_hash,
        crate::runs::RunFinishMeta {
            author_note: author_note.clone(),
            input_path: paper_path.to_string(),
            input_mode: input_mode.to_string(),
            input_interpretation: input_interpretation.to_string(),
            input_identity: input_identity.clone(),
            profile_id: settings.active_profile.clone(),
            profile_name: profile_name.clone(),
            workflow_source: workflow_source.clone(),
            workflow_fingerprint: workflow_fingerprint.clone(),
            specialist_catalog_revision: specialist_catalog_revision.clone(),
            provider: settings.preferred_provider.clone(),
            variables: durable_variables.clone(),
            ..Default::default()
        },
        preprocessing_log.as_deref(),
    )?;
    if let Some(rendered) = &slide_render {
        visuals::retain_slide_render(&mut writer, rendered)?;
    }
    crate::pipeline::author_note::save(&mut writer, author_note.as_deref())?;
    crate::pipeline::style_examples::save(&mut writer, style_examples.as_deref())?;
    writer
        .add_text(
            "context/workflow.json",
            "Workflow snapshot",
            "context",
            &workflow_json,
        )
        .map_err(|error| format!("Could not save the workflow snapshot: {error}"))?;
    super::rerun::save_agent_overrides(&mut writer, agent_overrides.as_ref())?;
    writer
        .add_text(
            crate::runs::DOCUMENT_TEXT_PATH,
            "Readable document",
            "document",
            &extraction.text,
        )
        .map_err(|error| format!("Could not save the extracted document: {error}"))?;
    if extraction.method == "paddleocr-vl-full" {
        match crate::pipeline::extract::read_paddle_structure_json_for_method(
            &extraction.paper_hash,
            &extraction.method,
        ) {
            Ok(Some(structure)) => {
                if let Err(e) = writer.add_text(
                    "context/paddle_structure.json",
                    "PaddleOCR-VL full-parser structure",
                    "context",
                    &structure,
                ) {
                    crate::pipeline::logging::emit(app, format!("WARNING: {e}"));
                }
            }
            Ok(None) => {}
            Err(e) => {
                crate::pipeline::logging::emit(
                    app,
                    format!("WARNING: could not retain PaddleOCR-VL structure: {e}"),
                );
            }
        }
    }

    let mut completion = RunCompletion {
        author_note: author_note.clone(),
        input_path: paper_path.to_string(),
        input_mode: input_mode.to_string(),
        input_interpretation: input_interpretation.to_string(),
        input_identity,
        profile_name,
        workflow_source,
        workflow_fingerprint,
        specialist_catalog_revision,
        variables: durable_variables,
        extra_inputs: Default::default(),
        extra_input_sources: provided_inputs.clone(),
        parent_run_id: None,
    };
    if let Some(error) = preparation_stop {
        return preparation::finish(
            app,
            writer,
            &config,
            &extraction,
            &settings,
            completion,
            pipeline_start.elapsed(),
            &error,
            extraction_usage.into_iter().collect(),
        );
    }

    let writer = visuals::collect_visual_artifacts(
        app,
        input_mode,
        captured_visual_pdf,
        &mut extraction,
        writer,
    )
    .await;

    if is_cancelled() {
        return Err("Pipeline cancelled".into());
    }

    // The blocking worker shares the extraction and hands it back when done.
    let shared_extraction = std::sync::Arc::new(extraction);
    let (mut writer, persisted) = document::build_and_persist_document_bundle(
        app,
        shared_extraction.clone(),
        captured_document_path,
        writer,
    )
    .await;
    extraction = std::sync::Arc::try_unwrap(shared_extraction)
        .unwrap_or_else(|shared| shared.as_ref().clone());
    let document::PersistedDocument {
        bundle: document_bundle,
        json: bundle_json,
        markdown: bundle_markdown,
    } = persisted?;

    super::reuse_artifacts::retain_source(&scoped_source, &mut writer)?;
    let scoped_source_path = scoped_source
        .source_path
        .as_deref()
        .and_then(|path| crate::pipeline::cli_paths::normalize_cli_root(&path.to_string_lossy()))
        .unwrap_or_default();
    let scoped_source_read_root = scoped_source
        .read_root
        .as_deref()
        .and_then(|path| crate::pipeline::cli_paths::normalize_cli_root(&path.to_string_lossy()));
    let inputs::NamedInputs {
        resolved_inputs,
        persisted_inputs,
        // Held until the steps have read them.
        extra_tmps: _extra_tmps,
        runtime_extra_sources,
        extra_sources,
        planning_inputs,
    } = match inputs::capture_named_inputs(
        app,
        &config,
        &provided_inputs,
        folder_files,
        &run_input_dir,
        &mut writer,
    )
    .await
    {
        Ok(inputs) => inputs,
        Err(error) if crate::pipeline::budget::review::stopped(&error) => {
            // Reading supporting files is part of reading the document.
            let usage = preparation::stopped_stage_usage(
                extraction_usage.into_iter().collect(),
                "extracting",
                input_processing_label,
                std::time::Duration::ZERO,
            );
            return preparation::finish(
                app,
                writer,
                &config,
                &extraction,
                &settings,
                completion,
                pipeline_start.elapsed(),
                &error,
                usage,
            );
        }
        Err(error) => return Err(error),
    };
    let source_record =
        super::rerun::files::read_run_file_in(writer.dir(), "context/source-snapshot.json")?;
    let recipe = super::run_contract::OrientationRecipe::new(
        &config,
        &settings,
        input_mode,
        &extraction.text,
        Some(&source_record),
        author_note.as_deref(),
        &extraction.quality_notes,
        &planning_inputs,
    )?;
    let usage_before_planning = crate::pipeline::logging::run_usage();
    let planning_start = std::time::Instant::now();
    let orientation::OrientedDocument {
        orientation,
        orientation_sampling,
        usage: orientation_usage,
    } = match orientation::prepare_orientation(
        app,
        &recipe,
        input_mode,
        &config,
        &extraction,
        document_bundle.as_ref(),
        &scoped_source_read_root,
        &mut writer,
        author_note.as_deref(),
        &planning_inputs,
    )
    .await
    {
        Ok(oriented) => oriented,
        Err(error) if crate::pipeline::budget::review::stopped(&error) => {
            let usage = preparation::stopped_stage_usage(
                extraction_usage.into_iter().collect(),
                "orienting",
                orientation::stage_label(&config),
                planning_start.elapsed(),
            );
            return preparation::finish(
                app,
                writer,
                &config,
                &extraction,
                &settings,
                completion,
                pipeline_start.elapsed(),
                &error,
                usage,
            );
        }
        Err(error) => return Err(error),
    };
    completion.extra_inputs = persisted_inputs;
    completion.extra_input_sources = extra_sources;
    let text = bundle_markdown.unwrap_or_else(|| extraction.text.clone());
    execute::execute_review(execute::PlannedReview {
        app,
        started: pipeline_start,
        usage_before_planning,
        settings: &settings,
        config: &config,
        recipe: &recipe,
        author_note: author_note.as_deref(),
        style_examples: style_examples.as_deref(),
        writer,
        artifact_write_dir,
        run_input_dir: run_input_dir.path(),
        orientation_notes: extraction.quality_notes.clone(),
        extraction,
        document: execute::PlannedDocument {
            bundle: document_bundle,
            bundle_json,
            text,
        },
        orientation,
        orientation_sampling,
        source_path: scoped_source_path,
        variables: &variables,
        named_texts: resolved_inputs,
        named_sources: runtime_extra_sources,
        stage_usage: extraction_usage
            .into_iter()
            .chain(orientation_usage)
            .collect(),
        completion,
        origin: execute::Origin::New { compare: diff },
    })
    .await
}
