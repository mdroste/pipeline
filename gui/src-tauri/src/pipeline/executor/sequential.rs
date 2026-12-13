//! Sequential dispatch with selected prior outputs.
use super::artifact_context::{
    normalized_path, prepare_selected_shared_context, resolve_artifact_context, ArtifactRuntime,
    ResolvedArtifactContext,
};
use super::findings::preserved_finding_ids;
use super::outputs::{effective_output_schema, step_output};
use super::paths::step_write_dir;
use super::prompts::{
    append_evidence_retrieval_guidance, append_shared_context_note, expand_template_with_context,
    output_format_block, specialist_context_outputs, tools_with_write,
};
use super::step_call::{execute_metered_step_call, StepCallRequest};
use super::validation;
use crate::models::StepOutput;
use crate::output::new_report_nonce;
use crate::pipeline::claude::{cli_parent_dir, normalize_cli_root};
use crate::pipeline_config::StepConfig;
use std::sync::Arc;

/// Each validation group has a private artifact view and journal identity.
/// Keep the original pass key for cancellation and checkpoint the assembled
/// step only after checking it against the entire synthesis.
#[allow(clippy::too_many_arguments)]
pub(super) async fn run_sequential_step(
    app: &crate::emit::EventBus,
    step: &StepConfig,
    artifacts: SequentialArtifacts,
    survey_hint: &str,
    variables: &std::collections::HashMap<String, String>,
    write_dir: Option<&str>,
    settings: &crate::settings::Settings,
    specialist_steps: &std::collections::HashSet<String>,
    author_note: Option<&str>,
) -> Result<StepOutput, String> {
    let schema = effective_output_schema(step)?;
    let plan = validation::Plan::new(step, schema.as_ref(), &artifacts.outputs)?;
    let count = plan.as_ref().map_or(1, |p| p.groups.len());
    let mut results = Vec::with_capacity(count);
    for index in 0..count {
        if let Some(error) = super::step_call::cancellation_error(&step.id) {
            return Err(error);
        }
        let mut inputs = artifacts.clone();
        let mut unit = step.id.clone();
        let mut label = format!("Step: {}", step.label);
        if let Some(plan) = &plan {
            inputs.outputs = Arc::new(vec![plan.groups[index].clone()]);
            unit = format!("{}/batch_{}", step.id, index + 1);
            label.push_str(&format!(" (batch {} of {count})", index + 1));
            crate::pipeline::logging::emit(app, label.clone());
        }
        crate::pipeline::review_budget::check()?;
        let (mut resolved, shared_context) = inputs.prepare(app, step).await?;
        let hint = if resolved.includes_survey {
            survey_hint
        } else {
            ""
        };
        let output = run_sequential_call(
            app,
            step,
            &mut resolved,
            hint,
            variables,
            write_dir,
            settings,
            shared_context,
            specialist_steps,
            author_note,
            &unit,
            &label,
            schema.as_ref(),
        )
        .await?;
        results.push(output);
    }
    match plan {
        Some(plan) => plan.assemble(results),
        None => Ok(results.pop().expect("one sequential call")),
    }
}

/// Run a single sequential call.
#[allow(clippy::too_many_arguments)]
async fn run_sequential_call(
    app: &crate::emit::EventBus,
    step: &StepConfig,
    artifacts: &mut ResolvedArtifactContext,
    survey_hint: &str,
    variables: &std::collections::HashMap<String, String>,
    write_dir: Option<&str>,
    settings: &crate::settings::Settings,
    shared_context: Option<Arc<crate::pipeline::context_cache::PreparedContext>>,
    specialist_steps: &std::collections::HashSet<String>,
    author_note: Option<&str>,
    unit: &str,
    log_label: &str,
    output_schema: Option<&serde_json::Value>,
) -> Result<StepOutput, String> {
    let _ = app.emit_event(
        "pipeline:pass",
        serde_json::json!({
            "name": step.id,
            "status": "running"
        }),
    );

    // The lineage baseline reads the untransformed upstream artifact; the
    // prompt context below may render specialist JSON into readable reports.
    let preserved_finding_ids =
        preserved_finding_ids(&step.id, output_schema, &artifacts.prior_outputs)?;

    let tracked = output_schema.is_some_and(crate::findings::paper::is_consolidation);
    let review_comments = tracked
        .then(|| crate::findings::paper::inputs(artifacts.prior_outputs.iter(), specialist_steps))
        .transpose()?;
    let prior_outputs =
        specialist_context_outputs(&artifacts.prior_outputs, specialist_steps, tracked);
    let base_prompt = expand_template_with_context(
        &step.prompt,
        &artifacts.orientation_path,
        survey_hint,
        &prior_outputs,
        &artifacts.paper_text_path,
        &artifacts.document_bundle_path,
        &artifacts.source_path,
        variables,
        &artifacts.extra_inputs,
    )?;
    let task_write_dir = step_write_dir(write_dir, unit)?;
    let tools = tools_with_write(
        &step.tools,
        !artifacts.read_dirs.is_empty(),
        artifacts.has_visuals,
        task_write_dir.as_deref(),
    );
    let report_rel = "report.md";
    let report_nonce = new_report_nonce()?;
    let mut prompt = base_prompt;
    if unit != step.id {
        crate::safety::push_str_limited(
            &mut prompt,
            "\n\nThis is one independent validation batch. Judge only the findings supplied here. Merge only within this batch. Start ranks at 1. If the schema includes topic_index, supply a label for each survivor even in a short batch.",
            crate::safety::MAX_EXPANDED_PROMPT_BYTES, "Validation batch",
        )?;
    }
    if !artifacts.document_bundle_path.is_empty() {
        let artifact_root = artifacts
            .artifact_root
            .clone()
            .unwrap_or_else(|| "(visual assets not selected)".to_string());
        crate::safety::push_str_limited(
            &mut prompt,
            &format!(
                "\n\nDOCUMENT ACCESS:\nA compact DocumentBundle index is at: {}\n\
                 Its asset rel_path values are relative to: {artifact_root}\n\
                 Use the readable document for prose. Consult the index selectively to locate equations, tables, figures, page renders, and provenance; do not read it wholesale. \
                 Inspect images with ReadDocumentAsset on direct APIs or the provider's native Read tool on CLI transports.",
                artifacts.document_bundle_path.replace('\\', "/")
            ),
            crate::safety::MAX_EXPANDED_PROMPT_BYTES,
            "Sequential prompt",
        )?;
    }
    crate::safety::push_str_limited(
        &mut prompt,
        "\n\n",
        crate::safety::MAX_EXPANDED_PROMPT_BYTES,
        "Sequential prompt",
    )?;
    crate::safety::push_str_limited(
        &mut prompt,
        &format!("\n\n{}", artifacts.manifest),
        crate::safety::MAX_EXPANDED_PROMPT_BYTES,
        "Sequential artifact context",
    )?;
    if shared_context.is_some() {
        prompt = append_shared_context_note(
            prompt,
            artifacts.includes_primary_text,
            artifacts.includes_survey,
        )?;
    }
    prompt = append_evidence_retrieval_guidance(prompt, &tools)?;
    crate::safety::push_str_limited(
        &mut prompt,
        &output_format_block(task_write_dir.as_deref(), &report_nonce, output_schema),
        crate::safety::MAX_EXPANDED_PROMPT_BYTES,
        "Sequential prompt",
    )?;

    let agent = step.agents.first().map(|s| s.as_str());
    if step.agents.len() > 1 {
        // Multi-agent execution (and its merge) exists only for Parallel
        // steps. Each sequential call uses the first agent. Say so instead of
        // silently ignoring the extra agents.
        let _ = app.emit_event(
            "pipeline:log",
            serde_json::json!({ "line": format!(
                "WARNING: sequential step '{}' lists {} agents; only the first ('{}') runs. Use a Parallel step with a merge to combine multiple agents.",
                step.id,
                step.agents.len(),
                agent.unwrap_or_default()
            ) }),
        );
    }

    // Use the paper's parent directory as CWD for steps with Read access
    let source = std::path::Path::new(&artifacts.source_path);
    let source_dir = if artifacts.source_path.is_empty() {
        Some(normalized_path(artifacts._view.path()))
    } else if source.is_dir() {
        normalize_cli_root(&artifacts.source_path)
    } else {
        cli_parent_dir(&artifacts.source_path)
    };
    let provider = agent
        .map(|a| a.to_string())
        .unwrap_or_else(|| settings.preferred_provider.clone());
    let model_selection = step.model_selection_for(settings, &provider);
    let resolution = crate::cancellation::await_or_cancel(
        crate::model_catalog::resolve(&provider, settings, model_selection.as_ref()),
        Some(&step.id),
    )
    .await??;
    let effort = step.effort_for(settings, &provider);
    let model_policy = resolution.selection.label();
    let editorial_inputs = output_schema
        .and_then(crate::pipeline::editorial::stage)
        .map(|_| crate::pipeline::editorial::Inputs {
            paper_path: artifacts.paper_text_path.clone(),
            orientation_path: artifacts.orientation_path.clone(),
            prior_outputs: std::mem::take(&mut artifacts.prior_outputs),
            view_dir: artifacts._view.path().to_path_buf(),
        });
    let call = execute_metered_step_call(StepCallRequest {
        editorial_inputs,
        author_note,
        app,
        pass_key: &step.id,
        journal_key: unit,
        log_label,
        prompt: &prompt,
        system_prompt: (!step.system_prompt.is_empty()).then_some(step.system_prompt.as_str()),
        tools: &tools,
        agent,
        cwd: source_dir.as_deref(),
        read_dirs: &artifacts.read_dirs,
        run_artifact_dir: write_dir,
        write_dir: task_write_dir.as_deref(),
        report_rel,
        report_nonce: &report_nonce,
        output_schema,
        preserved_finding_ids: preserved_finding_ids.clone(),
        review_comments,
        command_model: resolution.command_model.as_deref(),
        display_model: &resolution.resolved_model,
        model_policy: &model_policy,
        effort: &effort,
        settings,
        shared_context,
    })
    .await
    .or_else(|failure| {
        validation::handle_exhaustion(
            app,
            output_schema,
            preserved_finding_ids.as_deref(),
            &artifacts.prior_outputs,
            failure,
        )
    })?;

    Ok(step_output(
        &step.id,
        &step.label,
        "sequential",
        &provider,
        agent.unwrap_or(""),
        call,
        &resolution,
        &effort,
        step.output_schema.is_some(),
    ))
}

/// Owned inputs for resolving and staging a sequential step's selected
/// artifacts on a blocking worker, as parallel units do.
#[derive(Clone)]
pub(super) struct SequentialArtifacts {
    pub orientation_path: String,
    pub orientation_value: serde_json::Value,
    pub paper_text_path: String,
    pub document_bundle_path: String,
    pub source_path: String,
    pub extra_inputs: std::collections::HashMap<String, String>,
    pub extra_input_sources: std::collections::HashMap<String, String>,
    pub outputs: Arc<Vec<StepOutput>>,
    pub write_dir: Option<String>,
    pub context_cache_enabled: bool,
    pub context_pool: crate::pipeline::context_cache::PreparedContextPool,
}

type PreparedArtifacts = (
    ResolvedArtifactContext,
    Option<Arc<crate::pipeline::context_cache::PreparedContext>>,
);

impl SequentialArtifacts {
    /// Cancelling the run or this step ends the wait with a cancellation
    /// error; the worker stops at its next cancellation check.
    pub(super) async fn prepare(
        self,
        app: &crate::emit::EventBus,
        step: &StepConfig,
    ) -> Result<PreparedArtifacts, String> {
        let bus = app.clone();
        let owned_step = step.clone();
        let joined = crate::cancellation::await_or_cancel(
            crate::run_scope::spawn_blocking(move || {
                let resolved = resolve_artifact_context(
                    &owned_step,
                    ArtifactRuntime {
                        orientation_path: &self.orientation_path,
                        paper_text_path: &self.paper_text_path,
                        document_bundle_path: &self.document_bundle_path,
                        source_path: &self.source_path,
                        extra_inputs: &self.extra_inputs,
                        extra_input_sources: &self.extra_input_sources,
                        outputs: &self.outputs,
                        run_artifact_dir: self.write_dir.as_deref(),
                        context_pool: &self.context_pool,
                    },
                )?;
                resolved.log_warnings(&bus);
                let shared_context = prepare_selected_shared_context(
                    &bus,
                    self.context_cache_enabled,
                    &resolved,
                    &self.orientation_value,
                    &self.context_pool,
                );
                Ok((resolved, shared_context))
            }),
            Some(&step.id),
        )
        .await?;
        joined
            .map_err(|error| format!("Artifact preparation task failed: {error}"))
            .and_then(|prepared| prepared)
    }
}
