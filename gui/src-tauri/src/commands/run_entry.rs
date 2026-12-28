//! Where a review starts: checks before launch, and the runs started from the
//! command line.

use super::{
    acquire_run_slot, bind_author_note, bind_foreground_launch, bind_model_overrides,
    bind_review_limits, bind_runtime_snapshot, bind_style_examples, check_snapshot_dependencies,
    enforce_retention, executor, finalize_run, load_run_snapshot, load_run_snapshot_for_workflow,
    pipeline_config, require_snapshot_dependencies, resolved_input_interpretation,
    validate_named_input_paths, validate_primary_input_selection, validate_runtime_bindings,
    wait_for_run_slot, PipelineReport, PipelineRequest, PipelineTask, ReviewLimitOverrides,
    RunModelOverrides, RunSnapshot,
};

pub(super) struct RunCompletion {
    pub(super) author_note: Option<String>,
    pub(super) input_path: String,
    pub(super) input_mode: String,
    pub(super) input_interpretation: String,
    pub(super) input_identity: crate::runs::InputIdentity,
    pub(super) profile_name: String,
    pub(super) workflow_source: String,
    pub(super) workflow_fingerprint: String,
    pub(super) specialist_catalog_revision: String,
    pub(super) variables: std::collections::HashMap<String, String>,
    pub(super) extra_inputs: std::collections::HashMap<String, String>,
    pub(super) extra_input_sources: std::collections::HashMap<String, String>,
    pub(super) parent_run_id: Option<String>,
}

impl RunCompletion {
    /// What the run's record says as soon as its folder exists. The captured
    /// inputs are added once they have been read.
    pub(super) fn start_meta(
        &self,
        settings: &crate::settings::Settings,
    ) -> crate::runs::RunFinishMeta {
        crate::runs::RunFinishMeta {
            author_note: self.author_note.clone(),
            input_path: self.input_path.clone(),
            input_mode: self.input_mode.clone(),
            input_interpretation: self.input_interpretation.clone(),
            input_identity: self.input_identity.clone(),
            profile_id: settings.active_profile.clone(),
            profile_name: self.profile_name.clone(),
            workflow_source: self.workflow_source.clone(),
            workflow_fingerprint: self.workflow_fingerprint.clone(),
            specialist_catalog_revision: self.specialist_catalog_revision.clone(),
            provider: settings.preferred_provider.clone(),
            variables: self.variables.clone(),
            // Record all intended attachments before extraction. An interrupted
            // capture cannot silently resume with only a subset of them.
            extra_input_sources: self
                .extra_input_sources
                .iter()
                .filter(|(key, _)| crate::pipeline::attachments::kind(key).is_some())
                .map(|(key, path)| (key.clone(), path.clone()))
                .collect(),
            parent_run_id: self.parent_run_id.clone(),
            ..Default::default()
        }
    }

    /// What the finished run's record says.
    fn finish_meta(
        &self,
        settings: &crate::settings::Settings,
        status: &str,
        elapsed: std::time::Duration,
        report: &PipelineReport,
    ) -> crate::runs::RunFinishMeta {
        crate::runs::RunFinishMeta {
            status: status.to_string(),
            duration_secs: elapsed.as_secs(),
            usage: crate::pipeline::logging::run_usage(),
            step_count: report.output_count() as u32,
            failed_steps: report
                .failed_steps
                .iter()
                .map(|failure| failure.step_label.clone())
                .collect(),
            extra_inputs: self.extra_inputs.clone(),
            extra_input_sources: self.extra_input_sources.clone(),
            ..self.start_meta(settings)
        }
    }
}

/// Finalize persistence, retention, events, and the public response in one
/// place so fresh runs and re-runs cannot drift in status or metadata rules.
#[allow(clippy::too_many_arguments)]
pub(super) fn complete_run(
    app: &crate::emit::EventBus,
    writer: crate::runs::RunWriter,
    report: &PipelineReport,
    markdown: &str,
    extracted_text: &str,
    elapsed: std::time::Duration,
    settings: &crate::settings::Settings,
    completion: RunCompletion,
) -> Result<serde_json::Value, String> {
    let status = if report.quality.status.trim().is_empty() {
        if report.failed_steps.is_empty() {
            "done".to_string()
        } else {
            "partial".to_string()
        }
    } else {
        report.quality.status.clone()
    };
    let meta = completion.finish_meta(settings, &status, elapsed, report);
    // Another review's retention must not trash this run while it finishes,
    // and neither must its own: a later-started review can sit ahead of it.
    let _retention_hold = crate::runs::hold_from_retention(writer.run_id());
    let run_id = finalize_run(app, writer, report, markdown, meta)?;
    enforce_retention(
        app,
        settings.max_saved_runs as usize,
        settings.max_saved_run_bytes,
    );
    app.emit_event(
        "pipeline:stage",
        serde_json::json!({
            "stage": "done",
            "id": "done",
            "label": "Complete",
            "stepIds": [],
        }),
    )
    .ok();

    Ok(serde_json::json!({
        "report": report,
        "markdown": markdown,
        "extracted_text": extracted_text,
        "run_id": run_id,
        "status": status,
    }))
}

/// Validate one foreground launch and bind its immutable snapshot: runtime
/// values, the selected input, the plan fingerprint the user reviewed, and the
/// exact dependency set. Shared by immediate and queued launches.
#[allow(clippy::too_many_arguments)]
pub(super) async fn prepare_foreground_launch(
    paper_path: &str,
    input_interpretation: Option<&str>,
    diff: bool,
    variables: &std::collections::HashMap<String, String>,
    extra_inputs: &std::collections::HashMap<String, String>,
    expected_profile_snapshot_id: Option<&str>,
    run_parallel_overrides: Option<&RunModelOverrides>,
    author_note: Option<&str>,
    match_writing: bool,
) -> Result<RunSnapshot, String> {
    // Store-wide recovery runs at startup and with History refreshes, not on
    // every launch: it reads every manifest under the OS run lock.
    crate::safety::validate_runtime_context(variables, "Run variables")?;
    crate::safety::validate_runtime_context(extra_inputs, "Named input paths")?;
    let snapshot = bind_model_overrides(load_run_snapshot()?, run_parallel_overrides)?;
    validate_runtime_bindings(&snapshot.config, variables, extra_inputs, true)?;
    validate_primary_input_selection(&snapshot.config, Some(paper_path), input_interpretation)?;
    validate_named_input_paths(&snapshot.config, extra_inputs, true)?;
    let snapshot = bind_runtime_snapshot(snapshot, variables, extra_inputs)?;
    let snapshot = bind_author_note(snapshot, author_note)?;
    let snapshot = bind_style_examples(snapshot, match_writing)?;
    let snapshot = bind_foreground_launch(snapshot, paper_path, input_interpretation, diff)?;
    let expected_profile_snapshot_id = expected_profile_snapshot_id
        .filter(|expected| !expected.is_empty())
        .ok_or(
            "Run setup has not been prepared. Review the execution plan before launching the run.",
        )?;
    if expected_profile_snapshot_id != snapshot.fingerprint {
        return Err(
            "The active profile or run options changed after the execution plan was prepared. Review the updated plan and run again."
                .to_string(),
        );
    }
    let dependencies =
        check_snapshot_dependencies(&snapshot, diff, Some(paper_path), extra_inputs).await?;
    require_snapshot_dependencies(&dependencies)?;
    Ok(snapshot)
}

/// Complete invocation state for a headless run. Unlike the desktop command,
/// a CLI caller may select a profile without changing the persisted active
/// profile. An empty `input_path` is valid only for a no-input workflow.
#[derive(Debug, Clone, Default)]
pub struct HeadlessRunOptions {
    pub author_note: Option<String>,
    pub profile_id: Option<String>,
    pub workflow: Option<HeadlessWorkflow>,
    pub input_path: String,
    pub input_interpretation: Option<String>,
    pub variables: std::collections::HashMap<String, String>,
    pub extra_inputs: std::collections::HashMap<String, String>,
    /// One-run Review limits; empty keeps Settings.
    pub limits: ReviewLimitOverrides,
    /// One-run review model; `None` keeps Settings and the workflow.
    pub models: Option<RunModelOverrides>,
}

#[derive(Debug, Clone)]
pub struct HeadlessWorkflow {
    /// Human-readable origin retained in the run manifest (`stdin` or an
    /// absolute/entered file path). It is metadata, never an input path.
    pub source: String,
    pub document: crate::pipeline_config::WorkflowDocument,
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct HeadlessCheckReport {
    pub workflow_source: String,
    pub workflow_fingerprint: String,
    pub schema_version: u32,
    pub profile_id: String,
    pub profile_name: String,
    pub configured_input_mode: String,
    pub stages: Vec<crate::pipeline::executor::ExecutionPlanStage>,
    pub parallel_agents: Vec<String>,
    pub merge_agent: Option<String>,
    pub budget: crate::pipeline_config::run_limits::RunBudgetEstimate,
    /// Rough calls, tokens, and API list-price range with the limits in force.
    pub usage_estimate: crate::pipeline::executor::estimate::UsageEstimate,
    /// Limits on folder capture and on the time and usage estimates.
    pub input_notices: Vec<String>,
    /// Flatten the historical dependency report so existing `ready`/`deps`
    /// JSON consumers keep working as planning metadata is added.
    #[serde(flatten)]
    pub readiness: crate::deps::DepsReport,
}

async fn prepare_headless_run(
    options: &HeadlessRunOptions,
) -> Result<(RunSnapshot, crate::deps::DepsReport), String> {
    let snapshot =
        load_run_snapshot_for_workflow(options.profile_id.as_deref(), options.workflow.as_ref())?;
    Box::pin(prepare_headless_snapshot(options, snapshot)).await
}

async fn prepare_headless_snapshot(
    options: &HeadlessRunOptions,
    snapshot: RunSnapshot,
) -> Result<(RunSnapshot, crate::deps::DepsReport), String> {
    let snapshot = bind_headless_snapshot(options, snapshot)?;
    // Passing the concrete path is what makes `deps::check_snapshot` require
    // the selected PDF parser for PDF inputs while leaving TeX/DOCX runs free
    // of PDF-only dependencies.
    let dependency_input =
        (!options.input_path.trim().is_empty()).then_some(options.input_path.as_str());
    let dependencies =
        check_snapshot_dependencies(&snapshot, false, dependency_input, &options.extra_inputs)
            .await?;
    Ok((snapshot, dependencies))
}

fn bind_headless_snapshot(
    options: &HeadlessRunOptions,
    snapshot: RunSnapshot,
) -> Result<RunSnapshot, String> {
    let snapshot = bind_review_limits(snapshot, &options.limits)?;
    let snapshot = bind_model_overrides(snapshot, options.models.as_ref())?;
    crate::safety::validate_runtime_context(&options.variables, "Run variables")?;
    crate::safety::validate_runtime_context(&options.extra_inputs, "Named input paths")?;
    validate_runtime_bindings(
        &snapshot.config,
        &options.variables,
        &options.extra_inputs,
        true,
    )?;
    validate_primary_input_selection(
        &snapshot.config,
        Some(&options.input_path),
        options.input_interpretation.as_deref(),
    )?;
    validate_named_input_paths(&snapshot.config, &options.extra_inputs, true)?;
    let snapshot = bind_runtime_snapshot(snapshot, &options.variables, &options.extra_inputs)?;
    let snapshot = bind_author_note(snapshot, options.author_note.as_deref())?;
    bind_foreground_launch(
        snapshot,
        &options.input_path,
        options.input_interpretation.as_deref(),
        false,
    )
}

/// Validate the workflow, input, variables, and limits of one prospective
/// headless run without probing dependencies, so the CLI can tell invalid
/// input from a run that failed.
pub fn validate_headless_input(options: &HeadlessRunOptions) -> Result<(), String> {
    let snapshot =
        load_run_snapshot_for_workflow(options.profile_id.as_deref(), options.workflow.as_ref())?;
    bind_headless_snapshot(options, snapshot).map(drop)
}

/// Check the exact dependency set for one prospective headless run without
/// starting extraction or contacting a model. The CLI `check` command and the
/// execution path both call this preparation routine.
#[cfg(test)]
pub async fn check_headless_dependencies(
    options: &HeadlessRunOptions,
) -> Result<crate::deps::DepsReport, String> {
    prepare_headless_run(options)
        .await
        .map(|(_, dependencies)| dependencies)
}

/// Return the normalized identity, authoritative scheduler waves, worst-case
/// work bounds, and dependencies for the exact prospective CLI invocation.
pub async fn check_headless_plan(
    options: &HeadlessRunOptions,
) -> Result<HeadlessCheckReport, String> {
    let (snapshot, readiness) = prepare_headless_run(options).await?;
    let mut config = snapshot.config.clone();
    pipeline_config::apply_agent_defaults(&mut config, &snapshot.settings);
    let budget =
        crate::pipeline_config::run_limits::estimate_run_budget(&config, &snapshot.settings)?;
    crate::pipeline_config::run_limits::validate_run_budget(&config, &snapshot.settings)?;
    let usage_estimate = crate::pipeline::executor::estimate::preview_estimate(
        &config,
        &snapshot.settings,
        Some(options.input_path.as_str()),
        snapshot.author_note.as_deref(),
    )
    .await;
    let resolved_interpretation = resolved_input_interpretation(
        &config.extraction.input_mode,
        &options.input_path,
        options.input_interpretation.as_deref(),
    );
    let mut input_notices = super::reuse_artifacts::folder_capture_notices(
        &config,
        &snapshot.settings,
        Some(options.input_path.as_str()),
        resolved_interpretation == "source_tree",
        &options.extra_inputs,
    )
    .await;
    if options
        .extra_inputs
        .keys()
        .any(|key| crate::pipeline::attachments::kind(key).is_some())
    {
        input_notices.push(
            "The estimate excludes optional documents. Reading them may add time and API costs."
                .into(),
        );
    }
    input_notices
        .extend(super::local_advice::notices(&snapshot.settings, &config, &usage_estimate).await);
    let mut stages = executor::execution_plan(&config)?;
    if let Some(stage) = stages.iter_mut().find(|stage| stage.kind == "extracting") {
        stage.label = executor::input_processing_label(resolved_interpretation).to_string();
    }
    let merge_agent = (config.merge.enabled
        && config.steps.iter().any(|step| {
            step.enabled
                && step.phase == crate::pipeline_config::Phase::Parallel
                && step.agents.len() > 1
        }))
    .then(|| {
        config
            .merge
            .agents
            .first()
            .cloned()
            .unwrap_or_else(|| snapshot.settings.merge_agent().to_string())
    });
    Ok(HeadlessCheckReport {
        workflow_source: snapshot.workflow_source,
        workflow_fingerprint: snapshot.workflow_fingerprint,
        schema_version: crate::pipeline_config::CURRENT_SCHEMA_VERSION,
        profile_id: snapshot.settings.active_profile.clone(),
        profile_name: snapshot.profile_name,
        configured_input_mode: match config.extraction.input_mode.trim() {
            "" => "document".to_string(),
            mode => mode.to_string(),
        },
        stages,
        parallel_agents: snapshot.settings.parallel_agents(),
        merge_agent,
        budget,
        usage_estimate,
        input_notices,
        readiness,
    })
}

/// Headless entry point for the CLI. It performs the same concrete input,
/// named-input, run-budget, and provider dependency preflight as the GUI, then
/// runs one immutable settings/profile snapshot without a Tauri `AppHandle`.
#[cfg(test)]
pub async fn run_headless_with_options(
    bus: crate::emit::EventBus,
    options: HeadlessRunOptions,
) -> Result<serde_json::Value, String> {
    Box::pin(run_headless_batch_item(bus, options, None)).await
}

/// Opaque immutable settings/workflow capture shared by every document in a batch.
#[derive(Clone)]
pub struct HeadlessBatchSnapshot(RunSnapshot);
impl HeadlessBatchSnapshot {
    pub fn capture(
        profile: Option<&str>,
        workflow: Option<&HeadlessWorkflow>,
    ) -> Result<Self, String> {
        let snapshot = load_run_snapshot_for_workflow(profile, workflow)?;
        if snapshot.config.extraction.input_mode.trim() == "none" {
            return Err("Batch processing requires a workflow that accepts input".into());
        }
        Ok(Self(snapshot))
    }
}

pub async fn run_headless_batch_item(
    bus: crate::emit::EventBus,
    options: HeadlessRunOptions,
    batch: Option<&HeadlessBatchSnapshot>,
) -> Result<serde_json::Value, String> {
    let run = crate::run_scope::ActiveScope::begin(super::run_queue::next_run_key());
    // A CLI process has no app startup to recover runs at; its first run does
    // it once, not every item of a batch.
    static RECOVERED: std::sync::Once = std::sync::Once::new();
    RECOVERED.call_once(|| {
        let _ = crate::runs::recover_resumable_runs();
    });
    let (snapshot, dependencies) = match batch {
        Some(batch) => prepare_headless_snapshot(&options, batch.0.clone()).await?,
        None => prepare_headless_run(&options).await?,
    };
    require_snapshot_dependencies(&dependencies)?;
    let guard = match batch {
        Some(_) => crate::run_scope::scoped(run.scope().clone(), wait_for_run_slot(&bus)).await?,
        None => acquire_run_slot()?,
    };
    PipelineTask::spawn(
        run.scope().clone(),
        guard,
        PipelineRequest {
            bus,
            paper_path: options.input_path,
            input_interpretation: options.input_interpretation,
            diff: false,
            variables: options.variables,
            extra_inputs: options.extra_inputs,
            snapshot: Some(snapshot),
        },
    )
    .join()
    .await
}

/// Compatibility wrapper for existing crate callers. New headless clients
/// should use `run_headless_with_options` so they can select a profile and an
/// explicit input interpretation.
#[cfg(test)]
pub async fn run_headless(
    bus: crate::emit::EventBus,
    paper_path: &str,
    variables: std::collections::HashMap<String, String>,
    extra_inputs: std::collections::HashMap<String, String>,
) -> Result<serde_json::Value, String> {
    run_headless_with_options(
        bus,
        HeadlessRunOptions {
            input_path: paper_path.to_string(),
            variables,
            extra_inputs,
            ..Default::default()
        },
    )
    .await
}
