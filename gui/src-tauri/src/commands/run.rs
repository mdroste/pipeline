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
mod extraction;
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
    let extraction::Captured {
        mut extraction,
        scoped_source,
        folder_files,
        visual_pdf,
        document_path,
        slide_render,
        stopped,
        usage: extraction_usage,
    } = extraction::capture_and_extract(
        app,
        extraction::Selection {
            config: &config,
            settings: &settings,
            paper_path,
            input_mode,
            stage_label: input_processing_label,
            named_inputs: &provided_inputs,
            preprocessing_log: preprocessing_log.as_deref(),
        },
        run_input_dir.path(),
    )
    .await?;
    let mut input_identity = crate::runs::input_identity(
        paper_path,
        input_interpretation,
        &extraction.paper_hash,
        None,
    );

    input_identity.review_handoff_id = review_handoff_id;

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

    // Close/flush the preprocessing sink before copying it into the newly
    // addressable run directory.
    crate::pipeline::logging::set_log_sink(None);
    let (mut writer, artifact_write_dir) = create_run_workspace(
        app,
        &extraction.paper_hash,
        completion.start_meta(&settings),
        preprocessing_log.as_deref(),
    )?;
    if let Some(rendered) = &slide_render {
        visuals::retain_slide_render(&mut writer, rendered)?;
    }
    crate::pipeline::author_note::save(&mut writer, author_note.as_deref())?;
    crate::pipeline::style_examples::save(&mut writer, style_examples.as_deref())?;
    writer
        .add_text(
            crate::runs::WORKFLOW_SNAPSHOT_PATH,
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

    if let Some(error) = stopped {
        return preparation::finish(
            app,
            writer,
            preparation::StoppedPreparation {
                config: &config,
                extraction: &extraction,
                settings: &settings,
                completion,
                elapsed: pipeline_start.elapsed(),
                usage: extraction_usage.into_iter().collect(),
            },
            &error,
        );
    }

    let writer =
        visuals::collect_visual_artifacts(app, input_mode, visual_pdf, &mut extraction, writer)
            .await;

    if is_cancelled() {
        return Err("Pipeline cancelled".into());
    }

    // The blocking worker shares the extraction and hands it back when done.
    let shared_extraction = std::sync::Arc::new(extraction);
    let (mut writer, persisted) = document::build_and_persist_document_bundle(
        app,
        shared_extraction.clone(),
        document_path,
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
    let (scoped_source_path, scoped_source_read_root) = scoped_source.cli_roots();
    let inputs_start = std::time::Instant::now();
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
            let usage = preparation::collect_stage_usage(
                extraction_usage.into_iter().collect(),
                "extracting",
                input_processing_label,
                inputs_start.elapsed(),
            );
            return preparation::finish(
                app,
                writer,
                preparation::StoppedPreparation {
                    config: &config,
                    extraction: &extraction,
                    settings: &settings,
                    completion,
                    elapsed: pipeline_start.elapsed(),
                    usage,
                },
                &error,
            );
        }
        Err(error) => return Err(error),
    };
    // A supporting PDF may have needed its own model calls. Account for them
    // here even when the workflow makes no overview.
    let extraction_usage = preparation::collect_stage_usage(
        extraction_usage.into_iter().collect(),
        "extracting",
        input_processing_label,
        inputs_start.elapsed(),
    );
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
        &config,
        crate::pipeline::orient::OrientationInput {
            extraction: &extraction,
            bundle: document_bundle.as_ref(),
            template: Some(&recipe.template),
            schema: recipe.schema.as_ref(),
            source_read_root: scoped_source_read_root.as_deref(),
            author_note: author_note.as_deref(),
            artifact_root: None,
            supporting: &planning_inputs,
        },
        &mut writer,
    )
    .await
    {
        Ok(oriented) => oriented,
        Err(error) if crate::pipeline::budget::review::stopped(&error) => {
            let usage = preparation::collect_stage_usage(
                extraction_usage,
                "orienting",
                orientation::stage_label(&config),
                planning_start.elapsed(),
            );
            return preparation::finish(
                app,
                writer,
                preparation::StoppedPreparation {
                    config: &config,
                    extraction: &extraction,
                    settings: &settings,
                    completion,
                    elapsed: pipeline_start.elapsed(),
                    usage,
                },
                &error,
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
