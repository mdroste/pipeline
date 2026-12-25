//! Sequential dispatch with selected prior outputs.
//!
//! A failed sequential step still reports what it spent: its error carries
//! the call records of every attempt and, for a grouped check, of each group
//! that finished or was stopped. The first failing group stops the others.
use super::artifact_context::{
    prepare_selected_shared_context, resolve_artifact_context, ResolvedArtifactContext,
};
use super::contracts::RunInputs;
use super::findings::preserved_finding_ids;
use super::model_call::{run_model_call, CallFailure, ModelCall};
use super::outputs::effective_output_schema;
use super::paths::step_write_dir;
use super::prompts::{
    append_evidence_retrieval_guidance, append_shared_context_note, expand_template_with_context,
    output_format_block, specialist_context_outputs, tools_with_write, SHARED_SURVEY_HINT,
};
use super::step_call::is_cancellation_error;
use super::{ranking, review_groups, validation};
use crate::findings::review;
use crate::models::{StepCallRecord, StepOutput};
use crate::pipeline::context_cache::PreparedContext;
use crate::pipeline_config::StepConfig;
use std::sync::Arc;

impl CallFailure {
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
pub(super) async fn run_sequential_step(
    run: &Arc<RunInputs>,
    step: &StepConfig,
    outputs: Arc<Vec<StepOutput>>,
) -> Result<StepOutput, CallFailure> {
    let app = &run.app;
    let schema = effective_output_schema(step)?;
    if review::stage(step) == Some(review::CHECK) {
        let selected = outputs.clone();
        let owned_step = step.clone();
        let pool = run.context_pool.clone();
        let path = run.paper_text_path.clone();
        let bundle = run.document_bundle_path.clone();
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
            while failure.is_none() && tasks.len() < run.settings.max_workers.max(1) as usize {
                let Some((index, group)) = pending.next() else {
                    break;
                };
                let packet = plan.packets.get_mut(index).map(std::mem::take);
                // A packet keeps the complete selected artifacts available to
                // tools. Do not also send the entire paper in a cached prefix.
                let context_cache = run.context_cache_enabled && packet.is_none();
                let (run, step) = (run.clone(), step.clone());
                crate::run_scope::spawn_in(&mut tasks, async move {
                    if let Some(error) = super::step_call::cancellation_error(&step.id) {
                        return Err(CallFailure::from(error));
                    }
                    crate::pipeline::budget::review::check()?;
                    let unit = format!("{}/group_{}", step.id, index + 1);
                    // Groups start together, so a start line each would only
                    // repeat the request lines; completions report progress.
                    let label = format!("Step: {} (group {} of {count})", step.label, index + 1);
                    let (mut resolved, shared) =
                        prepare(&run, &step, Arc::new(group), context_cache).await?;
                    if let Some(packet) = packet {
                        crate::safety::push_str_limited(
                            &mut resolved.manifest,
                            &packet,
                            crate::safety::MAX_EXPANDED_PROMPT_BYTES,
                            "Selected evidence",
                        )?;
                    }
                    let schema = review::check_response(review::mode(&step));
                    let output = run_sequential_call(
                        &run,
                        &step,
                        &mut resolved,
                        shared,
                        &unit,
                        &label,
                        Some(&schema),
                    )
                    .await?;
                    Ok::<_, CallFailure>((index, output))
                });
            }
            if tasks.is_empty() {
                break;
            }
            let joined = match crate::cancellation::join_next_until_stopped(
                &mut tasks,
                &mut stop_by,
                crate::cancellation::UNIT_STOP_GRACE,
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
                .map_err(|e| CallFailure::from(e.to_string()))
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
                        stop_by.get_or_insert(
                            tokio::time::Instant::now() + crate::cancellation::UNIT_STOP_GRACE,
                        );
                        failure = Some(e.error);
                    }
                }
            }
        }
        results.sort_by_key(|p| p.0);
        let outputs: Vec<StepOutput> = results.into_iter().map(|p| p.1).collect();
        if let Some(error) = failure {
            return Err(CallFailure {
                error,
                calls: spent,
            }
            .after(&outputs));
        }
        let finished = calls_of(&outputs);
        let mut output = plan
            .assemble(step, outputs)
            .map_err(|error| CallFailure::from(error).with_earlier(finished))?;
        output.duration_secs = start.elapsed().as_secs();
        return Ok(output);
    }
    let plan = validation::Plan::new(step, schema.as_ref(), &outputs)?;
    let count = plan.as_ref().map_or(1, |p| p.groups.len());
    let mut results = Vec::with_capacity(count);
    for index in 0..count {
        let batch = async {
            if let Some(error) = super::step_call::cancellation_error(&step.id) {
                return Err(error.into());
            }
            let mut outputs = outputs.clone();
            let mut unit = step.id.clone();
            let mut label = format!("Step: {}", step.label);
            if let Some(plan) = &plan {
                outputs = Arc::new(vec![plan.groups[index].clone()]);
                unit = format!("{}/batch_{}", step.id, index + 1);
                label.push_str(&format!(" (batch {} of {count})", index + 1));
                crate::pipeline::logging::emit(app, label.clone());
            }
            crate::pipeline::budget::review::check()?;
            let (mut resolved, shared_context) =
                prepare(run, step, outputs, run.context_cache_enabled).await?;
            run_sequential_call(
                run,
                step,
                &mut resolved,
                shared_context,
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
                .map_err(|error| CallFailure::from(error).with_earlier(finished))
        }
        None => Ok(results.pop().expect("one sequential call")),
    }
}

/// Run a single sequential call.
async fn run_sequential_call(
    run: &RunInputs,
    step: &StepConfig,
    artifacts: &mut ResolvedArtifactContext,
    shared_context: Option<Arc<PreparedContext>>,
    unit: &str,
    log_label: &str,
    output_schema: Option<&serde_json::Value>,
) -> Result<StepOutput, CallFailure> {
    let RunInputs {
        app,
        variables,
        specialist_steps,
        ..
    } = run;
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
        match (artifacts.includes_survey, &shared_context) {
            (false, _) => "",
            (true, Some(_)) => SHARED_SURVEY_HINT,
            (true, None) => &run.survey_hint,
        },
        &prior_outputs,
        &artifacts.paper_text_path,
        &artifacts.document_bundle_path,
        &artifacts.source_path,
        variables,
        &artifacts.extra_inputs,
    )?;
    let task_write_dir = step_write_dir(run.write_dir.as_deref(), unit)?;
    let tools = tools_with_write(
        &step.tools,
        !artifacts.read_dirs.is_empty(),
        artifacts.has_visuals,
        task_write_dir.as_deref(),
    );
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
        &output_format_block(task_write_dir.as_deref(), output_schema),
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

    run_model_call(
        run,
        ModelCall {
            step,
            key: &step.id,
            journal_key: unit,
            label: &step.label,
            log_label,
            phase: "sequential",
            agent,
            prompt: &prompt,
            tools: &tools,
            artifacts,
            shared_context,
            write_dir: task_write_dir.as_deref(),
            output_schema,
            preserved_finding_ids,
            review_comments,
            item_in_prompt: false,
            defer_at_tool_limit: true,
        },
    )
    .await
}

type PreparedArtifacts = (ResolvedArtifactContext, Option<Arc<PreparedContext>>);

/// Selects and stages what a step works from on a blocking worker, as
/// parallel units do. Cancelling the run or this step ends the wait with a
/// cancellation error; the worker stops at its next cancellation check.
async fn prepare(
    run: &Arc<RunInputs>,
    step: &StepConfig,
    outputs: Arc<Vec<StepOutput>>,
    context_cache_enabled: bool,
) -> Result<PreparedArtifacts, String> {
    let owned_run = run.clone();
    let owned_step = step.clone();
    let joined = crate::cancellation::await_or_cancel(
        crate::run_scope::spawn_blocking(move || {
            let run = owned_run;
            let mut resolved = resolve_artifact_context(&owned_step, run.artifacts(&outputs))?;
            resolved.log_warnings(&run.app);
            let shared_context = prepare_selected_shared_context(
                &run.app,
                context_cache_enabled,
                &owned_step,
                &mut resolved,
                &run.orientation_value,
                &run.context_pool,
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
