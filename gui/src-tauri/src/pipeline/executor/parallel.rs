//! Concurrent wave dispatch with per-unit selector isolation.
use super::artifact_context::normalized_path;
use super::checkpoints::{checkpoint_output, OutputBudget};
use super::outputs::step_output;
use super::parallel_prepare::WaveInputs;
use super::step_call::{
    cancellation_error, execute_metered_step_call, is_cancellation_error, StepCallFailure,
    StepCallRequest,
};
use super::units::build_units;
use crate::models::{StepCallRecord, StepFailure, StepOutput};
use crate::output::capitalize;
use crate::pipeline::claude::cli_parent_dir;
use crate::pipeline_config::StepConfig;
use std::sync::Arc;
use tokio::sync::Semaphore;
use tokio::task::JoinSet;

/// A unit that ended without an output, with the provider calls it still
/// made: every attempt of a failed call, or a response the run could not keep.
pub(super) struct UnitFailure {
    pub(super) failure: StepFailure,
    pub(super) spent: Vec<StepCallRecord>,
}

impl From<StepFailure> for UnitFailure {
    fn from(failure: StepFailure) -> Self {
        Self {
            failure,
            spent: Vec::new(),
        }
    }
}

pub(super) type ParallelTaskResult = Result<((usize, String), StepOutput), UnitFailure>;

/// Announced units by task: their pass key and display label.
pub(super) type Announced = std::collections::HashMap<tokio::task::Id, (String, String)>;

/// How long units get to stop after the run is cancelled. A provider call
/// keeps five seconds to reap its children and the unit then journals what it
/// received, so a unit still running after this is ignoring cancellation.
pub(crate) const UNIT_STOP_GRACE: std::time::Duration = std::time::Duration::from_secs(10);

/// What one parallel wave produced. `failed_calls` are the provider calls of
/// failed units, which no output records, for the cost ledger; each failure
/// also keeps its own calls for the report. `coverage_notes` pairs a step id
/// with what its fan-out limit left out.
pub(super) struct WaveResult {
    pub(super) outputs: Vec<StepOutput>,
    pub(super) failures: Vec<StepFailure>,
    pub(super) failed_calls: Vec<StepCallRecord>,
    pub(super) coverage_notes: Vec<(String, String)>,
}

/// Run all parallel steps in a wave concurrently.
#[allow(clippy::too_many_arguments)]
pub(super) async fn run_parallel_wave(
    app: &crate::emit::EventBus,
    steps: &[&StepConfig],
    settings: &crate::settings::Settings,
    semaphore: &Arc<Semaphore>,
    orientation_path: &str,
    orientation_value: &serde_json::Value,
    paper_text_path: &str,
    document_bundle_path: &str,
    source_path: &str,
    paper_type: &str,
    survey_hint: &str,
    context_template: &str,
    variables: &std::collections::HashMap<String, String>,
    extra_inputs: &std::collections::HashMap<String, String>,
    extra_input_sources: &std::collections::HashMap<String, String>,
    prior_outputs: Arc<Vec<StepOutput>>,
    write_dir: Option<&str>,
    output_budget: &Arc<OutputBudget>,
    context_cache_enabled: bool,
    shared_context_pool: &crate::pipeline::context_cache::PreparedContextPool,
    author_note: Option<&str>,
) -> Result<WaveResult, String> {
    // Copy immutable inputs once per wave, rather than once per queued unit.
    let inputs = Arc::new(WaveInputs {
        orientation_path: orientation_path.into(),
        orientation_value: orientation_value.clone(),
        paper_text_path: paper_text_path.into(),
        document_bundle_path: document_bundle_path.into(),
        source_path: source_path.into(),
        paper_type: paper_type.into(),
        survey_hint: survey_hint.into(),
        context_template: context_template.into(),
        variables: variables.clone(),
        extra_inputs: extra_inputs.clone(),
        extra_input_sources: extra_input_sources.clone(),
        prior_outputs: Arc::clone(&prior_outputs),
        write_dir: write_dir.map(str::to_string),
        context_cache_enabled,
        shared_context_pool: shared_context_pool.clone(),
        readers: super::parallel_prepare::count_readers(steps),
    });
    let mut tasks: JoinSet<ParallelTaskResult> = JoinSet::new();
    let mut immediate_results: Vec<((usize, String), StepOutput)> = Vec::new();
    let mut failures: Vec<StepFailure> = Vec::new();
    let mut failed_calls: Vec<StepCallRecord> = Vec::new();
    let mut coverage_notes = Vec::new();
    // So an early return or a task panic still settles each announced unit.
    let mut announced = Announced::new();

    for (idx, step) in steps.iter().enumerate() {
        let step_owned = (*step).clone();
        let settings_owned = settings.clone();
        let source_owned = source_path.to_string();
        let app_owned = app.clone();
        // Artifact fan-out reads its completed upstream product here, before
        // unit discovery moves onto a blocking thread.
        let artifact_source_owned = step
            .for_each
            .as_ref()
            .and_then(|for_each| for_each.artifact.as_ref())
            .map(|source| super::units::source_artifacts(&prior_outputs, &source.step))
            .unwrap_or_default();
        let discovery = crate::cancellation::await_or_cancel(
            crate::run_scope::spawn_blocking(move || {
                build_units(
                    &step_owned,
                    &settings_owned,
                    &source_owned,
                    &artifact_source_owned,
                    &app_owned,
                )
            }),
            Some(&step.id),
        )
        .await
        .and_then(|joined| {
            joined.map_err(|e| format!("Fan-out discovery task failed for '{}': {e}", step.label))
        })
        .and_then(|units| {
            units.map_err(|e| {
                if is_cancellation_error(&e) {
                    e
                } else {
                    format!("Fan-out discovery failed for '{}': {e}", step.label)
                }
            })
        });
        // A discovery error belongs to this step alone: sibling units already
        // running keep their provider calls, and dependency policy decides
        // what the failure means downstream. Cancellation still stops the run.
        let units = match discovery {
            Ok(plan) => {
                coverage_notes.extend(plan.coverage_note.map(|note| (step.id.clone(), note)));
                plan.units
            }
            Err(error) if is_cancellation_error(&error) => {
                abandon(app, &mut tasks, &announced).await;
                return Err(error);
            }
            Err(error) => {
                let _ = app.emit_event(
                    "pipeline:pass",
                    serde_json::json!({"name": step.id, "status": "error"}),
                );
                failures.push(StepFailure {
                    step_id: step.id.clone(),
                    step_label: step.label.clone(),
                    phase: "parallel".to_string(),
                    error,
                    ..Default::default()
                });
                continue;
            }
        };
        if units.is_empty() {
            let _ = app.emit_event(
                "pipeline:pass",
                serde_json::json!({"name": step.id, "status": "skipped"}),
            );
            immediate_results.push((
                (idx, String::new()),
                StepOutput {
                    step_id: step.id.clone(),
                    step_label: step.label.clone(),
                    phase: "parallel".to_string(),
                    raw_text: super::schedule::EMPTY_FAN_OUT.to_string(),
                    skipped: true,
                    ..Default::default()
                },
            ));
            continue;
        }

        let step_config = Arc::new((*step).clone());
        for unit in units {
            let id = step.id.clone();
            let label = step.label.clone();
            let agent_name = unit.agent.clone();
            let model_selection = step.model_selection_for(settings, &agent_name);
            let effort_override = step.effort_for(settings, &agent_name);
            // Artifact fan-out records the element's display id, not the
            // element text, so manifests stay compact.
            let fan_out_item = unit
                .item
                .clone()
                .or_else(|| unit.inline_item.is_some().then(|| unit.display.clone()));
            let unit_lineage_ids = unit.lineage_ids.clone();
            let merge_group = if unit.merge_agents {
                if unit.item_suffix.is_empty() {
                    id.clone()
                } else {
                    format!("{}/{}", id, unit.item_suffix)
                }
            } else {
                String::new()
            };

            // Composite key when this is one of several units (multi-agent or
            // fan-out); the bare step id when it's a single plain run.
            let step_key = if unit.suffix.is_empty() {
                id.clone()
            } else {
                format!("{}/{}", id, unit.suffix)
            };
            let display_label = if unit.suffix.is_empty() {
                label.clone()
            } else {
                format!("{} [{}]", label, unit.display)
            };
            let run_artifact_dir = write_dir.map(str::to_string);
            let report_rel = "report.md".to_string();

            let app_handle = app.clone();
            let step_key_emit = step_key.clone();
            let log_label = if unit.suffix.is_empty() {
                format!("Step: {}", label)
            } else if unit.merge_agents {
                format!(
                    "Step: {} [{} · {}]",
                    label,
                    unit.display,
                    capitalize(&agent_name)
                )
            } else {
                format!("Step: {} [{}]", label, unit.display)
            };
            let sort_key = (idx, unit.suffix.clone());
            let sem = semaphore.clone();
            // display_label is moved into the success StepOutput; keep a copy
            // for failure reporting.
            let fail_label = display_label.clone();
            let settled_as = (step_key.clone(), fail_label.clone());
            let settings = settings.clone();
            let output_budget = output_budget.clone();
            let system_prompt = step.system_prompt.clone();
            let author_note = author_note.map(str::to_string);

            // Publish every concrete provider/fan-out unit before it waits for
            // a worker permit. The progress view can then distinguish queued
            // work from a logical step that never expanded into provider calls.
            // Preparation and provider failures both settle the announced unit.
            let mut waiting = serde_json::json!({
                "name": step_key,
                "status": "pending"
            });
            // What a repeated step works on, such as "Pages 1–6" or a file name.
            if fan_out_item.is_some() {
                waiting["item"] = unit.display.clone().into();
            }
            let _ = app.emit_event("pipeline:pass", waiting);

            let item_is_inline = unit.inline_item.is_some();
            let inputs = inputs.clone();
            let step_config = step_config.clone();
            let task = crate::run_scope::spawn_in(&mut tasks, async move {
                // Every early return settles the announced unit, so the
                // progress view never shows it running after it stopped.
                let failed = |error: String| {
                    let _ = app_handle.emit_event(
                        "pipeline:pass",
                        serde_json::json!({ "name": step_key_emit, "status": "error" }),
                    );
                    StepFailure {
                        step_id: step_key_emit.clone(),
                        step_label: fail_label.clone(),
                        phase: "parallel".to_string(),
                        error,
                        ..Default::default()
                    }
                };
                if let Some(error) = cancellation_error(&step_key_emit) {
                    return Err(failed(error).into());
                }
                let permit =
                    crate::cancellation::await_or_cancel(sem.acquire_owned(), Some(&step_key_emit))
                        .await
                        .map_err(failed)?
                        .map_err(|_| failed("Semaphore closed".to_string()))?;
                // Cancellation can happen while this unit is queued for the
                // worker permit. Re-check after acquisition before starting a
                // provider call (and therefore before incurring cost).
                if let Some(error) = cancellation_error(&step_key_emit) {
                    return Err(failed(error).into());
                }
                let prepare_app = app_handle.clone();
                let prepare_key = step_key.clone();
                // The blocking worker owns its permit: cancelling the async
                // waiter must not admit another preparation while it is still
                // copying artifacts. Only lightweight units wait in the queue.
                let prepared = crate::cancellation::await_or_cancel(
                    crate::run_scope::spawn_blocking(move || {
                        if let Some(error) = cancellation_error(&prepare_key) {
                            return Err(error);
                        }
                        let prepared =
                            inputs.prepare(&step_config, &unit, &prepare_key, &prepare_app)?;
                        Ok((permit, prepared))
                    }),
                    Some(&step_key_emit),
                )
                .await
                .map_err(failed)?
                .map_err(|error| failed(format!("Unit preparation task failed: {error}")))?
                .map_err(failed)?;
                let (
                    _permit,
                    super::parallel_prepare::PreparedUnit {
                        output_schema,
                        mut resolved,
                        shared_context,
                        task_write_dir,
                        tools,
                        report_nonce,
                        prompt,
                    },
                ) = prepared;
                if let Some(error) = cancellation_error(&step_key_emit) {
                    return Err(failed(error).into());
                }
                let editorial_inputs = output_schema
                    .as_ref()
                    .and_then(crate::pipeline::editorial::stage)
                    .map(|_| crate::pipeline::editorial::Inputs {
                        paper_path: resolved.paper_text_path.clone(),
                        orientation_path: resolved.orientation_path.clone(),
                        // Nothing reads them from `resolved` after this.
                        prior_outputs: std::mem::take(&mut resolved.prior_outputs),
                        view_dir: resolved._view.path().to_path_buf(),
                    });
                let task_cwd = if resolved.source_path.is_empty() {
                    Some(normalized_path(resolved._view.path()))
                } else {
                    let source = std::path::Path::new(&resolved.source_path);
                    if source.is_dir() {
                        Some(resolved.source_path.clone())
                    } else {
                        cli_parent_dir(&resolved.source_path)
                    }
                };
                let task_read_dirs = resolved.read_dirs.clone();
                let _context_view = resolved._view;
                let _ = app_handle.emit_event(
                    "pipeline:pass",
                    serde_json::json!({
                        "name": step_key_emit,
                        "status": "running"
                    }),
                );
                let given_paths_only = !item_is_inline
                    && editorial_inputs.is_none()
                    && shared_context.is_none()
                    && tools.iter().any(|tool| tool == "Read");
                let provider = agent_name.clone();
                let resolution = crate::cancellation::await_or_cancel(
                    crate::model_catalog::resolve(&provider, &settings, model_selection.as_ref()),
                    Some(&step_key_emit),
                )
                .await
                .map_err(failed)?
                .map_err(failed)?;
                let model_policy = resolution.selection.label();
                let effort_override = crate::pipeline::call::thinking_for(
                    &app_handle,
                    &log_label,
                    &resolution,
                    effort_override,
                );
                let call = execute_metered_step_call(StepCallRequest {
                    editorial_inputs,
                    author_note: author_note.as_deref(),
                    app: &app_handle,
                    journal_key: &step_key_emit,
                    pass_key: &step_key_emit,
                    log_label: &log_label,
                    prompt: &prompt,
                    system_prompt: (!system_prompt.is_empty()).then_some(system_prompt.as_str()),
                    tools: &tools,
                    agent: Some(&agent_name),
                    cwd: task_cwd.as_deref(),
                    read_dirs: &task_read_dirs,
                    run_artifact_dir: run_artifact_dir.as_deref(),
                    write_dir: task_write_dir.as_deref(),
                    report_rel: &report_rel,
                    report_nonce: &report_nonce,
                    output_schema: output_schema.as_ref(),
                    review_comments: None,
                    preserved_finding_ids: unit_lineage_ids.clone(),
                    command_model: resolution.command_model.as_deref(),
                    display_model: &resolution.resolved_model,
                    model_policy: &model_policy,
                    effort: &effort_override,
                    settings: &settings,
                    shared_context,
                })
                .await;

                match call {
                    Ok(call) => {
                        let mut output = step_output(
                            &step_key,
                            &display_label,
                            "parallel",
                            &provider,
                            &agent_name,
                            call,
                            &resolution,
                            &effort_override,
                            output_schema.is_some(),
                        );
                        super::outputs::note_unopened_documents(&mut output, given_paths_only);
                        output.merge_group = merge_group;
                        output.fan_out_item = fan_out_item;
                        if let Err(error) = output_budget.reserve(&output) {
                            let _ = app_handle.emit_event(
                                "pipeline:pass",
                                serde_json::json!({ "name": step_key_emit, "status": "error" }),
                            );
                            // This output is dropped, so its files go with it.
                            if let Some(root) = task_write_dir.as_deref() {
                                if let Err(reason) =
                                    crate::pipeline::unit_files::reject_call(root).await
                                {
                                    crate::pipeline::logging::emit(
                                        &app_handle,
                                        format!("WARNING: {reason}"),
                                    );
                                }
                            }
                            return Err(UnitFailure {
                                failure: StepFailure {
                                    step_id: step_key.clone(),
                                    step_label: fail_label.clone(),
                                    phase: "parallel".to_string(),
                                    error,
                                    ..Default::default()
                                },
                                spent: output.calls,
                            });
                        }
                        let _ = app_handle.emit_event(
                            "pipeline:pass",
                            serde_json::json!({ "name": step_key_emit, "status": "done" }),
                        );
                        Ok((sort_key, output))
                    }
                    Err(StepCallFailure { error, spent }) => {
                        let _ = app_handle.emit_event(
                            "pipeline:pass",
                            serde_json::json!({ "name": step_key_emit, "status": "error" }),
                        );
                        // The call records a kept output would carry, so
                        // failed attempts are priced like successful ones.
                        let spent = step_output(
                            &step_key,
                            &display_label,
                            "parallel",
                            &provider,
                            &agent_name,
                            spent,
                            &resolution,
                            &effort_override,
                            false,
                        )
                        .calls;
                        Err(UnitFailure {
                            failure: StepFailure {
                                step_id: step_key,
                                step_label: fail_label,
                                phase: "parallel".to_string(),
                                error,
                                ..Default::default()
                            },
                            spent,
                        })
                    }
                }
            });
            announced.insert(task.id(), settled_as);
        }
    }

    let mut results = immediate_results;
    let mut stop_by = None;

    loop {
        let res = match crate::run_scope::join_next_until_stopped(
            &mut tasks,
            &mut stop_by,
            UNIT_STOP_GRACE,
        )
        .await
        {
            Ok(Some(res)) => res,
            Ok(None) => break,
            Err(error) => {
                abandon(app, &mut tasks, &announced).await;
                return Err(error);
            }
        };
        match res {
            Ok(Ok(report)) => {
                // Durably checkpoint each unit as it completes, so a crash
                // later in the wave cannot lose analyses that already
                // finished. The completion-order ordinal is provisional: the
                // caller clears this wave's ordinal range and rewrites it in
                // final order once the wave (and any merge) settles.
                let (unit, output) = report;
                match checkpoint_output(write_dir, prior_outputs.len() + results.len(), output)
                    .await
                {
                    Ok(output) => results.push((unit, output)),
                    Err(error) => {
                        abandon(app, &mut tasks, &announced).await;
                        return Err(error);
                    }
                }
            }
            Ok(Err(unit)) => {
                // The ledger prices these calls; the failure keeps them for
                // the report's usage by step.
                let mut failure = unit.failure;
                failed_calls.extend(unit.spent.iter().cloned());
                failure.calls = unit.spent;
                failures.push(failure);
            }
            Err(e) => {
                let (step_id, step_label) = settle_unfinished(app, &announced, &e)
                    .unwrap_or_else(|| ("internal".to_string(), "Internal task".to_string()));
                failures.push(StepFailure {
                    step_id,
                    step_label,
                    phase: "parallel".to_string(),
                    error: format!("Task panicked: {e}"),
                    ..Default::default()
                });
            }
        }
    }

    if !failures.is_empty() {
        for f in &failures {
            crate::pipeline::logging::emit(
                app,
                format!("WARNING: step failed: {}: {}", f.step_label, f.error),
            );
        }
        crate::pipeline::logging::emit(
            app,
            format!(
                "WARNING: {}/{} parallel steps succeeded. Downstream steps will receive incomplete inputs.",
                results.len(),
                results.len() + failures.len()
            ),
        );
    }

    // Sort by original config order, then agent name
    results.sort_by(|a, b| a.0.cmp(&b.0));
    Ok(WaveResult {
        outputs: results.into_iter().map(|(_, r)| r).collect(),
        failures,
        failed_calls,
        coverage_notes,
    })
}

/// Reports an announced unit whose task ended without a terminal status
/// (it panicked or was stopped) as failed. Returns its key and label.
fn settle_unfinished(
    app: &crate::emit::EventBus,
    announced: &Announced,
    error: &tokio::task::JoinError,
) -> Option<(String, String)> {
    let (key, label) = announced.get(&error.id())?.clone();
    let _ = app.emit_event(
        "pipeline:pass",
        serde_json::json!({ "name": key, "status": "error" }),
    );
    Some((key, label))
}

/// Stops a wave that returns early and settles each announced unit that had
/// not finished, so the progress view never leaves it queued or running.
pub(super) async fn abandon(
    app: &crate::emit::EventBus,
    tasks: &mut JoinSet<ParallelTaskResult>,
    announced: &Announced,
) {
    tasks.abort_all();
    while let Some(result) = tasks.join_next().await {
        if let Err(error) = result {
            settle_unfinished(app, announced, &error);
        }
    }
}
