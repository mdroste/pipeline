//! Stable call-record construction shared by unit execution and merging.
//! Callers retain their own accounting and explicitly choose product roles.
use super::call::UsageLimitFallback;
use crate::model_catalog::ResolvedModel;
use crate::models::CallUsage;
use crate::models::{StepCallRecord, StepOutput};
use crate::review_run::ReviewRun as _;

/// The model to record for a call and how Pipeline knows it (see
/// `StepCallRecord::model_basis`). A provider's own report outranks the
/// request: a CLI alias such as `opus` is reported as the full model ID, and a
/// CLI Automatic call has no other record of its model.
pub(super) fn recorded_model(
    provider: &str,
    resolution: &ResolvedModel,
    reported: Option<&str>,
) -> (String, &'static str) {
    if let Some(model) = reported.map(str::trim).filter(|model| !model.is_empty()) {
        return (model.to_string(), "reported");
    }
    if resolution.command_model.is_some() || resolution.transport == "api" {
        return (resolution.resolved_model.clone(), "requested");
    }
    match crate::model_catalog::cli_default_model(provider) {
        Some(model) => (model, "expected"),
        None => (resolution.resolved_model.clone(), "unknown"),
    }
}

/// Which model a call asked for and which one answered.
pub(super) struct CallFacts<'a> {
    pub(super) role: &'a str,
    pub(super) provider: &'a str,
    pub(super) agent: &'a str,
    pub(super) resolution: &'a ResolvedModel,
    pub(super) reported_model: Option<&'a str>,
    pub(super) effort: &'a str,
}

pub(super) fn call_record(
    facts: CallFacts<'_>,
    duration_secs: u64,
    usage: CallUsage,
) -> StepCallRecord {
    let CallFacts {
        role,
        provider,
        agent,
        resolution,
        reported_model,
        effort,
    } = facts;
    let (model, model_basis) = recorded_model(provider, resolution, reported_model);
    StepCallRecord {
        connection: resolution.connection,
        role: role.to_string(),
        provider: provider.to_string(),
        agent: agent.to_string(),
        model,
        model_transport: resolution.transport.clone(),
        model_policy: resolution.selection.label(),
        model_source: resolution.source.clone(),
        model_catalog_updated_at: resolution.catalog_updated_at.clone(),
        model_basis: model_basis.to_string(),
        // Empty means the provider's own default applied. Readers name that
        // default by provider instead of storing a bare "default".
        effort: effort.trim().to_string(),
        duration_secs,
        input_tokens: usage.input_tokens,
        peak_input_tokens: usage.peak_input_tokens,
        output_tokens: usage.output_tokens,
        cached_input_tokens: usage.cached_input_tokens,
        cache_write_input_tokens: usage.cache_write_input_tokens,
        model_round_trips: usage.model_round_trips,
        tool_calls: usage.tool_calls,
        attempt_count: u32::try_from(usage.provider_attempts).unwrap_or(u32::MAX),
    }
}

pub(super) fn fallback_record(role: &str, fallback: &UsageLimitFallback) -> StepCallRecord {
    call_record(
        CallFacts {
            role,
            provider: &fallback.provider,
            agent: &fallback.provider,
            resolution: &fallback.resolution,
            reported_model: fallback.reported_model.as_deref(),
            effort: &fallback.effort,
        },
        fallback.fallback_duration_secs,
        fallback.fallback_usage,
    )
}

/// Records for one supervised call made outside a workflow step, such as
/// review planning or model extraction. A usage-limit fallback keeps its own
/// record, as it does for steps.
pub(super) fn stage_call_records(
    role: &str,
    provider: &str,
    resolution: &ResolvedModel,
    effort: &str,
    result: &super::call::Result,
) -> Vec<StepCallRecord> {
    let reported = result.reported_model.as_deref();
    match &result.usage_limit_fallback {
        Some(fallback) => vec![
            call_record(
                CallFacts {
                    role: "usage_limit_primary",
                    provider,
                    agent: provider,
                    resolution,
                    reported_model: reported,
                    effort,
                },
                fallback.primary_duration_secs,
                fallback.primary_usage,
            ),
            fallback_record("usage_limit_fallback", fallback),
        ],
        None => vec![call_record(
            CallFacts {
                role,
                provider,
                agent: provider,
                resolution,
                reported_model: reported,
                effort,
            },
            result.duration_secs,
            result.usage,
        )],
    }
}

/// Hold one stage call's records in the run until the run assigns the stage.
pub(super) fn hold_stage_call(
    role: &str,
    provider: &str,
    resolution: &ResolvedModel,
    effort: &str,
    result: &super::call::Result,
) {
    let scope = crate::run_scope::current();
    for record in stage_call_records(role, provider, resolution, effort, result) {
        scope.record_stage_call(record);
    }
}

pub(super) fn call_records_for_output(output: &StepOutput) -> Vec<StepCallRecord> {
    if !output.calls.is_empty() {
        return output.calls.clone();
    }

    vec![StepCallRecord {
        connection: None,
        role: output.phase.clone(),
        provider: output.provider.clone(),
        agent: output.agent.clone(),
        model: output.model.clone(),
        model_transport: output.model_transport.clone(),
        model_policy: output.model_policy.clone(),
        model_source: output.model_source.clone(),
        model_catalog_updated_at: output.model_catalog_updated_at.clone(),
        model_basis: String::new(),
        effort: String::new(),
        duration_secs: output.duration_secs,
        input_tokens: output.input_tokens,
        peak_input_tokens: None,
        output_tokens: output.output_tokens,
        cached_input_tokens: output.cached_input_tokens,
        cache_write_input_tokens: output.cache_write_input_tokens,
        model_round_trips: output.model_round_trips,
        tool_calls: output.tool_calls,
        attempt_count: output.attempt_count,
    }]
}

/// What a list of calls spent together.
pub(super) struct CallTotals {
    pub duration_secs: u64,
    pub input_tokens: u64,
    pub output_tokens: u64,
    pub cached_input_tokens: u64,
    pub cache_write_input_tokens: u64,
    pub model_round_trips: u64,
    pub tool_calls: crate::models::ToolCallCounts,
    pub attempt_count: u32,
}

impl CallTotals {
    pub(super) fn of(calls: &[StepCallRecord]) -> Self {
        let sum = |value: fn(&StepCallRecord) -> u64| {
            calls
                .iter()
                .fold(0u64, |total, call| total.saturating_add(value(call)))
        };
        Self {
            duration_secs: sum(|call| call.duration_secs),
            input_tokens: sum(|call| call.input_tokens),
            output_tokens: sum(|call| call.output_tokens),
            cached_input_tokens: sum(|call| call.cached_input_tokens),
            cache_write_input_tokens: sum(|call| call.cache_write_input_tokens),
            model_round_trips: sum(|call| call.model_round_trips),
            tool_calls: calls.iter().fold(
                crate::models::ToolCallCounts::default(),
                |mut total, call| {
                    total.add_counts(call.tool_calls);
                    total
                },
            ),
            attempt_count: calls
                .iter()
                .fold(0u32, |total, call| total.saturating_add(call.attempt_count)),
        }
    }
}

#[cfg(test)]
mod tests;
