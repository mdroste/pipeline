use super::*;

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
    let _settings_snapshot = crate::settings::freeze_for_run(settings.clone());
    let _budget = crate::pipeline::review_budget::begin(&settings, start);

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
    crate::safety::validate_run_budget(&config, &settings)?;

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
        .and_then(|path| crate::pipeline::claude::normalize_cli_root(&path.to_string_lossy()))
        .unwrap_or_default();
    let scoped_source_read_root = scoped_source
        .read_root
        .as_deref()
        .and_then(|path| crate::pipeline::claude::normalize_cli_root(&path.to_string_lossy()));

    let (mut run_writer, artifact_write_dir) = create_run_workspace(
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
    if let Some(writer) = run_writer.as_mut() {
        crate::pipeline::author_note::save(writer, author_note.as_deref())?;
        crate::pipeline::style_examples::save(writer, style_examples.as_deref())?;
        super::reuse_artifacts::retain_source(&scoped_source, writer)?;
        writer
            .add_text(
                workflow::WORKFLOW_SNAPSHOT_PATH,
                "Workflow snapshot",
                "context",
                &workflow_json,
            )
            .map_err(|error| format!("Could not save the workflow snapshot: {error}"))?;
        save_agent_overrides(writer, agent_overrides.as_ref())?;
        for (key, path) in &extra_input_sources {
            writer
                .record_extra_input_source(key, path)
                .map_err(|error| format!("Could not record named input '{key}': {error}"))?;
        }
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
        extra_tmps,
        planning_inputs,
    } = inputs::restore_named_inputs(
        &parent_dir,
        &parent,
        &config,
        &run_input_dir,
        &mut run_writer,
    )?;

    let writer = run_writer
        .as_mut()
        .ok_or("Missing durable re-run workspace")?;
    let orientation_bundle = document::restore_base_document(
        &parent_dir,
        &parent,
        &resumed_extraction,
        &scoped_source,
        writer,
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
        extra_inputs: persisted_inputs.clone(),
        extra_input_sources,
        parent_run_id: Some(parent_run_id.to_string()),
    };

    let orientation_rebuilt = orientation_error.is_some();
    let mut orientation_usage = None;
    let usage_before_orientation = crate::pipeline::logging::run_usage();
    if let Some(contract_error) = orientation_error {
        let orientation_label = if crate::auto_review::uses_auto_review_contract(&config) {
            "Choosing reviewers"
        } else {
            "Identifying content"
        };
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
            Err(error) if crate::pipeline::review_budget::stopped(&error) => {
                let usage = super::run::preparation::stopped_stage_usage(
                    Vec::new(),
                    "orienting",
                    orientation_label,
                    planning_start.elapsed(),
                );
                return super::run::preparation::finish(
                    app,
                    run_writer,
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
        prepared.persist_preparation(writer)?;
        prepared.persist(writer)?;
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
    // Review limits count from the start of the re-run, including a rebuilt
    // orientation.
    let budget_start = executor::budget::BudgetStart::after_orientation(
        start,
        &usage_before_orientation,
        &settings,
    )
    .await;

    // Reconstruct the same bounded Auto Review workflow before deciding what
    // can be reused. Dynamic specialist IDs are ordinary steps from here on.
    let mut execution_config = crate::auto_review::materialize_config(&config, &orientation_value)?;
    crate::auto_review::apply_specialist_models(&mut execution_config, &config, &settings);
    pipeline_config::apply_agent_defaults(&mut execution_config, &settings);
    crate::pipeline::style_examples::apply(&mut execution_config, style_examples.as_deref());
    crate::pipeline_config::validate_runtime_config(&execution_config)?;
    crate::safety::validate_run_budget(&execution_config, &settings)?;

    if scoped_source_path.is_empty()
        && super::reuse_artifacts::requires_primary_source(&execution_config)
    {
        return Err("The expanded workflow requires source files that this run did not capture. Start a new run.".into());
    }

    for key in persisted_inputs.keys() {
        if !runtime_extra_sources.contains_key(key)
            && super::reuse_artifacts::requires_named_source(&execution_config, key)
        {
            return Err(format!("The expanded workflow requires source files for '{key}' that this run did not capture. Start a new run."));
        }
    }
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
        writer,
    )?;

    document::require_visual_input(&execution_config, report_bundle.as_ref())?;

    // Document + orientation + named-input temp files for the steps to
    // Read, confined to the same private root as the staged source context.
    let (_text_tmp, paper_text_path) = write_run_input_file(
        run_input_dir.path(),
        "pipeline_document_",
        ".md",
        &rerun_document_text,
        "document-view",
    )?;
    let mut _bundle_tmp = None;
    let document_bundle_path = if let Some(json) = rerun_bundle_json.as_deref() {
        let (file, path) = write_run_input_file(
            run_input_dir.path(),
            "pipeline_document_bundle_",
            ".json",
            json,
            "document-bundle",
        )?;
        _bundle_tmp = Some(file);
        path
    } else {
        String::new()
    };

    let mut _orient_tmp = None;
    let orientation_path = if makes_overview {
        let orient_json = serde_json::to_string(&orientation_value).unwrap_or_default();
        let (file, path) = write_run_input_file(
            run_input_dir.path(),
            "pipeline_orient_",
            ".json",
            &orient_json,
            "orientation",
        )?;
        _orient_tmp = Some(file);
        path
    } else {
        String::new()
    };

    let mut contract = super::run_contract::ExecutionContract::build(
        &execution_config,
        &settings,
        &recipe,
        &orientation_value,
        orientation_notes,
        author_note.as_deref(),
        &variables,
        &persisted_inputs,
        writer.artifacts(),
    )?;
    let mut changed = contract.changed_steps(parent_contract.as_ref());
    let preloaded = if !orientation_rebuilt && (only_failed || from_step.is_some()) {
        let config = execution_config.clone();
        let id = parent_run_id.to_owned();
        let bus = app.clone();
        let child_root = writer.dir().join("artifacts");
        crate::run_scope::spawn_blocking(move || {
            let parent_root = parent_dir.join("artifacts");
            for step in config.steps.iter().filter(|step| step.enabled) {
                if !changed.contains(&step.id) && !crate::runs::receipts::matches(&parent_root, &parent_root, &step.id, &parent_report.step_outputs) {
                    changed.insert(step.id.clone());
                }
            }
            let cached = reuse::select_reusable_outputs(&bus, &id, &parent_dir, &config, &parent_report, false, &changed, from_step, only_failed);
            super::reuse_artifacts::restore_producers(&parent_dir, &child_root, cached.keys().cloned())?;
            // Verify the copy as well as the parent. A replaced file between
            // verification and copying cannot feed a consumer of cached work.
            for (step, outputs) in &cached {
                if !crate::runs::receipts::matches(&parent_root, &child_root, step, outputs) {
                    return Err(format!("The retained files for step '{step}' changed during restoration. Regenerate the review."));
                }
            }
            Ok::<_, String>(cached)
        }).await.map_err(|e|e.to_string())??
    } else {
        Default::default()
    };
    contract.save(
        writer,
        preloaded
            .keys()
            .map(|id| (id.clone(), parent_run_id.to_owned())),
    )?;

    let paper_type = crate::models::paper_view(&orientation_value)
        .map(|v| v.metadata.paper_type.to_string())
        .unwrap_or_default();
    let survey_hint = crate::models::survey_hint(&orientation_value);

    let result = executor::budget::counted_from(
        budget_start,
        executor::execute_steps(crate::pipeline::executor::ExecutionRequest {
            app,
            config: &execution_config,
            variables: &variables,
            extra_inputs: &resolved_inputs,
            extra_input_sources: &runtime_extra_sources,
            preloaded: &preloaded,
            write_dir: artifact_write_dir.as_deref(),
            settings: &settings,
            author_note: author_note.as_deref(),
            sources: crate::pipeline::executor::ExecutionSources {
                orientation_path: &orientation_path,
                orientation_value: &orientation_value,
                paper_text_path: &paper_text_path,
                document_bundle_path: &document_bundle_path,
                source_path: &scoped_source_path,
                paper_type: &paper_type,
                survey_hint: &survey_hint,
            },
        }),
    )
    .await?;
    drop(extra_tmps);
    if is_cancelled() {
        return Err("Pipeline cancelled".into());
    }

    let mut report = super::run::report::assemble_report(
        app,
        &mut run_writer,
        &execution_config,
        result,
        &resumed_extraction,
        &report_bundle,
        &orientation_sampling,
        orientation_value,
        &scoped_source_path,
        &runtime_extra_sources,
    );
    report.paper_hash = resumed_extraction.paper_hash.clone();
    report.stage_usage = orientation_usage.into_iter().collect();
    let elapsed = start.elapsed();
    let markdown =
        output::render_markdown(&report, &completion.profile_name, None, elapsed, &settings);

    complete_run(
        app,
        run_writer,
        &report,
        &markdown,
        &document_text,
        elapsed,
        &settings,
        completion,
    )
}

#[cfg(test)]
mod plan_tests {
    use super::*;

    // Run the real queue worker against its own HOME. The storage location
    // is process-wide, so a test thread cannot switch it in place.
    #[cfg(unix)]
    #[tokio::test]
    async fn a_capped_second_planning_round_publishes_a_partial_child() {
        use std::sync::{
            atomic::{AtomicUsize, Ordering},
            Arc,
        };
        const CHILD: &str = "PIPELINE_CAPPED_REPLAN_TEST_HOME";
        let Some(home) = std::env::var_os(CHILD) else {
            let home = tempfile::tempdir().unwrap();
            let output = std::process::Command::new(std::env::current_exe().unwrap())
                .args(["--exact", "commands::rerun::plan_tests::a_capped_second_planning_round_publishes_a_partial_child", "--nocapture"])
                .env(CHILD, home.path())
                .env("HOME", home.path())
                .env("RUST_MIN_STACK", "16777216")
                .output().unwrap();
            assert!(
                output.status.success(),
                "{}",
                String::from_utf8_lossy(&output.stderr)
            );
            assert!(home.path().join("verified").exists());
            return;
        };
        let home = std::path::PathBuf::from(home);
        assert_eq!(
            crate::storage::local_root().unwrap(),
            home.join(".pipeline")
        );
        let mut parent = crate::runs::RunWriter::create("parent").unwrap();
        let parent_dir = parent.dir().to_owned();
        let text =
            "<!-- PAGE 1 -->\nLabor supply.\n<!-- PAGE 2 -->\nTheorem 1. Proof of equilibrium.";
        parent
            .add_text(crate::runs::DOCUMENT_TEXT_PATH, "Paper", "document", text)
            .unwrap();
        parent
            .add_text(
                "report.json",
                "Report",
                "context",
                r#"{"paper_hash":"1234567890abcdef"}"#,
            )
            .unwrap();
        parent
            .finish(crate::runs::RunFinishMeta {
                status: "done".into(),
                input_mode: "document".into(),
                input_path: "paper.pdf".into(),
                ..Default::default()
            })
            .unwrap();
        let before = std::fs::read(parent_dir.join("manifest.json")).unwrap();
        let calls = Arc::new(AtomicUsize::new(0));
        let local_base_url = orient::serve_survey(calls.clone(), |_, _| {
            serde_json::json!({
                "evidence_requests":[{"locator":"page:2","question":"What supports equilibrium?"}]
            })
        });
        let mut plan = RerunPlan::fixture();
        plan.settings = crate::settings::Settings {
            preferred_provider: "local".into(),
            default_orientation_agent: "local".into(),
            local_base_url,
            local_model: "fixture".into(),
            review_max_calls: 1,
            max_saved_runs: 0,
            max_saved_run_bytes: 0,
            ..Default::default()
        };
        let config = &mut plan.workflow.document.config;
        config.orientation_schema = Some(crate::auto_review::orientation_schema());
        config.orientation_prompt = "Plan {input_text}".into();
        for step in &mut config.steps {
            step.agents = vec!["local".into()];
        }
        let bus: crate::emit::EventBus = Arc::new(crate::emit::NullEvents);
        let run = crate::run_scope::ActiveScope::begin("replan-budget");
        let result = crate::run_scope::scoped(
            run.scope().clone(),
            Box::pin(rerun_run_inner(
                &bus,
                "parent",
                None,
                false,
                Default::default(),
                plan,
            )),
        )
        .await
        .unwrap();
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        assert_eq!(result["status"], "partial");
        let child_id = result["run_id"].as_str().unwrap();
        let child = crate::runs::load_manifest(child_id).unwrap();
        assert_eq!(child.parent_run_id.as_deref(), Some("parent"));
        assert_eq!(child.usage.provider_attempts, 1);
        assert_eq!(child.status, "partial");
        let report = load_run_report(child_id).unwrap();
        assert!(crate::pipeline::review_budget::stopped(
            &report.failed_steps[0].error
        ));
        assert_eq!(
            read_run_file(child_id, crate::runs::DOCUMENT_TEXT_PATH).unwrap(),
            text
        );
        assert_eq!(
            std::fs::read(parent_dir.join("manifest.json")).unwrap(),
            before
        );
        std::fs::write(home.join("verified"), "").unwrap();
    }

    // Rebuilding the plan calls a model, so the report's usage lists it, as a
    // new review's does.
    #[cfg(unix)]
    #[tokio::test]
    async fn a_rebuilt_plan_is_counted_in_the_reports_usage() {
        use std::sync::{atomic::AtomicUsize, Arc};
        const CHILD: &str = "PIPELINE_REPLAN_USAGE_TEST_HOME";
        let Some(home) = std::env::var_os(CHILD) else {
            let home = tempfile::tempdir().unwrap();
            let output = std::process::Command::new(std::env::current_exe().unwrap())
                .args([
                    "--exact",
                    "commands::rerun::plan_tests::a_rebuilt_plan_is_counted_in_the_reports_usage",
                    "--nocapture",
                ])
                .env(CHILD, home.path())
                .env("HOME", home.path())
                .env("RUST_MIN_STACK", "16777216")
                .output()
                .unwrap();
            assert!(
                output.status.success(),
                "{}",
                String::from_utf8_lossy(&output.stderr)
            );
            assert!(home.path().join("verified").exists());
            return;
        };
        let home = std::path::PathBuf::from(home);
        let mut parent = crate::runs::RunWriter::create("parent").unwrap();
        for (path, text) in [
            (
                crate::runs::DOCUMENT_TEXT_PATH,
                "<!-- PAGE 1 -->\nLabor supply.",
            ),
            ("report.json", r#"{"paper_hash":"1234567890abcdef"}"#),
        ] {
            parent.add_text(path, "Saved", "document", text).unwrap();
        }
        parent
            .finish(crate::runs::RunFinishMeta {
                status: "done".into(),
                input_mode: "document".into(),
                input_path: "paper.pdf".into(),
                ..Default::default()
            })
            .unwrap();

        let calls = Arc::new(AtomicUsize::new(0));
        let local_base_url = orient::serve_survey(calls.clone(), |call, _| {
            if call == 0 {
                serde_json::json!({"summary": "Labor supply."})
            } else {
                serde_json::json!({"content": "The labor supply result holds as stated."})
            }
        });
        let mut plan = RerunPlan::fixture();
        plan.settings = crate::settings::Settings {
            preferred_provider: "local".into(),
            default_orientation_agent: "local".into(),
            local_base_url,
            local_model: "fixture".into(),
            max_saved_runs: 0,
            max_saved_run_bytes: 0,
            ..Default::default()
        };
        let config = &mut plan.workflow.document.config;
        config.outputs = Default::default();
        config.orientation_schema = Some(serde_json::json!({"type": "object"}));
        config.orientation_prompt = "Describe {input_text}".into();
        config.steps = vec![crate::pipeline_config::StepConfig {
            id: "report".into(),
            label: "Report".into(),
            phase: crate::pipeline_config::Phase::Sequential,
            prompt: "Review the paper.".into(),
            agents: vec!["local".into()],
            ..Default::default()
        }];

        let bus: crate::emit::EventBus = Arc::new(crate::emit::NullEvents);
        let run = crate::run_scope::ActiveScope::begin("replan-usage");
        let result = crate::run_scope::scoped(
            run.scope().clone(),
            Box::pin(rerun_run_inner(
                &bus,
                "parent",
                None,
                false,
                Default::default(),
                plan,
            )),
        )
        .await
        .unwrap();
        let report = load_run_report(result["run_id"].as_str().unwrap()).unwrap();
        assert_eq!(report.step_outputs.len(), 1);
        let [planning] = &report.stage_usage[..] else {
            panic!("expected the planning stage: {:?}", report.stage_usage);
        };
        assert_eq!(planning.stage, "orienting");
        assert_eq!(planning.label, "Identifying content");
        assert_eq!(planning.calls.len(), 1);
        assert_eq!(planning.calls[0].input_tokens, 100_000);
        std::fs::write(home.join("verified"), "").unwrap();
    }

    // A re-run of a workflow of Pipeline checks makes no overview either, and
    // reaches its report with no provider configured.
    #[cfg(unix)]
    #[tokio::test]
    async fn a_workflow_of_checks_is_rerun_without_a_model() {
        const CHILD: &str = "PIPELINE_MODEL_FREE_RERUN_TEST_HOME";
        let Some(home) = std::env::var_os(CHILD) else {
            let home = tempfile::tempdir().unwrap();
            let output = std::process::Command::new(std::env::current_exe().unwrap())
                .args([
                    "--exact",
                    "commands::rerun::plan_tests::a_workflow_of_checks_is_rerun_without_a_model",
                    "--nocapture",
                ])
                .env(CHILD, home.path())
                .env("HOME", home.path())
                .env("PATH", "/usr/bin:/bin")
                .env("RUST_MIN_STACK", "16777216")
                .output()
                .unwrap();
            assert!(
                output.status.success(),
                "{}",
                String::from_utf8_lossy(&output.stderr)
            );
            assert!(home.path().join("verified").exists());
            return;
        };
        let home = std::path::PathBuf::from(home);
        let mut parent = crate::runs::RunWriter::create("parent").unwrap();
        for (path, text) in [
            (
                crate::runs::DOCUMENT_TEXT_PATH,
                "<!-- PAGE 1 -->\nLabor supply.",
            ),
            ("report.json", r#"{"paper_hash":"1234567890abcdef"}"#),
        ] {
            parent.add_text(path, "Saved", "document", text).unwrap();
        }
        parent
            .finish(crate::runs::RunFinishMeta {
                status: "done".into(),
                input_mode: "document".into(),
                input_path: "paper.pdf".into(),
                ..Default::default()
            })
            .unwrap();

        let mut plan = RerunPlan::fixture();
        plan.settings.max_saved_runs = 0;
        plan.settings.max_saved_run_bytes = 0;
        let config = &mut plan.workflow.document.config;
        config.outputs = Default::default();
        config.steps = vec![crate::pipeline_config::StepConfig {
            id: "refs".into(),
            label: "Check References".into(),
            kind: crate::pipeline_config::StepKind::Analyzer,
            analyzer: Some(crate::pipeline_config::AnalyzerSpec {
                id: "reference_audit".into(),
                version: 1,
                options: serde_json::json!({ "network": false }),
            }),
            phase: crate::pipeline_config::Phase::Sequential,
            ..Default::default()
        }];
        let stages: Vec<_> = plan.stages().into_iter().map(|stage| stage.kind).collect();
        assert!(!stages.contains(&"orienting".to_string()), "{stages:?}");

        let bus: crate::emit::EventBus = std::sync::Arc::new(crate::emit::NullEvents);
        let run = crate::run_scope::ActiveScope::begin("model-free-rerun");
        let result = crate::run_scope::scoped(
            run.scope().clone(),
            Box::pin(rerun_run_inner(
                &bus,
                "parent",
                None,
                false,
                Default::default(),
                plan,
            )),
        )
        .await
        .unwrap();
        let child_id = result["run_id"].as_str().unwrap();
        let child = crate::runs::load_manifest(child_id).unwrap();
        assert_eq!(child.status, "done");
        assert_eq!(child.usage.provider_attempts, 0);
        let report = load_run_report(child_id).unwrap();
        assert_eq!(report.orientation, serde_json::json!({}));
        assert_eq!(report.step_outputs[0].provider, "pipeline");
        assert!(read_run_file(child_id, "context/orientation.json").is_err());
        std::fs::write(home.join("verified"), "").unwrap();
    }

    // A whole Pangram Check: sent once, saved with the review, and kept when
    // the review is repeated.
    #[cfg(unix)]
    #[tokio::test]
    async fn a_pangram_check_is_saved_and_a_repeat_sends_nothing() {
        use crate::pangram::stand_in::{accepted, paper, result, sent_text, Stand};
        const CHILD: &str = "PIPELINE_PANGRAM_REVIEW_TEST_HOME";
        let Some(home) = std::env::var_os(CHILD) else {
            let home = tempfile::tempdir().unwrap();
            let output = std::process::Command::new(std::env::current_exe().unwrap())
                .args([
                    "--exact",
                    "commands::rerun::plan_tests::a_pangram_check_is_saved_and_a_repeat_sends_nothing",
                    "--nocapture",
                ])
                .env(CHILD, home.path())
                .env("HOME", home.path())
                .env("PATH", "/usr/bin:/bin")
                .env("RUST_MIN_STACK", "16777216")
                .output()
                .unwrap();
            assert!(
                output.status.success(),
                "{}",
                String::from_utf8_lossy(&output.stderr)
            );
            assert!(home.path().join("verified").exists());
            return;
        };
        let home = std::path::PathBuf::from(home);
        let text = paper();
        let mut parent = crate::runs::RunWriter::create("parent").unwrap();
        for (path, text) in [
            (crate::runs::DOCUMENT_TEXT_PATH, text.as_str()),
            ("report.json", r#"{"paper_hash":"1234567890abcdef"}"#),
        ] {
            parent.add_text(path, "Saved", "document", text).unwrap();
        }
        parent
            .finish(crate::runs::RunFinishMeta {
                status: "done".into(),
                input_mode: "document".into(),
                input_path: "paper.tex".into(),
                ..Default::default()
            })
            .unwrap();
        let plan = |approved: bool| {
            let mut plan = RerunPlan::fixture();
            plan.settings.max_saved_runs = 0;
            plan.settings.max_saved_run_bytes = 0;
            plan.workflow.document.name = "Pangram Check".into();
            let config = &mut plan.workflow.document.config;
            *config = crate::pipeline_config::stock_builtin("pangram-check");
            if approved {
                crate::pangram::approve(
                    config,
                    &crate::pangram::Approval {
                        approval: "0123456789abcdef0123456789abcdef".into(),
                        max_words: 500,
                        appendices: false,
                    },
                )
                .unwrap();
            }
            plan
        };
        let bus: crate::emit::EventBus = std::sync::Arc::new(crate::emit::NullEvents);
        let run = |parent: String, plan: RerunPlan| {
            let bus = bus.clone();
            async move {
                let run = crate::run_scope::ActiveScope::begin("pangram-review");
                crate::run_scope::scoped(
                    run.scope().clone(),
                    Box::pin(rerun_run_inner(
                        &bus,
                        &parent,
                        None,
                        false,
                        Default::default(),
                        plan,
                    )),
                )
                .await
            }
        };
        let stand = Stand::with(vec![accepted(), result(&sent_text())]).await;
        crate::pangram::TEST_API
            .scope(stand.api.clone(), async {
                // Without a price nobody saw, it never starts.
                let refused = run("parent".into(), plan(false)).await.unwrap_err();
                assert!(refused.contains("New review"), "{refused}");
                // Without an account it says where to connect one.
                let unconnected = run("parent".into(), plan(true)).await.unwrap();
                assert_ne!(unconnected["status"], "done");
                assert_eq!(stand.sent(), 0);

                crate::pangram::save_test_key();
                let first = run("parent".into(), plan(true)).await.unwrap();
                assert_eq!(first["status"], "done");
                let id = first["run_id"].as_str().unwrap().to_string();
                let report = load_run_report(&id).unwrap();
                let labels = report.products.pangram.as_ref().unwrap();
                assert_eq!(labels.generated, 0.25);
                assert_eq!(labels.paragraphs[1].pieces[0].segment, Some(1));
                let markdown = read_run_file(&id, "report.md").unwrap();
                assert!(markdown.starts_with("# Pangram Check"), "{markdown}");
                assert!(!markdown.contains("**LLM**"), "{markdown}");
                assert_eq!(stand.sent(), 1);

                let again = run(id, plan(true)).await.unwrap();
                assert_eq!(again["status"], "done");
                let repeated = load_run_report(again["run_id"].as_str().unwrap()).unwrap();
                assert_eq!(repeated.products.pangram.as_ref(), Some(labels));
                assert_eq!(stand.sent(), 1);
            })
            .await;
        // The key is nowhere in what the reviews saved.
        for entry in std::fs::read_dir(home.join(".pipeline/runs")).unwrap() {
            for file in ["report.json", "manifest.json", "logs/run.log"] {
                let saved = std::fs::read_to_string(entry.as_ref().unwrap().path().join(file));
                assert!(!saved.unwrap_or_default().contains("pk-test"));
            }
        }
        std::fs::write(home.join("verified"), "").unwrap();
    }

    #[test]
    fn plan_lists_every_stage_a_resumed_run_reuses_or_has_yet_to_reach() {
        let stages = RerunPlan::fixture().stages();
        let kinds = stages
            .iter()
            .map(|stage| stage.kind.as_str())
            .collect::<Vec<_>>();
        assert_eq!(kinds[..2], ["extracting", "orienting"]);
        assert_eq!(kinds.last(), Some(&"done"));
        assert!(kinds.len() > 3, "{kinds:?}");
    }

    #[test]
    fn approved_plan_rejects_design_edits_and_active_profile_switches() {
        let mut plan = RerunPlan::fixture();
        let approved = plan.fingerprint().unwrap();
        plan.verify(Some(&approved)).unwrap();
        plan.settings.active_profile = "b".into();
        assert!(plan.verify(Some(&approved)).is_err());
        let mut edited = RerunPlan::fixture();
        edited.workflow.document.fingerprint = "edited".into();
        assert!(edited.verify(Some(&approved)).is_err());
    }
}
