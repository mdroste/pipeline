//! One step's model call, from its prepared material to its record. Parallel
//! units and sequential steps share it. Their prompts, their progress events
//! and what a failure means for the run stay with them.
use super::artifact_context::ResolvedArtifactContext;
use super::contracts::RunInputs;
use super::finding_lineage::PreservedFinding;
use super::outputs::{note_unopened_documents, step_output};
use super::step_call::{execute_metered_step_call, StepCallRequest};
use super::{ranking, validation};
use crate::models::{StepCallRecord, StepOutput};
use crate::pipeline::context_cache::PreparedContext;
use crate::pipeline::editorial;
use crate::pipeline_config::StepConfig;
use std::sync::Arc;

/// A call that ended without an output, with the provider calls it made
/// anyway, so the report and the Review's limits can count them.
#[derive(Debug)]
pub(super) struct CallFailure {
    pub(super) error: String,
    pub(super) calls: Vec<StepCallRecord>,
}

impl From<String> for CallFailure {
    fn from(error: String) -> Self {
        Self {
            error,
            calls: Vec::new(),
        }
    }
}

impl From<&str> for CallFailure {
    fn from(error: &str) -> Self {
        error.to_string().into()
    }
}

pub(super) struct ModelCall<'a> {
    pub(super) step: &'a StepConfig,
    /// Names the output, and stops the call when the researcher cancels it.
    pub(super) key: &'a str,
    /// Names the saved responses. The groups and batches of one sequential
    /// step share a `key` but not these.
    pub(super) journal_key: &'a str,
    pub(super) label: &'a str,
    pub(super) log_label: &'a str,
    pub(super) phase: &'static str,
    /// Without one, the preferred provider answers.
    pub(super) agent: Option<&'a str>,
    pub(super) prompt: &'a str,
    pub(super) tools: &'a [String],
    pub(super) artifacts: &'a mut ResolvedArtifactContext,
    pub(super) shared_context: Option<Arc<PreparedContext>>,
    pub(super) write_dir: Option<&'a str>,
    pub(super) output_schema: Option<&'a serde_json::Value>,
    pub(super) preserved_finding_ids: Option<Vec<PreservedFinding>>,
    pub(super) review_comments: Option<ranking::Check>,
    /// The prompt holds the item to work on, so opening no file is no sign
    /// that the documents went unread.
    pub(super) item_in_prompt: bool,
    /// Leave the comments to a person when a check runs out of tool calls,
    /// rather than fail. Only sequential steps check comments.
    pub(super) defer_at_tool_limit: bool,
}

pub(super) async fn run_model_call(
    run: &RunInputs,
    call: ModelCall<'_>,
) -> Result<StepOutput, CallFailure> {
    let ModelCall {
        step,
        key,
        journal_key,
        label,
        log_label,
        phase,
        agent,
        prompt,
        tools,
        artifacts,
        shared_context,
        write_dir,
        output_schema,
        preserved_finding_ids,
        review_comments,
        item_in_prompt,
        defer_at_tool_limit,
    } = call;
    let (app, settings) = (&run.app, &run.settings);
    let provider = agent.unwrap_or(&settings.preferred_provider);
    let model_selection = step.model_selection_for(settings, provider);
    let resolution = crate::cancellation::await_or_cancel(
        crate::model_catalog::resolve(provider, settings, model_selection.as_ref()),
        Some(key),
    )
    .await??;
    let effort = crate::pipeline::request::thinking_for(
        app,
        log_label,
        &resolution,
        step.effort_for(settings, provider),
    );
    let cwd = artifacts.working_dir();
    let editorial_inputs = output_schema
        .and_then(editorial::stage)
        .map(|_| editorial::Inputs {
            paper_path: artifacts.paper_text_path.clone(),
            orientation_path: artifacts.orientation_path.clone(),
            // Nothing else reads an editorial step's earlier outputs.
            prior_outputs: std::mem::take(&mut artifacts.prior_outputs),
            view_dir: artifacts._view.path().to_path_buf(),
        });
    let given_paths_only = !item_in_prompt
        && editorial_inputs.is_none()
        && shared_context.is_none()
        && tools.iter().any(|tool| tool == "Read");
    let result = execute_metered_step_call(StepCallRequest {
        editorial_inputs,
        author_note: run.author_note.as_deref(),
        app,
        pass_key: key,
        journal_key,
        log_label,
        prompt,
        system_prompt: (!step.system_prompt.is_empty()).then_some(step.system_prompt.as_str()),
        tools,
        agent,
        cwd: cwd.as_deref(),
        read_dirs: &artifacts.read_dirs,
        run_artifact_dir: run.write_dir.as_deref(),
        write_dir,
        output_schema,
        preserved_finding_ids: preserved_finding_ids.clone(),
        review_comments,
        command_model: resolution.command_model.as_deref(),
        display_model: &resolution.resolved_model,
        model_policy: &resolution.selection.label(),
        effort: &effort,
        settings,
        shared_context,
    })
    .await;
    let record = |result, structured| {
        step_output(
            key,
            label,
            phase,
            provider,
            agent.unwrap_or(""),
            result,
            &resolution,
            &effort,
            structured,
        )
    };
    let result = match result {
        Ok(result) => result,
        Err(failure) => {
            // The call records a kept output would carry, so failed attempts
            // are priced like successful ones.
            let calls = record((*failure.spent).clone(), false).calls;
            let settled = if defer_at_tool_limit {
                validation::handle_exhaustion(
                    app,
                    output_schema,
                    preserved_finding_ids.as_deref(),
                    &artifacts.prior_outputs,
                    failure,
                )
            } else {
                Err(failure.error)
            };
            settled.map_err(|error| CallFailure { error, calls })?
        }
    };
    let mut output = record(result, output_schema.is_some());
    note_unopened_documents(&mut output, given_paths_only);
    Ok(output)
}
