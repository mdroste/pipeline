//! Run-level mutable execution state and completion ordering.
use super::analyzer_step::{analyzer_result, crossref_api, AnalyzerInputs};
use super::checkpoints::{
    checkpoint_failures, checkpoint_output, checkpoint_wave, reuse_outputs, set_aside_step_files,
};
use super::contracts::{ExecutionRequest, RunInputs};
use super::finding_lineage::collapse_findings_fan_out;
use super::merging::merge_wave;
use super::model_call::CallFailure;
use super::parallel::{run_parallel_wave, WaveResult};
use super::schedule::{
    base_id, dependency_policy_failure, emit_skip, empty_fan_out_failure, not_started, phase_name,
    skip_output, Schedule, Wave,
};
use super::sequential::run_sequential_step;
use super::step_call::is_cancellation_error;
use crate::models::{StepFailure, StepOutput};
use crate::pipeline::budget::BudgetLedger;
use crate::pipeline_config::{Phase, PipelineConfig, StepConfig, StepKind};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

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

fn failure(step: &StepConfig, error: String) -> StepFailure {
    StepFailure {
        step_id: step.id.clone(),
        step_label: step.label.clone(),
        phase: phase_name(step).into(),
        error,
        ..Default::default()
    }
}

/// Names the reviewers an automatic review's plan chose.
fn announce_reviewers(app: &crate::emit::EventBus, orientation: &serde_json::Value) {
    let Some(plan) = orientation
        .pointer("/review_plan")
        .cloned()
        .and_then(|value| serde_json::from_value::<crate::models::ReviewPlan>(value).ok())
    else {
        return;
    };
    let labels = |ids: &[&str]| {
        ids.iter()
            .map(|id| crate::auto_review::label_for(id).unwrap_or(id).to_string())
            .collect::<Vec<_>>()
    };
    let subject_ids: Vec<&str> = plan
        .subject_specialist_ids
        .iter()
        .map(String::as_str)
        .collect();
    let method_ids: Vec<&str> = plan
        .method_specialist_ids
        .iter()
        .map(String::as_str)
        .filter(|id| !id.is_empty())
        .collect();
    let ids = [subject_ids.as_slice(), method_ids.as_slice()].concat();
    let _ = app.emit_event(
        "pipeline:routing",
        serde_json::json!({
            "primaryDomain": plan.primary_domain,
            "subject": plan.subject,
            "subjectIds": subject_ids,
            "subjectLabels": labels(&subject_ids),
            "methodIds": method_ids,
            "methodLabels": labels(&method_ids),
            "specialistIds": ids,
            "specialistLabels": labels(&ids),
        }),
    );
    crate::pipeline::logging::emit(
        app,
        format!(
            "Auto review detected {} / {}; selected {}",
            plan.primary_domain,
            plan.subject,
            labels(&ids).join(", ")
        ),
    );
}

/// The review whose files are written under `write_dir`, `<run>/artifacts`.
fn run_id(write_dir: Option<&str>) -> &str {
    write_dir
        .and_then(|dir| std::path::Path::new(dir).parent()?.file_name()?.to_str())
        .unwrap_or_default()
}

/// Execute all enabled steps in the pipeline.
///
/// Steps run on an explicit dependency schedule: `after` contributes
/// order-only edges, while upstream step selectors contribute dataflow edges.
/// A step's `run_if` guard can skip it; a skipped step still "completes" so its
/// dependents proceed. A failed sequential step stops further execution but
/// does not discard prior outputs. Review limits count from the start that
/// `budget::counted_from` sets around this call, or from this call.
pub async fn execute_steps(request: ExecutionRequest<'_>) -> Result<ExecutionResult, String> {
    let run = Arc::new(RunInputs::new(&request));
    announce_reviewers(&run.app, &run.orientation_value);
    Execution {
        config: request.config,
        preloaded: request.preloaded,
        crossref_api: crossref_api(),
        schedule: Schedule::new(request.config),
        ledger: BudgetLedger::new(&run.settings, crate::pipeline::budget::run_start()),
        run,
        outputs: Arc::default(),
        failed: Vec::new(),
        successful: HashSet::new(),
        budget_stop: None,
    }
    .execute()
    .await
}

/// What the scheduler decides for a step whose turn has come.
enum Admission<'a> {
    /// A step it needs did not succeed.
    Blocked(String),
    /// Resume: the parent run's results stand.
    Reuse(&'a [StepOutput]),
    /// Its `run_if` condition is not met.
    Skip,
    Run,
}

/// Where admission left a step.
#[derive(PartialEq)]
enum Admitted {
    /// It still has to run.
    Run,
    /// It ended without running, and the workflow goes on.
    Settled,
    /// The parent run's results could not be kept.
    ReuseFailed,
}

/// Scheduling progress is distinct from immutable inputs and provider policy.
struct Execution<'a> {
    run: Arc<RunInputs>,
    config: &'a PipelineConfig,
    preloaded: &'a HashMap<String, Vec<StepOutput>>,
    crossref_api: String,
    schedule: Schedule<'a>,
    ledger: BudgetLedger,
    // Blocking staging and parallel waves share the same immutable prefix.
    outputs: Arc<Vec<StepOutput>>,
    failed: Vec<StepFailure>,
    /// Steps with a complete result. Unlike the schedule's finished steps,
    /// this leaves out skipped, failed, partially failed and blocked ones.
    successful: HashSet<String>,
    budget_stop: Option<String>,
}

impl<'a> Execution<'a> {
    async fn execute(mut self) -> Result<ExecutionResult, String> {
        self.run_waves().await?;
        // A failed step ends the workflow, so the report names those after it
        // too.
        if let (None, Some(last)) = (&self.budget_stop, self.failed.last()) {
            let unstarted = not_started(
                self.schedule.remaining(),
                &format!("Not started, because {} failed.", last.step_label),
            );
            self.checkpoint_failures(&unstarted).await?;
            self.failed.extend(unstarted);
        }
        self.run.context_pool.release().await;
        Ok(ExecutionResult {
            outputs: Arc::unwrap_or_clone(self.outputs),
            failed_steps: self.failed,
            budget_stop: self.budget_stop,
        })
    }

    /// Runs wave after wave until none is left, a sequential step fails, or
    /// the Review reaches its limit.
    async fn run_waves(&mut self) -> Result<(), String> {
        while !self.schedule.remaining().is_empty() {
            if let Some(reason) = self.limit_reached() {
                self.schedule.announce_unstarted(&self.run.app);
                return self.stop_at_budget(reason).await;
            }
            let Some(wave) = self.schedule.next_wave() else {
                let stuck: Vec<&str> = self
                    .schedule
                    .remaining()
                    .iter()
                    .map(|step| step.label.as_str())
                    .collect();
                return Err(format!(
                    "Pipeline stalled — steps have unsatisfiable dependencies (a cycle or a disabled upstream step): {}",
                    stuck.join(", ")
                ));
            };
            wave.announce(&self.run.app);
            if wave.is_parallel() {
                self.run_parallel(&wave).await?;
            } else if !self.run_sequential(wave.steps[0]).await? {
                self.schedule.announce_unstarted(&self.run.app);
                return Ok(());
            }
        }
        Ok(())
    }

    fn limit_reached(&mut self) -> Option<String> {
        self.ledger.observe(&crate::pipeline::logging::run_usage());
        if crate::pipeline::budget::review::active() {
            crate::pipeline::budget::review::reason()
        } else {
            self.ledger.exhausted()
        }
    }

    /// Records every step not yet started as stopped by the Review's limit.
    async fn stop_at_budget(&mut self, reason: String) -> Result<(), String> {
        let steps = self.schedule.remaining();
        let failures = not_started(
            steps.iter().copied(),
            &format!("{} {reason}.", crate::pipeline::budget::BUDGET_STOP_PREFIX),
        );
        for step in &steps {
            crate::pipeline::logging::emit_pass(&self.run.app, &step.id, "error");
        }
        crate::pipeline::logging::emit(
            &self.run.app,
            format!(
                "Stopped: this Review reached its {reason}. {} step(s) were not started; completed results are kept.",
                steps.len()
            ),
        );
        self.checkpoint_failures(&failures).await?;
        self.failed.extend(failures);
        self.budget_stop = Some(reason);
        Ok(())
    }

    async fn checkpoint_failures(&self, failures: &[StepFailure]) -> Result<(), String> {
        checkpoint_failures(&self.run.app, self.run.write_dir.as_deref(), failures).await
    }

    fn admission(&self, step: &StepConfig) -> Admission<'a> {
        if let Some(error) = dependency_policy_failure(step, &self.successful) {
            return Admission::Blocked(error);
        }
        if let Some(cached) = self.preloaded.get(&step.id) {
            return Admission::Reuse(cached);
        }
        let met = step.run_if.as_ref().is_none_or(|condition| {
            crate::pipeline::conditions::condition_met(
                condition,
                &self.run.orientation_value,
                &self.outputs,
            )
        });
        if met {
            Admission::Run
        } else {
            Admission::Skip
        }
    }

    /// Settles a step that needs no run of its own.
    async fn admit(&mut self, step: &StepConfig) -> Result<Admitted, String> {
        let run = self.run.clone();
        let (app, write_dir) = (&run.app, run.write_dir.as_deref());
        let start = self.outputs.len();
        let admitted = match self.admission(step) {
            Admission::Run => return Ok(Admitted::Run),
            Admission::Blocked(error) => {
                let error = if step.phase == Phase::Sequential {
                    empty_fan_out_failure(step, &self.successful, &self.outputs).unwrap_or(error)
                } else {
                    error
                };
                crate::pipeline::logging::emit_pass(app, &step.id, "error");
                self.fail(failure(step, error)).await?;
                Admitted::Settled
            }
            Admission::Reuse(cached) => {
                match reuse_outputs(app, write_dir, &run.output_budget, step, cached, start).await?
                {
                    Ok(completed) => {
                        Arc::make_mut(&mut self.outputs).extend(completed);
                        if !cached.is_empty() {
                            self.successful.insert(step.id.clone());
                        }
                        Admitted::Settled
                    }
                    Err(failure) => {
                        self.fail(failure).await?;
                        Admitted::ReuseFailed
                    }
                }
            }
            Admission::Skip => {
                emit_skip(app, step);
                let steps = vec![step.id.clone()];
                let [skipped] =
                    checkpoint_wave(write_dir, start, steps, [skip_output(step)]).await?;
                Arc::make_mut(&mut self.outputs).push(skipped);
                Admitted::Settled
            }
        };
        self.schedule.finish(step);
        Ok(admitted)
    }

    async fn fail(&mut self, failure: StepFailure) -> Result<(), String> {
        self.checkpoint_failures(std::slice::from_ref(&failure))
            .await?;
        self.failed.push(failure);
        Ok(())
    }

    fn succeed(&mut self, step: &StepConfig, output: StepOutput) {
        self.successful.insert(step.id.clone());
        Arc::make_mut(&mut self.outputs).push(output);
    }

    /// Checkpoints a finished step's only output, at its position in the run.
    async fn keep(
        &self,
        step: &StepConfig,
        position: usize,
        output: StepOutput,
    ) -> Result<StepOutput, String> {
        let write_dir = self.run.write_dir.as_deref();
        let output = checkpoint_output(write_dir, position, output).await?;
        crate::pipeline::logging::emit_pass(&self.run.app, &step.id, "done");
        let steps = vec![step.id.clone()];
        let [output] = checkpoint_wave(write_dir, position, steps, [output]).await?;
        Ok(output)
    }

    /// Runs one check on this computer and checkpoints how it ended.
    async fn run_check(
        &self,
        step: &StepConfig,
        position: usize,
    ) -> Result<Result<StepOutput, StepFailure>, String> {
        let run = &self.run;
        // A deterministic check may consult workflow slots only.
        let named_only = |inputs: &std::collections::HashMap<String, String>| {
            inputs
                .iter()
                .filter(|(key, _)| crate::pipeline::attachments::kind(key).is_none())
                .map(|(key, path)| (key.clone(), path.clone()))
                .collect()
        };
        let inputs = AnalyzerInputs {
            document_bundle_path: &run.document_bundle_path,
            paper_text_path: &run.paper_text_path,
            source_path: &run.source_path,
            crossref_api: &self.crossref_api,
            extra_input_sources: &named_only(&run.extra_input_sources),
            extra_inputs: &named_only(&run.extra_inputs),
            steps: &self.config.steps,
            run: run_id(run.write_dir.as_deref()),
        };
        match analyzer_result(&run.app, step, &inputs, &self.outputs, &run.output_budget).await? {
            Ok(output) => self.keep(step, position, output).await.map(Ok),
            Err(failure) => {
                self.checkpoint_failures(std::slice::from_ref(&failure))
                    .await?;
                Ok(Err(failure))
            }
        }
    }

    /// Analyzer steps run on the host alongside the wave's model calls; steps
    /// in one wave never depend on each other. Each check settles its status
    /// and checkpoints as soon as it ends, so a slow network check holds back
    /// no reviewer.
    async fn run_parallel(&mut self, wave: &Wave<'a>) -> Result<(), String> {
        let start = self.outputs.len();
        let mut cached = Vec::new();
        let mut to_run = Vec::new();
        for step in &wave.steps {
            let before = self.outputs.len();
            if self.admit(step).await? == Admitted::Run {
                to_run.push(*step);
            } else if self.preloaded.contains_key(&step.id) {
                // No sibling may see a reused answer in its input context.
                cached.extend(Arc::make_mut(&mut self.outputs).drain(before..));
            }
        }
        let (checks, calls): (Vec<&StepConfig>, Vec<&StepConfig>) = to_run
            .into_iter()
            .partition(|step| step.kind == StepKind::Analyzer);
        let checked = async {
            let mut position = self.outputs.len();
            let mut results = Vec::with_capacity(checks.len());
            for step in &checks {
                let result = self.run_check(step, position).await?;
                position += usize::from(result.is_ok());
                results.push((*step, result));
            }
            Ok::<_, String>(results)
        };
        let called = async {
            if calls.is_empty() {
                return Ok(None);
            }
            run_parallel_wave(&self.run, &calls, Arc::clone(&self.outputs))
                .await
                .map(Some)
        };
        let (checked, called) = tokio::try_join!(checked, called)?;
        for (step, result) in checked {
            self.schedule.finish(step);
            match result {
                Ok(output) => self.succeed(step, output),
                Err(failure) => self.failed.push(failure),
            }
        }
        match called {
            Some(result) => self.settle_wave(wave, &calls, result).await?,
            None => wave.announce_merge(&self.run.app, true),
        }
        if !cached.is_empty() {
            let outputs = Arc::make_mut(&mut self.outputs);
            outputs.extend(cached);
            wave.order(&mut outputs[start..]);
        }
        Ok(())
    }

    async fn settle_wave(
        &mut self,
        wave: &Wave<'a>,
        steps: &[&StepConfig],
        result: WaveResult,
    ) -> Result<(), String> {
        let run = self.run.clone();
        let WaveResult {
            mut outputs,
            failures,
            failed_calls,
            coverage_notes,
        } = result;
        // Every dispatched step is terminal once its wave returns. A failed
        // unit and a fan-out with zero matching units both lack a StepOutput,
        // so deriving completion from outputs alone leaves their dependents
        // permanently blocked.
        let failed: HashSet<_> = failures.iter().map(|f| base_id(&f.step_id)).collect();
        for step in steps {
            let produced = outputs
                .iter()
                .any(|output| !output.skipped && base_id(&output.step_id) == step.id);
            if produced && !failed.contains(step.id.as_str()) {
                self.successful.insert(step.id.clone());
            }
            self.schedule.finish(step);
        }
        self.checkpoint_failures(&failures).await?;
        self.failed.extend(failures);

        let to_merge = outputs.iter().any(|output| !output.merge_group.is_empty());
        wave.announce_merge(&run.app, !to_merge);
        if to_merge && self.config.merge.enabled {
            let merged = merge_wave(
                &run,
                &self.config.merge,
                self.schedule.steps(),
                steps,
                &self.outputs,
                outputs,
            )
            .await?;
            outputs = merged.outputs;
            for failure in merged.failures {
                self.successful.remove(base_id(&failure.step_id));
                self.failed.push(failure);
            }
        }
        outputs =
            collapse_findings_fan_out(&run.app, steps, &self.outputs, outputs, &run.output_budget);
        record_coverage_notes(&mut outputs, coverage_notes);
        let outputs = checkpoint_wave(
            run.write_dir.as_deref(),
            self.outputs.len(),
            steps.iter().map(|step| step.id.clone()).collect(),
            outputs,
        )
        .await?;
        self.ledger.record(&outputs, &run.settings);
        self.ledger
            .record_failed_calls(&failed_calls, &run.settings);
        Arc::make_mut(&mut self.outputs).extend(outputs);
        Ok(())
    }

    /// Returns false when the step failed, which ends the workflow. A step
    /// that was blocked does not.
    async fn run_sequential(&mut self, step: &StepConfig) -> Result<bool, String> {
        match self.admit(step).await? {
            Admitted::Run => {}
            Admitted::Settled => return Ok(true),
            Admitted::ReuseFailed => return Ok(false),
        }
        let position = self.outputs.len();
        let result = if step.kind == StepKind::Analyzer {
            self.run_check(step, position).await?
        } else {
            match self.call_sequential(step).await? {
                Ok(output) => {
                    let output = self.keep(step, position, output).await?;
                    self.ledger
                        .record(std::slice::from_ref(&output), &self.run.settings);
                    Ok(output)
                }
                Err(failure) => {
                    self.checkpoint_failures(std::slice::from_ref(&failure))
                        .await?;
                    Err(failure)
                }
            }
        };
        self.schedule.finish(step);
        Ok(match result {
            Ok(output) => {
                self.succeed(step, output);
                true
            }
            Err(failure) => {
                self.failed.push(failure);
                false
            }
        })
    }

    /// Makes a sequential step's model calls. A staging failure, or a report
    /// over the run output limit, fails the step like a provider error; only
    /// stopping the Review ends the run.
    async fn call_sequential(
        &mut self,
        step: &StepConfig,
    ) -> Result<Result<StepOutput, StepFailure>, String> {
        let run = self.run.clone();
        let CallFailure { error, calls } =
            match run_sequential_step(&run, step, self.outputs.clone()).await {
                Ok(output) => match run.output_budget.reserve(&output) {
                    Ok(()) => return Ok(Ok(output)),
                    Err(error) => {
                        // Its files are set aside, as a rejected unit's are.
                        set_aside_step_files(&run.app, run.write_dir.as_deref(), &step.id).await;
                        CallFailure {
                            error,
                            calls: output.calls,
                        }
                    }
                },
                Err(failure)
                    if is_cancellation_error(&failure.error)
                        && crate::cancellation::is_cancelled() =>
                {
                    return Err("Pipeline cancelled".into());
                }
                Err(failure) => failure,
            };
        crate::pipeline::logging::emit_pass(&run.app, &step.id, "error");
        crate::pipeline::logging::emit(
            &run.app,
            format!(
                "WARNING: step '{}' failed: {error}. Returning prior outputs.",
                step.label
            ),
        );
        self.ledger.record_failed_calls(&calls, &run.settings);
        // The step's calls go with its failure, so the report shows what it
        // spent.
        Ok(Err(StepFailure {
            calls,
            ..failure(step, error)
        }))
    }
}
