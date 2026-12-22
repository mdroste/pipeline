//! The models one review gives a stage, a single step, or the specialists.
//!
//! New review lists the review model and any added models, and says by
//! position which of them run each stage or step. A stage choice becomes this
//! run's stage defaults, which steps with no agents of their own inherit. A
//! step choice is written on the step, where it wins over the stage.

use super::models::{ReviewModelChoice, RunModelOverrides};
use crate::auto_review::specialist_donor;
use crate::pipeline::providers::request_provider_label;
use crate::pipeline_config::{Phase, PipelineConfig};
use crate::settings::{ModelSelection, Settings, StepModels};
use std::collections::BTreeMap;

/// The subject and method specialists Auto Review adds during a run. They are
/// not in the workflow yet, and `@` cannot start a step ID.
pub(in crate::commands) const SPECIALISTS: &str = "@specialists";
/// The call that combines several models' feedback on one step.
pub(in crate::commands) const COMBINE: &str = "@combine";

const STALE: &str = "This review's model choices no longer match its workflow. Choose them again.";

/// Position 0 is the review model; the rest follow the added models' order.
fn choice(overrides: &RunModelOverrides, position: usize) -> Result<&ReviewModelChoice, String> {
    match position {
        0 => overrides.review.as_ref(),
        added => overrides.added_models.get(added - 1),
    }
    .ok_or_else(|| STALE.to_string())
}

/// The review model needs no overrides: it is already the run's default for
/// its provider. An added model with no thinking level takes that default too
/// when it shares the provider, so New review always sets one there.
fn step_models(
    overrides: &RunModelOverrides,
    positions: &[usize],
    single: bool,
) -> Result<StepModels, String> {
    if positions.is_empty() || (single && positions.len() > 1) {
        return Err(STALE.into());
    }
    let mut models = StepModels::default();
    for &position in positions {
        let choice = choice(overrides, position)?;
        let provider = choice.provider.trim().to_string();
        if !matches!(
            provider.as_str(),
            "claude" | "codex" | "antigravity" | "local"
        ) {
            return Err(format!("Unknown review model provider '{provider}'"));
        }
        if models.agents.contains(&provider) {
            return Err(format!(
                "One step can't run two {} models at once. Choose one of them.",
                request_provider_label(&provider, "cli")
            ));
        }
        if position > 0 {
            let model = choice.model.trim();
            models.model_overrides.insert(
                provider.clone(),
                if model.is_empty() {
                    ModelSelection::Automatic
                } else {
                    ModelSelection::Pinned {
                        model: model.to_string(),
                    }
                },
            );
            let effort = choice.effort.trim();
            if !effort.is_empty() {
                models
                    .effort_overrides
                    .insert(provider.clone(), effort.to_string());
            }
        }
        models.agents.push(provider);
    }
    Ok(models)
}

fn only(models: &StepModels) -> String {
    models.agents.first().cloned().unwrap_or_default()
}

fn set_merge(settings: &mut Settings, models: StepModels) {
    settings.default_merge_agent = only(&models);
    settings.default_merge_model_overrides = models.model_overrides;
    settings.default_merge_effort_overrides = models.effort_overrides;
}

fn apply_stages(
    settings: &mut Settings,
    overrides: &RunModelOverrides,
    stages: &BTreeMap<String, Vec<usize>>,
) -> Result<(), String> {
    for (stage, positions) in stages {
        match stage.as_str() {
            "plan" => {
                let models = step_models(overrides, positions, true)?;
                settings.default_orientation_agent = only(&models);
                settings.default_orientation_model_overrides = models.model_overrides;
                settings.default_orientation_effort_overrides = models.effort_overrides;
            }
            "review" => {
                let models = step_models(overrides, positions, false)?;
                settings.default_parallel_agents = models.agents;
                settings.default_parallel_model_overrides = models.model_overrides;
                settings.default_parallel_effort_overrides = models.effort_overrides;
            }
            // Combining feedback inherits the sequential defaults.
            "check" => {
                let models = step_models(overrides, positions, true)?;
                settings.default_sequential_agent = only(&models);
                settings.default_sequential_model_overrides = models.model_overrides;
                settings.default_sequential_effort_overrides = models.effort_overrides;
            }
            _ => return Err(STALE.into()),
        }
    }
    Ok(())
}

/// Folds the review's stage and step models into its settings and workflow.
pub(super) fn apply(
    settings: &mut Settings,
    config: &mut PipelineConfig,
    overrides: &RunModelOverrides,
) -> Result<(), String> {
    if overrides.stage_models.is_empty() && overrides.step_models.is_empty() {
        return Ok(());
    }
    apply_stages(settings, overrides, &overrides.stage_models)?;
    for (id, positions) in &overrides.step_models {
        match id.as_str() {
            SPECIALISTS => {}
            COMBINE => set_merge(settings, step_models(overrides, positions, true)?),
            _ => {
                let step = config
                    .steps
                    .iter_mut()
                    .find(|step| step.id == *id && step.kind.is_model())
                    .ok_or(STALE)?;
                let single = step.phase == Phase::Sequential || step.is_editorial();
                let models = step_models(overrides, positions, single)?;
                step.model.clear();
                step.effort.clear();
                step.agents = models.agents;
                step.model_overrides = models.model_overrides;
                step.effort_overrides = models.effort_overrides;
            }
        }
    }
    // Specialists otherwise copy the first reviewer. A choice made for that
    // one step must not reach them, so they follow the stage explicitly.
    if specialist_donor(config).is_some() {
        let positions = overrides
            .step_models
            .get(SPECIALISTS)
            .or_else(|| overrides.stage_models.get("review"))
            .map_or(&[0][..], Vec::as_slice);
        settings.specialist_models = Some(step_models(overrides, positions, false)?);
    }
    Ok(())
}
