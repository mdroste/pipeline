//! Fresh-run product evidence, quality, and report assembly.

use crate::models::{PipelineReport, StageUsage};
use crate::output;

/// The model calls held since the previous stage, as this stage's usage.
/// A stage that called no model, such as local extraction, keeps only its
/// duration; one that took under a second and called nothing returns `None`.
pub(super) fn take_stage_usage(
    stage: &str,
    label: &str,
    elapsed: std::time::Duration,
) -> Option<StageUsage> {
    let calls = crate::run_scope::current().take_stage_calls();
    (!calls.is_empty() || elapsed.as_secs() > 0).then(|| StageUsage {
        stage: stage.to_string(),
        label: label.to_string(),
        duration_secs: elapsed.as_secs(),
        calls,
    })
}

#[allow(clippy::too_many_arguments)]
pub(in crate::commands) fn assemble_report(
    app: &crate::emit::EventBus,
    run_writer: &mut Option<crate::runs::RunWriter>,
    execution_config: &crate::pipeline_config::PipelineConfig,
    mut result: crate::pipeline::executor::ExecutionResult,
    extraction: &crate::models::ExtractionResult,
    document_bundle: &Option<crate::document_bundle::DocumentBundle>,
    orientation_sampling: &crate::pipeline::orient::OrientationSample,
    orientation: serde_json::Value,
    scoped_source_path: &str,
    named_sources: &std::collections::HashMap<String, String>,
) -> PipelineReport {
    let mut products = crate::findings::build_run_products(execution_config, &result.outputs);
    products.edits =
        crate::pipeline::editorial::product::from_outputs(&result.outputs, &orientation, || {
            Some(extraction.text.clone())
        });
    products.pangram = crate::pangram::from_outputs(&result.outputs);
    crate::findings::check_publication(
        execution_config,
        &result.outputs,
        &products,
        &mut result.failed_steps,
    );
    let mut roots = vec![("", std::path::Path::new(scoped_source_path))];
    roots.extend(
        named_sources
            .iter()
            .map(|(key, path)| (key.as_str(), std::path::Path::new(path))),
    );
    // The Paper and Code Check contract assigns source evidence to its code
    // input, including findings from saved workflows predating source_input.
    let code_input = execution_config
        .steps
        .iter()
        .filter_map(|step| step.analyzer.as_ref())
        .find(|spec| spec.id == crate::pipeline::analyzers::paper_code::MAP)
        .map(|spec| crate::pipeline::analyzers::paper_code::code_input(&spec.options))
        .filter(|key| named_sources.contains_key(*key));
    if let (Some(key), Some(set)) = (code_input, products.findings.as_mut()) {
        for evidence in set.findings.iter_mut().flat_map(|f| &mut f.evidence) {
            if evidence.evidence_type == "source"
                && !evidence.source_path.is_empty()
                && evidence.source_input.is_empty()
            {
                evidence.source_input = key.to_owned();
            }
        }
    }
    if let Some(writer) = run_writer.as_mut() {
        for warning in writer.capture_qualified_evidence(&mut products, &roots) {
            let _ = app.emit_event(
                "pipeline:log",
                serde_json::json!({ "line": format!("WARNING: {warning}") }),
            );
        }
    }
    crate::pipeline::analyzers::quotes::verify_run(
        &mut products,
        document_bundle.as_ref(),
        extraction,
        run_writer.as_ref().map(|writer| writer.dir()),
    );
    let mut quality = output::build_report_quality(
        extraction,
        document_bundle.as_ref(),
        orientation_sampling,
        execution_config,
        &result.outputs,
        &result.failed_steps,
        &products,
    );
    output::describe_orientation(&mut quality, &orientation);
    PipelineReport {
        orientation,
        step_outputs: result.outputs,
        stage_usage: Vec::new(),
        failed_steps: result.failed_steps,
        products,
        quality,
        referee_reports: vec![],
        editor: None,
        report_date: chrono::Local::now().date_naive(),
        paper_hash: extraction.paper_hash.clone(),
    }
}
