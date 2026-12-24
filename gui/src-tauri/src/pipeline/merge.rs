use super::provenance::{call_record, call_records_for_output, fallback_record};
use super::response_journal::{AttemptStatus, CapturedAttempt};
use crate::models::{StepCallRecord, StepOutput};
use crate::output::{
    capitalize, normalize_math_delimiters, structured_output_format, text_artifact_output_format,
};
use crate::pipeline_config::MergeConfig;
use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;
use tokio::sync::Semaphore;
use tokio::task::JoinSet;

/// A valid merge response whose journal entry stays open until the caller
/// knows whether its report is kept: the lineage check or the run output
/// limit can still replace it with the unmerged outputs.
#[derive(Debug)]
pub struct OpenMergeResponse {
    merge_group: String,
    capture: CapturedAttempt,
    accepted: &'static str,
}

/// Merged outputs, with the journal entries `close_merge_responses` closes.
#[derive(Debug)]
pub struct MergedOutputs {
    pub outputs: Vec<StepOutput>,
    pub responses: Vec<OpenMergeResponse>,
}

/// Records each merge response's final status: rejected when `rejected`
/// gives a reason for its merge group, not selected when `unused` says why no
/// merged report was kept, and accepted otherwise.
pub async fn close_merge_responses(
    app: &crate::emit::EventBus,
    responses: Vec<OpenMergeResponse>,
    rejected: &HashMap<String, String>,
    unused: Option<&str>,
) {
    for response in responses {
        let (status, reason) = match (rejected.get(&response.merge_group), unused) {
            (Some(reason), _) => (AttemptStatus::RejectedSchema, reason.as_str()),
            (None, Some(reason)) => (AttemptStatus::Ignored, reason),
            (None, None) => (AttemptStatus::Accepted, response.accepted),
        };
        if let Err(error) = response.capture.finish(status, reason).await {
            crate::pipeline::logging::emit(
                app,
                format!(
                    "WARNING: could not classify merge response for {}: {error}",
                    response.merge_group
                ),
            );
        }
    }
}

/// Call records for a merge that failed: the primary call and, after a
/// usage-limit fallback, the fallback call too, so both calls' tokens and time
/// reach the step output that replaces the merge.
fn failed_merge_records(
    primary: StepCallRecord,
    fallback: Option<&super::call::UsageLimitFallback>,
) -> Vec<StepCallRecord> {
    let mut failed = primary;
    failed.role = "failed_merge".to_string();
    let mut records = vec![failed];
    records.extend(fallback.map(|fallback| fallback_record("failed_fallback_merge", fallback)));
    records
}

/// A failed merge: its group, why, and the usage and calls it spent.
type MergeError = (
    usize,
    String,
    crate::pipeline::logging::CallUsage,
    u64,
    Vec<StepCallRecord>,
);

fn group_outputs(outputs: Vec<StepOutput>) -> Vec<(String, Vec<StepOutput>)> {
    let mut groups: Vec<(String, Vec<StepOutput>)> = Vec::new();
    let mut group_index: BTreeMap<String, usize> = BTreeMap::new();
    for output in outputs {
        // Non-merge outputs get a private key so even identical-looking IDs
        // cannot be collapsed accidentally.
        let group_id = if output.merge_group.is_empty() {
            format!("\0{}", groups.len())
        } else {
            output.merge_group.clone()
        };
        if let Some(&idx) = group_index.get(&group_id) {
            groups[idx].1.push(output);
        } else {
            let idx = groups.len();
            group_index.insert(group_id.clone(), idx);
            groups.push((group_id, vec![output]));
        }
    }
    groups
}

/// Merge multi-agent step outputs into single per-step outputs.
///
/// Groups only outputs carrying an explicit `merge_group`. This avoids
/// mistaking fan-out IDs for agent suffixes and permits one merge per fan-out
/// item when both features are enabled.
/// For groups with multiple agents, runs a parallel merge LLM call using
/// the merge prompt template. Single-agent outputs pass through unchanged.
///
/// A failed merge is tried again as a step is. When it still fails, falls back
/// to concatenated original agent outputs, with a note for the report, rather
/// than silently dropping the step.
///
/// Returns one StepOutput per step, in original config order. Each valid merge
/// response's journal entry is returned open for the caller to close with
/// `close_merge_responses`; when this returns an error, they are already
/// recorded as not selected.
#[allow(clippy::too_many_arguments)]
pub async fn merge_step_outputs(
    app: &crate::emit::EventBus,
    outputs: Vec<StepOutput>,
    merge_config: &MergeConfig,
    semaphore: &Arc<Semaphore>,
    run_artifact_dir: Option<&str>,
    settings: &crate::settings::Settings,
    output_schemas: &BTreeMap<String, serde_json::Value>,
    author_note: Option<&str>,
) -> Result<MergedOutputs, String> {
    // Validate merge prompt has required placeholders
    if !merge_config.prompt.contains("{topic}") || !merge_config.prompt.contains("{agent_reports}")
    {
        return Err(
            "Merge prompt is missing required placeholders ({topic} and/or {agent_reports})".into(),
        );
    }

    // Group by base step ID, preserving insertion order
    let groups = group_outputs(outputs);

    let total = groups.len();
    let mut results: Vec<Option<StepOutput>> = vec![None; total];
    // Save original multi-agent outputs for fallback on merge failure
    let mut originals: Vec<Option<Vec<StepOutput>>> = vec![None; total];
    type MergeSuccess = (usize, StepOutput, Option<OpenMergeResponse>);
    let mut tasks: JoinSet<Result<MergeSuccess, MergeError>> = JoinSet::new();
    // A task that panics returns no error of its own, so its group and pass
    // are found from its task id.
    let mut task_groups = std::collections::HashMap::<tokio::task::Id, (usize, String)>::new();

    for (idx, (_base_id, group)) in groups.into_iter().enumerate() {
        if group.len() == 1 {
            // Single agent — pass through unchanged
            results[idx] = Some(group.into_iter().next().unwrap());
            continue;
        }

        // Save originals for fallback before building the merge task
        originals[idx] = Some(group.clone());

        // Multi-agent — build merge prompt and spawn task
        let topic = group[0].step_label.clone();

        let limit = crate::safety::MAX_EXPANDED_PROMPT_BYTES;
        let mut agent_reports_text = String::new();
        for (report_index, output) in group.iter().enumerate() {
            if report_index > 0 {
                crate::safety::push_str_limited(
                    &mut agent_reports_text,
                    "\n\n---\n\n",
                    limit,
                    "Merge context",
                )?;
            }
            let capitalized_agent = capitalize(&output.agent);
            for value in [
                "### Analysis by ",
                capitalized_agent.as_str(),
                "\n\n",
                output.raw_text.as_str(),
            ] {
                crate::safety::push_str_limited(
                    &mut agent_reports_text,
                    value,
                    limit,
                    "Merge context",
                )?;
            }
        }

        let prompt = crate::safety::replace_all_limited(
            &merge_config.prompt,
            "{topic}",
            &topic,
            limit,
            "Merge prompt",
        )?;
        let prompt = crate::safety::replace_all_limited(
            &prompt,
            "{agent_reports}",
            &agent_reports_text,
            limit,
            "Merge prompt",
        )?;
        let base_id = group[0].merge_group.clone();
        let output_schema = output_schemas
            .iter()
            .find(|(step_id, _)| {
                base_id == **step_id
                    || base_id
                        .strip_prefix(step_id.as_str())
                        .is_some_and(|rest| rest.starts_with('/'))
            })
            .map(|(_, schema)| schema.clone());
        let terminal_schema = output_schema
            .clone()
            .unwrap_or_else(crate::output::text_artifact_schema);
        let mut prompt = prompt;
        crate::safety::push_str_limited(&mut prompt, "\n\n", limit, "Merge prompt")?;
        crate::safety::push_str_limited(
            &mut prompt,
            &if output_schema.is_some() {
                structured_output_format(None)
            } else {
                text_artifact_output_format(None, "merged Markdown report")
            },
            limit,
            "Merge prompt",
        )?;
        let original_calls: Vec<StepCallRecord> =
            group.iter().flat_map(call_records_for_output).collect();
        let original_duration = original_calls
            .iter()
            .fold(0u64, |total, call| total.saturating_add(call.duration_secs));
        let original_input = original_calls
            .iter()
            .fold(0u64, |total, call| total.saturating_add(call.input_tokens));
        let original_output = original_calls
            .iter()
            .fold(0u64, |total, call| total.saturating_add(call.output_tokens));
        let original_cached = original_calls.iter().fold(0u64, |total, call| {
            total.saturating_add(call.cached_input_tokens)
        });
        let original_cache_write = original_calls.iter().fold(0u64, |total, call| {
            total.saturating_add(call.cache_write_input_tokens)
        });
        let original_model_round_trips = original_calls.iter().fold(0u64, |total, call| {
            total.saturating_add(call.model_round_trips)
        });
        let original_tool_calls = original_calls.iter().fold(
            crate::models::ToolCallCounts::default(),
            |mut total, call| {
                total.add_counts(call.tool_calls);
                total
            },
        );
        let original_attempts = original_calls
            .iter()
            .fold(0u32, |total, call| total.saturating_add(call.attempt_count));

        let (provider, selection, effort) = merge_config.call_policy(settings);
        let agents_joined = group
            .iter()
            .map(|o| o.agent.clone())
            .collect::<Vec<_>>()
            .join("+");

        let fan_out_item = group[0].fan_out_item.clone();
        let merge_key = format!("merge/{}", base_id);

        let app_handle = app.clone();
        let merge_key_done = merge_key.clone();
        let response_root = run_artifact_dir.map(str::to_string);
        let sem = semaphore.clone();
        let timeout = settings.step_timeout_secs.max(60);
        let run_settings = settings.clone();
        let author_note = author_note.map(str::to_string);

        let task = crate::run_scope::spawn_in(&mut tasks, async move {
            let early_error = |error: String| {
                (
                    idx,
                    error,
                    crate::pipeline::logging::CallUsage::default(),
                    0,
                    Vec::new(),
                )
            };
            let cancellation_error = || {
                if crate::cancellation::is_cancelled() {
                    Some("Pipeline cancelled".to_string())
                } else if crate::cancellation::is_pass_cancelled(&merge_key_done) {
                    Some("Cancelled by user".to_string())
                } else {
                    None
                }
            };
            if let Some(error) = cancellation_error() {
                return Err(early_error(error));
            }
            let _permit =
                crate::cancellation::await_or_cancel(sem.acquire(), Some(&merge_key_done))
                    .await
                    .map_err(early_error)?
                    .map_err(|_| {
                        early_error(format!("Semaphore closed during merge for {base_id}"))
                    })?;
            if let Some(error) = cancellation_error() {
                return Err(early_error(error));
            }
            let _ = app_handle.emit_event(
                "pipeline:pass",
                serde_json::json!({ "name": merge_key_done, "status": "running" }),
            );
            let log_label = format!("Merge: {}", topic);
            let resolution = crate::cancellation::await_or_cancel(
                crate::model_catalog::resolve(&provider, &run_settings, Some(&selection)),
                Some(&merge_key_done),
            )
            .await
            .map_err(early_error)?
            .map_err(|error| {
                early_error(format!(
                    "Model resolution failed for merge {base_id}: {error}"
                ))
            })?;
            if let Some(error) = cancellation_error() {
                return Err(early_error(error));
            }
            let model_policy = resolution.selection.label();
            let effort = super::call::thinking_for(&app_handle, &log_label, &resolution, effort);
            let mut attempt = 0;
            let mut attempt_prompt = std::borrow::Cow::Borrowed(prompt.as_str());
            // What tries that brought no usable report spent.
            let mut spent = crate::pipeline::logging::CallUsage::default();
            let mut spent_secs = 0u64;
            let mut spent_calls = Vec::new();
            loop {
                let call = super::call::execute(super::call::Request {
                    author_note: author_note.as_deref(),
                    app: &app_handle,
                    pass_key: &merge_key_done,
                    log_label: &log_label,
                    prompt: &attempt_prompt,
                    system_prompt: None,
                    tools: &[],
                    output_schema: Some(&terminal_schema),
                    timeout_secs: timeout,
                    agent: Some(&provider),
                    cwd: None,
                    read_dirs: &[],
                    write_dir: None,
                    command_model: resolution.command_model.as_deref(),
                    display_model: &resolution.resolved_model,
                    model_policy: &model_policy,
                    effort: &effort,
                    settings: &run_settings,
                    shared_context: None,
                    correction: None,
                })
                .await;
                let fallback = call.usage_limit_fallback.as_ref();
                let primary_usage = fallback.map_or(call.usage, |value| value.primary_usage);
                let primary_duration =
                    fallback.map_or(call.duration_secs, |value| value.primary_duration_secs);
                let mut response_capture = match call.output.as_ref() {
                    Ok(raw_text) => match super::response_journal::capture(
                        response_root.as_deref(),
                        &merge_key_done,
                        attempt + 1,
                        "terminal",
                        raw_text,
                    )
                    .await
                    {
                        Ok(capture) => capture,
                        Err(error) => {
                            crate::pipeline::logging::emit(
                                &app_handle,
                                format!(
                                "WARNING: could not preserve merge response for {base_id}: {error}"
                            ),
                            );
                            None
                        }
                    },
                    Err(_) => None,
                };
                let merge_call = call_record(
                    if fallback.is_some() {
                        "usage_limit_primary_merge"
                    } else {
                        "merge"
                    },
                    &provider,
                    &provider,
                    &resolution,
                    call.reported_model.as_deref(),
                    &effort,
                    primary_duration,
                    primary_usage,
                );
                let fallback_merge_call = fallback
                    .map(|fallback| fallback_record("usage_limit_fallback_merge", fallback));
                if let Some(error) = cancellation_error() {
                    if let Some(capture) = response_capture.take() {
                        if let Err(journal_error) = capture
                            .finish(super::response_journal::AttemptStatus::Ignored, &error)
                            .await
                        {
                            crate::pipeline::logging::emit(
                                &app_handle,
                                format!(
                                    "WARNING: could not classify cancelled merge response for {base_id}: {journal_error}"
                                ),
                            );
                        }
                    }
                    let _ = app_handle.emit_event(
                        "pipeline:pass",
                        serde_json::json!({ "name": merge_key_done, "status": "error" }),
                    );
                    spent.add_usage(call.usage);
                    spent_calls.extend(failed_merge_records(merge_call, fallback));
                    let secs = spent_secs.saturating_add(call.duration_secs);
                    return Err((idx, error, spent, secs, spent_calls));
                }
                let (failure, rejection) = 'outcome: {
                    match call.output {
                        Ok(raw_text) => {
                            let report = match crate::pipeline::structured::canonicalize(
                                &terminal_schema,
                                &raw_text,
                            ) {
                                Err(error) => Err((
                                    super::response_journal::AttemptStatus::RejectedSchema,
                                    error,
                                )),
                                Ok(canonical) if output_schema.is_some() => Ok(canonical),
                                Ok(canonical) => crate::output::extract_text_artifact(&canonical)
                                    .map(|report| normalize_math_delimiters(&report))
                                    .map_err(|error| {
                                        (
                                            super::response_journal::AttemptStatus::RejectedContent,
                                            error,
                                        )
                                    }),
                            };
                            let report = match report {
                                Ok(report) => report,
                                Err((rejection_status, error)) => {
                                    let rejection_reason = error.clone();
                                    if let Some(capture) = response_capture.take() {
                                        if let Err(journal_error) = capture
                                            .finish(rejection_status, &rejection_reason)
                                            .await
                                        {
                                            crate::pipeline::logging::emit(
                                                &app_handle,
                                                format!(
                                                    "WARNING: could not classify rejected merge response for {base_id}: {journal_error}"
                                                ),
                                            );
                                        }
                                    }
                                    break 'outcome (
                                        format!(
                                    "Merge for {base_id} returned an invalid artifact: {error}"
                                ),
                                        Some(rejection_reason),
                                    );
                                }
                            };
                            // The caller closes this entry once it knows whether the
                            // merged report is kept.
                            let response =
                                response_capture.take().map(|capture| OpenMergeResponse {
                                    merge_group: base_id.clone(),
                                    capture,
                                    accepted: if output_schema.is_some() {
                                        "Validated and canonicalized native structured output."
                                    } else {
                                        "Validated and extracted a schema-backed text artifact."
                                    },
                                });
                            let _ = app_handle.emit_event(
                                "pipeline:pass",
                                serde_json::json!({ "name": merge_key_done, "status": "done" }),
                            );
                            let mut calls = original_calls;
                            calls.extend(spent_calls);
                            calls.push(merge_call);
                            calls.extend(fallback_merge_call);
                            spent.add_usage(call.usage);
                            let merge_secs = spent_secs.saturating_add(call.duration_secs);
                            let effective_provider = fallback
                                .map(|value| value.provider.clone())
                                .unwrap_or_else(|| provider.clone());
                            let effective_resolution = fallback
                                .map(|value| value.resolution.clone())
                                .unwrap_or_else(|| resolution.clone());
                            let (effective_model, _) = super::provenance::recorded_model(
                                &effective_provider,
                                &effective_resolution,
                                fallback.map_or(call.reported_model.as_deref(), |value| {
                                    value.reported_model.as_deref()
                                }),
                            );
                            return Ok((
                                idx,
                                StepOutput {
                                    step_id: base_id,
                                    step_label: topic,
                                    fan_out_item,
                                    phase: "parallel".to_string(),
                                    provider: effective_provider,
                                    agent: agents_joined,
                                    raw_text: report,
                                    structured_json: output_schema.is_some(),
                                    duration_secs: original_duration.saturating_add(merge_secs),
                                    input_tokens: original_input.saturating_add(spent.input_tokens),
                                    output_tokens: original_output
                                        .saturating_add(spent.output_tokens),
                                    cached_input_tokens: original_cached
                                        .saturating_add(spent.cached_input_tokens),
                                    cache_write_input_tokens: original_cache_write
                                        .saturating_add(spent.cache_write_input_tokens),
                                    model_round_trips: original_model_round_trips
                                        .saturating_add(spent.model_round_trips),
                                    tool_calls: {
                                        let mut total = original_tool_calls;
                                        total.add_counts(spent.tool_calls);
                                        total
                                    },
                                    attempt_count: original_attempts.saturating_add(attempt + 1),
                                    model: effective_model,
                                    model_transport: effective_resolution.transport,
                                    model_policy: effective_resolution.selection.label(),
                                    model_source: effective_resolution.source,
                                    model_catalog_updated_at: effective_resolution
                                        .catalog_updated_at,
                                    calls,
                                    ..Default::default()
                                },
                                response,
                            ));
                        }
                        Err(e) => (format!("Merge for {base_id} failed: {e}"), None),
                    }
                };
                spent.add_usage(call.usage);
                spent_secs = spent_secs.saturating_add(call.duration_secs);
                spent_calls.extend(failed_merge_records(merge_call, fallback));
                let stops = rejection.is_none()
                    && (super::provider_error::Failure::from_legacy(&failure).stops_retries()
                        || super::review_budget::stopped(&failure));
                if stops || attempt >= run_settings.max_retries {
                    let _ = app_handle.emit_event(
                        "pipeline:pass",
                        serde_json::json!({ "name": merge_key_done, "status": "error" }),
                    );
                    return Err((idx, failure, spent, spent_secs, spent_calls));
                }
                crate::pipeline::logging::emit(
                    &app_handle,
                    format!(
                        "{log_label}: retry {}/{} after failure: {failure}",
                        attempt + 1,
                        run_settings.max_retries
                    ),
                );
                let ready = match rejection {
                    Some(reason) => {
                        let mut corrected = prompt.clone();
                        crate::safety::push_str_limited(
                            &mut corrected,
                            &format!("\n\nRETRY NOTICE:\nThe previous response was rejected: {reason}\nReturn the complete merged report again and satisfy the supplied response schema."),
                            crate::safety::MAX_EXPANDED_PROMPT_BYTES,
                            "Merge retry prompt",
                        )
                        .map(|()| attempt_prompt = corrected.into())
                    }
                    None => {
                        super::provider_error::wait_out_throttling(
                            &app_handle,
                            &log_label,
                            Some(&merge_key_done),
                            &failure,
                            attempt,
                            run_settings.max_retries,
                        )
                        .await
                    }
                };
                if let Err(error) = ready {
                    let _ = app_handle.emit_event(
                        "pipeline:pass",
                        serde_json::json!({ "name": merge_key_done, "status": "error" }),
                    );
                    return Err((idx, error, spent, spent_secs, spent_calls));
                }
                attempt += 1;
            }
        });
        task_groups.insert(task.id(), (idx, merge_key));
    }

    // Collect merge results
    let mut errors = Vec::new();
    let mut responses = Vec::new();
    let mut stop_by = None;
    loop {
        let res = match crate::run_scope::join_next_until_stopped(
            &mut tasks,
            &mut stop_by,
            crate::pipeline::executor::UNIT_STOP_GRACE,
        )
        .await
        {
            Ok(Some(res)) => res,
            Ok(None) => break,
            Err(error) => {
                close_merge_responses(app, responses, &HashMap::new(), Some(&error)).await;
                return Err(error);
            }
        };
        match res {
            Ok(Ok((idx, output, response))) => {
                results[idx] = Some(output);
                responses.extend(response);
            }
            Ok(Err(error)) => errors.push(error),
            Err(e) => {
                let (idx, merge_key) = task_groups
                    .remove(&e.id())
                    .unwrap_or((usize::MAX, String::new()));
                let _ = app.emit_event(
                    "pipeline:pass",
                    serde_json::json!({ "name": merge_key, "status": "error" }),
                );
                errors.push((
                    idx,
                    format!("Merge task panicked: {e}"),
                    Default::default(),
                    0,
                    Vec::new(),
                ));
            }
        }
    }

    if !errors.is_empty() {
        let failure = if crate::cancellation::is_cancelled() {
            Err(errors
                .iter()
                .find(|(_, error, _, _, _)| {
                    crate::cancellation::is_pipeline_cancellation_error(error)
                })
                .map_or_else(|| "Pipeline cancelled".to_string(), |error| error.1.clone()))
        } else {
            use_unmerged_outputs(app, &errors, &mut results, &mut originals)
        };
        if let Err(error) = failure {
            close_merge_responses(app, responses, &HashMap::new(), Some(&error)).await;
            return Err(error);
        }
    }

    Ok(MergedOutputs {
        outputs: results.into_iter().flatten().collect(),
        responses,
    })
}

/// The report's note about reports that could not be combined.
pub(super) fn kept_apart_note(label: &str) -> String {
    format!(
        "The models' separate reports for '{label}' could not be combined, so each one was used as it was."
    )
}

/// Replaces each failed merge with its group's concatenated agent outputs,
/// so no step's analyses are lost. Fails only when every merge failed.
fn use_unmerged_outputs(
    app: &crate::emit::EventBus,
    errors: &[MergeError],
    results: &mut [Option<StepOutput>],
    originals: &mut [Option<Vec<StepOutput>>],
) -> Result<(), String> {
    let total = results.len();
    for (idx, err, merge_usage, merge_duration_secs, merge_calls) in errors {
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
                for (report_index, output) in original_outputs.iter().enumerate() {
                    if report_index > 0 {
                        crate::safety::push_str_limited(
                            &mut combined_text,
                            "\n\n---\n\n",
                            crate::safety::MAX_RUN_OUTPUT_BYTES,
                            "Merged fallback output",
                        )?;
                    }
                    let capitalized_agent = capitalize(&output.agent);
                    for value in [
                        "### Analysis by ",
                        capitalized_agent.as_str(),
                        "\n\n",
                        output.raw_text.as_str(),
                    ] {
                        crate::safety::push_str_limited(
                            &mut combined_text,
                            value,
                            crate::safety::MAX_RUN_OUTPUT_BYTES,
                            "Merged fallback output",
                        )?;
                    }
                }
                let mut calls: Vec<StepCallRecord> = original_outputs
                    .iter()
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
                let duration_secs = calls
                    .iter()
                    .fold(0u64, |total, call| total.saturating_add(call.duration_secs));
                let input_tokens = calls
                    .iter()
                    .fold(0u64, |total, call| total.saturating_add(call.input_tokens));
                let output_tokens = calls
                    .iter()
                    .fold(0u64, |total, call| total.saturating_add(call.output_tokens));
                let cached_input_tokens = calls.iter().fold(0u64, |total, call| {
                    total.saturating_add(call.cached_input_tokens)
                });
                let cache_write_input_tokens = calls.iter().fold(0u64, |total, call| {
                    total.saturating_add(call.cache_write_input_tokens)
                });
                let model_round_trips = calls.iter().fold(0u64, |total, call| {
                    total.saturating_add(call.model_round_trips)
                });
                let tool_calls = calls.iter().fold(
                    crate::models::ToolCallCounts::default(),
                    |mut total, call| {
                        total.add_counts(call.tool_calls);
                        total
                    },
                );
                let attempt_count = calls
                    .iter()
                    .fold(0u32, |total, call| total.saturating_add(call.attempt_count));
                results[*idx] = Some(StepOutput {
                    step_id: base_id,
                    step_label: topic,
                    fan_out_item,
                    coverage_note: Some(
                        match err.find(super::executor::budget::BUDGET_STOP_PREFIX) {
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
                .map(|(_, e, _, _, _)| e.as_str())
                .collect::<Vec<_>>()
                .join("; ")
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn output(id: &str, merge_group: &str) -> StepOutput {
        StepOutput {
            step_id: id.to_string(),
            merge_group: merge_group.to_string(),
            ..Default::default()
        }
    }

    /// Panics in the merge task itself, past every provider-call boundary.
    struct PanicsWhenAMergeStarts;

    impl crate::emit::Events for PanicsWhenAMergeStarts {
        fn emit_event(
            &self,
            event: &str,
            payload: serde_json::Value,
        ) -> Result<(), crate::emit::EmitError> {
            assert!(!(event == "pipeline:pass" && payload["status"] == "running"));
            Ok(())
        }
    }

    #[tokio::test]
    async fn a_panicked_merge_falls_back_to_that_groups_agent_outputs() {
        let agent_output = |id: &str, agent: &str, text: &str| StepOutput {
            step_id: id.to_string(),
            step_label: "Review".to_string(),
            merge_group: "review".to_string(),
            agent: agent.to_string(),
            raw_text: text.to_string(),
            ..Default::default()
        };
        let app: crate::emit::EventBus = Arc::new(PanicsWhenAMergeStarts);
        let run = crate::run_scope::ActiveScope::begin("merge-panic-test");
        let merged = crate::run_scope::scoped(run.scope().clone(), async {
            merge_step_outputs(
                &app,
                vec![
                    agent_output("review/claude", "claude", "first analysis"),
                    agent_output("review/codex", "codex", "second analysis"),
                    output("summary", ""),
                ],
                &MergeConfig {
                    prompt: "{topic} {agent_reports}".to_string(),
                    ..Default::default()
                },
                &Arc::new(Semaphore::new(1)),
                None,
                &crate::settings::Settings::default(),
                &BTreeMap::new(),
                None,
            )
            .await
        })
        .await
        .unwrap()
        .outputs;

        assert_eq!(merged.len(), 2);
        assert_eq!(merged[0].step_id, "review");
        assert!(merged[0].raw_text.contains("first analysis"));
        assert!(merged[0].raw_text.contains("second analysis"));
        assert_eq!(merged[1].step_id, "summary");
    }

    async fn merged_by(
        replies: &[serde_json::Value],
        schema: Option<serde_json::Value>,
    ) -> (Vec<StepOutput>, Vec<serde_json::Value>) {
        let replies = replies
            .iter()
            .map(|content| {
                let body = serde_json::json!({
                    "choices":[{"finish_reason":"stop","message":{"role":"assistant","content":content.to_string()}}],
                    "usage":{"prompt_tokens":6,"completion_tokens":3}
                });
                (200, body)
            })
            .collect();
        let (url, server) = crate::pipeline::api_common::web_tests::server(replies).await;
        let settings = crate::settings::Settings {
            preferred_provider: "local".into(),
            local_base_url: url,
            local_model: "fixture".into(),
            max_retries: 1,
            ..Default::default()
        };
        let unit = |agent: &str| StepOutput {
            step_id: format!("claims/{agent}"),
            step_label: "Claims".into(),
            merge_group: "claims".into(),
            agent: agent.into(),
            raw_text: format!("{agent} analysis"),
            ..Default::default()
        };
        let app: crate::emit::EventBus = Arc::new(crate::emit::NullEvents);
        let run = crate::run_scope::ActiveScope::begin("merge-retry-test");
        let merged = crate::run_scope::scoped(
            run.scope().clone(),
            merge_step_outputs(
                &app,
                vec![unit("claude"), unit("codex")],
                &MergeConfig {
                    prompt: "{topic} {agent_reports}".into(),
                    agents: vec!["local".into()],
                    ..Default::default()
                },
                &Arc::new(Semaphore::new(1)),
                None,
                &settings,
                &schema
                    .map(|schema| BTreeMap::from([("claims".to_string(), schema)]))
                    .unwrap_or_default(),
                None,
            ),
        )
        .await
        .unwrap();
        (merged.outputs, server.await.unwrap())
    }

    #[tokio::test]
    async fn a_refused_merge_is_corrected_before_its_reports_are_kept_apart() {
        let schema = serde_json::json!({"type":"object","required":["findings"],
            "properties":{"findings":{"type":"array","items":{"type":"string"}}}});
        let wrong = serde_json::json!({"findings":"one"});
        let right = serde_json::json!({"findings":["one"]});
        let (merged, requests) =
            merged_by(&[wrong.clone(), right.clone()], Some(schema.clone())).await;
        let roles = |output: &StepOutput| -> Vec<String> {
            output.calls.iter().map(|call| call.role.clone()).collect()
        };
        assert_eq!(merged.len(), 1);
        assert_eq!(
            serde_json::from_str::<serde_json::Value>(&merged[0].raw_text).unwrap(),
            right
        );
        assert!(merged[0].coverage_note.is_none());
        assert_eq!(roles(&merged[0])[2..], ["failed_merge", "merge"]);
        assert_eq!(merged[0].output_tokens, 6, "both tries were paid for");
        assert!(!requests[0].to_string().contains("RETRY NOTICE"));
        assert!(requests[1].to_string().contains("RETRY NOTICE"));

        let (merged, requests) = merged_by(&[wrong.clone(), wrong], Some(schema)).await;
        assert_eq!(requests.len(), 2, "one retry, as Settings say");
        assert_eq!(roles(&merged[0])[2..], ["failed_merge", "failed_merge"]);
        assert!(merged[0].raw_text.contains("claude analysis"));
        assert!(merged[0].raw_text.contains("codex analysis"));
        assert!(merged[0]
            .coverage_note
            .as_deref()
            .unwrap()
            .contains("'Claims' could not be combined"));
    }

    #[test]
    fn a_failed_merge_keeps_the_usage_limit_fallback_calls_usage() {
        let usage = |input_tokens, output_tokens| crate::pipeline::logging::CallUsage {
            input_tokens,
            output_tokens,
            ..Default::default()
        };
        let resolution = crate::model_catalog::ResolvedModel {
            connection: None,
            selection: crate::settings::ModelSelection::Automatic,
            command_model: None,
            resolved_model: "fixture-model".into(),
            transport: "cli".into(),
            source: "account".into(),
            catalog_updated_at: "fixture-version".into(),
            supported_efforts: vec![],
        };
        let primary = call_record(
            "usage_limit_primary_merge",
            "claude",
            "claude",
            &resolution,
            None,
            "",
            3,
            usage(100, 10),
        );
        let fallback = super::super::call::UsageLimitFallback {
            provider: "api_openai".into(),
            resolution: resolution.clone(),
            effort: String::new(),
            reported_model: None,
            primary_usage: usage(100, 10),
            primary_duration_secs: 3,
            fallback_usage: usage(2_000, 400),
            fallback_duration_secs: 40,
        };
        let records = failed_merge_records(primary.clone(), Some(&fallback));
        assert_eq!(records.len(), 2);
        assert_eq!(records[0].role, "failed_merge");
        assert_eq!(records[1].role, "failed_fallback_merge");
        let input: u64 = records.iter().map(|record| record.input_tokens).sum();
        let output: u64 = records.iter().map(|record| record.output_tokens).sum();
        let seconds: u64 = records.iter().map(|record| record.duration_secs).sum();
        assert_eq!((input, output, seconds), (2_100, 410, 43));
        assert_eq!(failed_merge_records(primary, None).len(), 1);
    }

    #[tokio::test]
    async fn a_merge_response_is_journaled_with_the_final_decision() {
        let folder = tempfile::tempdir().unwrap();
        let root = folder.path().to_str().unwrap();
        let app: crate::emit::EventBus = Arc::new(crate::emit::NullEvents);
        let open = |group: &'static str| async move {
            OpenMergeResponse {
                merge_group: group.to_string(),
                capture: super::super::response_journal::capture(
                    Some(root),
                    &format!("merge/{group}"),
                    1,
                    "terminal",
                    "{\"findings\":[]}",
                )
                .await
                .unwrap()
                .unwrap(),
                accepted: "Validated.",
            }
        };
        let journal = |group: &str| {
            let prefix = format!("merge-{group}--");
            std::fs::read_dir(folder.path().join("agent-responses"))
                .unwrap()
                .map(|entry| entry.unwrap().file_name().into_string().unwrap())
                .filter(|name| name.starts_with(&prefix))
                .collect::<Vec<_>>()
        };
        let responses = vec![open("kept").await, open("lineage").await];
        let rejected = HashMap::from([("lineage".to_string(), "Dropped finding a".to_string())]);
        close_merge_responses(&app, responses, &rejected, None).await;
        assert!(journal("kept")[0].ends_with("-accepted.md"));
        assert!(journal("lineage")[0].ends_with("-rejected-schema.md"));

        close_merge_responses(
            &app,
            vec![open("over").await],
            &rejected,
            Some("Over the limit"),
        )
        .await;
        assert!(journal("over")[0].ends_with("-ignored.md"));
        assert_eq!(journal("over").len(), 1, "the open capture is retired");
    }

    #[test]
    fn slash_ids_do_not_imply_agent_merging() {
        let groups = group_outputs(vec![
            output("review/file_a", ""),
            output("review/file_b", ""),
        ]);
        assert_eq!(groups.len(), 2);
        assert!(groups.iter().all(|(_, group)| group.len() == 1));
    }

    #[test]
    fn agent_outputs_merge_only_within_their_item() {
        let groups = group_outputs(vec![
            output("review/a/claude", "review/a"),
            output("review/a/antigravity", "review/a"),
            output("review/b/claude", "review/b"),
            output("review/b/antigravity", "review/b"),
        ]);
        assert_eq!(groups.len(), 2);
        assert_eq!(groups[0].0, "review/a");
        assert_eq!(groups[1].0, "review/b");
        assert!(groups.iter().all(|(_, group)| group.len() == 2));
    }
}
