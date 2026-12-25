//! The first half of a re-run: restore what the parent captured, and plan
//! again only when its plan no longer fits. `run::execute` does the rest.

use super::run::execute::{Origin, PlannedDocument, PlannedReview};
use super::{
    begin_run_state, create_run_workspace, durable_variables, executor, is_cancelled, orient,
    pipeline_config, preflight_run_storage, rerun_extra_input_sources, rerun_variables,
    secrets_to_reenter, validate_runtime_bindings, PipelineReport, RunCompletion,
    RunModelOverrides,
};

mod agents;
mod document;
pub(super) mod files;
mod inputs;
mod repeats;
mod reuse;
mod workflow;

pub(super) use agents::save_agent_overrides;
use files::read_parent_report;
pub(super) use files::{load_run_report, load_run_report_in, read_run_file, read_run_file_in};
use reuse::orientation_contract_error;
pub(super) use reuse::ParentReview;
#[cfg(test)]
pub(super) use reuse::{
    collect_preloaded_outputs, failed_base_ids, incompatible_reuse_ids, resume_seed_ids,
    select_reusable_outputs,
};

/// Execution choices captured before a re-run enters the queue. Device keys
/// are loaded only by the worker, separate from the approved settings.
pub(super) struct RerunPlan {
    workflow: workflow::RerunWorkflow,
    settings: crate::settings::Settings,
    agent_overrides: Option<RunModelOverrides>,
}

impl RerunPlan {
    pub(super) fn prepare(
        parent: &crate::runs::RunManifest,
        only_failed: bool,
    ) -> Result<Self, String> {
        crate::runs::validate_run_id(&parent.run_id)?;
        crate::runs::captured_document_rel_path(
            &crate::runs::runs_dir()?.join(&parent.run_id),
            parent,
        )?;
        let mut settings = crate::settings::load_persisted_required().map_err(|e| {
            format!("Cannot re-run because settings could not be loaded safely: {e}")
        })?;
        let mut workflow = workflow::load_rerun_workflow(
            &parent.run_id,
            parent,
            &settings.active_profile,
            only_failed,
        )?;
        let agent_overrides = agents::saved_agent_overrides(&parent.run_id)?;
        if let Some(overrides) = agent_overrides.as_ref() {
            agents::reapply(overrides, &mut settings, &mut workflow.document.config)?;
        }
        settings.anthropic_api_key.clear();
        settings.openai_api_key.clear();
        settings.google_api_key.clear();
        settings.local_api_key.clear();
        Ok(Self {
            settings,
            workflow,
            agent_overrides,
        })
    }

    pub(super) fn fingerprint(&self) -> Result<String, String> {
        super::run_context::stable_content_fingerprint(&(
            &self.workflow.document.fingerprint,
            &self.workflow.source,
            &self.workflow.notice,
            &self.agent_overrides,
            super::run_context::settings_for_snapshot_fingerprint(&self.settings),
        ))
        .map_err(|e| e.to_string())
    }

    /// The re-run's planned schedule, built as a new review's preview builds
    /// it, so its progress lists every stage before the executor reaches it,
    /// including those it reuses from the earlier run. Display only: a
    /// schedule that cannot be planned is refused when the re-run starts.
    pub(super) fn stages(&self) -> Vec<executor::ExecutionPlanStage> {
        let mut config = self.workflow.document.config.clone();
        pipeline_config::apply_agent_defaults(&mut config, &self.settings);
        executor::execution_plan(&config).unwrap_or_default()
    }

    pub(super) fn verify(&self, expected: Option<&str>) -> Result<(), String> {
        if let Some(expected) = expected {
            if self.fingerprint()? != expected {
                return Err("The workflow or settings changed. Open the re-run again to confirm its current configuration.".into());
            }
        }
        Ok(())
    }

    #[cfg(test)]
    pub(super) fn fixture() -> Self {
        Self {
            settings: Default::default(),
            agent_overrides: None,
            workflow: workflow::RerunWorkflow {
                document: crate::pipeline_config::workflow_template().unwrap(),
                profile_id: "a".into(),
                source: "profile:a".into(),
                notice: None,
            },
        }
    }
}

/// A secret a re-run must ask for again before it can start.
#[derive(Debug, Clone, serde::Serialize)]
pub struct RerunSecret {
    pub key: String,
    pub label: String,
}

/// What the researcher must see or supply before a re-run can start.
#[derive(Debug, Clone, serde::Serialize)]
pub struct RerunRequirements {
    pub fingerprint: String,
    pub secrets: Vec<RerunSecret>,
    pub notice: Option<String>,
    /// Which finished steps will run again, and why.
    pub repeats: Option<String>,
    /// The one-report agents this re-run uses again, when the run had any.
    pub agent_notice: Option<String>,
}

/// Check a re-run before it is queued: this refuses a run whose workflow can
/// no longer be established, and lists what to ask the researcher.
#[tauri::command]
pub async fn rerun_requirements(
    run_id: String,
    only_failed: bool,
) -> Result<RerunRequirements, String> {
    // Reading the run and comparing it is file work, kept off the runtime.
    let (parent, plan, repeats) = tokio::task::spawn_blocking(move || {
        let parent = crate::runs::load_manifest(&run_id)?;
        let plan = RerunPlan::prepare(&parent, only_failed)?;
        // Resume promises to keep finished steps; Regenerate runs them all.
        // A run that can't be compared here is refused when the re-run starts.
        let repeats = if only_failed {
            repeats::notice(&crate::runs::runs_dir()?.join(&run_id), &parent, &plan)
                .unwrap_or_default()
        } else {
            None
        };
        Ok::<_, String>((parent, plan, repeats))
    })
    .await
    .map_err(|e| format!("The re-run could not be prepared: {e}"))??;
    let fingerprint = plan.fingerprint()?;
    let RerunPlan {
        workflow,
        agent_overrides,
        ..
    } = plan;
    let secrets = secrets_to_reenter(&workflow.document.config, &parent.variables)
        .into_iter()
        .map(|spec| RerunSecret {
            key: spec.key.clone(),
            label: if spec.label.trim().is_empty() {
                spec.key.clone()
            } else {
                spec.label.clone()
            },
        })
        .collect();
    Ok(RerunRequirements {
        fingerprint,
        secrets,
        notice: workflow.notice,
        repeats,
        agent_notice: agent_overrides.as_ref().map(agents::notice),
    })
}

/// The local server address in `settings` is not the one the device's local
/// key was saved for, and the Review can call that server.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct LocalServerChanged;

/// Whether a Review with these settings and workflow can call the local model
/// server: the providers its dependency check probes, including the
/// usage-limit backup.
pub(super) fn uses_local_server(
    settings: &crate::settings::Settings,
    config: &crate::pipeline_config::PipelineConfig,
    input_path: Option<&str>,
    extra_inputs: Option<&std::collections::HashMap<String, String>>,
) -> bool {
    let mut config = config.clone();
    pipeline_config::apply_agent_defaults(&mut config, settings);
    crate::deps::run_providers(settings, &config, false, input_path, extra_inputs)
        .iter()
        .any(|provider| provider == "local")
}

/// Binds this device's API keys into settings captured earlier, as a queued
/// re-run's or an automation's. Captured settings never hold keys, and a key
/// belongs to the server it was saved for: when the local server's address
/// changed since the capture, a saved local key is never sent to the old one.
/// A Review that can call that server (`uses_local`) is refused; any other
/// gets its other keys and no local key. Call this before anything, the
/// dependency check included, contacts a server.
pub(super) fn bind_device_credentials(
    settings: &mut crate::settings::Settings,
    device: &crate::settings::Settings,
    uses_local: bool,
) -> Result<(), LocalServerChanged> {
    fn address(url: &str) -> &str {
        url.trim().trim_end_matches('/')
    }
    let moved = !device.local_api_key.is_empty()
        && address(&settings.local_base_url) != address(&device.local_base_url);
    if moved && uses_local {
        return Err(LocalServerChanged);
    }
    settings
        .anthropic_api_key
        .clone_from(&device.anthropic_api_key);
    settings.openai_api_key.clone_from(&device.openai_api_key);
    settings.google_api_key.clone_from(&device.google_api_key);
    if moved {
        settings.local_api_key.clear();
    } else {
        settings.local_api_key.clone_from(&device.local_api_key);
    }
    Ok(())
}

pub(super) async fn rerun_run_inner(
    app: &crate::emit::EventBus,
    parent_run_id: &str,
    from_step: Option<String>,
    only_failed: bool,
    secret_variables: std::collections::HashMap<String, String>,
    plan: RerunPlan,
) -> Result<serde_json::Value, String> {
    super::run_storage::closing_stopped_run(rerun_review(
        app,
        parent_run_id,
        from_step,
        only_failed,
        secret_variables,
        plan,
    ))
    .await
}

async fn rerun_review(
    app: &crate::emit::EventBus,
    parent_run_id: &str,
    from_step: Option<String>,
    only_failed: bool,
    secret_variables: std::collections::HashMap<String, String>,
    plan: RerunPlan,
) -> Result<serde_json::Value, String> {
    let _run_state = begin_run_state();
    // Held for the whole re-run: another review's retention must not move the
    // parent to Trash while its files are being read.
    let _parent_hold = crate::runs::hold_from_retention(parent_run_id);
    let start = std::time::Instant::now();
    let RerunPlan {
        mut settings,
        workflow,
        agent_overrides,
    } = plan;
    let device = crate::settings::load_persisted_required()
        .map_err(|e| format!("Cannot read Review credentials: {e}"))?;
    // The re-run extracts nothing new, so no input path; with none the check
    // counts any extraction the workflow could run.
    let uses_local = uses_local_server(&settings, &workflow.document.config, None, None);
    bind_device_credentials(&mut settings, &device, uses_local).map_err(|LocalServerChanged| {
        "The local model endpoint changed after this Review was queued. Prepare the re-run again."
            .to_string()
    })?;
    // Store-wide recovery waits until no review is running, so a parent that
    // stopped since then may not have its report yet.
    let parent_recovery = crate::runs::recover_stopped_run(parent_run_id);
    let parent = crate::runs::load_manifest(parent_run_id)?;
    let author_note = crate::pipeline::author_note::normalize(parent.author_note.as_deref())?;
    // As for a one-off CLI run, the run records the workflow it executes
    // without changing the persisted active profile.
    settings.active_profile = workflow.profile_id.clone();
    let _settings_snapshot = crate::review_run::settings::freeze_for_run(settings.clone());
    let _budget = crate::pipeline::budget::review::begin(&settings, start);

    preflight_run_storage(std::path::Path::new(&parent.input_path))?;
    let parent_dir = crate::runs::runs_dir()?.join(parent_run_id);
    // A re-run matches the writing its parent did, not About you as it is now.
    let style_examples = crate::pipeline::style_examples::load(&parent_dir);
    let report_json = read_parent_report(&parent_dir, parent_recovery.err())?;
    let parent_report: PipelineReport = serde_json::from_str(&report_json)
        .map_err(|e| format!("Invalid parent report.json: {e}"))?;
    if parent_report.quality.extraction_method == "incomplete" {
        return Err("The review stopped before the document was extracted. Start a new review from the original document.".into());
    }
    let input_identity = crate::runs::input_identity(
        &parent.input_path,
        &parent.input_interpretation,
        &parent_report.paper_hash,
        Some(&parent.input_identity),
    );
    let document_rel = crate::runs::captured_document_rel_path(&parent_dir, &parent)?;
    let document_text = files::read_captured_text(&parent_dir, &parent, document_rel)?;
    let mut orientation_value: serde_json::Value = parent_report.orientation.clone();

    let workflow_notice = workflow.notice;
    if let Some(notice) = &workflow_notice {
        crate::pipeline::logging::emit(app, format!("WARNING: {notice}"));
    }
    if let Some(overrides) = agent_overrides.as_ref() {
        crate::pipeline::logging::emit(app, agents::notice(overrides));
    }
    let workflow_source = workflow.source;
    let workflow = workflow.document;
    let mut config = workflow.config.clone();
    let profile_name = workflow.name.clone();
    let workflow_fingerprint = workflow.fingerprint.clone();
    let workflow_json = workflow.canonical_json.clone();
    pipeline_config::validate_enabled_sequential_step(&config.steps)?;
    crate::auto_review::validate_auto_review_preflight(&config)?;
    crate::pangram::require_approval(&config)?;
    let specialist_catalog_revision = if crate::auto_review::uses_auto_review_contract(&config) {
        crate::auto_review::catalog_revision().to_string()
    } else {
        String::new()
    };
    // A source-tree parent captured only a file inventory as its document
    // text; the adaptive router and reviewers would treat that inventory as
    // the paper (same rule as a fresh launch).
    let parent_is_source_tree = parent.input_interpretation == "source_tree"
        || (parent.input_interpretation.is_empty() && parent.input_mode == "folder");
    if parent_is_source_tree && crate::auto_review::uses_auto_review_contract(&config) {
        return Err(
            "This review reads a single document, not a browsable source tree. Re-run this \
             folder input with a folder-oriented workflow, or start a new run on the paper \
             file itself."
                .to_string(),
        );
    }
    pipeline_config::apply_agent_defaults(&mut config, &settings);
    let variables = rerun_variables(&config, &parent.variables, secret_variables)?;
    // Slots the edited workflow no longer declares are left behind.
    let extra_input_sources = rerun_extra_input_sources(&config, &parent.extra_input_sources);
    crate::safety::validate_runtime_context(&variables, "Re-run variables")?;
    crate::safety::validate_runtime_context(&extra_input_sources, "Re-run named input paths")?;
    crate::safety::validate_runtime_context(&parent.extra_inputs, "Re-run captured input paths")?;
    validate_runtime_bindings(&config, &variables, &extra_input_sources, true)?;
    let durable_variables = durable_variables(&config, &variables);
    crate::pipeline_config::run_limits::validate_run_budget(&config, &settings)?;

    // Keep all reconstructed model-readable inputs in one private root.
    // If the original selection has since disappeared, captured text can still
    // support steps that did not select the source artifact.
    let run_input_dir = tempfile::Builder::new()
        .prefix("pipeline_run_inputs_")
        .tempdir()
        .map_err(|e| format!("Failed to create run input directory: {e}"))?;
    let source_required = super::reuse_artifacts::requires_primary_source(&config);
    let scoped_source =
        super::reuse_artifacts::restore_source(&parent_dir, run_input_dir.path(), source_required)?;
    let scoped_source_path = scoped_source
        .source_path
        .as_deref()
        .and_then(|path| crate::pipeline::cli_paths::normalize_cli_root(&path.to_string_lossy()))
        .unwrap_or_default();
    let scoped_source_read_root = scoped_source
        .read_root
        .as_deref()
        .and_then(|path| crate::pipeline::cli_paths::normalize_cli_root(&path.to_string_lossy()));

    let (mut writer, artifact_write_dir) = create_run_workspace(
        app,
        &parent_report.paper_hash,
        crate::runs::RunFinishMeta {
            author_note: author_note.clone(),
            input_path: parent.input_path.clone(),
            input_mode: parent.input_mode.clone(),
            input_interpretation: parent.input_interpretation.clone(),
            input_identity: input_identity.clone(),
            profile_id: settings.active_profile.clone(),
            profile_name: profile_name.clone(),
            workflow_source: workflow_source.clone(),
            workflow_fingerprint: workflow_fingerprint.clone(),
            specialist_catalog_revision: specialist_catalog_revision.clone(),
            provider: settings.preferred_provider.clone(),
            variables: durable_variables.clone(),
            parent_run_id: Some(parent_run_id.to_string()),
            ..Default::default()
        },
        None,
    )?;
    crate::pipeline::author_note::save(&mut writer, author_note.as_deref())?;
    crate::pipeline::style_examples::save(&mut writer, style_examples.as_deref())?;
    super::reuse_artifacts::retain_source(&scoped_source, &mut writer)?;
    writer
        .add_text(
            workflow::WORKFLOW_SNAPSHOT_PATH,
            "Workflow snapshot",
            "context",
            &workflow_json,
        )
        .map_err(|error| format!("Could not save the workflow snapshot: {error}"))?;
    save_agent_overrides(&mut writer, agent_overrides.as_ref())?;
    for (key, path) in &extra_input_sources {
        writer
            .record_extra_input_source(key, path)
            .map_err(|error| format!("Could not record named input '{key}': {error}"))?;
    }
    let resumed_extraction = crate::models::ExtractionResult {
        text: document_text.clone(),
        method: "resumed-document".to_string(),
        source_path: parent.input_path.clone(),
        paper_hash: parent_report.paper_hash.clone(),
        // The report keeps what the researcher was told before continuing.
        quality_notes: workflow_notice.into_iter().collect(),
    };
    let inputs::RestoredInputs {
        runtime_extra_sources,
        resolved_inputs,
        persisted_inputs,
        // Held until the steps have read them.
        extra_tmps: _extra_tmps,
        planning_inputs,
    } = inputs::restore_named_inputs(&parent_dir, &parent, &config, &run_input_dir, &mut writer)?;

    let orientation_bundle = document::restore_base_document(
        &parent_dir,
        &parent,
        &resumed_extraction,
        &scoped_source,
        &mut writer,
    )?;
    // Regenerate may run an edited workflow, so a cached orientation is
    // reusable only when it still satisfies that workflow's schema and semantic
    // contract. Rebuilding it invalidates every downstream step.
    let parent_contract = super::run_contract::ExecutionContract::load(&parent_dir);
    let orientation_notes = parent_contract
        .as_ref()
        .map(|c| c.orientation_notes.clone())
        .unwrap_or_else(|| parent_report.quality.extraction_notes.clone());
    let source_record =
        super::rerun::files::read_run_file_in(&parent_dir, "context/source-snapshot.json").ok();
    let recipe = super::run_contract::OrientationRecipe::new(
        &config,
        &settings,
        &parent.input_mode,
        &document_text,
        source_record.as_deref(),
        author_note.as_deref(),
        &orientation_notes,
        &planning_inputs,
    )?;
    let makes_overview = config.makes_overview();
    if !makes_overview {
        orientation_value = serde_json::json!({});
    }
    let orientation_error =
        orientation_contract_error(&config, &orientation_value, &parent.input_mode).err();
    let same_recipe = parent_contract
        .as_ref()
        .map(|c| c.matches_orientation(&recipe, &orientation_value))
        .transpose()?
        .unwrap_or(false);
    let orientation_error = orientation_error
        .or_else(|| (!same_recipe).then(|| "the orientation inputs or instructions changed, or the parent predates execution contracts".to_string()))
        .filter(|_| makes_overview);
    let completion = RunCompletion {
        author_note: author_note.clone(),
        input_path: parent.input_path,
        input_mode: parent.input_mode,
        input_interpretation: parent.input_interpretation,
        input_identity,
        profile_name,
        workflow_source,
        workflow_fingerprint,
        specialist_catalog_revision,
        variables: durable_variables,
        extra_inputs: persisted_inputs,
        extra_input_sources,
        parent_run_id: Some(parent_run_id.to_string()),
    };

    let orientation_rebuilt = orientation_error.is_some();
    let mut orientation_usage = None;
    let usage_before_planning = crate::pipeline::logging::run_usage();
    if let Some(contract_error) = orientation_error {
        let orientation_label = super::run::orientation::stage_label(&config);
        crate::pipeline::logging::emit(
            app,
            format!(
                "Re-run: rebuilding the saved review plan because it does not satisfy this workflow ({contract_error})"
            ),
        );
        app.emit_event(
            "pipeline:stage",
            serde_json::json!({
                "stage": "orienting",
                "id": "orienting",
                "label": orientation_label,
                "stepIds": [],
                "stepLabels": [],
            }),
        )
        .ok();
        let extraction = crate::models::ExtractionResult {
            quality_notes: orientation_notes.clone(),
            ..resumed_extraction.clone()
        };
        let planning_start = std::time::Instant::now();
        let prepared = match orient::build_paper_orientation(
            app,
            &extraction,
            Some(&orientation_bundle),
            Some(&recipe.template),
            recipe.schema.as_ref(),
            scoped_source_read_root.as_deref(),
            author_note.as_deref(),
            Some(writer.dir()),
            &planning_inputs,
        )
        .await
        {
            Ok(prepared) => prepared,
            Err(error) if crate::pipeline::budget::review::stopped(&error) => {
                let usage = super::run::preparation::stopped_stage_usage(
                    Vec::new(),
                    "orienting",
                    orientation_label,
                    planning_start.elapsed(),
                );
                return super::run::preparation::finish(
                    app,
                    writer,
                    &config,
                    &extraction,
                    &settings,
                    completion,
                    start.elapsed(),
                    &error,
                    usage,
                );
            }
            Err(error) => return Err(error),
        };
        orientation_usage = super::run::report::take_stage_usage(
            "orienting",
            orientation_label,
            planning_start.elapsed(),
        );
        prepared.persist_preparation(&mut writer)?;
        prepared.persist(&mut writer)?;
        orientation_value = prepared.orientation;
        if is_cancelled() {
            return Err("Pipeline cancelled".into());
        }
    } else if makes_overview {
        for (path, label) in [
            (orient::ORIENTATION_INDEX_PATH, "Document index"),
            (orient::PREPARATION_PATH, "Document preparation"),
            (orient::REGISTRY_PATH, "Reviewer registry snapshot"),
            (orient::REVIEW_PLAN_PATH, "Review plan"),
        ] {
            if let Ok(mut content) = read_run_file_in(&parent_dir, path) {
                if path == orient::REGISTRY_PATH {
                    content = crate::auto_review::registry::with_current_modules(content);
                }
                writer.add_text(path, label, "context", &content)?;
            }
        }
    }
    drop(planning_inputs);
    // A reused orientation keeps the coverage it actually received, even if
    // the sampling policy has changed since the parent run.
    let saved_sampling = (!orientation_rebuilt)
        .then(|| read_run_file_in(&parent_dir, orient::ORIENTATION_SAMPLING_PATH).ok())
        .flatten()
        .and_then(|json| serde_json::from_str::<orient::OrientationSample>(&json).ok())
        .filter(|sample| sample.original_bytes == document_text.len());
    let orientation_sampling = if makes_overview {
        saved_sampling.unwrap_or_else(|| orient::orientation_sample(&document_text))
    } else {
        orient::OrientationSample::not_made(&document_text)
    };
    let document::RestoredDocument {
        rerun_bundle_json,
        report_bundle,
        rerun_document_text,
    } = document::restore_document_context(
        app,
        &document_text,
        &orientation_value,
        &orientation_sampling,
        orientation_bundle,
        &mut writer,
    )?;

    let run_id = parent_run_id.to_string();
    super::run::execute::execute_review(PlannedReview {
        app,
        started: start,
        usage_before_planning,
        settings: &settings,
        config: &config,
        recipe: &recipe,
        author_note: author_note.as_deref(),
        style_examples: style_examples.as_deref(),
        writer,
        artifact_write_dir,
        run_input_dir: run_input_dir.path(),
        extraction: resumed_extraction,
        document: PlannedDocument {
            bundle: report_bundle,
            bundle_json: rerun_bundle_json,
            text: rerun_document_text,
        },
        orientation: orientation_value,
        orientation_sampling,
        orientation_notes,
        source_path: scoped_source_path,
        variables: &variables,
        named_texts: resolved_inputs,
        named_sources: runtime_extra_sources,
        stage_usage: orientation_usage.into_iter().collect(),
        completion,
        origin: Origin::Rerun(Box::new(ParentReview {
            run_id,
            dir: parent_dir,
            report: parent_report,
            contract: parent_contract,
            plan_rebuilt: orientation_rebuilt,
            from_step,
            only_failed,
        })),
    })
    .await
}

#[cfg(test)]
mod plan_tests;
