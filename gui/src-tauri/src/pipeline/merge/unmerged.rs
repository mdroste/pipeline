//! What a step reports when its models' reports could not be combined: each
//! one as it was, with a note that says so.

use super::task::MergeFailure;
use super::CallTotals;
use crate::models::{StepCallRecord, StepOutput};
use crate::output::capitalize;
use crate::pipeline::provenance::call_records_for_output;

/// The report's note about reports that could not be combined.
pub(in crate::pipeline) fn kept_apart_note(label: &str) -> String {
    format!(
        "The models' separate reports for '{label}' could not be combined, so each one was used as it was."
    )
}

/// Replaces each failed merge with its group's concatenated agent outputs,
/// so no step's analyses are lost. Fails only when every merge failed.
pub(super) fn use_unmerged_outputs(
    app: &crate::emit::EventBus,
    errors: &[MergeFailure],
    results: &mut [Option<StepOutput>],
    originals: &mut [Option<Vec<&StepOutput>>],
) -> Result<(), String> {
    let total = results.len();
    for MergeFailure {
        index: idx,
        error: err,
        usage: merge_usage,
        duration_secs: merge_duration_secs,
        calls: merge_calls,
    } in errors
    {
        crate::pipeline::logging::emit(app, format!("WARNING: merge failed: {err}"));
        // Fall back to concatenated original outputs instead of losing data
        if *idx < total {
            if let Some(original_outputs) = originals[*idx].take() {
                let base_id = original_outputs[0].merge_group.clone();
                let topic = original_outputs[0].step_label.clone();
                let fan_out_item = original_outputs[0].fan_out_item.clone();
                let agents_joined = original_outputs
                    .iter()
                    .map(|o| o.agent.clone())
                    .collect::<Vec<_>>()
                    .join("+");
                let mut combined_text = String::new();
                crate::safety::push_str_limited(
                    &mut combined_text,
                    "> **Note**: Multi-agent merge failed. Showing individual agent outputs.\n\n",
                    crate::safety::MAX_RUN_OUTPUT_BYTES,
                    "Merged fallback output",
                )?;
                push_reports(
                    &mut combined_text,
                    &original_outputs,
                    crate::safety::MAX_RUN_OUTPUT_BYTES,
                    "Merged fallback output",
                )?;
                let mut calls: Vec<StepCallRecord> = original_outputs
                    .iter()
                    .copied()
                    .flat_map(call_records_for_output)
                    .collect();
                if !merge_calls.is_empty() {
                    calls.extend(merge_calls.iter().cloned());
                } else if merge_usage.input_tokens > 0
                    || merge_usage.output_tokens > 0
                    || merge_usage.model_round_trips > 0
                    || !merge_usage.tool_calls.is_empty()
                    || *merge_duration_secs > 0
                {
                    calls.push(StepCallRecord {
                        role: "failed_merge".to_string(),
                        duration_secs: *merge_duration_secs,
                        input_tokens: merge_usage.input_tokens,
                        output_tokens: merge_usage.output_tokens,
                        cached_input_tokens: merge_usage.cached_input_tokens,
                        cache_write_input_tokens: merge_usage.cache_write_input_tokens,
                        model_round_trips: merge_usage.model_round_trips,
                        tool_calls: merge_usage.tool_calls,
                        attempt_count: 1,
                        ..Default::default()
                    });
                }
                let CallTotals {
                    duration_secs,
                    input_tokens,
                    output_tokens,
                    cached_input_tokens,
                    cache_write_input_tokens,
                    model_round_trips,
                    tool_calls,
                    attempt_count,
                } = CallTotals::of(&calls);
                results[*idx] = Some(StepOutput {
                    step_id: base_id,
                    step_label: topic,
                    fan_out_item,
                    coverage_note: Some(
                        match err.find(crate::pipeline::budget::BUDGET_STOP_PREFIX) {
                            Some(start) => err[start..].to_string(),
                            None => kept_apart_note(&original_outputs[0].step_label),
                        },
                    ),
                    phase: "parallel".to_string(),
                    agent: agents_joined,
                    raw_text: combined_text,
                    duration_secs,
                    input_tokens,
                    output_tokens,
                    cached_input_tokens,
                    cache_write_input_tokens,
                    model_round_trips,
                    tool_calls,
                    attempt_count,
                    calls,
                    ..Default::default()
                });
                crate::pipeline::logging::emit(
                    app,
                    format!(
                        "INFO: Using unmerged agent outputs for step '{}'",
                        results[*idx].as_ref().unwrap().step_label
                    ),
                );
            }
        }
    }

    let missing = results.iter().filter(|r| r.is_none()).count();
    if missing == total {
        return Err(format!(
            "All merges failed: {}",
            errors
                .iter()
                .map(|failure| failure.error.as_str())
                .collect::<Vec<_>>()
                .join("; ")
        ));
    }
    Ok(())
}

/// Adds each model's report under its own heading, in order. `what` names the
/// text in the error for one that passes `limit`.
pub(super) fn push_reports(
    text: &mut String,
    outputs: &[&StepOutput],
    limit: usize,
    what: &str,
) -> Result<(), String> {
    for (report_index, output) in outputs.iter().enumerate() {
        if report_index > 0 {
            crate::safety::push_str_limited(text, "\n\n---\n\n", limit, what)?;
        }
        let capitalized_agent = capitalize(&output.agent);
        for value in [
            "### Analysis by ",
            capitalized_agent.as_str(),
            "\n\n",
            output.raw_text.as_str(),
        ] {
            crate::safety::push_str_limited(text, value, limit, what)?;
        }
    }
    Ok(())
}
