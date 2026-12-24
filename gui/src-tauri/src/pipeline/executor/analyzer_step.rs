//! Runs an analyzer step on the host. Its JSON product is recorded like any
//! step output, with `pipeline` as the provider and no model usage.

use crate::models::{StepFailure, StepOutput};
use crate::pipeline::analyzers::{self, AnalyzerContext, UpstreamReport};
use crate::pipeline_config::{ArtifactSelector, Phase, StepArtifactPart, StepConfig};

pub(super) struct AnalyzerInputs<'a> {
    pub document_bundle_path: &'a str,
    pub paper_text_path: &'a str,
    pub source_path: &'a str,
    pub crossref_api: &'a str,
    pub extra_input_sources: &'a std::collections::HashMap<String, String>,
    /// The extracted text of each named document, by key.
    pub extra_inputs: &'a std::collections::HashMap<String, String>,
    /// The workflow's steps, for the limit of a step that fans out over this
    /// one.
    pub steps: &'a [StepConfig],
    /// The review's ID, or empty outside one.
    pub run: &'a str,
}

/// The reports of the steps `step` selects, read as JSON. A skipped step and
/// a report that is not JSON pass nothing.
fn selected_reports(step: &StepConfig, prior: &[StepOutput]) -> Vec<UpstreamReport> {
    let selected: std::collections::HashSet<&str> = step
        .context
        .include
        .iter()
        .filter_map(|selector| match selector {
            ArtifactSelector::Step { step, parts, .. }
                if parts.contains(&StepArtifactPart::Report) =>
            {
                Some(step.as_str())
            }
            _ => None,
        })
        .collect();
    prior
        .iter()
        .filter(|output| !output.skipped)
        .filter_map(|output| {
            let producer = super::schedule::base_id(&output.step_id);
            if !selected.contains(producer) {
                return None;
            }
            Some(UpstreamReport {
                step: producer.to_string(),
                item: output.fan_out_item.clone(),
                value: serde_json::from_str(output.raw_text.trim()).ok()?,
            })
        })
        .collect()
}

/// The smallest `max` of the enabled steps that fan out over `step`. A
/// changed limit changes what a check lists, so a rerun repeats the check.
pub(crate) fn fan_out_limit(step: &StepConfig, steps: &[StepConfig]) -> Option<usize> {
    steps
        .iter()
        .filter(|other| other.enabled)
        .filter_map(|other| other.for_each.as_ref())
        .filter(|each| {
            each.artifact
                .as_ref()
                .is_some_and(|artifact| artifact.step.trim() == step.id)
        })
        .map(|each| each.max as usize)
        .min()
}

#[cfg(test)]
tokio::task_local! {
    /// A local Crossref stand-in for scheduler tests.
    pub(super) static TEST_CROSSREF_API: String;
}

/// Where the reference check looks works up.
pub(super) fn crossref_api() -> String {
    #[cfg(test)]
    if let Ok(api) = TEST_CROSSREF_API.try_with(Clone::clone) {
        return api;
    }
    crate::pipeline::analyzers::references::CROSSREF_API.to_string()
}

pub(super) async fn run_analyzer_step(
    app: &crate::emit::EventBus,
    step: &StepConfig,
    inputs: &AnalyzerInputs<'_>,
    prior: &[StepOutput],
) -> Result<StepOutput, String> {
    let spec = step
        .analyzer
        .as_ref()
        .ok_or_else(|| format!("Analyzer step '{}' names no analyzer", step.id))?;
    let _ = app.emit_event(
        "pipeline:pass",
        serde_json::json!({"name": step.id, "status": "running"}),
    );
    if let Some(info) = analyzers::registry::find(&spec.id, spec.version) {
        let network = analyzers::registry::uses_network(info, &spec.options);
        let _ = app.emit_event(
            "pipeline:log",
            serde_json::json!({ "line": format!(
                "{}: running on this computer{}",
                info.label,
                if network {
                    format!(" with lookups at {}", info.network_services.join(", "))
                } else {
                    String::new()
                }
            ) }),
        );
    }
    let started = std::time::Instant::now();
    let upstream = selected_reports(step, prior);
    // Stops at every await inside the check, so ✕ and Stop end it at once.
    let mut value = crate::cancellation::await_or_cancel(
        analyzers::run(
            spec,
            &AnalyzerContext {
                document_bundle_path: inputs.document_bundle_path,
                paper_text_path: inputs.paper_text_path,
                source_path: inputs.source_path,
                crossref_api: inputs.crossref_api,
                named_sources: inputs.extra_input_sources,
                named_texts: inputs.extra_inputs,
                upstream: &upstream,
                fan_out_limit: fan_out_limit(step, inputs.steps),
                run: inputs.run,
            },
        ),
        Some(&step.id),
    )
    .await??;
    let rendered_markdown = value
        .as_object_mut()
        .and_then(|object| object.remove(analyzers::REPORT_MARKDOWN_KEY))
        .and_then(|markdown| markdown.as_str().map(str::to_string));
    let raw_text = serde_json::to_string_pretty(&value)
        .map_err(|error| format!("Could not record analyzer output: {error}"))?;
    Ok(StepOutput {
        step_id: step.id.clone(),
        step_label: step.label.clone(),
        phase: match step.phase {
            Phase::Parallel => "parallel",
            Phase::Sequential => "sequential",
        }
        .to_string(),
        provider: "pipeline".to_string(),
        agent: "pipeline".to_string(),
        model: format!("{}@{}", spec.id, spec.version),
        raw_text,
        structured_json: true,
        rendered_markdown,
        duration_secs: started.elapsed().as_secs(),
        ..Default::default()
    })
}

/// An analyzer's output, reserved in the run output budget, or its recorded
/// failure. Stopping the Review propagates; ✕ on this check or an output over
/// the run output limit fails only this check, as it does a model step.
/// `prior` holds the outputs so far; the step reads those it selects.
pub(super) async fn analyzer_result(
    app: &crate::emit::EventBus,
    step: &StepConfig,
    inputs: &AnalyzerInputs<'_>,
    prior: &[StepOutput],
    budget: &super::checkpoints::OutputBudget,
) -> Result<Result<StepOutput, StepFailure>, String> {
    let error = match run_analyzer_step(app, step, inputs, prior).await {
        Ok(output) => match budget.reserve(&output) {
            Ok(()) => return Ok(Ok(output)),
            Err(error) => error,
        },
        Err(error)
            if super::step_call::is_cancellation_error(&error)
                && crate::cancellation::is_cancelled() =>
        {
            return Err("Pipeline cancelled".to_string());
        }
        Err(error) => error,
    };
    let _ = app.emit_event(
        "pipeline:pass",
        serde_json::json!({"name": step.id, "status": "error"}),
    );
    let _ = app.emit_event(
        "pipeline:log",
        serde_json::json!({ "line": format!("WARNING: check '{}' failed: {error}", step.label) }),
    );
    Ok(Err(StepFailure {
        step_id: step.id.clone(),
        step_label: step.label.clone(),
        phase: match step.phase {
            Phase::Parallel => "parallel",
            Phase::Sequential => "sequential",
        }
        .to_string(),
        error,
        ..Default::default()
    }))
}
