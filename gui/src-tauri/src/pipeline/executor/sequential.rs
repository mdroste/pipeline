//! Sequential dispatch with selected prior outputs.
//!
//! A failed sequential step still reports what it spent: its error carries
//! the call records of every attempt and, for a grouped check, of each group
//! that finished or was stopped. The first failing group stops the others.
use super::artifact_context::{
    normalized_path, prepare_selected_shared_context, resolve_artifact_context, ArtifactRuntime,
    ResolvedArtifactContext,
};
use super::findings::preserved_finding_ids;
use super::outputs::{effective_output_schema, step_output};
use super::paths::step_write_dir;
use super::prompts::{
    append_evidence_retrieval_guidance, append_shared_context_note, expand_template_with_context,
    output_format_block, specialist_context_outputs, tools_with_write, SHARED_SURVEY_HINT,
};
use super::step_call::{execute_metered_step_call, is_cancellation_error, StepCallRequest};
use super::{ranking, review_groups, validation};
use crate::findings::review;
use crate::models::{StepCallRecord, StepOutput};
use crate::output::new_report_nonce;
use crate::pipeline::claude::{cli_parent_dir, normalize_cli_root};
use crate::pipeline_config::StepConfig;
use std::sync::Arc;

/// A sequential step that ended without an output, with the provider calls
/// it made anyway, so the report can show what the step spent.
#[derive(Debug)]
pub(super) struct SequentialFailure {
    pub(super) error: String,
    pub(super) calls: Vec<StepCallRecord>,
}

impl From<String> for SequentialFailure {
    fn from(error: String) -> Self {
        Self {
            error,
            calls: Vec::new(),
        }
    }
}

impl From<&str> for SequentialFailure {
    fn from(error: &str) -> Self {
        error.to_string().into()
    }
}

impl SequentialFailure {
    /// Adds the calls of parts that finished before this failure.
    fn after(self, finished: &[StepOutput]) -> Self {
        self.with_earlier(calls_of(finished))
    }

    fn with_earlier(mut self, mut calls: Vec<StepCallRecord>) -> Self {
        calls.append(&mut self.calls);
        self.calls = calls;
        self
    }
}

fn calls_of(outputs: &[StepOutput]) -> Vec<StepCallRecord> {
    outputs
        .iter()
        .flat_map(|o| o.calls.iter().cloned())
        .collect()
}

/// Each group has a private artifact view and journal identity. Keep the
/// step's pass key for cancellation. Publish only after checking the combined
/// result against all original inputs. The first group that fails stops the
/// rest: its pass key is cancelled, which ends their provider waits and kills
/// their CLI children, and a group still running after the grace is aborted.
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
) -> Result<StepOutput, SequentialFailure> {
    let schema = effective_output_schema(step)?;
    if review::stage(step) == Some(review::CHECK) {
        let selected = artifacts.outputs.clone();
        let owned_step = step.clone();
        let pool = artifacts.context_pool.clone();
        let path = artifacts.paper_text_path.clone();
        let bundle = artifacts.document_bundle_path.clone();
        let mut plan = crate::run_scope::spawn_blocking(move || {
            let index = if review::mode(&owned_step).is_some()
                && !path.is_empty()
                && super::artifact_context::selected_primary_parts(&owned_step)
                    .contains(&crate::pipeline_config::PrimaryArtifactPart::Text)
            {
                pool.review_index(&path).ok()
            } else {
                None
            };
            let anchors = if review::mode(&owned_step).is_some()
                && !bundle.is_empty()
                && super::artifact_context::selected_primary_parts(&owned_step)
                    .contains(&crate::pipeline_config::PrimaryArtifactPart::Structure)
            {
                crate::pipeline::review_context::Anchors::read(&bundle)?
            } else {
                Default::default()
            };
            review_groups::Plan::with_anchors(&owned_step, &selected, index, &anchors)
        })
        .await
        .map_err(|e| e.to_string())??;
        let count = plan.groups.len();
        if !plan.deferred.is_empty() {
            crate::pipeline::logging::emit(
                app,
                format!(
                    "{} · {} reviewer comments are over the limit of {} for one checking step and are left for manual review",
                    step.label,
                    plan.deferred.len(),
                    review::MAX_CHECKED_COMMENTS
                ),
            );
        }
        if review::mode(step).is_some() {
            crate::pipeline::logging::emit(
                app,
                format!(
                    "{} · {} minor repairs matched locally · {count} independent groups",
                    step.label,
                    plan.retained.len()
                ),
            );
        }
        let start = std::time::Instant::now();
        let mut pending = std::mem::take(&mut plan.groups).into_iter().enumerate();
        let mut tasks = tokio::task::JoinSet::new();
        let mut results = Vec::new();
        let mut failure = None;
        // Calls of groups that failed or were stopped; finished groups keep
        // theirs in their outputs.
        let mut spent = Vec::new();
        let mut stop_by = None;
        loop {
            while failure.is_none() && tasks.len() < settings.max_workers.max(1) as usize {
                let Some((index, group)) = pending.next() else {
                    break;
                };
                let mut inputs = artifacts.clone();
                inputs.outputs = Arc::new(group);
                let packet = plan.packets.get_mut(index).map(std::mem::take);
                if packet.is_some() {
                    // Keep the complete selected artifacts available to tools.
                    // Do not also send the entire paper in a cached prefix.
                    inputs.context_cache_enabled = false;
                }
                let (app, step, settings, variables, reviewers, survey, note) = (
                    app.clone(),
                    step.clone(),
                    settings.clone(),
                    variables.clone(),
                    specialist_steps.clone(),
                    survey_hint.to_string(),
                    author_note.map(str::to_string),
                );
                crate::run_scope::spawn_in(&mut tasks, async move {
                    if let Some(error) = super::step_call::cancellation_error(&step.id) {
                        return Err(SequentialFailure::from(error));
                    }
                    crate::pipeline::review_budget::check()?;
                    let unit = format!("{}/group_{}", step.id, index + 1);
                    // Groups start together, so a start line each would only
                    // repeat the request lines; completions report progress.
                    let label = format!("Step: {} (group {} of {count})", step.label, index + 1);
                    let root = inputs.write_dir.clone();
                    let (mut resolved, shared) = inputs.prepare(&app, &step).await?;
                    if let Some(packet) = packet {
                        crate::safety::push_str_limited(
                            &mut resolved.manifest,
                            &packet,
                            crate::safety::MAX_EXPANDED_PROMPT_BYTES,
                            "Selected evidence",
                        )?;
                    }
                    let hint = if resolved.includes_survey {
                        survey.as_str()
                    } else {
                        ""
                    };
                    let schema = review::check_response(review::mode(&step));
                    let output = run_sequential_call(
                        &app,
                        &step,
                        &mut resolved,
                        hint,
                        &variables,
                        root.as_deref(),
                        &settings,
                        shared,
                        &reviewers,
                        note.as_deref(),
                        &unit,
                        &label,
                        Some(&schema),
                    )
                    .await?;
                    Ok::<_, SequentialFailure>((index, output))
                });
            }
            if tasks.is_empty() {
                break;
            }
            let joined = match crate::run_scope::join_next_until_stopped(
                &mut tasks,
                &mut stop_by,
                super::UNIT_STOP_GRACE,
            )
            .await
            {
                Ok(Some(joined)) => joined,
                Ok(None) => break,
                // A group outlasted the grace. Dropping the set aborts it.
                Err(error) => {
                    failure.get_or_insert(error);
                    break;
                }
            };
            match joined
                .map_err(|e| SequentialFailure::from(e.to_string()))
                .and_then(|r| r)
            {
                Ok(part) => {
                    results.push(part);
                    crate::pipeline::logging::emit(
                        app,
                        format!(
                            "{} · {} of {count} groups complete",
                            step.label,
                            results.len()
                        ),
                    );
                }
                Err(e) => {
                    spent.extend(e.calls);
                    if failure.is_none() {
                        if !is_cancellation_error(&e.error) {
                            crate::run_scope::current().cancel_pass(&step.id);
                        }
                        stop_by.get_or_insert(tokio::time::Instant::now() + super::UNIT_STOP_GRACE);
                        failure = Some(e.error);
                    }
                }
            }
        }
        results.sort_by_key(|p| p.0);
        let outputs: Vec<StepOutput> = results.into_iter().map(|p| p.1).collect();
        if let Some(error) = failure {
            return Err(SequentialFailure {
                error,
                calls: spent,
            }
            .after(&outputs));
        }
        let finished = calls_of(&outputs);
        let mut output = plan
            .assemble(step, outputs)
            .map_err(|error| SequentialFailure::from(error).with_earlier(finished))?;
        output.duration_secs = start.elapsed().as_secs();
        return Ok(output);
    }
    let plan = validation::Plan::new(step, schema.as_ref(), &artifacts.outputs)?;
    let count = plan.as_ref().map_or(1, |p| p.groups.len());
    let mut results = Vec::with_capacity(count);
    for index in 0..count {
        let batch = async {
            if let Some(error) = super::step_call::cancellation_error(&step.id) {
                return Err(error.into());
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
            run_sequential_call(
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
            .await
        };
        let output = batch.await.map_err(|failure| failure.after(&results))?;
        results.push(output);
    }
    match plan {
        Some(plan) => {
            let finished = calls_of(&results);
            plan.assemble(results)
                .map_err(|error| SequentialFailure::from(error).with_earlier(finished))
        }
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
) -> Result<StepOutput, SequentialFailure> {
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
    let mut review_comments = tracked
        .then(|| crate::findings::paper::inputs(artifacts.prior_outputs.iter(), specialist_steps))
        .transpose()?
        .map(|inputs| {
            if matches!(review::mode(step), Some("focused" | "selective")) {
                ranking::Check::Focused(
                    inputs,
                    super::evidence::Confirmations::new(&artifacts.prior_outputs),
                )
            } else {
                ranking::Check::Comments(inputs)
            }
        });
    let decisions = if review::stage(step) == Some(review::RANK) {
        let [source] = &artifacts.prior_outputs[..] else {
            return Err("Ranking requires one checked report".into());
        };
        let candidates = ranking::Candidates::read(&source.raw_text)?;
        if candidates.is_empty() {
            let mut result = review_groups::empty(step);
            result.raw_text =
                candidates.apply(r#"{"selected":[],"omitted":[],"priorities":[]}"#)?;
            return Ok(result);
        }
        review_comments = Some(ranking::Check::Ranking(candidates));
        Some(review::decisions_schema())
    } else {
        None
    };
    let output_schema = decisions.as_ref().or(output_schema);
    let mut prior_outputs =
        specialist_context_outputs(&artifacts.prior_outputs, specialist_steps, tracked);
    if let Some(ranking::Check::Ranking(candidates)) = &review_comments {
        prior_outputs.to_mut()[0].raw_text = candidates.editor_input();
    }
    let base_prompt = expand_template_with_context(
        &step.prompt,
        &artifacts.orientation_path,
        if shared_context.is_some() && artifacts.includes_survey {
            SHARED_SURVEY_HINT
        } else {
            survey_hint
        },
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
    if review::stage(step) == Some(review::CHECK) {
        crate::safety::push_str_limited(&mut prompt,
            "\n\nCheck only the supplied comments. Use local ranks starting at 1. Return a decision for every Comment id. If a required check runs out of reads, use deferred with the missing check and page in reason.",
            crate::safety::MAX_EXPANDED_PROMPT_BYTES,"Comment group")?;
        if let Some(ranking::Check::Focused(_, records)) = &review_comments {
            crate::safety::push_str_limited(
                &mut prompt,
                &records.instructions(),
                crate::safety::MAX_EXPANDED_PROMPT_BYTES,
                "Confirmation choices",
            )?;
        }
    } else if unit != step.id {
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
    if let Some(shared) = shared_context
        .as_ref()
        .filter(|_| review::mode(step) != Some("sources"))
    {
        prompt = append_shared_context_note(
            prompt,
            artifacts.includes_primary_text,
            artifacts.includes_survey,
            shared.compact(),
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
        crate::pipeline::logging::emit(
            app,
            format!(
                "WARNING: sequential step '{}' lists {} agents; only the first ('{}') runs. Use a Parallel step with a merge to combine multiple agents.",
                step.id,
                step.agents.len(),
                agent.unwrap_or_default()
            ),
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
    let effort = crate::pipeline::call::thinking_for(
        app,
        log_label,
        &resolution,
        step.effort_for(settings, &provider),
    );
    let model_policy = resolution.selection.label();
    let editorial_inputs = output_schema
        .and_then(crate::pipeline::editorial::stage)
        .map(|_| crate::pipeline::editorial::Inputs {
            paper_path: artifacts.paper_text_path.clone(),
            orientation_path: artifacts.orientation_path.clone(),
            prior_outputs: std::mem::take(&mut artifacts.prior_outputs),
            view_dir: artifacts._view.path().to_path_buf(),
        });
    let given_paths_only = editorial_inputs.is_none()
        && shared_context.is_none()
        && tools.iter().any(|tool| tool == "Read");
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
        // Price the attempts as a kept output would, so a failed step still
        // reports its usage.
        let calls = step_output(
            &step.id,
            &step.label,
            "sequential",
            &provider,
            agent.unwrap_or(""),
            failure.spent.clone(),
            &resolution,
            &effort,
            false,
        )
        .calls;
        validation::handle_exhaustion(
            app,
            output_schema,
            preserved_finding_ids.as_deref(),
            &artifacts.prior_outputs,
            failure,
        )
        .map_err(|error| SequentialFailure { error, calls })
    })?;

    let mut output = step_output(
        &step.id,
        &step.label,
        "sequential",
        &provider,
        agent.unwrap_or(""),
        call,
        &resolution,
        &effort,
        step.output_schema.is_some(),
    );
    super::outputs::note_unopened_documents(&mut output, given_paths_only);
    Ok(output)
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
                let mut resolved = resolve_artifact_context(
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
                    &owned_step,
                    &mut resolved,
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
