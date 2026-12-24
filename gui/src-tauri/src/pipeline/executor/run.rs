//! Run-level mutable execution state and completion ordering.
use super::analyzer_step::{analyzer_result, AnalyzerInputs};
use super::checkpoints::{
    checkpoint_failures, checkpoint_output, checkpoint_wave, reuse_outputs, set_aside_step_files,
    OutputBudget,
};
use super::contracts::{ExecutionRequest, ExecutionSources};
use super::findings::collapse_findings_fan_out;
use super::outputs::{effective_output_schema, enforce_merge_output_schemas, note_kept_apart};
use super::parallel::run_parallel_wave;
use super::schedule::{
    base_id, dependency_policy_failure, emit_skip, empty_fan_out_failure, mark_steps_done,
    ready_indices, resolve_dependencies, skip_output,
};
use super::sequential::{run_sequential_step, SequentialArtifacts, SequentialFailure};
use super::step_call::is_cancellation_error;
use crate::models::{StepFailure, StepOutput};
use crate::pipeline::merge;
use crate::pipeline_config::{Phase, StepConfig, StepKind};
use std::sync::Arc;
use tokio::sync::Semaphore;

/// Result of pipeline execution: successful outputs and any step failures.
pub struct ExecutionResult {
    pub outputs: Vec<StepOutput>,
    pub failed_steps: Vec<StepFailure>,
    /// The Review limit that stopped scheduling, when one did. The report reads
    /// it from the steps; only tests look here.
    #[cfg_attr(not(test), allow(dead_code))]
    pub budget_stop: Option<String>,
}

/// Puts each fan-out's coverage note on one of its final outputs, after merge
/// and reassembly have replaced the unit outputs, so a checkpoint, a recovery,
/// and a Resume that reuses the step all keep it.
pub(super) fn record_coverage_notes(outputs: &mut [StepOutput], notes: Vec<(String, String)>) {
    for (step_id, note) in notes {
        if let Some(output) = outputs
            .iter_mut()
            .find(|output| !output.skipped && base_id(&output.step_id) == step_id)
        {
            super::outputs::add_note(output, note);
        }
    }
}

/// Records every step not yet started as stopped by the Review's limit.
async fn stop_at_budget(
    app: &crate::emit::EventBus,
    write_dir: Option<&str>,
    steps: &[&StepConfig],
    reason: &str,
) -> Result<Vec<StepFailure>, String> {
    let failures = super::schedule::not_started(
        steps.iter().copied(),
        &format!("{} {reason}.", super::budget::BUDGET_STOP_PREFIX),
    );
    for step in steps {
        let _ = app.emit_event(
            "pipeline:pass",
            serde_json::json!({"name": step.id, "status": "error"}),
        );
    }
    crate::pipeline::logging::emit(
        app,
        format!(
            "Stopped: this Review reached its {reason}. {} step(s) were not started; completed results are kept.",
            steps.len()
        ),
    );
    checkpoint_failures(app, write_dir, &failures).await?;
    Ok(failures)
}

/// Marks every wave the scheduler will no longer start as skipped, so the
/// progress view never shows steps that did not run as completed. Continues
/// the readiness simulation of `execution_plan` from the current state, so the
/// stage ids match the preflight plan. Call before any pass event for those
/// steps, so the events cannot land in the last wave that did run.
fn emit_unstarted_waves(
    app: &crate::emit::EventBus,
    merge_enabled: bool,
    enabled: &[&StepConfig],
    deps: &[std::collections::HashSet<String>],
    remaining: &[usize],
    done: &std::collections::HashSet<String>,
    (mut schedule_index, mut parallel_number, mut sequential_number): (usize, usize, usize),
) {
    let mut remaining = remaining.to_vec();
    let mut done = done.clone();
    loop {
        let ready = ready_indices(&remaining, deps, &done);
        let Some(&first) = ready.iter().min() else {
            return;
        };
        schedule_index += 1;
        let parallel: Vec<usize> = ready
            .iter()
            .copied()
            .filter(|&i| enabled[i].phase == Phase::Parallel)
            .collect();
        let wave = if parallel.is_empty() {
            sequential_number += 1;
            let step = enabled[first];
            let _ = app.emit_event(
                "pipeline:stage",
                serde_json::json!({
                    "stage": "synthesizing",
                    "id": format!("wave-{schedule_index}-sequential"),
                    "label": super::schedule::step_stage_label(step),
                    "stepIds": [step.id.clone()],
                    "stepLabels": [if step.label.is_empty() {
                        format!("Sequential step {sequential_number}")
                    } else {
                        step.label.clone()
                    }],
                    "skipped": true,
                }),
            );
            vec![first]
        } else {
            parallel_number += 1;
            let steps: Vec<&StepConfig> = parallel.iter().map(|&i| enabled[i]).collect();
            let merged: Vec<&StepConfig> = steps
                .iter()
                .copied()
                .filter(|step| step.agents.len() > 1)
                .collect();
            let ids =
                |steps: &[&StepConfig]| steps.iter().map(|s| s.id.clone()).collect::<Vec<_>>();
            let labels =
                |steps: &[&StepConfig]| steps.iter().map(|s| s.label.clone()).collect::<Vec<_>>();
            let _ = app.emit_event(
                "pipeline:stage",
                serde_json::json!({
                    "stage": "dispatching",
                    "id": format!("wave-{schedule_index}-parallel"),
                    "label": "Parallel agent wave",
                    "stepIds": ids(&steps),
                    "stepLabels": labels(&steps),
                    "mergeStepIds": ids(&merged),
                    "mergeStepLabels": labels(&merged),
                    "skipped": true,
                }),
            );
            if merge_enabled && !merged.is_empty() {
                let _ = app.emit_event(
                    "pipeline:stage",
                    serde_json::json!({
                        "stage": "merging",
                        "id": format!("wave-{schedule_index}-merge"),
                        "label": format!("Merge parallel wave {parallel_number}"),
                        "stepIds": ids(&merged),
                        "stepLabels": labels(&merged),
                        "skipped": true,
                    }),
                );
            }
            parallel
        };
        done.extend(wave.iter().map(|&i| enabled[i].id.clone()));
        remaining.retain(|i| !wave.contains(i));
    }
}

/// Execute all enabled steps in the pipeline.
///
/// Steps run on an explicit dependency schedule: `after` contributes
/// order-only edges, while upstream step selectors contribute dataflow edges.
/// A step's `run_if` guard can skip it; a skipped step still "completes" so its
/// dependents proceed. A failed sequential step stops further execution but
/// does not discard prior outputs. Review limits count from the start that
/// `budget::counted_from` sets around this call, or from this call.
/// Scheduling progress is distinct from immutable inputs and provider policy.
struct RunState {
    // Blocking staging and parallel waves share the same immutable prefix.
    all_outputs: Arc<Vec<StepOutput>>,
    failed_steps: Vec<StepFailure>,
    done: std::collections::HashSet<String>,
    successful: std::collections::HashSet<String>,
    remaining: Vec<usize>,
    budget_stop: Option<String>,
}
impl RunState {
    fn new(steps: usize) -> Self {
        Self {
            all_outputs: Arc::default(),
            failed_steps: vec![],
            done: Default::default(),
            successful: Default::default(),
            remaining: (0..steps).collect(),
            budget_stop: None,
        }
    }
}
/// The review whose files are written under `write_dir`, `<run>/artifacts`.
fn run_id(write_dir: Option<&str>) -> &str {
    write_dir
        .and_then(|dir| std::path::Path::new(dir).parent()?.file_name()?.to_str())
        .unwrap_or_default()
}

pub async fn execute_steps(request: ExecutionRequest<'_>) -> Result<ExecutionResult, String> {
    let ExecutionRequest {
        app,
        config,
        variables,
        extra_inputs,
        extra_input_sources,
        preloaded,
        write_dir,
        settings,
        author_note,
        sources:
            ExecutionSources {
                orientation_path,
                orientation_value,
                paper_text_path,
                document_bundle_path,
                source_path,
                paper_type,
                survey_hint,
            },
    } = request;
    let semaphore = Arc::new(Semaphore::new(settings.max_workers.max(1) as usize));
    let output_budget = Arc::new(OutputBudget::default());
    let shared_context_pool =
        crate::pipeline::context_cache::PreparedContextPool::with_author_note(author_note);

    if let Some(plan) = orientation_value
        .pointer("/review_plan")
        .cloned()
        .and_then(|value| serde_json::from_value::<crate::models::ReviewPlan>(value).ok())
    {
        let subject_ids = plan
            .subject_specialist_ids
            .iter()
            .map(String::as_str)
            .collect::<Vec<_>>();
        let method_ids = plan
            .method_specialist_ids
            .iter()
            .map(String::as_str)
            .filter(|id| !id.is_empty())
            .collect::<Vec<_>>();
        let subject_labels = subject_ids
            .iter()
            .map(|id| crate::auto_review::label_for(id).unwrap_or(id).to_string())
            .collect::<Vec<_>>();
        let method_labels = method_ids
            .iter()
            .map(|id| crate::auto_review::label_for(id).unwrap_or(id).to_string())
            .collect::<Vec<_>>();
        let ids = subject_ids
            .iter()
            .chain(method_ids.iter())
            .copied()
            .collect::<Vec<_>>();
        let labels = ids
            .iter()
            .map(|id| crate::auto_review::label_for(id).unwrap_or(id).to_string())
            .collect::<Vec<_>>();
        let _ = app.emit_event(
            "pipeline:routing",
            serde_json::json!({
                "primaryDomain": plan.primary_domain,
                "subject": plan.subject,
                "subjectIds": subject_ids,
                "subjectLabels": subject_labels,
                "methodIds": method_ids,
                "methodLabels": method_labels,
                "specialistIds": ids,
                "specialistLabels": labels,
            }),
        );
        crate::pipeline::logging::emit(
            app,
            format!(
                "Auto review detected {} / {}; selected {}",
                plan.primary_domain,
                plan.subject,
                labels.join(", ")
            ),
        );
    }

    let enabled: Vec<&StepConfig> = config.steps.iter().filter(|s| s.enabled).collect();
    let deps = resolve_dependencies(&enabled);

    // Producer steps whose structured artifact renders back to a readable
    // referee report when it enters downstream sequential context.
    let specialist_steps: std::collections::HashSet<String> = config
        .steps
        .iter()
        .filter(|step| {
            step.output_schema
                .as_ref()
                .is_some_and(crate::auto_review::is_specialist_schema)
        })
        .map(|step| step.id.clone())
        .collect();

    // Ids that have completed (including skipped) so dependents can start.
    // Ids that produced a complete successful result. Unlike `done`, this
    // excludes skipped, failed, partially failed fan-out, and blocked steps.
    let mut state = RunState::new(enabled.len());
    let mut schedule_index = 0usize;
    let mut parallel_number = 0usize;
    let mut sequential_number = 0usize;
    let mut ledger = super::budget::BudgetLedger::new(settings, super::budget::run_start());
    let crossref_api = super::analyzer_step::crossref_api();
    let analyzer_inputs = AnalyzerInputs {
        document_bundle_path,
        paper_text_path,
        source_path,
        crossref_api: &crossref_api,
        extra_input_sources,
        extra_inputs,
        steps: &config.steps,
        run: run_id(write_dir),
    };

    while !state.remaining.is_empty() {
        ledger.observe(&crate::pipeline::logging::run_usage());
        if let Some(reason) = if crate::pipeline::review_budget::active() {
            crate::pipeline::review_budget::reason()
        } else {
            ledger.exhausted()
        } {
            emit_unstarted_waves(
                app,
                config.merge.enabled,
                &enabled,
                &deps,
                &state.remaining,
                &state.done,
                (schedule_index, parallel_number, sequential_number),
            );
            let unstarted = state
                .remaining
                .iter()
                .map(|&i| enabled[i])
                .collect::<Vec<_>>();
            state
                .failed_steps
                .extend(stop_at_budget(app, write_dir, &unstarted, &reason).await?);
            state.budget_stop = Some(reason);
            break;
        }
        let ready = ready_indices(&state.remaining, &deps, &state.done);
        if ready.is_empty() {
            let stuck: Vec<&str> = state
                .remaining
                .iter()
                .map(|&i| enabled[i].label.as_str())
                .collect();
            return Err(format!(
                "Pipeline stalled — steps have unsatisfiable dependencies (a cycle or a disabled upstream step): {}",
                stuck.join(", ")
            ));
        }
        schedule_index += 1;

        let ready_parallel: Vec<usize> = ready
            .iter()
            .copied()
            .filter(|&i| enabled[i].phase == Phase::Parallel)
            .collect();

        if !ready_parallel.is_empty() {
            parallel_number += 1;
            let wave_id = format!("wave-{schedule_index}-parallel");
            let wave_label = "Parallel agent wave";
            let wave_step_ids = ready_parallel
                .iter()
                .map(|index| enabled[*index].id.clone())
                .collect::<Vec<_>>();
            let wave_step_labels = ready_parallel
                .iter()
                .map(|index| enabled[*index].label.clone())
                .collect::<Vec<_>>();
            let merged_step_ids = ready_parallel
                .iter()
                .filter(|index| enabled[**index].agents.len() > 1)
                .map(|index| enabled[*index].id.clone())
                .collect::<Vec<_>>();
            let merged_step_labels = ready_parallel
                .iter()
                .filter(|index| enabled[**index].agents.len() > 1)
                .map(|index| enabled[*index].label.clone())
                .collect::<Vec<_>>();
            let planned_merge = config.merge.enabled && !merged_step_ids.is_empty();
            app.emit_event(
                "pipeline:stage",
                serde_json::json!({
                    "stage": "dispatching",
                    "id": wave_id,
                    "label": wave_label,
                    "stepIds": wave_step_ids,
                    "stepLabels": wave_step_labels,
                    "mergeStepIds": merged_step_ids,
                    "mergeStepLabels": merged_step_labels,
                }),
            )
            .ok();

            // Partition into steps whose run_if guard passes (dispatch) and
            // those it skips (record a placeholder so dependents proceed).
            let mut to_run: Vec<&StepConfig> = Vec::new();
            for &i in &ready_parallel {
                let step = enabled[i];
                if let Some(error) = dependency_policy_failure(step, &state.successful) {
                    let failure = StepFailure {
                        step_id: step.id.clone(),
                        step_label: step.label.clone(),
                        phase: "parallel".to_string(),
                        error,
                        ..Default::default()
                    };
                    let _ = app.emit_event(
                        "pipeline:pass",
                        serde_json::json!({"name": step.id, "status": "error"}),
                    );
                    checkpoint_failures(app, write_dir, std::slice::from_ref(&failure)).await?;
                    state.failed_steps.push(failure);
                    state.done.insert(step.id.clone());
                    continue;
                }
                // Resume: a preloaded step reuses the parent run's output.
                if let Some(cached) = preloaded.get(&step.id) {
                    let start = state.all_outputs.len();
                    match reuse_outputs(app, write_dir, &output_budget, step, cached, start).await?
                    {
                        Ok(completed) => {
                            Arc::make_mut(&mut state.all_outputs).extend(completed);
                            if !cached.is_empty() {
                                state.successful.insert(step.id.clone());
                            }
                        }
                        Err(failure) => {
                            checkpoint_failures(app, write_dir, std::slice::from_ref(&failure))
                                .await?;
                            state.failed_steps.push(failure);
                        }
                    }
                    state.done.insert(step.id.clone());
                    continue;
                }
                if let Some(cond) = &step.run_if {
                    if !crate::pipeline::conditions::condition_met(
                        cond,
                        orientation_value,
                        &state.all_outputs,
                    ) {
                        emit_skip(app, step);
                        let skipped = skip_output(step);
                        let [skipped] = checkpoint_wave(
                            write_dir,
                            state.all_outputs.len(),
                            vec![step.id.clone()],
                            [skipped],
                        )
                        .await?;
                        Arc::make_mut(&mut state.all_outputs).push(skipped);
                        state.done.insert(step.id.clone());
                        continue;
                    }
                }
                to_run.push(step);
            }
            state.remaining.retain(|i| !ready_parallel.contains(i));

            // Analyzer steps run on the host alongside the wave's model calls;
            // steps in one wave never depend on each other. Each check settles
            // its status and checkpoints as soon as it ends, so a slow network
            // check holds back no reviewer.
            let (analyzer_steps, to_run): (Vec<&StepConfig>, Vec<&StepConfig>) = to_run
                .into_iter()
                .partition(|step| step.kind == StepKind::Analyzer);
            let analyzers = async {
                let mut ordinal = state.all_outputs.len();
                let mut results = Vec::with_capacity(analyzer_steps.len());
                for step in &analyzer_steps {
                    match analyzer_result(
                        app,
                        step,
                        &analyzer_inputs,
                        &state.all_outputs,
                        &output_budget,
                    )
                    .await?
                    {
                        Ok(output) => {
                            let output = checkpoint_output(write_dir, ordinal, output).await?;
                            let _ = app.emit_event(
                                "pipeline:pass",
                                serde_json::json!({"name": step.id, "status": "done"}),
                            );
                            let [output] = checkpoint_wave(
                                write_dir,
                                ordinal,
                                vec![step.id.clone()],
                                [output],
                            )
                            .await?;
                            ordinal += 1;
                            results.push((*step, Ok(output)));
                        }
                        Err(failure) => {
                            checkpoint_failures(app, write_dir, std::slice::from_ref(&failure))
                                .await?;
                            results.push((*step, Err(failure)));
                        }
                    }
                }
                Ok::<_, String>(results)
            };
            let prior_outputs = Arc::clone(&state.all_outputs);
            let wave = async {
                if to_run.is_empty() {
                    return Ok(None);
                }
                run_parallel_wave(
                    app,
                    &to_run,
                    settings,
                    &semaphore,
                    orientation_path,
                    orientation_value,
                    paper_text_path,
                    document_bundle_path,
                    source_path,
                    paper_type,
                    survey_hint,
                    &config.parallel_context_template,
                    variables,
                    extra_inputs,
                    extra_input_sources,
                    prior_outputs,
                    write_dir,
                    &output_budget,
                    config.context_cache.enabled,
                    &shared_context_pool,
                    author_note,
                )
                .await
                .map(Some)
            };
            let (analyzer_results, wave) = tokio::try_join!(analyzers, wave)?;
            for (step, result) in analyzer_results {
                state.done.insert(step.id.clone());
                match result {
                    Ok(output) => {
                        state.successful.insert(step.id.clone());
                        Arc::make_mut(&mut state.all_outputs).push(output);
                    }
                    Err(failure) => state.failed_steps.push(failure),
                }
            }

            if let Some(wave) = wave {
                let mut wave_outputs = wave.outputs;
                let wave_failures = wave.failures;
                let failed_calls = wave.failed_calls;
                // Every dispatched step is terminal once its wave returns. A
                // failed unit and a fan-out with zero matching units both lack
                // a StepOutput, so deriving completion from outputs alone
                // leaves their dependents permanently blocked.
                let failed_bases = wave_failures
                    .iter()
                    .map(|failure| base_id(&failure.step_id))
                    .collect::<std::collections::HashSet<_>>();
                for step in &to_run {
                    let produced = wave_outputs
                        .iter()
                        .any(|output| !output.skipped && base_id(&output.step_id) == step.id);
                    if produced && !failed_bases.contains(step.id.as_str()) {
                        state.successful.insert(step.id.clone());
                    }
                }
                mark_steps_done(&mut state.done, &to_run);
                checkpoint_failures(app, write_dir, &wave_failures).await?;
                state.failed_steps.extend(wave_failures);

                let has_multi_agent = wave_outputs.iter().any(|o| !o.merge_group.is_empty());
                if planned_merge {
                    app.emit_event(
                        "pipeline:stage",
                        serde_json::json!({
                            "stage": "merging",
                            "id": format!("wave-{schedule_index}-merge"),
                            "label": format!("Merge parallel wave {parallel_number}"),
                            "stepIds": merged_step_ids,
                            "stepLabels": merged_step_labels,
                            "skipped": !has_multi_agent,
                        }),
                    )
                    .ok();
                }
                if has_multi_agent && config.merge.enabled {
                    let mut output_schemas = std::collections::BTreeMap::new();
                    for step in &to_run {
                        if let Some(schema) = effective_output_schema(step)? {
                            output_schemas.insert(step.id.clone(), schema);
                        }
                    }
                    match merge::merge_step_outputs(
                        app,
                        wave_outputs.clone(),
                        &config.merge,
                        &semaphore,
                        write_dir,
                        settings,
                        &output_schemas,
                        author_note,
                    )
                    .await
                    {
                        Ok(merge::MergedOutputs {
                            outputs: mut merged,
                            responses,
                        }) => {
                            for output in &merged {
                                if let Some(reason) =
                                    output.coverage_note.as_deref().filter(|note| {
                                        note.starts_with(super::budget::BUDGET_STOP_PREFIX)
                                    })
                                {
                                    let base = base_id(&output.step_id);
                                    state.successful.remove(base);
                                    let failure = StepFailure {
                                        step_id: output.step_id.clone(),
                                        step_label: output.step_label.clone(),
                                        phase: "merge".into(),
                                        error: reason.into(),
                                        ..Default::default()
                                    };
                                    checkpoint_failures(
                                        app,
                                        write_dir,
                                        std::slice::from_ref(&failure),
                                    )
                                    .await?;
                                    state.failed_steps.push(failure);
                                }
                            }
                            let rejected = enforce_merge_output_schemas(
                                app,
                                &enabled,
                                &wave_outputs,
                                &state.all_outputs,
                                &mut merged,
                            );
                            // `merged` holds clones of already-reserved
                            // pass-through outputs plus newly synthesized
                            // per-group merge reports; only the latter are new
                            // bytes. A merge result that would exceed the run
                            // budget degrades to the (already reserved)
                            // unmerged outputs instead of failing the run.
                            let already_reserved: std::collections::HashSet<&str> = wave_outputs
                                .iter()
                                .map(|output| output.raw_text.as_str())
                                .collect();
                            let mut reserve_failure = None;
                            for output in &merged {
                                if already_reserved.contains(output.raw_text.as_str()) {
                                    continue;
                                }
                                if let Err(error) = output_budget.reserve(output) {
                                    reserve_failure = Some(error);
                                    break;
                                }
                            }
                            merge::close_merge_responses(
                                app,
                                responses,
                                &rejected,
                                reserve_failure.is_some().then_some(
                                    "Not used: the merged reports would exceed the run output limit, so the unmerged analyses were kept.",
                                ),
                            )
                            .await;
                            match reserve_failure {
                                None => wave_outputs = merged,
                                Some(error) => {
                                    crate::pipeline::logging::emit(
                                        app,
                                        format!(
                                            "WARNING: merged outputs exceed the run output budget ({error}); keeping the unmerged analyses."
                                        ),
                                    );
                                    note_kept_apart(&mut wave_outputs);
                                }
                            }
                        }
                        Err(e) if is_cancellation_error(&e) => return Err(e),
                        Err(e) => {
                            crate::pipeline::logging::emit(
                                app,
                                format!("WARNING: merge failed: {e}. Using unmerged outputs."),
                            );
                            note_kept_apart(&mut wave_outputs);
                        }
                    }
                }
                wave_outputs = collapse_findings_fan_out(
                    app,
                    &to_run,
                    &state.all_outputs,
                    wave_outputs,
                    &output_budget,
                );
                record_coverage_notes(&mut wave_outputs, wave.coverage_notes);
                let wave_outputs = checkpoint_wave(
                    write_dir,
                    state.all_outputs.len(),
                    to_run.iter().map(|s| s.id.clone()).collect(),
                    wave_outputs,
                )
                .await?;
                ledger.record(&wave_outputs, settings);
                ledger.record_failed_calls(&failed_calls, settings);
                Arc::make_mut(&mut state.all_outputs).extend(wave_outputs);
            } else if planned_merge {
                app.emit_event(
                    "pipeline:stage",
                    serde_json::json!({
                        "stage": "merging",
                        "id": format!("wave-{schedule_index}-merge"),
                        "label": format!("Merge parallel wave {parallel_number}"),
                        "stepIds": merged_step_ids,
                        "stepLabels": merged_step_labels,
                        "skipped": true,
                    }),
                )
                .ok();
            }
            continue;
        }

        // No parallel steps ready — run one sequential step (lowest index).
        let i = *ready.iter().min().unwrap();
        let step = enabled[i];
        state.remaining.retain(|&j| j != i);
        sequential_number += 1;
        app.emit_event(
            "pipeline:stage",
            serde_json::json!({
                "stage": "synthesizing",
                "id": format!("wave-{schedule_index}-sequential"),
                "label": super::schedule::step_stage_label(step),
                "stepIds": [step.id.clone()],
                "stepLabels": [if step.label.is_empty() {
                    format!("Sequential step {sequential_number}")
                } else {
                    step.label.clone()
                }],
            }),
        )
        .ok();

        if let Some(error) = dependency_policy_failure(step, &state.successful) {
            let error =
                empty_fan_out_failure(step, &state.successful, &state.all_outputs).unwrap_or(error);
            let failure = StepFailure {
                step_id: step.id.clone(),
                step_label: step.label.clone(),
                phase: "sequential".to_string(),
                error,
                ..Default::default()
            };
            let _ = app.emit_event(
                "pipeline:pass",
                serde_json::json!({"name": step.id, "status": "error"}),
            );
            checkpoint_failures(app, write_dir, std::slice::from_ref(&failure)).await?;
            state.failed_steps.push(failure);
            state.done.insert(step.id.clone());
            continue;
        }

        // Resume: a preloaded step reuses the parent run's output.
        if let Some(cached) = preloaded.get(&step.id) {
            let start = state.all_outputs.len();
            state.done.insert(step.id.clone());
            match reuse_outputs(app, write_dir, &output_budget, step, cached, start).await? {
                Ok(completed) => {
                    Arc::make_mut(&mut state.all_outputs).extend(completed);
                    if !cached.is_empty() {
                        state.successful.insert(step.id.clone());
                    }
                    continue;
                }
                Err(failure) => {
                    checkpoint_failures(app, write_dir, std::slice::from_ref(&failure)).await?;
                    state.failed_steps.push(failure);
                    emit_unstarted_waves(
                        app,
                        config.merge.enabled,
                        &enabled,
                        &deps,
                        &state.remaining,
                        &state.done,
                        (schedule_index, parallel_number, sequential_number),
                    );
                    break;
                }
            }
        }

        if let Some(cond) = &step.run_if {
            if !crate::pipeline::conditions::condition_met(
                cond,
                orientation_value,
                &state.all_outputs,
            ) {
                emit_skip(app, step);
                let skipped = skip_output(step);
                let [skipped] = checkpoint_wave(
                    write_dir,
                    state.all_outputs.len(),
                    vec![step.id.clone()],
                    [skipped],
                )
                .await?;
                Arc::make_mut(&mut state.all_outputs).push(skipped);
                state.done.insert(step.id.clone());
                continue;
            }
        }

        if step.kind == StepKind::Analyzer {
            match analyzer_result(
                app,
                step,
                &analyzer_inputs,
                &state.all_outputs,
                &output_budget,
            )
            .await?
            {
                Ok(output) => {
                    let output =
                        checkpoint_output(write_dir, state.all_outputs.len(), output).await?;
                    let _ = app.emit_event(
                        "pipeline:pass",
                        serde_json::json!({"name": step.id, "status": "done"}),
                    );
                    state.done.insert(step.id.clone());
                    state.successful.insert(step.id.clone());
                    let [output] = checkpoint_wave(
                        write_dir,
                        state.all_outputs.len(),
                        vec![step.id.clone()],
                        [output],
                    )
                    .await?;
                    Arc::make_mut(&mut state.all_outputs).push(output);
                    continue;
                }
                Err(failure) => {
                    checkpoint_failures(app, write_dir, std::slice::from_ref(&failure)).await?;
                    state.failed_steps.push(failure);
                    state.done.insert(step.id.clone());
                    emit_unstarted_waves(
                        app,
                        config.merge.enabled,
                        &enabled,
                        &deps,
                        &state.remaining,
                        &state.done,
                        (schedule_index, parallel_number, sequential_number),
                    );
                    break;
                }
            }
        }

        // Staging copies files, so it runs on a blocking worker. A staging
        // failure fails this step like a provider error; only stopping the
        // Review ends the run.
        let artifacts = SequentialArtifacts {
            orientation_path: orientation_path.to_string(),
            orientation_value: orientation_value.clone(),
            paper_text_path: paper_text_path.to_string(),
            document_bundle_path: document_bundle_path.to_string(),
            source_path: source_path.to_string(),
            extra_inputs: extra_inputs.clone(),
            extra_input_sources: extra_input_sources.clone(),
            outputs: state.all_outputs.clone(),
            write_dir: write_dir.map(str::to_string),
            context_cache_enabled: config.context_cache.enabled,
            context_pool: shared_context_pool.clone(),
        };
        let outcome = run_sequential_step(
            app,
            step,
            artifacts,
            survey_hint,
            variables,
            write_dir,
            settings,
            &specialist_steps,
            author_note,
        )
        .await;
        if outcome
            .as_ref()
            .is_err_and(|failure| is_cancellation_error(&failure.error))
            && crate::cancellation::is_cancelled()
        {
            return Err("Pipeline cancelled".into());
        }
        // A report over the run output limit fails this step like a provider
        // error; its files are set aside, as a rejected unit's are.
        let outcome = match outcome.map(|output| (output_budget.reserve(&output), output)) {
            Ok((Ok(()), output)) => Ok(output),
            Ok((Err(error), output)) => {
                set_aside_step_files(app, write_dir, &step.id).await;
                Err(SequentialFailure {
                    error,
                    calls: output.calls,
                })
            }
            Err(failure) => Err(failure),
        };
        match outcome {
            Ok(output) => {
                let output = checkpoint_output(write_dir, state.all_outputs.len(), output).await?;
                let _ = app.emit_event(
                    "pipeline:pass",
                    serde_json::json!({"name": step.id, "status": "done"}),
                );
                state.done.insert(step.id.clone());
                state.successful.insert(step.id.clone());
                let [output] = checkpoint_wave(
                    write_dir,
                    state.all_outputs.len(),
                    vec![step.id.clone()],
                    [output],
                )
                .await?;
                ledger.record(std::slice::from_ref(&output), settings);
                Arc::make_mut(&mut state.all_outputs).push(output);
            }
            Err(SequentialFailure { error: e, calls }) => {
                let _ = app.emit_event(
                    "pipeline:pass",
                    serde_json::json!({"name": step.id, "status": "error"}),
                );
                crate::pipeline::logging::emit(
                    app,
                    format!(
                        "WARNING: step '{}' failed: {e}. Returning prior outputs.",
                        step.label
                    ),
                );
                ledger.record_failed_calls(&calls, settings);
                // The step's calls go with its failure, so the report shows
                // what it spent.
                let failure = StepFailure {
                    step_id: step.id.clone(),
                    step_label: step.label.clone(),
                    phase: "sequential".to_string(),
                    error: e,
                    calls,
                };
                checkpoint_failures(app, write_dir, std::slice::from_ref(&failure)).await?;
                state.failed_steps.push(failure);
                state.done.insert(step.id.clone());
                emit_unstarted_waves(
                    app,
                    config.merge.enabled,
                    &enabled,
                    &deps,
                    &state.remaining,
                    &state.done,
                    (schedule_index, parallel_number, sequential_number),
                );
                break;
            }
        }
    }

    // A failed step ends the workflow, so the report names those after it too.
    if let (None, Some(last)) = (&state.budget_stop, state.failed_steps.last()) {
        let unstarted = super::schedule::not_started(
            state.remaining.iter().map(|&i| enabled[i]),
            &format!("Not started, because {} failed.", last.step_label),
        );
        checkpoint_failures(app, write_dir, &unstarted).await?;
        state.failed_steps.extend(unstarted);
    }
    shared_context_pool.release().await;
    Ok(ExecutionResult {
        outputs: Arc::unwrap_or_clone(state.all_outputs),
        failed_steps: state.failed_steps,
        budget_stop: state.budget_stop,
    })
}
