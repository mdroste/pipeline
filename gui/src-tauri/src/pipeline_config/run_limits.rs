//! How many model calls a workflow can make, checked before a run starts.

use super::{ArtifactSelector, Phase, PipelineConfig, StepConfig};
use crate::findings::review;
use crate::pipeline::structured::{PRESERVE_FINDINGS_KEY, SCHEMA_REFERENCE_KEY};
use crate::settings::Settings;

pub const MAX_RUN_STEP_UNITS: u64 = 2_000;
pub const MAX_RUN_PROVIDER_ATTEMPTS: u64 = 5_000;

pub(crate) const GROUP_SIZE: usize = 8;
pub(crate) const MAX_BATCHES: usize = 40_usize.div_ceil(GROUP_SIZE);

/// Only the designated automatic validation stage with its single synthesis
/// input has this batching contract. Other designs may need joint decisions.
pub(crate) fn batches_enabled(step: &StepConfig) -> bool {
    step.id == "auto_validate"
        && step.prompt.contains("{last_output}")
        && step.output_schema.as_ref().is_some_and(|s| {
            s[PRESERVE_FINDINGS_KEY] == "auto_synthesis"
                && (crate::findings::paper::is_validation(s)
                    || s[SCHEMA_REFERENCE_KEY] == "findings-v2-validation")
        })
        && step.context.include.iter().all(|selector| {
            !matches!(selector, ArtifactSelector::Step {step, ..} if step != "auto_synthesis")
        })
}

/// Maximum logical units before multiplying by the parallel agent count.
/// The same groups reach the dispatch safety check and the cost preview.
pub(crate) fn step_units(step: &StepConfig) -> u64 {
    if step.phase == Phase::Parallel {
        step.for_each
            .as_ref()
            .map_or(1, |fan_out| u64::from(fan_out.max.max(1)))
    } else if review::stage(step) == Some(review::CHECK) {
        review::MAX_GROUPS as u64
    } else if batches_enabled(step) {
        MAX_BATCHES as u64
    } else {
        1
    }
}

/// Reject profiles whose declared Cartesian products and retry policy can
/// create an unexpectedly large or costly run before any extraction or model
/// call starts.
#[derive(Debug, Clone, serde::Serialize, PartialEq, Eq)]
pub struct RunBudgetEstimate {
    pub step_units_upper_bound: u64,
    pub merge_calls_upper_bound: u64,
    pub provider_attempts_upper_bound: u64,
}

pub fn estimate_run_budget(
    config: &PipelineConfig,
    settings: &Settings,
) -> Result<RunBudgetEstimate, String> {
    estimate_steps(
        &config.steps,
        config.merge.enabled,
        config.context_cache.enabled,
        settings,
        4,
    )
}

/// A single step imported into the designer inherits its destination's
/// merge and cache settings. A whole workflow includes the preparation and
/// comparison allowance, exactly as when launching it.
pub(crate) fn estimate_steps(
    steps: &[super::StepConfig],
    merge: bool,
    cache: bool,
    settings: &Settings,
    other_calls: u64,
) -> Result<RunBudgetEstimate, String> {
    let mut units = 0u64;
    let mut merge_calls = 0u64;
    for step in steps.iter().filter(|step| step.enabled) {
        let items = step_units(step);
        let agents = if step.phase == Phase::Parallel {
            step.agents.len().max(1) as u64
        } else {
            1
        };
        units = units
            .checked_add(
                items
                    .checked_mul(agents)
                    .ok_or_else(|| "Run unit count overflow".to_string())?,
            )
            .ok_or_else(|| "Run unit count overflow".to_string())?;
        if merge && agents > 1 {
            merge_calls = merge_calls
                .checked_add(items)
                .ok_or_else(|| "Merge call count overflow".to_string())?;
        }
    }
    let attempts_per_step = u64::from(settings.max_retries).saturating_add(1);
    let mut attempts = units
        .checked_mul(attempts_per_step)
        // Shared slots normally warm only once. A timed-out warm-up can leave
        // its slot unprepared, however, so the safe upper bound is one warm-up
        // for every dispatched logical attempt.
        .and_then(|value| {
            if cache {
                units
                    .checked_mul(attempts_per_step)
                    .and_then(|warmups| value.checked_add(warmups))
            } else {
                Some(value)
            }
        })
        // Every failed merge can consume the same retries as a step.
        .and_then(|value| value.checked_add(merge_calls.checked_mul(attempts_per_step)?))
        // Reserve a few calls for extraction, orientation, and reconciliation.
        .and_then(|value| value.checked_add(other_calls))
        .ok_or_else(|| "Provider attempt count overflow".to_string())?;
    // Any logical call can make one additional provider call after a durable
    // usage-limit failure when the user enables the cross-provider fallback.
    if settings.usage_limit_fallback_agent().is_some() {
        attempts = attempts
            .checked_mul(2)
            .ok_or_else(|| "Provider attempt count overflow".to_string())?;
    }
    Ok(RunBudgetEstimate {
        step_units_upper_bound: units,
        merge_calls_upper_bound: merge_calls,
        provider_attempts_upper_bound: attempts,
    })
}

pub fn validate_run_budget(config: &PipelineConfig, settings: &Settings) -> Result<(), String> {
    let estimate = estimate_run_budget(config, settings)?;
    if estimate.step_units_upper_bound > MAX_RUN_STEP_UNITS {
        return Err(format!(
            "Profile can dispatch {} step units; the safety limit is {MAX_RUN_STEP_UNITS}",
            estimate.step_units_upper_bound
        ));
    }
    if estimate.provider_attempts_upper_bound > MAX_RUN_PROVIDER_ATTEMPTS {
        return Err(format!(
            "Profile can make up to {} provider attempts; the safety limit is {MAX_RUN_PROVIDER_ATTEMPTS}",
            estimate.provider_attempts_upper_bound
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::super::{ForEach, StepConfig};
    use super::*;

    #[test]
    fn run_budget_rejects_large_agent_fan_out_products() {
        let step = StepConfig {
            id: "fan-out".to_string(),
            enabled: true,
            phase: Phase::Parallel,
            agents: vec![
                "claude".to_string(),
                "codex".to_string(),
                "antigravity".to_string(),
            ],
            for_each: Some(ForEach {
                glob: "**/*".to_string(),
                max: 1_000,
                artifact: None,
            }),
            ..Default::default()
        };
        let config = PipelineConfig {
            steps: vec![step],
            merge: Default::default(),
            outputs: Default::default(),
            context_cache: Default::default(),
            use_orientation: true,
            orientation_prompt: String::new(),
            orientation_schema: None,
            extraction: Default::default(),
            parallel_context_template: String::new(),
            variables: Vec::new(),
        };
        assert!(validate_run_budget(&config, &Settings::default()).is_err());
    }

    #[test]
    fn run_budget_accounts_for_shared_context_warmups() {
        let step = StepConfig {
            id: "fan-out".to_string(),
            enabled: true,
            phase: Phase::Parallel,
            agents: vec![
                "claude".to_string(),
                "codex".to_string(),
                "antigravity".to_string(),
                "local".to_string(),
            ],
            for_each: Some(ForEach {
                glob: "**/*".to_string(),
                max: 5,
                artifact: None,
            }),
            ..Default::default()
        };
        let mut config = PipelineConfig {
            steps: (0..100).map(|_| step.clone()).collect(),
            merge: Default::default(),
            outputs: Default::default(),
            context_cache: Default::default(),
            use_orientation: true,
            orientation_prompt: String::new(),
            orientation_schema: None,
            extraction: Default::default(),
            parallel_context_template: String::new(),
            variables: Vec::new(),
        };
        let settings = Settings {
            max_retries: 1,
            ..Default::default()
        };
        config.merge.enabled = false;
        assert!(validate_run_budget(&config, &settings).is_ok());
        config.context_cache.enabled = true;
        let error = validate_run_budget(&config, &settings).unwrap_err();
        assert!(error.contains("provider attempts"), "{error}");
    }

    #[test]
    fn merge_retries_count_toward_preflight_and_import_limits() {
        let mut config = crate::pipeline_config::workflow_template().unwrap().config;
        config.merge.enabled = true;
        config.context_cache.enabled = false;
        config.steps = (0..9)
            .map(|id| StepConfig {
                id: format!("group-{id}"),
                phase: Phase::Parallel,
                agents: vec!["claude".into(), "codex".into()],
                for_each: Some(ForEach {
                    glob: "*".into(),
                    max: 100,
                    artifact: None,
                }),
                ..Default::default()
            })
            .collect();
        config.steps.push(StepConfig {
            id: "last".into(),
            phase: Phase::Sequential,
            ..Default::default()
        });
        let mut settings = Settings {
            max_retries: 1,
            ..Default::default()
        };
        let estimate = estimate_run_budget(&config, &settings).unwrap();
        assert_eq!(estimate.merge_calls_upper_bound, 900);
        assert_eq!(estimate.provider_attempts_upper_bound, 5406);
        assert!(validate_run_budget(&config, &settings).is_err());
        let step = &config.steps[..1];
        assert_eq!(
            estimate_steps(step, true, false, &settings, 0)
                .unwrap()
                .provider_attempts_upper_bound,
            600
        );
        settings.usage_limit_fallback_agent = "codex".into();
        assert_eq!(
            estimate_steps(step, true, true, &settings, 0)
                .unwrap()
                .provider_attempts_upper_bound,
            2000
        );
    }
}
