//! Concurrent wave dispatch with per-unit selector isolation.
use super::checkpoints::checkpoint_output;
use super::contracts::RunInputs;
use super::model_call::{run_model_call, CallFailure, ModelCall};
use super::parallel_prepare::{count_readers, prepare_unit, PreparedUnit};
use super::step_call::{cancellation_error, is_cancellation_error};
use super::units::{build_units, unit_names, Unit, UnitNames};
use crate::models::{StepCallRecord, StepFailure, StepOutput};
use crate::pipeline_config::StepConfig;
use std::sync::Arc;
use tokio::task::JoinSet;

/// A unit that ended without an output, with the provider calls it still
/// made: every attempt of a failed call, or a response the run could not keep.
pub(super) struct UnitFailure {
    pub(super) failure: StepFailure,
    pub(super) spent: Vec<StepCallRecord>,
}

impl From<StepFailure> for Box<UnitFailure> {
    fn from(failure: StepFailure) -> Self {
        Box::new(UnitFailure {
            failure,
            spent: Vec::new(),
        })
    }
}

pub(super) type ParallelTaskResult = Result<((usize, String), StepOutput), Box<UnitFailure>>;

/// Announced units by task: their pass key and display label.
pub(super) type Announced = std::collections::HashMap<tokio::task::Id, (String, String)>;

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
pub(super) async fn run_parallel_wave(
    run: &Arc<RunInputs>,
    steps: &[&StepConfig],
    prior_outputs: Arc<Vec<StepOutput>>,
) -> Result<WaveResult, String> {
    let app = &run.app;
    let readers = count_readers(steps);
    let mut tasks: JoinSet<ParallelTaskResult> = JoinSet::new();
    let mut immediate_results: Vec<((usize, String), StepOutput)> = Vec::new();
    let mut failures: Vec<StepFailure> = Vec::new();
    let mut failed_calls: Vec<StepCallRecord> = Vec::new();
    let mut coverage_notes = Vec::new();
    // So an early return or a task panic still settles each announced unit.
    let mut announced = Announced::new();

    for (idx, step) in steps.iter().enumerate() {
        let step_config = Arc::new((*step).clone());
        let discovery_step = step_config.clone();
        let settings_owned = run.settings.clone();
        let source_owned = run.source_path.clone();
        let app_owned = app.clone();
        // Only artifact discovery needs the prior outputs. Borrow the selected
        // answers inside the worker so the dispatch list owns only its items.
        let artifact = step
            .for_each
            .as_ref()
            .and_then(|for_each| for_each.artifact.as_ref())
            .map(|source| (source.step.clone(), prior_outputs.clone()));
        let discovery = crate::cancellation::await_or_cancel(
            crate::run_scope::spawn_blocking(move || {
                let sources = artifact
                    .as_ref()
                    .map(|(id, outputs)| super::units::source_artifacts(outputs, id))
                    .unwrap_or_default();
                build_units(
                    &discovery_step,
                    &settings_owned,
                    &source_owned,
                    &sources,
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
                crate::pipeline::logging::emit_pass(app, &step.id, "error");
                failures.push(parallel_failure(&step.id, &step.label, error));
                continue;
            }
        };
        if units.is_empty() {
            crate::pipeline::logging::emit_pass(app, &step.id, "skipped");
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

        let readers = readers.get(&step.id).copied().unwrap_or(1);
        for unit in units {
            let names = unit_names(step, &unit, idx);
            // Publish every concrete provider/fan-out unit before it waits for
            // a worker permit. The progress view can then distinguish queued
            // work from a logical step that never expanded into provider calls.
            // Preparation and provider failures both settle the announced unit.
            let mut waiting = serde_json::json!({
                "name": names.step_key,
                "status": "pending"
            });
            // What a repeated step works on, such as "Pages 1–6" or a file name.
            if names.fan_out_item.is_some() {
                waiting["item"] = unit.display.clone().into();
            }
            let _ = app.emit_event("pipeline:pass", waiting);

            let settled_as = (names.step_key.clone(), names.display_label.clone());
            let job = UnitJob {
                run: run.clone(),
                step: step_config.clone(),
                prior_outputs: prior_outputs.clone(),
                readers,
                unit,
                names,
            };
            let task = crate::run_scope::spawn_in(&mut tasks, run_unit(job));
            announced.insert(task.id(), settled_as);
        }
    }

    let mut results = immediate_results;
    let mut stop_by = None;

    loop {
        let res = match crate::cancellation::join_next_until_stopped(
            &mut tasks,
            &mut stop_by,
            crate::cancellation::UNIT_STOP_GRACE,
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
                match checkpoint_output(
                    run.write_dir.as_deref(),
                    prior_outputs.len() + results.len(),
                    output,
                )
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
                failures.push(parallel_failure(
                    &step_id,
                    &step_label,
                    format!("Task panicked: {e}"),
                ));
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

fn parallel_failure(step_id: &str, step_label: &str, error: String) -> StepFailure {
    StepFailure {
        step_id: step_id.to_string(),
        step_label: step_label.to_string(),
        phase: "parallel".to_string(),
        error,
        ..Default::default()
    }
}

/// One announced unit, ready to wait for its worker.
struct UnitJob {
    run: Arc<RunInputs>,
    step: Arc<StepConfig>,
    prior_outputs: Arc<Vec<StepOutput>>,
    /// How many readers share the step's material; see `count_readers`.
    readers: usize,
    unit: Unit,
    names: UnitNames,
}

/// Waits for a worker, prepares the unit's material and makes its call.
async fn run_unit(job: UnitJob) -> ParallelTaskResult {
    let UnitJob {
        run,
        step,
        prior_outputs,
        readers,
        unit,
        names:
            UnitNames {
                step_key,
                display_label,
                log_label,
                merge_group,
                fan_out_item,
                sort_key,
            },
    } = job;
    let agent_name = unit.agent.clone();
    let unit_lineage_ids = unit.lineage_ids.clone();
    let item_is_inline = unit.inline_item.is_some();
    // Every early return settles the announced unit, so the
    // progress view never shows it running after it stopped.
    let failed = |error: String| {
        crate::pipeline::logging::emit_pass(&run.app, &step_key, "error");
        parallel_failure(&step_key, &display_label, error)
    };
    if let Some(error) = cancellation_error(&step_key) {
        return Err(failed(error).into());
    }
    let permit =
        crate::cancellation::await_or_cancel(run.workers.clone().acquire_owned(), Some(&step_key))
            .await
            .map_err(failed)?
            .map_err(|_| failed("Semaphore closed".to_string()))?;
    // Cancellation can happen while this unit is queued for the
    // worker permit. Re-check after acquisition before starting a
    // provider call (and therefore before incurring cost).
    if let Some(error) = cancellation_error(&step_key) {
        return Err(failed(error).into());
    }
    let prepare_run = run.clone();
    let prepare_step = step.clone();
    let prepare_key = step_key.clone();
    // The blocking worker owns its permit: cancelling the async
    // waiter must not admit another preparation while it is still
    // copying artifacts. Only lightweight units wait in the queue.
    let prepared = crate::cancellation::await_or_cancel(
        crate::run_scope::spawn_blocking(move || {
            if let Some(error) = cancellation_error(&prepare_key) {
                return Err(error);
            }
            let prepared = prepare_unit(
                &prepare_run,
                &prior_outputs,
                &prepare_step,
                readers,
                &unit,
                &prepare_key,
            )?;
            Ok((permit, prepared))
        }),
        Some(&step_key),
    )
    .await
    .map_err(failed)?
    .map_err(|error| failed(format!("Unit preparation task failed: {error}")))?
    .map_err(failed)?;
    let (
        _permit,
        PreparedUnit {
            output_schema,
            mut resolved,
            shared_context,
            task_write_dir,
            tools,
            prompt,
        },
    ) = prepared;
    if let Some(error) = cancellation_error(&step_key) {
        return Err(failed(error).into());
    }
    crate::pipeline::logging::emit_pass(&run.app, &step_key, "running");
    let call = run_model_call(
        &run,
        ModelCall {
            step: &step,
            key: &step_key,
            journal_key: &step_key,
            label: &display_label,
            log_label: &log_label,
            phase: "parallel",
            agent: Some(&agent_name),
            prompt: &prompt,
            tools: &tools,
            artifacts: &mut resolved,
            shared_context,
            write_dir: task_write_dir.as_deref(),
            output_schema: output_schema.as_ref(),
            preserved_finding_ids: unit_lineage_ids,
            review_comments: None,
            item_in_prompt: item_is_inline,
            defer_at_tool_limit: false,
        },
    )
    .await;

    match call {
        Ok(mut output) => {
            output.merge_group = merge_group;
            output.fan_out_item = fan_out_item;
            if let Err(error) = run.output_budget.reserve(&output) {
                crate::pipeline::logging::emit_pass(&run.app, &step_key, "error");
                // This output is dropped, so its files go with it.
                if let Some(root) = task_write_dir.as_deref() {
                    if let Err(reason) = crate::pipeline::unit_files::reject_call(root).await {
                        crate::pipeline::logging::emit(&run.app, format!("WARNING: {reason}"));
                    }
                }
                return Err(Box::new(UnitFailure {
                    failure: parallel_failure(&step_key, &display_label, error),
                    spent: output.calls,
                }));
            }
            crate::pipeline::logging::emit_pass(&run.app, &step_key, "done");
            Ok((sort_key, output))
        }
        Err(CallFailure { error, calls }) => {
            crate::pipeline::logging::emit_pass(&run.app, &step_key, "error");
            Err(Box::new(UnitFailure {
                failure: parallel_failure(&step_key, &display_label, error),
                spent: calls,
            }))
        }
    }
}

/// Reports an announced unit whose task ended without a terminal status
/// (it panicked or was stopped) as failed. Returns its key and label.
fn settle_unfinished(
    app: &crate::emit::EventBus,
    announced: &Announced,
    error: &tokio::task::JoinError,
) -> Option<(String, String)> {
    let (key, label) = announced.get(&error.id())?.clone();
    crate::pipeline::logging::emit_pass(app, &key, "error");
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
