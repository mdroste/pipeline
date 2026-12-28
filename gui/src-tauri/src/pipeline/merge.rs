//! Merges the reports several models wrote for one step into one report.
//!
//! This file groups borrowed outputs, prepares each merge only after
//! acquiring a worker slot and collects each result, even after a group fails.
//! `task` runs a group's call, and `unmerged` keeps the separate reports when
//! that fails.

use super::provenance::{call_records_for_output, CallTotals};
use super::response_journal::{AttemptStatus, CapturedAttempt};
use crate::models::{StepCallRecord, StepOutput};
use crate::output::{structured_output_format, text_artifact_output_format};
use crate::pipeline_config::MergeConfig;
use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;
use tokio::sync::Semaphore;
use tokio::task::JoinSet;

mod task;
mod unmerged;

use task::{MergeFailure, MergeJob, MergeSuccess};
pub(super) use unmerged::kept_apart_note;
use unmerged::{push_reports, use_unmerged_outputs};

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

fn group_outputs(outputs: &[StepOutput]) -> Vec<(String, Vec<&StepOutput>)> {
    let mut groups: Vec<(String, Vec<&StepOutput>)> = Vec::new();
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
    outputs: &[StepOutput],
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
    let shared_settings = Arc::new(settings.clone());
    let mut results: Vec<Option<StepOutput>> = vec![None; total];
    // Save original multi-agent outputs for fallback on merge failure
    let mut originals: Vec<Option<Vec<&StepOutput>>> = vec![None; total];
    let mut tasks: JoinSet<Result<MergeSuccess, Box<MergeFailure>>> = JoinSet::new();
    // A task that panics returns no error of its own, so its group and pass
    // are found from its task id.
    let mut task_groups = std::collections::HashMap::<tokio::task::Id, (usize, String)>::new();

    let mut errors = Vec::new();
    for (idx, (base_id, group)) in groups.into_iter().enumerate() {
        if group.len() == 1 {
            results[idx] = Some(group[0].clone());
            continue;
        }

        // The task owns its permit until its prompt and schema are dropped.
        // Even a late preparation error is a group failure: settle every
        // already-started call, its usage, and the raw response journal.
        let merge_key = format!("merge/{base_id}");
        let permit = crate::cancellation::await_or_cancel(
            semaphore.clone().acquire_owned(),
            Some(&merge_key),
        )
        .await
        .and_then(|permit| {
            permit.map_err(|_| format!("Semaphore closed during merge for {base_id}"))
        });
        let job = permit.and_then(|permit| {
            prepare_job(
                idx,
                app,
                &group,
                merge_config,
                run_artifact_dir,
                &shared_settings,
                output_schemas,
                author_note,
                permit,
            )
        });
        originals[idx] = Some(group);
        let job = match job {
            Ok(job) => job,
            Err(error) => {
                crate::pipeline::logging::emit_pass(app, &merge_key, "error");
                errors.push(MergeFailure {
                    index: idx,
                    error,
                    ..Default::default()
                });
                continue;
            }
        };
        let task = crate::run_scope::spawn_in(&mut tasks, task::merge_group(job));
        task_groups.insert(task.id(), (idx, merge_key));
    }

    // Collect merge results
    let mut responses = Vec::new();
    let mut stop_by = None;
    loop {
        let res = match crate::cancellation::join_next_until_stopped(
            &mut tasks,
            &mut stop_by,
            crate::cancellation::UNIT_STOP_GRACE,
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
            Ok(Err(error)) => errors.push(*error),
            Err(e) => {
                let (idx, merge_key) = task_groups
                    .remove(&e.id())
                    .unwrap_or((usize::MAX, String::new()));
                crate::pipeline::logging::emit_pass(app, &merge_key, "error");
                errors.push(MergeFailure {
                    index: idx,
                    error: format!("Merge task panicked: {e}"),
                    ..Default::default()
                });
            }
        }
    }

    if !errors.is_empty() {
        let failure = if crate::cancellation::is_cancelled() {
            Err(errors
                .iter()
                .find(|failure| crate::cancellation::is_pipeline_cancellation_error(&failure.error))
                .map_or_else(
                    || "Pipeline cancelled".to_string(),
                    |failure| failure.error.clone(),
                ))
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

#[allow(clippy::too_many_arguments)]
fn prepare_job(
    idx: usize,
    app: &crate::emit::EventBus,
    group: &[&StepOutput],
    merge_config: &MergeConfig,
    run_artifact_dir: Option<&str>,
    settings: &Arc<crate::settings::Settings>,
    output_schemas: &BTreeMap<String, serde_json::Value>,
    author_note: Option<&str>,
    permit: tokio::sync::OwnedSemaphorePermit,
) -> Result<MergeJob, String> {
    let topic = group[0].step_label.clone();

    let limit = crate::safety::MAX_EXPANDED_PROMPT_BYTES;
    let mut agent_reports_text = String::new();
    push_reports(&mut agent_reports_text, group, limit, "Merge context")?;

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
    let original_calls: Vec<StepCallRecord> = group
        .iter()
        .copied()
        .flat_map(call_records_for_output)
        .collect();
    let (provider, selection, effort) = merge_config.call_policy(settings);
    let agents_joined = group
        .iter()
        .map(|o| o.agent.clone())
        .collect::<Vec<_>>()
        .join("+");

    let fan_out_item = group[0].fan_out_item.clone();
    let merge_key = format!("merge/{}", base_id);

    Ok(MergeJob {
        index: idx,
        app: app.clone(),
        base_id,
        topic,
        prompt,
        output_schema,
        terminal_schema,
        original_calls,
        provider,
        selection,
        effort,
        agents_joined,
        fan_out_item,
        merge_key,
        run_artifact_dir: run_artifact_dir.map(str::to_string),
        permit,
        timeout: settings.step_timeout_secs.max(60),
        settings: settings.clone(),
        author_note: author_note.map(str::to_string),
    })
}

#[cfg(test)]
mod tests;
