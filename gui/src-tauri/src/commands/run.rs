use super::*;

mod document;
mod inputs;
mod orientation;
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
    let _settings_snapshot = crate::settings::freeze_for_run(settings.clone());
    let _budget = crate::pipeline::review_budget::begin(&settings, pipeline_start);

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
    crate::safety::validate_run_budget(&config, &settings)?;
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
        Err(error) if crate::pipeline::review_budget::stopped(&error) => {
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
                        crate::file_viewer::display_path(path)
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
            Err(error) if crate::pipeline::review_budget::stopped(&error) => {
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
    let (mut run_writer, artifact_write_dir) = create_run_workspace(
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
    if let Some(w) = run_writer.as_mut() {
        if let Some(rendered) = &slide_render {
            visuals::retain_slide_render(w, rendered)?;
        }
        crate::pipeline::author_note::save(w, author_note.as_deref())?;
        crate::pipeline::style_examples::save(w, style_examples.as_deref())?;
        w.add_text(
            "context/workflow.json",
            "Workflow snapshot",
            "context",
            &workflow_json,
        )
        .map_err(|error| format!("Could not save the workflow snapshot: {error}"))?;
        super::rerun::save_agent_overrides(w, agent_overrides.as_ref())?;
        w.add_text(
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
                    if let Err(e) = w.add_text(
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
    }

    let mut completion = RunCompletion {
        author_note: author_note.clone(),
        input_path: paper_path.to_string(),
        input_mode: input_mode.to_string(),
        input_interpretation: input_interpretation.to_string(),
        input_identity: input_identity.clone(),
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
            run_writer,
            &config,
            &extraction,
            &settings,
            completion,
            pipeline_start.elapsed(),
            &error,
            extraction_usage.into_iter().collect(),
        );
    }

    visuals::collect_visual_artifacts(
        app,
        input_mode,
        captured_visual_pdf,
        &mut extraction,
        &mut run_writer,
    )
    .await;

    if is_cancelled() {
        return Err("Pipeline cancelled".into());
    }

    // The blocking worker shares the extraction and hands it back when done.
    let shared_extraction = std::sync::Arc::new(extraction);
    let persisted = document::build_and_persist_document_bundle(
        app,
        shared_extraction.clone(),
        captured_document_path,
        &mut run_writer,
    )
    .await;
    extraction = std::sync::Arc::try_unwrap(shared_extraction)
        .unwrap_or_else(|shared| shared.as_ref().clone());
    let document::PersistedDocument {
        bundle: document_bundle,
        json: bundle_json,
        markdown: bundle_markdown,
    } = persisted?;

    if let Some(writer) = run_writer.as_mut() {
        super::reuse_artifacts::retain_source(&scoped_source, writer)?;
    }
    let scoped_source_path = scoped_source
        .source_path
        .as_deref()
        .and_then(|path| crate::pipeline::claude::normalize_cli_root(&path.to_string_lossy()))
        .unwrap_or_default();
    let scoped_source_read_root = scoped_source
        .read_root
        .as_deref()
        .and_then(|path| crate::pipeline::claude::normalize_cli_root(&path.to_string_lossy()));
    let inputs::NamedInputs {
        resolved_inputs,
        persisted_inputs,
        extra_tmps,
        runtime_extra_sources,
        extra_sources,
        planning_inputs,
    } = match inputs::capture_named_inputs(
        app,
        &config,
        &provided_inputs,
        folder_files,
        &run_input_dir,
        &mut run_writer,
    )
    .await
    {
        Ok(inputs) => inputs,
        Err(error) if crate::pipeline::review_budget::stopped(&error) => {
            // Reading supporting files is part of reading the document.
            let usage = preparation::stopped_stage_usage(
                extraction_usage.into_iter().collect(),
                "extracting",
                input_processing_label,
                std::time::Duration::ZERO,
            );
            return preparation::finish(
                app,
                run_writer,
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
    let source_record = super::rerun::files::read_run_file_in(
        run_writer.as_ref().ok_or("Missing Review workspace")?.dir(),
        "context/source-snapshot.json",
    )?;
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
    let usage_before_orientation = crate::pipeline::logging::run_usage();
    let planning_start = std::time::Instant::now();
    let orientation::OrientedDocument {
        orientation,
        orientation_path,
        orientation_sampling,
        usage: orientation_usage,
        _orient_tmp,
    } = match orientation::prepare_orientation(
        app,
        &recipe,
        input_mode,
        &config,
        &extraction,
        document_bundle.as_ref(),
        &scoped_source_read_root,
        &run_input_dir,
        &mut run_writer,
        author_note.as_deref(),
        &planning_inputs,
    )
    .await
    {
        Ok(oriented) => oriented,
        Err(error) if crate::pipeline::review_budget::stopped(&error) => {
            let usage = preparation::stopped_stage_usage(
                extraction_usage.into_iter().collect(),
                "orienting",
                orientation::stage_label(&config),
                planning_start.elapsed(),
            );
            return preparation::finish(
                app,
                run_writer,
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
    // Review limits count document preparation and orientation too.
    let budget_start = executor::budget::BudgetStart::after_orientation(
        pipeline_start,
        &usage_before_orientation,
        &settings,
    )
    .await;

    // Adaptive reviews store only their stable core skeleton. Once the
    // validated router has selected allowlisted IDs, assemble this run's
    // small concrete workflow before any step scheduling or budget checks.
    let mut execution_config = crate::auto_review::materialize_config(&config, &orientation)?;
    crate::auto_review::apply_specialist_models(&mut execution_config, &config, &settings);
    pipeline_config::apply_agent_defaults(&mut execution_config, &settings);
    crate::pipeline::style_examples::apply(&mut execution_config, style_examples.as_deref());
    crate::pipeline_config::validate_runtime_config(&execution_config)?;
    crate::safety::validate_run_budget(&execution_config, &settings)?;

    // New steps receive the readable bundle projection. Runs where bundle
    // construction was unavailable receive the exact canonical document.
    let paper_document_text = bundle_markdown.as_deref().unwrap_or(&extraction.text);
    let (_paper_tmp, paper_text_path) = write_run_input_file(
        run_input_dir.path(),
        "pipeline_document_",
        ".md",
        paper_document_text,
        "document-view",
    )?;
    let mut _bundle_tmp = None;
    let document_bundle_path = if let Some(json) = bundle_json.as_deref() {
        let (file, path) = write_run_input_file(
            run_input_dir.path(),
            "pipeline_document_bundle_",
            ".json",
            json,
            "document-bundle",
        )?;
        _bundle_tmp = Some(file);
        path
    } else {
        String::new()
    };

    // {paper_type} resolves only for paper-shaped surveys; empty otherwise.
    let paper_type = crate::models::paper_view(&orientation)
        .map(|v| v.metadata.paper_type.to_string())
        .unwrap_or_default();
    let survey_hint = crate::models::survey_hint(&orientation);

    if is_cancelled() {
        return Err("Pipeline cancelled".into());
    }

    let writer = run_writer.as_mut().ok_or("Missing Review workspace")?;
    let mut contract = super::run_contract::ExecutionContract::build(
        &execution_config,
        &settings,
        &recipe,
        &orientation,
        extraction.quality_notes.clone(),
        author_note.as_deref(),
        &variables,
        &persisted_inputs,
        writer.artifacts(),
    )?;
    contract.save(writer, std::iter::empty())?;
    let result = executor::budget::counted_from(
        budget_start,
        executor::execute_steps(crate::pipeline::executor::ExecutionRequest {
            app,
            config: &execution_config,
            variables: &variables,
            extra_inputs: &resolved_inputs,
            extra_input_sources: &runtime_extra_sources,
            preloaded: &std::collections::HashMap::new(),
            write_dir: artifact_write_dir.as_deref(),
            settings: &settings,
            author_note: author_note.as_deref(),
            sources: crate::pipeline::executor::ExecutionSources {
                orientation_path: &orientation_path,
                orientation_value: &orientation,
                paper_text_path: &paper_text_path,
                document_bundle_path: &document_bundle_path,
                source_path: &scoped_source_path,
                paper_type: &paper_type,
                survey_hint: &survey_hint,
            },
        }),
    )
    .await?;
    drop(extra_tmps); // keep temp files alive until steps have run

    // Steps are done — close the write window before rendering/reconciling.

    if is_cancelled() {
        return Err("Pipeline cancelled".into());
    }

    let mut report = report::assemble_report(
        app,
        &mut run_writer,
        &execution_config,
        result,
        &extraction,
        &document_bundle,
        &orientation_sampling,
        orientation,
        &scoped_source_path,
        &runtime_extra_sources,
    );
    report.stage_usage = extraction_usage
        .into_iter()
        .chain(orientation_usage)
        .collect();

    // Comparing with the previous review calls a model, so a workflow of
    // Pipeline checks does it only when asked.
    let diff_text =
        if diff || (settings.auto_revision_reconciliation && execution_config.calls_model()) {
            let workflow = crate::runs::WorkflowIdentity {
                profile_id: &settings.active_profile,
                source: &completion.workflow_source,
            };
            revision_diff(app, &input_identity, &workflow, &mut report).await
        } else {
            None
        };
    let elapsed = pipeline_start.elapsed();
    let markdown = output::render_markdown(
        &report,
        &completion.profile_name,
        diff_text.as_deref(),
        elapsed,
        &settings,
    );

    completion.extra_inputs = persisted_inputs;
    completion.extra_input_sources = extra_sources;
    complete_run(
        app,
        run_writer,
        &report,
        &markdown,
        &extraction.text,
        elapsed,
        &settings,
        completion,
    )
}

/// The comparison with this paper's previous Review. When one was asked for
/// and cannot be made, the report says so: a missing section must not read as
/// a paper with nothing to compare.
async fn revision_diff(
    app: &crate::emit::EventBus,
    identity: &crate::runs::InputIdentity,
    workflow: &crate::runs::WorkflowIdentity<'_>,
    report: &mut crate::models::PipelineReport,
) -> Option<String> {
    let handoffs = match identity.review_handoff_id.clone() {
        Some(id) => crate::workbench::runtime::run_store(move |store| {
            crate::workbench::release::paper_handoffs(&store, &id)
        })
        .await
        .map_err(|error| error.message),
        None => Ok(Vec::new()),
    };
    let prior =
        handoffs.and_then(|handoffs| crate::runs::load_prior_report(identity, &handoffs, workflow));
    let compared = match prior {
        Ok(crate::runs::PriorReport::None) => return None,
        Ok(crate::runs::PriorReport::OtherWorkflow) => {
            report.quality.limitations.push("Only other workflows have reviewed this document before, so this report has no comparison with an earlier one.".into());
            return None;
        }
        Ok(crate::runs::PriorReport::Same(prior)) => {
            match crate::pipeline::review_budget::check() {
                Ok(()) => reconcile::reconcile(app, &prior, report).await,
                Err(error) => Err(format!("Revision comparison skipped: {error}")),
            }
        }
        Err(error) => Err(error),
    };
    match compared {
        Ok(diff) => Some(diff),
        Err(error) => {
            record_failed_revision_diff(app, report, &error);
            None
        }
    }
}

fn record_failed_revision_diff(
    app: &crate::emit::EventBus,
    report: &mut crate::models::PipelineReport,
    error: &str,
) {
    crate::pipeline::logging::emit(app, format!("WARNING: revision diff failed: {error}"));
    report.quality.limitations.push(if crate::pipeline::review_budget::stopped(error) {
        format!("Revision comparison stopped because the review limit was reached; this report has no revision diff. {error}")
    } else {
        "The comparison with the previous Review of this paper could not be completed, so this report has no revision diff.".to_string()
    });
}

#[cfg(test)]
mod revision_diff_tests {
    use super::*;

    #[derive(Default)]
    struct Lines(std::sync::Mutex<Vec<String>>);

    impl crate::emit::Events for Lines {
        fn emit_event(
            &self,
            event: &str,
            payload: serde_json::Value,
        ) -> Result<(), crate::emit::EmitError> {
            if event == "pipeline:log" {
                self.0.lock().unwrap().push(payload.to_string());
            }
            Ok(())
        }
    }

    #[test]
    fn a_failed_revision_diff_is_named_in_the_report_and_the_log() {
        let lines = std::sync::Arc::new(Lines::default());
        let app: crate::emit::EventBus = lines.clone();
        let mut report = crate::models::PipelineReport {
            orientation: serde_json::Value::Null,
            step_outputs: Vec::new(),
            stage_usage: Vec::new(),
            failed_steps: Vec::new(),
            products: Default::default(),
            quality: crate::models::ReportQuality {
                schema_version: 2,
                status: "done".into(),
                ..Default::default()
            },
            referee_reports: Vec::new(),
            editor: None,
            report_date: chrono::Local::now().date_naive(),
            paper_hash: "test".into(),
        };

        record_failed_revision_diff(&app, &mut report, "You've hit your limit");

        let markdown = crate::output::render_markdown(
            &report,
            "Paper Review",
            None,
            std::time::Duration::from_secs(1),
            &crate::settings::Settings::default(),
        );
        assert!(markdown.contains("no revision diff"), "{markdown}");
        assert!(lines
            .0
            .lock()
            .unwrap()
            .iter()
            .any(|line| line.contains("revision diff failed: You've hit your limit")));

        record_failed_revision_diff(
            &app,
            &mut report,
            "Not started: this Review reached its limit of 2 model calls (2 made or reserved)",
        );
        assert!(report
            .quality
            .limitations
            .last()
            .unwrap()
            .contains("review limit was reached"));
        assert!(report
            .quality
            .limitations
            .last()
            .unwrap()
            .contains("2 model calls"));
    }
}
