//! How many model calls a workflow can make, checked before a run starts.

use super::{Phase, PipelineConfig};
use crate::settings::Settings;

pub const MAX_RUN_STEP_UNITS: u64 = 2_000;
pub const MAX_RUN_PROVIDER_ATTEMPTS: u64 = 5_000;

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
    let mut units = 0u64;
    let mut merge_calls = 0u64;
    for step in config.steps.iter().filter(|step| step.enabled) {
        let items = if step.phase == Phase::Parallel {
            step.for_each
                .as_ref()
                .map(|fan_out| u64::from(fan_out.max.max(1)))
                .unwrap_or(1)
        } else {
            1
        };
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
        if config.merge.enabled && agents > 1 {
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
            if config.context_cache.enabled {
                units
                    .checked_mul(attempts_per_step)
                    .and_then(|warmups| value.checked_add(warmups))
            } else {
                Some(value)
            }
        })
        .and_then(|value| value.checked_add(merge_calls))
        // Reserve a few calls for extraction, orientation, and reconciliation.
        .and_then(|value| value.checked_add(4))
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
        assert!(validate_run_budget(&config, &settings).is_ok());
        config.context_cache.enabled = true;
        let error = validate_run_budget(&config, &settings).unwrap_err();
        assert!(error.contains("provider attempts"), "{error}");
    }
}
