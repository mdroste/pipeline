//! The half of a Review that new reviews and re-runs share: add the plan's
//! reviewers to the workflow, check it, run it, and save the report.
//!
//! The halves before it differ on purpose. A new review captures and reads its
//! input and always plans. A re-run restores what its parent captured and
//! plans only when the saved plan no longer fits. [`Origin`] names what still
//! differs from here on.

use super::super::rerun::ParentReview;
use super::super::run_contract::{ExecutionContract, OrientationRecipe};
use super::super::{complete_run, is_cancelled, write_run_input_file, RunCompletion};
use super::report;
use crate::models::{ExtractionResult, StageUsage};
use crate::pipeline::{executor, orient, reconcile};
use crate::pipeline_config::{self, PipelineConfig};
use crate::runs::RunWriter;
use std::collections::HashMap;

/// A Review whose document is saved and whose plan is ready.
pub(in crate::commands) struct PlannedReview<'a> {
    pub app: &'a crate::emit::EventBus,
    /// When the Review began; its time limit and duration count from here.
    pub started: std::time::Instant,
    pub usage_before_planning: crate::models::CallUsage,
    pub settings: &'a crate::settings::Settings,
    /// The workflow as chosen, before the plan adds its reviewers.
    pub config: &'a PipelineConfig,
    pub recipe: &'a OrientationRecipe,
    pub author_note: Option<&'a str>,
    pub style_examples: Option<&'a str>,
    pub writer: RunWriter,
    pub artifact_write_dir: String,
    /// Private folder for the files the steps read. The caller owns it, so it
    /// outlives them.
    pub run_input_dir: &'a std::path::Path,
    pub extraction: ExtractionResult,
    pub document: PlannedDocument,
    pub orientation: serde_json::Value,
    pub orientation_sampling: orient::OrientationSample,
    /// The extraction notes the plan was made with.
    pub orientation_notes: Vec<String>,
    /// The captured source, or empty when there is none.
    pub source_path: String,
    pub variables: &'a HashMap<String, String>,
    /// Named inputs by key: the extracted text, and the captured source.
    pub named_texts: HashMap<String, String>,
    pub named_sources: HashMap<String, String>,
    /// The model calls and time of the stages that already ran.
    pub stage_usage: Vec<StageUsage>,
    pub completion: RunCompletion,
    pub origin: Origin,
}

pub(in crate::commands) struct PlannedDocument {
    pub bundle: Option<crate::document_bundle::DocumentBundle>,
    pub bundle_json: Option<String>,
    /// The readable projection of the bundle, or the exact extracted text when
    /// there is no valid bundle.
    pub text: String,
}

pub(in crate::commands) enum Origin {
    /// Only a new review can have a changed document, so only it is compared
    /// with the previous review of the paper: always when `compare` is set,
    /// and otherwise when the setting asks for it.
    New { compare: bool },
    /// Only a re-run can take finished steps from its parent, and only it can
    /// find that its plan needs files the parent never captured.
    Rerun(Box<ParentReview>),
}

/// The steps this run executes. Adaptive reviews store only their stable core;
/// once the validated plan has selected allowlisted reviewers, this assembles
/// the concrete workflow before anything is scheduled or budgeted.
fn planned_steps(
    config: &PipelineConfig,
    orientation: &serde_json::Value,
    settings: &crate::settings::Settings,
    style_examples: Option<&str>,
) -> Result<PipelineConfig, String> {
    let mut steps = crate::auto_review::materialize_config(config, orientation)?;
    crate::auto_review::apply_specialist_models(&mut steps, config, settings);
    pipeline_config::apply_agent_defaults(&mut steps, settings);
    crate::pipeline::style_examples::apply(&mut steps, style_examples);
    pipeline_config::validate_runtime_config(&steps)?;
    crate::pipeline_config::run_limits::validate_run_budget(&steps, settings)?;
    Ok(steps)
}

pub(in crate::commands) async fn execute_review(
    review: PlannedReview<'_>,
) -> Result<serde_json::Value, String> {
    let PlannedReview {
        app,
        started,
        usage_before_planning,
        settings,
        config,
        recipe,
        author_note,
        style_examples,
        mut writer,
        artifact_write_dir,
        run_input_dir,
        extraction,
        document,
        orientation,
        orientation_sampling,
        orientation_notes,
        source_path,
        variables,
        named_texts,
        named_sources,
        stage_usage,
        completion,
        origin,
    } = review;
    // Review limits count document preparation and planning too.
    let budget_start = crate::pipeline::budget::BudgetStart::after_orientation(
        started,
        &usage_before_planning,
        settings,
    )
    .await;
    let execution_config = planned_steps(config, &orientation, settings, style_examples)?;
    if let Origin::Rerun(parent) = &origin {
        parent.require_captured(
            &execution_config,
            &source_path,
            completion.extra_inputs.keys(),
            &named_sources,
            document.bundle.as_ref(),
        )?;
    }

    // Files for the steps to read, beside the staged source. Their handles
    // delete them, so they are held until the steps end.
    let mut held = Vec::new();
    let mut stage = |prefix: &str, suffix: &str, text: &str, label: &str| {
        write_run_input_file(run_input_dir, prefix, suffix, text, label).map(|(file, path)| {
            held.push(file);
            path
        })
    };
    let paper_text_path = stage("pipeline_document_", ".md", &document.text, "document-view")?;
    let document_bundle_path = match document.bundle_json.as_deref() {
        Some(json) => stage(
            "pipeline_document_bundle_",
            ".json",
            json,
            "document-bundle",
        )?,
        None => String::new(),
    };
    let orientation_path = if config.makes_overview() {
        let json = serde_json::to_string(&orientation)
            .map_err(|error| format!("Failed to serialize document overview: {error}"))?;
        let path = stage("pipeline_orient_", ".json", &json, "orientation")?;
        crate::pipeline::logging::emit(
            app,
            format!(
                "Document overview written to temp file ({} bytes)",
                json.len()
            ),
        );
        path
    } else {
        String::new()
    };

    let mut contract = ExecutionContract::build(
        &execution_config,
        settings,
        recipe,
        &orientation,
        orientation_notes,
        author_note,
        variables,
        &completion.extra_inputs,
        writer.artifacts(),
    )?;
    let parent_id = completion.parent_run_id.clone().unwrap_or_default();
    let (compare, preloaded) = match origin {
        Origin::New { compare } => (Some(compare), HashMap::new()),
        Origin::Rerun(parent) => {
            let changed = contract.changed_steps(parent.contract.as_ref());
            let reused = parent
                .reusable_steps(app, &execution_config, changed, writer.dir())
                .await?;
            (None, reused)
        }
    };
    contract.save(
        &mut writer,
        preloaded.keys().map(|id| (id.clone(), parent_id.clone())),
    )?;
    // Checked once the plan's record is saved, so a Resume of a Review that
    // stopped here does not plan again.
    if is_cancelled() {
        return Err("Pipeline cancelled".into());
    }

    // {paper_type} resolves only for paper-shaped surveys; empty otherwise.
    let paper_type = crate::models::paper_view(&orientation)
        .map(|view| view.metadata.paper_type.to_string())
        .unwrap_or_default();
    let survey_hint = crate::models::survey_hint(&orientation);
    let result = crate::pipeline::budget::counted_from(
        budget_start,
        executor::execute_steps(executor::ExecutionRequest {
            app,
            config: &execution_config,
            variables,
            extra_inputs: &named_texts,
            extra_input_sources: &named_sources,
            preloaded: &preloaded,
            write_dir: Some(&artifact_write_dir),
            settings,
            author_note,
            sources: executor::ExecutionSources {
                orientation_path: &orientation_path,
                orientation_value: &orientation,
                paper_text_path: &paper_text_path,
                document_bundle_path: &document_bundle_path,
                source_path: &source_path,
                paper_type: &paper_type,
                survey_hint: &survey_hint,
            },
        }),
    )
    .await?;
    drop(held);
    if is_cancelled() {
        return Err("Pipeline cancelled".into());
    }

    let mut report = report::assemble_report(
        app,
        &mut writer,
        &execution_config,
        result,
        &extraction,
        &document.bundle,
        &orientation_sampling,
        orientation,
        &source_path,
        &named_sources,
    );
    report.stage_usage = stage_usage;

    // Comparing with the previous review calls a model, so a workflow of
    // Pipeline checks does it only when asked.
    let compares = compare.is_some_and(|asked| {
        asked || (settings.auto_revision_reconciliation && execution_config.calls_model())
    });
    let diff_text = if compares {
        let workflow = crate::runs::WorkflowIdentity {
            profile_id: &settings.active_profile,
            source: &completion.workflow_source,
        };
        revision_diff(app, &completion.input_identity, &workflow, &mut report).await?
    } else {
        None
    };
    let elapsed = started.elapsed();
    let markdown = crate::output::render_markdown(
        &report,
        &completion.profile_name,
        diff_text.as_deref(),
        elapsed,
        settings,
    );
    complete_run(
        app,
        writer,
        &report,
        &markdown,
        &extraction.text,
        elapsed,
        settings,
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
) -> Result<Option<String>, String> {
    let handoffs = match identity.review_handoff_id.clone() {
        Some(id) => crate::workbench::store::run_store(move |store| {
            crate::workbench::release::paper_handoffs(&store, &id)
        })
        .await
        .map_err(|error| error.message),
        None => Ok(Vec::new()),
    };
    let prior =
        handoffs.and_then(|handoffs| crate::runs::load_prior_report(identity, &handoffs, workflow));
    let compared = match prior {
        Ok(crate::runs::PriorReport::None) => return Ok(None),
        Ok(crate::runs::PriorReport::OtherWorkflow) => {
            report.quality.limitations.push("Only other workflows have reviewed this document before, so this report has no comparison with an earlier one.".into());
            return Ok(None);
        }
        Ok(crate::runs::PriorReport::Same(prior)) => {
            match crate::pipeline::budget::review::check() {
                Ok(()) => reconcile::reconcile(app, &prior, report).await,
                Err(error) => Err(format!("Revision comparison skipped: {error}")),
            }
        }
        Err(error) => Err(error),
    };
    if is_cancelled() {
        return Err("Pipeline cancelled".into());
    }
    match compared {
        Ok(diff) => Ok(Some(diff)),
        Err(error) if crate::cancellation::is_pipeline_cancellation_error(&error) => Err(error),
        Err(error) => {
            record_failed_revision_diff(app, report, &error);
            Ok(None)
        }
    }
}

fn record_failed_revision_diff(
    app: &crate::emit::EventBus,
    report: &mut crate::models::PipelineReport,
    error: &str,
) {
    crate::pipeline::logging::emit(app, format!("WARNING: revision diff failed: {error}"));
    report.quality.limitations.push(if crate::pipeline::budget::review::stopped(error) {
        let label = "Revision comparison";
        report.quality.status = "partial".into();
        report.quality.failed_steps.push(label.into());
        report.failed_steps.push(crate::models::StepFailure {
            step_id: "reconciliation".into(),
            step_label: label.into(),
            phase: "reconciliation".into(),
            error: error.into(),
            ..Default::default()
        });
        format!("Revision comparison stopped because the review limit was reached; this report has no revision diff. {error}")
    } else {
        "The comparison with the previous Review of this paper could not be completed, so this report has no revision diff.".to_string()
    });
}

#[cfg(test)]
mod revision_diff_tests {
    use super::*;

    #[test]
    fn a_failed_revision_diff_is_named_in_the_report_and_the_log() {
        let lines = std::sync::Arc::new(crate::emit::Recorded::default());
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
        assert!(report.failed_steps.is_empty());
        assert_eq!(report.quality.status, "done");
        assert!(lines.payloads().iter().any(|line| line["line"]
            .as_str()
            .unwrap()
            .contains("revision diff failed: You've hit your limit")));

        record_failed_revision_diff(
            &app,
            &mut report,
            "Not started: this Review reached its limit of 2 model calls (2 made or reserved)",
        );
        assert_eq!(report.quality.status, "partial");
        assert_eq!(report.failed_steps.len(), 1);
        assert_eq!(report.failed_steps[0].step_id, "reconciliation");
        assert_eq!(report.quality.failed_steps, ["Revision comparison"]);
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

#[cfg(test)]
mod tests {
    use super::*;

    // The plan may have cost several model calls. Its record is what lets a
    // Resume use it again.
    #[tokio::test]
    async fn a_stop_before_the_first_step_keeps_the_record_of_the_plan() {
        let root = tempfile::tempdir().unwrap();
        let inputs = tempfile::tempdir().unwrap();
        let app: crate::emit::EventBus = std::sync::Arc::new(crate::emit::NullEvents);
        let settings = crate::settings::Settings::default();
        let config = pipeline_config::workflow_template().unwrap().config;
        let recipe =
            OrientationRecipe::new(&config, &settings, "document", "Text", None, None, &[], &[])
                .unwrap();
        let writer = RunWriter::create_in(root.path(), "stopped-before-steps").unwrap();
        let folder = writer.dir().to_owned();
        let variables = HashMap::new();
        let review = PlannedReview {
            app: &app,
            started: std::time::Instant::now(),
            usage_before_planning: Default::default(),
            settings: &settings,
            config: &config,
            recipe: &recipe,
            author_note: None,
            style_examples: None,
            artifact_write_dir: folder.join("artifacts").to_string_lossy().into_owned(),
            writer,
            run_input_dir: inputs.path(),
            extraction: ExtractionResult {
                text: "Text".into(),
                method: "test".into(),
                source_path: "paper.md".into(),
                paper_hash: "test".into(),
                quality_notes: Vec::new(),
            },
            document: PlannedDocument {
                bundle: None,
                bundle_json: None,
                text: "Text".into(),
            },
            orientation: serde_json::json!({}),
            orientation_sampling: orient::orientation_sample("Text"),
            orientation_notes: Vec::new(),
            source_path: String::new(),
            variables: &variables,
            named_texts: HashMap::new(),
            named_sources: HashMap::new(),
            stage_usage: Vec::new(),
            completion: RunCompletion {
                author_note: None,
                input_path: "paper.md".into(),
                input_mode: "document".into(),
                input_interpretation: "document".into(),
                input_identity: Default::default(),
                profile_name: "Fixture".into(),
                workflow_source: String::new(),
                workflow_fingerprint: String::new(),
                specialist_catalog_revision: String::new(),
                variables: HashMap::new(),
                extra_inputs: HashMap::new(),
                extra_input_sources: HashMap::new(),
                parent_run_id: None,
            },
            origin: Origin::New { compare: false },
        };
        let run = crate::run_scope::ActiveScope::begin("stopped-before-steps");
        run.scope().cancel();
        let stopped = crate::run_scope::scoped(run.scope().clone(), execute_review(review)).await;
        assert_eq!(stopped.unwrap_err(), "Pipeline cancelled");
        assert!(ExecutionContract::load(&folder).is_some());
    }
}
