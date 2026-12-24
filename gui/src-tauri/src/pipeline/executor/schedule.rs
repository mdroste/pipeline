//! One dependency algorithm for preview and runtime readiness.
use crate::models::{StepFailure, StepOutput};
use crate::pipeline_config::{Phase, PipelineConfig, StepConfig};
use std::collections::HashSet;

/// One authoritative row in the profile's planned execution timeline.
#[derive(Debug, Clone, serde::Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ExecutionPlanStage {
    pub id: String,
    pub kind: String,
    pub label: String,
    pub step_ids: Vec<String>,
    pub step_labels: Vec<String>,
    /// Holds only bookkeeping steps, which a list of steps leaves out unless
    /// they fail.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub bookkeeping: bool,
}

/// Whether the step only prepares or tidies what the steps around it use.
pub fn bookkeeping(step: &StepConfig) -> bool {
    step.analyzer.as_ref().is_some_and(|spec| {
        crate::pipeline::analyzers::registry::find(&spec.id, spec.version)
            .is_some_and(|info| info.bookkeeping)
    })
}

/// Human-facing work item for the input-preparation stage. The selected
/// container and its declared interpretation are distinct, so a folder used
/// as a source tree must not be described as a document bundle.
pub fn input_processing_label(input_interpretation: &str) -> &'static str {
    match input_interpretation.trim() {
        "folder" | "source_tree" => "Creating source-tree inventory",
        "none" => "Preparing workflow context",
        _ => "Preparing document bundle",
    }
}

pub(super) fn step_stage_label(step: &StepConfig) -> &'static str {
    use crate::findings::review;
    match review::stage(step) {
        Some(review::CHECK) => "Parallel comment checks",
        Some(review::RANK) => "Final ranking",
        _ => "Sequential agent wave",
    }
}

/// Follow the [`Schedule`] a run uses, without its dynamic `run_if`
/// predicates. The resulting waves are the canonical preflight timeline
/// exposed to the UI.
pub fn execution_plan(config: &PipelineConfig) -> Result<Vec<ExecutionPlanStage>, String> {
    let mut plan = vec![ExecutionPlanStage {
        id: "extracting".to_string(),
        kind: "extracting".to_string(),
        label: input_processing_label(&config.extraction.input_mode).to_string(),
        step_ids: Vec::new(),
        step_labels: Vec::new(),
        bookkeeping: false,
    }];
    if config.makes_overview() {
        plan.push(ExecutionPlanStage {
            id: "orienting".to_string(),
            kind: "orienting".to_string(),
            label: if crate::auto_review::uses_auto_review_contract(config) {
                "Choosing reviewers"
            } else {
                "Identifying content"
            }
            .to_string(),
            step_ids: Vec::new(),
            step_labels: Vec::new(),
            bookkeeping: false,
        });
    }

    let mut schedule = Schedule::new(config);
    while let Some(wave) = schedule.next_wave() {
        wave.steps.iter().for_each(|step| schedule.finish(step));
        plan.push(wave.stage);
        plan.extend(wave.merge);
    }
    let stuck = schedule.remaining();
    if !stuck.is_empty() {
        return Err(format!(
            "Pipeline plan has unsatisfiable dependencies: {}",
            labels(&stuck).join(", ")
        ));
    }
    plan.push(ExecutionPlanStage {
        id: "done".to_string(),
        kind: "done".to_string(),
        label: "Complete".to_string(),
        step_ids: Vec::new(),
        step_labels: Vec::new(),
        bookkeeping: false,
    });
    Ok(plan)
}

/// One wave of a [`Schedule`]: parallel steps that start together, or one
/// sequential step.
pub(super) struct Wave<'a> {
    pub(super) steps: Vec<&'a StepConfig>,
    /// The steps several models answer. Their reports are merged after the
    /// wave when the workflow merges.
    several_agents: Vec<&'a StepConfig>,
    stage: ExecutionPlanStage,
    merge: Option<ExecutionPlanStage>,
}

impl Wave<'_> {
    pub(super) fn is_parallel(&self) -> bool {
        self.steps.iter().any(|step| step.phase == Phase::Parallel)
    }

    pub(super) fn announce(&self, app: &crate::emit::EventBus) {
        let _ = app.emit_event("pipeline:stage", self.event());
    }

    /// `skipped` when no step of the wave has several reports to merge.
    pub(super) fn announce_merge(&self, app: &crate::emit::EventBus, skipped: bool) {
        if let Some(stage) = &self.merge {
            let mut event = stage_event(stage);
            event["skipped"] = skipped.into();
            let _ = app.emit_event("pipeline:stage", event);
        }
    }

    fn event(&self) -> serde_json::Value {
        let mut event = stage_event(&self.stage);
        if self.is_parallel() {
            event["mergeStepIds"] = ids(&self.several_agents).into();
            event["mergeStepLabels"] = labels(&self.several_agents).into();
        }
        event
    }
}

fn stage_event(stage: &ExecutionPlanStage) -> serde_json::Value {
    serde_json::json!({
        "stage": stage.kind,
        "id": stage.id,
        "label": stage.label,
        "stepIds": stage.step_ids,
        "stepLabels": stage.step_labels,
    })
}

fn ids(steps: &[&StepConfig]) -> Vec<String> {
    steps.iter().map(|step| step.id.clone()).collect()
}

fn labels(steps: &[&StepConfig]) -> Vec<String> {
    steps.iter().map(|step| step.label.clone()).collect()
}

/// The order a workflow's enabled steps run in, and the only source of the
/// names of its stages. The preview follows it without running anything, a run
/// follows it step by step, and a run that ends early follows a copy to name
/// the waves it never starts.
#[derive(Clone)]
pub(super) struct Schedule<'a> {
    steps: Vec<&'a StepConfig>,
    deps: Vec<HashSet<String>>,
    merges: bool,
    remaining: Vec<usize>,
    /// Steps that ended, whatever the outcome, so their dependents can start.
    done: HashSet<String>,
    waves: usize,
    parallel_waves: usize,
    sequential_waves: usize,
}

impl<'a> Schedule<'a> {
    pub(super) fn new(config: &'a PipelineConfig) -> Self {
        let steps: Vec<_> = config.steps.iter().filter(|step| step.enabled).collect();
        Self {
            deps: resolve_dependencies(&steps),
            merges: config.merge.enabled,
            remaining: (0..steps.len()).collect(),
            done: HashSet::new(),
            waves: 0,
            parallel_waves: 0,
            sequential_waves: 0,
            steps,
        }
    }

    pub(super) fn steps(&self) -> &[&'a StepConfig] {
        &self.steps
    }

    /// The steps no wave has taken yet.
    pub(super) fn remaining(&self) -> Vec<&'a StepConfig> {
        self.remaining.iter().map(|&i| self.steps[i]).collect()
    }

    pub(super) fn finish(&mut self, step: &StepConfig) {
        self.done.insert(step.id.clone());
    }

    /// Takes the next wave: every parallel step whose dependencies ended, or
    /// else the first sequential one. None when no step is left, or when the
    /// remaining ones wait for each other or for a step that is off.
    pub(super) fn next_wave(&mut self) -> Option<Wave<'a>> {
        let ready: Vec<usize> = self
            .remaining
            .iter()
            .copied()
            .filter(|&i| self.deps[i].iter().all(|id| self.done.contains(id)))
            .collect();
        let parallel: Vec<usize> = ready
            .iter()
            .copied()
            .filter(|&i| self.steps[i].phase == Phase::Parallel)
            .collect();
        let taken = if parallel.is_empty() {
            vec![*ready.iter().min()?]
        } else {
            parallel
        };
        self.remaining.retain(|i| !taken.contains(i));
        self.waves += 1;
        let steps: Vec<_> = taken.iter().map(|&i| self.steps[i]).collect();
        Some(if steps[0].phase == Phase::Parallel {
            self.parallel_wave(steps)
        } else {
            self.sequential_wave(steps[0])
        })
    }

    fn parallel_wave(&mut self, steps: Vec<&'a StepConfig>) -> Wave<'a> {
        self.parallel_waves += 1;
        let several_agents: Vec<_> = steps
            .iter()
            .copied()
            .filter(|step| step.agents.len() > 1)
            .collect();
        Wave {
            stage: ExecutionPlanStage {
                id: format!("wave-{}-parallel", self.waves),
                kind: "dispatching".into(),
                label: "Parallel agent wave".into(),
                step_ids: ids(&steps),
                step_labels: labels(&steps),
                bookkeeping: steps.iter().all(|step| bookkeeping(step)),
            },
            merge: (self.merges && !several_agents.is_empty()).then(|| ExecutionPlanStage {
                id: format!("wave-{}-merge", self.waves),
                kind: "merging".into(),
                label: format!("Merge parallel wave {}", self.parallel_waves),
                step_ids: ids(&several_agents),
                step_labels: labels(&several_agents),
                bookkeeping: false,
            }),
            several_agents,
            steps,
        }
    }

    fn sequential_wave(&mut self, step: &'a StepConfig) -> Wave<'a> {
        self.sequential_waves += 1;
        Wave {
            stage: ExecutionPlanStage {
                id: format!("wave-{}-sequential", self.waves),
                kind: "synthesizing".into(),
                label: step_stage_label(step).into(),
                step_ids: vec![step.id.clone()],
                step_labels: vec![if step.label.is_empty() {
                    format!("Sequential step {}", self.sequential_waves)
                } else {
                    step.label.clone()
                }],
                bookkeeping: bookkeeping(step),
            },
            merge: None,
            several_agents: Vec::new(),
            steps: vec![step],
        }
    }

    /// Marks every wave the run will no longer start as skipped, so the
    /// progress view never shows steps that did not run as completed. Call
    /// before any pass event for those steps, so the events cannot land in
    /// the last wave that did run.
    pub(super) fn announce_unstarted(&self, app: &crate::emit::EventBus) {
        let mut rest = self.clone();
        while let Some(wave) = rest.next_wave() {
            let mut event = wave.event();
            event["skipped"] = true.into();
            let _ = app.emit_event("pipeline:stage", event);
            wave.announce_merge(app, true);
            wave.steps.iter().for_each(|step| rest.finish(step));
        }
    }
}

/// The placeholder text of a fan-out that had no files or items to run on.
pub(super) const EMPTY_FAN_OUT: &str = "_(skipped: fan-out matched no files)_";

/// Why a step could not run, when the only thing missing is a required
/// fan-out that had nothing to run on. That fan-out did not fail, so the
/// policy's own message would send a reader looking for an error.
pub(super) fn empty_fan_out_failure(
    step: &StepConfig,
    successful: &HashSet<String>,
    outputs: &[crate::models::StepOutput],
) -> Option<String> {
    let missing = step
        .dependency_policy
        .required
        .iter()
        .filter(|dependency| !successful.contains(dependency.as_str()));
    let mut labels = Vec::new();
    for dependency in missing {
        let skipped = outputs.iter().find(|output| {
            output.step_id == *dependency && output.skipped && output.raw_text == EMPTY_FAN_OUT
        })?;
        labels.push(format!("“{}”", skipped.step_label));
    }
    (!labels.is_empty() && step.dependency_policy.quorum.is_empty()).then(|| {
        format!(
            "{} found nothing to work on, so this step did not run.",
            labels.join(" and ")
        )
    })
}

pub(super) fn dependency_policy_failure(
    step: &StepConfig,
    successful: &HashSet<String>,
) -> Option<String> {
    let missing_required = step
        .dependency_policy
        .required
        .iter()
        .filter(|dependency| !successful.contains(dependency.as_str()))
        .cloned()
        .collect::<Vec<_>>();
    let quorum_succeeded = step
        .dependency_policy
        .quorum
        .iter()
        .filter(|dependency| successful.contains(dependency.as_str()))
        .count();
    let quorum_minimum = step.dependency_policy.minimum_successes as usize;
    if missing_required.is_empty() && quorum_succeeded >= quorum_minimum {
        return None;
    }

    let mut reasons = Vec::new();
    if !missing_required.is_empty() {
        reasons.push(format!(
            "required dependencies did not succeed: {}",
            missing_required.join(", ")
        ));
    }
    if quorum_succeeded < quorum_minimum {
        let missing_quorum = step
            .dependency_policy
            .quorum
            .iter()
            .filter(|dependency| !successful.contains(dependency.as_str()))
            .cloned()
            .collect::<Vec<_>>();
        reasons.push(format!(
            "dependency quorum was not met ({quorum_succeeded}/{quorum_minimum}); unavailable: {}",
            missing_quorum.join(", ")
        ));
    }
    Some(format!(
        "Step was blocked because {}; partial upstream reports remain available for resume.",
        reasons.join("; ")
    ))
}

/// Failures for steps the workflow ended before starting.
pub(super) fn not_started<'a>(
    steps: impl IntoIterator<Item = &'a StepConfig>,
    error: &str,
) -> Vec<StepFailure> {
    steps
        .into_iter()
        .map(|step| StepFailure {
            step_id: step.id.clone(),
            step_label: step.label.clone(),
            phase: phase_name(step).into(),
            error: error.to_string(),
            ..Default::default()
        })
        .collect()
}

/// The phase saved with a step's output or failure.
pub(super) fn phase_name(step: &StepConfig) -> &'static str {
    match step.phase {
        Phase::Parallel => "parallel",
        Phase::Sequential => "sequential",
    }
}

/// Base id of a (possibly composite) step key: "technical/claude" → "technical".
pub(super) fn base_id(step_key: &str) -> &str {
    step_key.split('/').next().unwrap_or(step_key)
}

/// Delegate to the configuration module so validation and scheduling use the
/// exact same effective dependency graph.
pub(super) fn resolve_dependencies(enabled: &[&StepConfig]) -> Vec<HashSet<String>> {
    crate::pipeline_config::resolve_dependencies(enabled)
}

/// The set of enabled steps that transitively depend on any of `seeds`
/// (i.e. everything downstream of the seeds, seeds excluded). Used by resume to
/// decide what must re-run when some upstream steps are re-executed.
pub fn dependents_of(config: &PipelineConfig, seeds: &HashSet<String>) -> HashSet<String> {
    let enabled: Vec<&StepConfig> = config.steps.iter().filter(|s| s.enabled).collect();
    let deps = resolve_dependencies(&enabled);
    // Reverse edges: dep -> steps that depend on it.
    let mut dependents: std::collections::HashMap<&str, Vec<&str>> =
        std::collections::HashMap::new();
    for (i, s) in enabled.iter().enumerate() {
        for d in &deps[i] {
            dependents
                .entry(d.as_str())
                .or_default()
                .push(s.id.as_str());
        }
    }
    let mut out: HashSet<String> = HashSet::new();
    let mut stack: Vec<String> = seeds.iter().cloned().collect();
    while let Some(node) = stack.pop() {
        if let Some(children) = dependents.get(node.as_str()) {
            for c in children {
                if out.insert(c.to_string()) {
                    stack.push(c.to_string());
                }
            }
        }
    }
    out
}

/// Placeholder output for a step skipped by its run_if guard.
pub(super) fn skip_output(step: &StepConfig) -> StepOutput {
    StepOutput {
        step_id: step.id.clone(),
        step_label: step.label.clone(),
        phase: phase_name(step).into(),
        raw_text: "_(skipped: run_if condition not met)_".to_string(),
        skipped: true,
        ..Default::default()
    }
}

pub(super) fn emit_skip(app: &crate::emit::EventBus, step: &StepConfig) {
    let _ = app.emit_event(
        "pipeline:pass",
        serde_json::json!({"name": step.id, "status": "skipped"}),
    );
    crate::pipeline::logging::emit(
        app,
        format!("Step '{}' skipped (run_if condition not met)", step.label),
    );
}
