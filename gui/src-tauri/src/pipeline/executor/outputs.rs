//! Step products and schema-safe merge acceptance.
use super::step_call::StepCallResult;
use crate::models::StepOutput;
use crate::pipeline::provenance::{call_record, fallback_record, CallFacts};
use crate::pipeline_config::StepConfig;

/// A local model can answer about documents it was only told where to find.
/// The report says so, because nothing else in it would.
pub(super) fn note_unopened_documents(output: &mut StepOutput, given_paths_only: bool) {
    let used = &output.tool_calls;
    let opened = used.text_file + used.image + used.shell_or_other + used.unknown > 0;
    if given_paths_only && output.provider == "local" && !opened && output.coverage_note.is_none() {
        output.coverage_note = Some(format!(
            "{} never opened the documents it was given. Check what it says against them.",
            output.step_label
        ));
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn step_output(
    step_key: &str,
    display_label: &str,
    phase: &str,
    provider: &str,
    agent: &str,
    call: StepCallResult,
    resolution: &crate::model_catalog::ResolvedModel,
    effort: &str,
    structured_json: bool,
) -> StepOutput {
    let fallback_usage = call.usage_limit_fallbacks.iter().fold(
        crate::models::CallUsage::default(),
        |mut total, fallback| {
            total.add_usage(fallback.fallback_usage);
            total
        },
    );
    let fallback_duration = call
        .usage_limit_fallbacks
        .iter()
        .fold(0u64, |total, fallback| {
            total.saturating_add(fallback.fallback_duration_secs)
        });
    let subtract = |total: u64, fallback: u64| total.saturating_sub(fallback);
    let primary_usage = crate::models::CallUsage {
        input_tokens: subtract(call.usage.input_tokens, fallback_usage.input_tokens),
        // A maximum cannot be subtracted. Do not assign a fallback peak to the primary.
        peak_input_tokens: call
            .usage
            .peak_input_tokens
            .filter(|peak| Some(*peak) > fallback_usage.peak_input_tokens),
        output_tokens: subtract(call.usage.output_tokens, fallback_usage.output_tokens),
        cached_input_tokens: subtract(
            call.usage.cached_input_tokens,
            fallback_usage.cached_input_tokens,
        ),
        cache_write_input_tokens: subtract(
            call.usage.cache_write_input_tokens,
            fallback_usage.cache_write_input_tokens,
        ),
        provider_attempts: subtract(
            call.usage.provider_attempts,
            fallback_usage.provider_attempts,
        ),
        model_round_trips: subtract(
            call.usage.model_round_trips,
            fallback_usage.model_round_trips,
        ),
        tool_calls: crate::models::ToolCallCounts {
            text_file: subtract(
                call.usage.tool_calls.text_file,
                fallback_usage.tool_calls.text_file,
            ),
            image: subtract(call.usage.tool_calls.image, fallback_usage.tool_calls.image),
            web: subtract(call.usage.tool_calls.web, fallback_usage.tool_calls.web),
            shell_or_other: subtract(
                call.usage.tool_calls.shell_or_other,
                fallback_usage.tool_calls.shell_or_other,
            ),
            unknown: subtract(
                call.usage.tool_calls.unknown,
                fallback_usage.tool_calls.unknown,
            ),
        },
    };
    let effective = call.effective_fallback.as_ref();
    let effective_provider = effective.map_or(provider, |fallback| fallback.provider.as_str());
    let effective_agent = effective.map_or(agent, |fallback| fallback.provider.as_str());
    let effective_resolution = effective.map_or(resolution, |fallback| &fallback.resolution);
    let (effective_model, _) = match effective {
        Some(fallback) => crate::pipeline::provenance::recorded_model(
            &fallback.provider,
            &fallback.resolution,
            fallback.reported_model.as_deref(),
        ),
        None => crate::pipeline::provenance::recorded_model(
            provider,
            resolution,
            call.reported_model.as_deref(),
        ),
    };
    let mut call_records = vec![call_record(
        CallFacts {
            role: if effective.is_some() {
                "usage_limit_primary"
            } else {
                "step"
            },
            provider,
            agent,
            resolution,
            reported_model: call.reported_model.as_deref(),
            effort,
        },
        call.duration_secs.saturating_sub(fallback_duration),
        primary_usage,
    )];
    call_records.extend(
        call.usage_limit_fallbacks
            .iter()
            .map(|fallback| fallback_record("usage_limit_fallback", fallback)),
    );
    StepOutput {
        step_id: step_key.to_string(),
        step_label: display_label.to_string(),
        phase: phase.to_string(),
        provider: effective_provider.to_string(),
        agent: effective_agent.to_string(),
        raw_text: call.text,
        rendered_markdown: call.rendered_markdown,
        structured_json,
        duration_secs: call.duration_secs,
        input_tokens: call.usage.input_tokens,
        output_tokens: call.usage.output_tokens,
        cached_input_tokens: call.usage.cached_input_tokens,
        cache_write_input_tokens: call.usage.cache_write_input_tokens,
        model_round_trips: call.usage.model_round_trips,
        tool_calls: call.usage.tool_calls,
        attempt_count: call.attempt_count,
        model: effective_model,
        model_transport: effective_resolution.transport.clone(),
        model_policy: effective_resolution.selection.label(),
        model_source: effective_resolution.source.clone(),
        model_catalog_updated_at: effective_resolution.catalog_updated_at.clone(),
        calls: call_records,
        ..Default::default()
    }
}

/// A merge report replaces schema-validated unit outputs, so it must satisfy
/// the producing step's `output_schema` too. A non-conforming merge falls back
/// to every unit's own already-valid output, as a workflow without merging
/// keeps them — never the concatenation banner, which would also break JSON
/// consumers. Only the first unit's output stays where the workflow needs one
/// answer: a step that judges findings it was given returns one verdict for
/// each, and a step whose findings another must account for (`steps` is every
/// enabled step) has one list of them. Either way the report
/// gets a note, and the merge call stays as `failed_merge` with the first unit
/// so its spend is visible. Returns why each rejected merge report was
/// replaced, by merge group, so its journal entry says so.
pub(super) fn enforce_merge_output_schemas(
    app: &crate::emit::EventBus,
    steps: &[&StepConfig],
    unit_outputs: &[StepOutput],
    upstream_outputs: &[StepOutput],
    merged: &mut Vec<StepOutput>,
) -> std::collections::HashMap<String, String> {
    let mut rejected = std::collections::HashMap::new();
    let mut kept_apart = Vec::new();
    let mut fan_out_elements = std::collections::HashMap::new();
    for (index, output) in merged.iter_mut().enumerate() {
        // A group replacement (synthesized merge or merge-failure banner
        // fallback) carries the merge group as its step_id — the step id, or
        // `{id}/{item}` for a fan-out item. Pass-through unit outputs never
        // match a merge group and were already validated by execute_step_call.
        let Some(first_unit) = unit_outputs
            .iter()
            .find(|unit| unit.merge_group == output.step_id)
        else {
            continue;
        };
        let Some(step) = steps.iter().find(|step| {
            step.id == output.step_id
                || output
                    .step_id
                    .strip_prefix(&step.id)
                    .is_some_and(|rest| rest.starts_with('/'))
        }) else {
            continue;
        };
        let Some(schema) = effective_output_schema(step).ok().flatten() else {
            continue;
        };
        // A findings fan-out's merge groups are numbered across every source
        // output, so each is checked against the source element it ran on.
        let lineage = match super::finding_lineage::preserving_fan_out_source(step, &schema) {
            Some(source) => {
                let elements = fan_out_elements.entry(step.id.clone()).or_insert_with(|| {
                    super::finding_lineage::complete_fan_out_elements(
                        step,
                        source,
                        upstream_outputs,
                        app,
                    )
                });
                super::finding_lineage::merge_group_lineage(&step.id, &output.step_id, elements)
            }
            None => super::finding_lineage::preserved_finding_ids(
                &step.id,
                Some(&schema),
                upstream_outputs,
            ),
        };
        let one_answer = !matches!(lineage, Ok(None)) || findings_are_accounted_for(steps, step);
        let reason = if output
            .calls
            .iter()
            .any(|call| matches!(call.role.as_str(), "merge" | "usage_limit_fallback_merge"))
        {
            let checked = lineage.and_then(|expected| match expected {
                Some(expected) => super::finding_lineage::validate_preserved_output(
                    &schema,
                    &expected,
                    &output.raw_text,
                ),
                None => crate::pipeline::structured::check(&schema, &output.raw_text)
                    .map(|()| output.raw_text.clone()),
            });
            match checked {
                Ok(text) => {
                    output.raw_text = text;
                    continue;
                }
                Err(reason) => {
                    rejected.insert(output.step_id.clone(), reason.clone());
                    reason
                }
            }
        } else {
            // The merge already failed upstream; its banner concatenation is
            // never schema-shaped, so replace it without validating.
            "the merge failed and its concatenation fallback is not schema-shaped".to_string()
        };
        crate::pipeline::logging::emit(
            app,
            format!(
                "WARNING: merged output for step '{}' did not satisfy the step's output schema ({reason}); keeping the {} validated output.",
                output.step_label,
                if one_answer { "first agent's" } else { "agents' own" },
            ),
        );
        for call in &mut output.calls {
            if matches!(call.role.as_str(), "merge" | "usage_limit_fallback_merge") {
                call.role = "failed_merge".to_string();
            }
        }
        let budget_stop = output
            .coverage_note
            .take()
            .filter(|note| note.starts_with(crate::pipeline::budget::BUDGET_STOP_PREFIX));
        if one_answer {
            output.raw_text = first_unit.raw_text.clone();
            output.structured_json = first_unit.structured_json;
            output.agent = first_unit.agent.clone();
            output.provider = first_unit.provider.clone();
            output.model = first_unit.model.clone();
            output.model_transport = first_unit.model_transport.clone();
            output.model_policy = first_unit.model_policy.clone();
            output.model_source = first_unit.model_source.clone();
            output.model_catalog_updated_at = first_unit.model_catalog_updated_at.clone();
            output.coverage_note = budget_stop.or_else(|| {
                Some(format!(
                    "The models' separate reports for '{}' could not be combined, so only the first one was used.",
                    output.step_label
                ))
            });
            continue;
        }
        let mut units: Vec<StepOutput> = unit_outputs
            .iter()
            .filter(|unit| unit.merge_group == output.step_id)
            .cloned()
            .collect();
        for unit in &mut units {
            unit.merge_group.clear();
        }
        let first = &mut units[0];
        add_note(
            first,
            budget_stop
                .unwrap_or_else(|| crate::pipeline::merge::kept_apart_note(&output.step_label)),
        );
        first.calls = crate::pipeline::provenance::call_records_for_output(first);
        for call in &output.calls {
            if !matches!(
                call.role.as_str(),
                "failed_merge" | "failed_fallback_merge" | "usage_limit_primary_merge"
            ) {
                continue;
            }
            first.duration_secs = first.duration_secs.saturating_add(call.duration_secs);
            first.input_tokens = first.input_tokens.saturating_add(call.input_tokens);
            first.output_tokens = first.output_tokens.saturating_add(call.output_tokens);
            first.cached_input_tokens = first
                .cached_input_tokens
                .saturating_add(call.cached_input_tokens);
            first.cache_write_input_tokens = first
                .cache_write_input_tokens
                .saturating_add(call.cache_write_input_tokens);
            first.model_round_trips = first
                .model_round_trips
                .saturating_add(call.model_round_trips);
            first.tool_calls.add_counts(call.tool_calls);
            first.attempt_count = first.attempt_count.saturating_add(call.attempt_count);
            first.calls.push(call.clone());
        }
        kept_apart.push((index, units));
    }
    for (index, units) in kept_apart.into_iter().rev() {
        merged.splice(index..=index, units);
    }
    rejected
}

/// Whether another step must keep or answer each finding `producer` returned.
fn findings_are_accounted_for(steps: &[&StepConfig], producer: &StepConfig) -> bool {
    steps.iter().any(|step| {
        step.output_schema
            .as_ref()
            .and_then(|schema| schema.get(crate::pipeline::structured::PRESERVE_FINDINGS_KEY))
            .and_then(serde_json::Value::as_str)
            == Some(producer.id.as_str())
    })
}

pub(super) fn add_note(output: &mut StepOutput, note: String) {
    output.coverage_note = Some(match output.coverage_note.take() {
        Some(earlier) => format!("{note} {earlier}"),
        None => note,
    });
}

/// Says in the report that each group of agents' reports was used uncombined.
pub(super) fn note_kept_apart(outputs: &mut [StepOutput]) {
    let mut noted = std::collections::HashSet::new();
    for output in outputs {
        if !output.merge_group.is_empty() && noted.insert(output.merge_group.clone()) {
            let note = crate::pipeline::merge::kept_apart_note(&output.step_label);
            add_note(output, note);
        }
    }
}

/// A step's dispatch-time output schema, with any live `x-pipeline-schema`
/// contract reference resolved. Saved profiles keep only the reference.
pub(super) fn effective_output_schema(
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

#[cfg(test)]
mod unopened_tests {
    use super::*;

    #[test]
    fn only_a_local_step_that_opened_nothing_is_noted() {
        let output = |provider: &str, reads: u64| {
            let mut output = StepOutput {
                step_label: "Consistency check".into(),
                provider: provider.into(),
                ..Default::default()
            };
            output.tool_calls.text_file = reads;
            output
        };
        for (provider, reads, given, noted) in [
            ("local", 0, true, true),
            ("local", 1, true, false),
            ("local", 0, false, false),
            ("claude", 0, true, false),
        ] {
            let mut output = output(provider, reads);
            note_unopened_documents(&mut output, given);
            assert_eq!(output.coverage_note.is_some(), noted, "{provider} {reads}");
        }
        let mut output = output("local", 0);
        output.coverage_note = Some("4 of 9 files".into());
        note_unopened_documents(&mut output, true);
        assert_eq!(output.coverage_note.as_deref(), Some("4 of 9 files"));
    }
}
