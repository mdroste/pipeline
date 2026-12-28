//! Shared workflow order for execution, preview, and checkpoint recovery.
use super::{resolve_dependencies, Phase, PipelineConfig, StepConfig, StepKind};
use crate::models::StepOutput;
use std::collections::HashSet;

#[derive(Clone)]
pub(crate) struct ReadySteps<'a> {
    steps: Vec<&'a StepConfig>,
    deps: Vec<HashSet<String>>,
    remaining: Vec<usize>,
    /// Steps that ended, whatever the outcome, so their dependents can start.
    done: HashSet<String>,
}

impl<'a> ReadySteps<'a> {
    pub(crate) fn new(config: &'a PipelineConfig) -> Self {
        let steps: Vec<_> = config.steps.iter().filter(|step| step.enabled).collect();
        Self {
            deps: resolve_dependencies(&steps),
            remaining: (0..steps.len()).collect(),
            done: HashSet::new(),
            steps,
        }
    }

    pub(crate) fn steps(&self) -> &[&'a StepConfig] {
        &self.steps
    }

    /// The steps no wave has taken yet.
    pub(crate) fn remaining(&self) -> Vec<&'a StepConfig> {
        self.remaining.iter().map(|&i| self.steps[i]).collect()
    }

    pub(crate) fn finish(&mut self, step: &StepConfig) {
        self.done.insert(step.id.clone());
    }

    /// Takes the next wave: every parallel step whose dependencies ended, or
    /// else the first sequential one. None when no step is left, or when the
    /// remaining ones wait for each other or for a step that is off.
    pub(crate) fn next_wave(&mut self) -> Option<Vec<&'a StepConfig>> {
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
        Some(taken.iter().map(|&i| self.steps[i]).collect())
    }
}

/// The placeholder text of a fan-out that had no files or items to run on.
pub(crate) const EMPTY_FAN_OUT: &str = "_(skipped: fan-out matched no files)_";

/// Base id of a (possibly composite) step key: "technical/claude" → "technical".
pub(crate) fn base_id(step_key: &str) -> &str {
    step_key.split('/').next().unwrap_or(step_key)
}

/// The artifact `step` fans out over when its schema preserves the findings
/// of that same source, so each unit validates one source finding.
pub(crate) fn preserving_fan_out_source<'s>(
    step: &'s StepConfig,
    schema: &serde_json::Value,
) -> Option<&'s crate::pipeline_config::ForEachArtifact> {
    let source = step.for_each.as_ref()?.artifact.as_ref()?;
    (schema
        .get(crate::pipeline::structured::PRESERVE_FINDINGS_KEY)
        .and_then(serde_json::Value::as_str)
        == Some(source.step.as_str()))
    .then_some(source)
}

/// A step's dispatch-time output schema, with any live `x-pipeline-schema`
/// contract reference resolved. Saved profiles keep only the reference.
pub(crate) fn effective_output_schema(
    step: &StepConfig,
) -> Result<Option<serde_json::Value>, String> {
    step.output_schema
        .as_ref()
        .map(|schema| {
            crate::pipeline::structured::resolve_schema_reference(schema)
                .map_err(|error| format!("Step '{}' output schema is invalid: {error}", step.id))
        })
        .transpose()
}

/// Use exactly the order of a fresh wave. Conditional skips settle at admission,
/// then analyzers finish, then model groups, with reassembled findings last.
/// A stable sort keeps each group's agent and item order intact.
fn rank_wave(
    steps: &[&StepConfig],
    wave: usize,
    ranks: &mut std::collections::HashMap<String, (usize, usize, usize)>,
) {
    for (position, step) in steps.iter().enumerate() {
        let group = if step.kind == StepKind::Analyzer {
            1
        } else if step.for_each.is_some()
            && effective_output_schema(step)
                .ok()
                .flatten()
                .is_some_and(|schema| preserving_fan_out_source(step, &schema).is_some())
        {
            3
        } else {
            2
        };
        ranks.insert(step.id.clone(), (wave, group, position));
    }
}

fn order_outputs(
    outputs: &mut [StepOutput],
    ranks: &std::collections::HashMap<String, (usize, usize, usize)>,
) {
    outputs.sort_by_key(|output| {
        let (wave, group, position) =
            ranks
                .get(base_id(&output.step_id))
                .copied()
                .unwrap_or((usize::MAX, 0, 0));
        let skipped = output.skipped && output.raw_text != EMPTY_FAN_OUT;
        (wave, if skipped { 0 } else { group }, position)
    });
}

/// Checkpoints are published at completion, which can put a cached sibling
/// ahead of a newly run one. The saved dependency graph supplies the order.
pub(crate) fn order_recovered_outputs(config: &PipelineConfig, outputs: &mut [StepOutput]) {
    let mut schedule = ReadySteps::new(config);
    let mut ranks = std::collections::HashMap::new();
    while let Some(wave) = schedule.next_wave() {
        rank_wave(&wave, ranks.len(), &mut ranks);
        wave.iter().for_each(|step| schedule.finish(step));
    }
    order_outputs(outputs, &ranks);
}

pub(crate) fn order_wave(steps: &[&StepConfig], outputs: &mut [StepOutput]) {
    let mut ranks = std::collections::HashMap::new();
    rank_wave(steps, 0, &mut ranks);
    order_outputs(outputs, &ranks);
}
