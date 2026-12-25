//! One group's merge call: its tries, its journal entries, and the merged step
//! output. A valid response's journal entry is handed back open; a failure
//! carries the usage and calls it spent.

use super::{CallTotals, OpenMergeResponse};
use crate::models::{StepCallRecord, StepOutput};
use crate::output::normalize_math_delimiters;
use crate::pipeline::provenance::{call_record, fallback_record};
use crate::pipeline::response_journal::{AttemptStatus, CapturedAttempt};
use std::sync::Arc;
use tokio::sync::Semaphore;

/// What one group's merge needs, taken out of the run before its task starts.
pub(super) struct MergeJob {
    /// The group's place in the step order.
    pub index: usize,
    pub app: crate::emit::EventBus,
    pub base_id: String,
    pub topic: String,
    pub prompt: String,
    /// The step's own schema; without one the merge returns a text report.
    pub output_schema: Option<serde_json::Value>,
    pub terminal_schema: serde_json::Value,
    pub original_calls: Vec<StepCallRecord>,
    pub provider: String,
    pub selection: crate::settings::ModelSelection,
    pub effort: String,
    pub agents_joined: String,
    pub fan_out_item: Option<String>,
    pub merge_key: String,
    pub run_artifact_dir: Option<String>,
    pub semaphore: Arc<Semaphore>,
    pub timeout: u64,
    pub settings: Arc<crate::settings::Settings>,
    pub author_note: Option<String>,
}

/// A failed merge: its group, why, and the usage and calls it spent.
#[derive(Default)]
pub(super) struct MergeFailure {
    pub index: usize,
    pub error: String,
    pub usage: crate::models::CallUsage,
    pub duration_secs: u64,
    pub calls: Vec<StepCallRecord>,
}

pub(super) type MergeSuccess = (usize, StepOutput, Option<OpenMergeResponse>);

/// Call records for a merge that failed: the primary call and, after a
/// usage-limit fallback, the fallback call too, so both calls' tokens and time
/// reach the step output that replaces the merge.
pub(super) fn failed_merge_records(
    primary: StepCallRecord,
    fallback: Option<&crate::pipeline::call::UsageLimitFallback>,
) -> Vec<StepCallRecord> {
    let mut failed = primary;
    failed.role = "failed_merge".to_string();
    let mut records = vec![failed];
    records.extend(fallback.map(|fallback| fallback_record("failed_fallback_merge", fallback)));
    records
}

/// What a group's tries spent so far.
#[derive(Default)]
struct Spent {
    usage: crate::models::CallUsage,
    secs: u64,
    calls: Vec<StepCallRecord>,
}

impl Spent {
    fn add(&mut self, usage: crate::models::CallUsage, secs: u64) {
        self.usage.add_usage(usage);
        self.secs = self.secs.saturating_add(secs);
    }

    fn failure(self, index: usize, error: String) -> MergeFailure {
        MergeFailure {
            index,
            error,
            usage: self.usage,
            duration_secs: self.secs,
            calls: self.calls,
        }
    }

    /// A step output with the totals of the merged reports and of the merge.
    fn totals_with(&self, original: CallTotals, attempts: u32) -> StepOutput {
        let mut tool_calls = original.tool_calls;
        tool_calls.add_counts(self.usage.tool_calls);
        StepOutput {
            duration_secs: original.duration_secs.saturating_add(self.secs),
            input_tokens: original
                .input_tokens
                .saturating_add(self.usage.input_tokens),
            output_tokens: original
                .output_tokens
                .saturating_add(self.usage.output_tokens),
            cached_input_tokens: original
                .cached_input_tokens
                .saturating_add(self.usage.cached_input_tokens),
            cache_write_input_tokens: original
                .cache_write_input_tokens
                .saturating_add(self.usage.cache_write_input_tokens),
            model_round_trips: original
                .model_round_trips
                .saturating_add(self.usage.model_round_trips),
            tool_calls,
            attempt_count: original.attempt_count.saturating_add(attempts),
            ..Default::default()
        }
    }
}

/// The report in a response, or why the response is no report.
fn read_report(
    terminal_schema: &serde_json::Value,
    structured: bool,
    raw_text: &str,
) -> Result<String, (AttemptStatus, String)> {
    let canonical = crate::pipeline::structured::canonicalize(terminal_schema, raw_text)
        .map_err(|error| (AttemptStatus::RejectedSchema, error))?;
    if structured {
        return Ok(canonical);
    }
    crate::output::extract_text_artifact(&canonical)
        .map(|report| normalize_math_delimiters(&report))
        .map_err(|error| (AttemptStatus::RejectedContent, error))
}

/// Closes the journal entry of a response that is not used. `kind` names it
/// in the log if that fails.
async fn close_entry(
    app: &crate::emit::EventBus,
    base_id: &str,
    entry: Option<CapturedAttempt>,
    status: AttemptStatus,
    reason: &str,
    kind: &str,
) {
    let Some(entry) = entry else { return };
    if let Err(error) = entry.finish(status, reason).await {
        crate::pipeline::logging::emit(
            app,
            format!("WARNING: could not classify {kind} merge response for {base_id}: {error}"),
        );
    }
}

pub(super) async fn merge_group(job: MergeJob) -> Result<MergeSuccess, MergeFailure> {
    let MergeJob {
        index,
        app,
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
        run_artifact_dir,
        semaphore,
        timeout,
        settings,
        author_note,
    } = job;
    let original = CallTotals::of(&original_calls);
    let early_error = |error: String| MergeFailure {
        index,
        error,
        ..Default::default()
    };
    let cancellation_error = || {
        if crate::cancellation::is_cancelled() {
            Some("Pipeline cancelled".to_string())
        } else if crate::cancellation::is_pass_cancelled(&merge_key) {
            Some("Cancelled by user".to_string())
        } else {
            None
        }
    };
    if let Some(error) = cancellation_error() {
        return Err(early_error(error));
    }
    let _permit = crate::cancellation::await_or_cancel(semaphore.acquire(), Some(&merge_key))
        .await
        .map_err(early_error)?
        .map_err(|_| early_error(format!("Semaphore closed during merge for {base_id}")))?;
    if let Some(error) = cancellation_error() {
        return Err(early_error(error));
    }
    let _ = app.emit_event(
        "pipeline:pass",
        serde_json::json!({ "name": merge_key, "status": "running" }),
    );
    let log_label = format!("Merge: {}", topic);
    let resolution = crate::cancellation::await_or_cancel(
        crate::model_catalog::resolve(&provider, &settings, Some(&selection)),
        Some(&merge_key),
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
    let effort = crate::pipeline::request::thinking_for(&app, &log_label, &resolution, effort);
    let mut attempt = 0;
    let mut attempt_prompt = std::borrow::Cow::Borrowed(prompt.as_str());
    // What tries that brought no usable report spent.
    let mut spent = Spent::default();
    loop {
        let call = crate::pipeline::call::execute(crate::pipeline::call::Request {
            author_note: author_note.as_deref(),
            app: &app,
            pass_key: &merge_key,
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
            settings: &settings,
            shared_context: None,
            correction: None,
        })
        .await;
        let fallback = call.usage_limit_fallback.as_ref();
        let primary_usage = fallback.map_or(call.usage, |value| value.primary_usage);
        let primary_duration =
            fallback.map_or(call.duration_secs, |value| value.primary_duration_secs);
        let mut response_capture = match call.output.as_ref() {
            Ok(raw_text) => match crate::pipeline::response_journal::capture(
                run_artifact_dir.as_deref(),
                &merge_key,
                attempt + 1,
                "terminal",
                raw_text,
            )
            .await
            {
                Ok(capture) => capture,
                Err(error) => {
                    crate::pipeline::logging::emit(
                        &app,
                        format!(
                            "WARNING: could not preserve merge response for {base_id}: {error}"
                        ),
                    );
                    None
                }
            },
            Err(_) => None,
        };
        spent.add(call.usage, call.duration_secs);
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
        let fallback_merge_call =
            fallback.map(|fallback| fallback_record("usage_limit_fallback_merge", fallback));
        if let Some(error) = cancellation_error() {
            let entry = response_capture.take();
            close_entry(
                &app,
                &base_id,
                entry,
                AttemptStatus::Ignored,
                &error,
                "cancelled",
            )
            .await;
            let _ = app.emit_event(
                "pipeline:pass",
                serde_json::json!({ "name": merge_key, "status": "error" }),
            );
            spent
                .calls
                .extend(failed_merge_records(merge_call, fallback));
            return Err(spent.failure(index, error));
        }
        let (failure, rejection) = 'outcome: {
            match call.output {
                Ok(raw_text) => {
                    let report = read_report(&terminal_schema, output_schema.is_some(), &raw_text);
                    let report = match report {
                        Ok(report) => report,
                        Err((status, error)) => {
                            let entry = response_capture.take();
                            close_entry(&app, &base_id, entry, status, &error, "rejected").await;
                            break 'outcome (
                                format!(
                                    "Merge for {base_id} returned an invalid artifact: {error}"
                                ),
                                Some(error),
                            );
                        }
                    };
                    // The caller closes this entry once it knows whether the
                    // merged report is kept.
                    let response = response_capture.take().map(|capture| OpenMergeResponse {
                        merge_group: base_id.clone(),
                        capture,
                        accepted: if output_schema.is_some() {
                            "Validated and canonicalized native structured output."
                        } else {
                            "Validated and extracted a schema-backed text artifact."
                        },
                    });
                    let _ = app.emit_event(
                        "pipeline:pass",
                        serde_json::json!({ "name": merge_key, "status": "done" }),
                    );
                    let totals = spent.totals_with(original, attempt + 1);
                    let mut calls = original_calls;
                    calls.extend(spent.calls);
                    calls.push(merge_call);
                    calls.extend(fallback_merge_call);
                    let effective_provider = fallback
                        .map(|value| value.provider.clone())
                        .unwrap_or_else(|| provider.clone());
                    let effective_resolution = fallback
                        .map(|value| value.resolution.clone())
                        .unwrap_or_else(|| resolution.clone());
                    let (effective_model, _) = crate::pipeline::provenance::recorded_model(
                        &effective_provider,
                        &effective_resolution,
                        fallback.map_or(call.reported_model.as_deref(), |value| {
                            value.reported_model.as_deref()
                        }),
                    );
                    return Ok((
                        index,
                        StepOutput {
                            step_id: base_id,
                            step_label: topic,
                            fan_out_item,
                            phase: "parallel".to_string(),
                            provider: effective_provider,
                            agent: agents_joined,
                            raw_text: report,
                            structured_json: output_schema.is_some(),
                            model: effective_model,
                            model_transport: effective_resolution.transport,
                            model_policy: effective_resolution.selection.label(),
                            model_source: effective_resolution.source,
                            model_catalog_updated_at: effective_resolution.catalog_updated_at,
                            calls,
                            ..totals
                        },
                        response,
                    ));
                }
                Err(e) => (format!("Merge for {base_id} failed: {e}"), None),
            }
        };
        spent
            .calls
            .extend(failed_merge_records(merge_call, fallback));
        let stops = rejection.is_none()
            && (crate::pipeline::provider_error::Failure::from_legacy(&failure).stops_retries()
                || crate::pipeline::budget::review::stopped(&failure));
        if stops || attempt >= settings.max_retries {
            let _ = app.emit_event(
                "pipeline:pass",
                serde_json::json!({ "name": merge_key, "status": "error" }),
            );
            return Err(spent.failure(index, failure));
        }
        crate::pipeline::logging::emit(
            &app,
            format!(
                "{log_label}: retry {}/{} after failure: {failure}",
                attempt + 1,
                settings.max_retries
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
                crate::pipeline::provider_error::wait_out_throttling(
                    &app,
                    &log_label,
                    Some(&merge_key),
                    &failure,
                    attempt,
                    settings.max_retries,
                )
                .await
            }
        };
        if let Err(error) = ready {
            let _ = app.emit_event(
                "pipeline:pass",
                serde_json::json!({ "name": merge_key, "status": "error" }),
            );
            return Err(spent.failure(index, error));
        }
        attempt += 1;
    }
}
