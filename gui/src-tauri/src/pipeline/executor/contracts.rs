//! Named immutable run inputs. No scheduling or provider state.
use super::artifact_context::ArtifactRuntime;
use super::checkpoints::OutputBudget;
use crate::models::StepOutput;
use crate::pipeline::context_cache::PreparedContextPool;
use crate::pipeline_config::PipelineConfig;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use tokio::sync::Semaphore;

/// Immutable inputs for one execution, shared by fresh runs and Resume.
pub struct ExecutionRequest<'a> {
    pub app: &'a crate::emit::EventBus,
    pub config: &'a PipelineConfig,
    pub variables: &'a std::collections::HashMap<String, String>,
    pub extra_inputs: &'a std::collections::HashMap<String, String>,
    pub extra_input_sources: &'a std::collections::HashMap<String, String>,
    pub preloaded: &'a std::collections::HashMap<String, Vec<StepOutput>>,
    pub write_dir: Option<&'a str>,
    pub settings: &'a crate::settings::Settings,
    pub author_note: Option<&'a str>,
    pub sources: ExecutionSources<'a>,
}
pub struct ExecutionSources<'a> {
    pub orientation_path: &'a str,
    pub orientation_value: &'a serde_json::Value,
    pub paper_text_path: &'a str,
    pub document_bundle_path: &'a str,
    pub source_path: &'a str,
    pub paper_type: &'a str,
    pub survey_hint: &'a str,
}

/// What every step of one run works from. Steps run on tasks and blocking
/// threads of their own, so it is owned, and shared rather than copied.
pub(super) struct RunInputs {
    pub(super) app: crate::emit::EventBus,
    pub(super) settings: crate::settings::Settings,
    pub(super) author_note: Option<String>,
    pub(super) orientation_path: String,
    pub(super) orientation_value: serde_json::Value,
    pub(super) paper_text_path: String,
    pub(super) document_bundle_path: String,
    pub(super) source_path: String,
    pub(super) paper_type: String,
    pub(super) survey_hint: String,
    /// Wraps the prompt of every parallel step.
    pub(super) context_template: String,
    pub(super) variables: HashMap<String, String>,
    pub(super) extra_inputs: HashMap<String, String>,
    pub(super) extra_input_sources: HashMap<String, String>,
    pub(super) write_dir: Option<String>,
    pub(super) context_cache_enabled: bool,
    pub(super) context_pool: PreparedContextPool,
    /// Steps whose structured report renders back to a readable referee
    /// report when it enters a sequential step's prompt.
    pub(super) specialist_steps: HashSet<String>,
    /// A permit for each model call a wave, or the merge after it, may have
    /// running at once.
    pub(super) workers: Arc<Semaphore>,
    pub(super) output_budget: OutputBudget,
}

impl RunInputs {
    pub(super) fn new(request: &ExecutionRequest<'_>) -> Self {
        let ExecutionRequest {
            app,
            config,
            variables,
            extra_inputs,
            extra_input_sources,
            write_dir,
            settings,
            author_note,
            sources,
            ..
        } = request;
        Self {
            app: (*app).clone(),
            settings: (*settings).clone(),
            author_note: author_note.map(str::to_string),
            orientation_path: sources.orientation_path.into(),
            orientation_value: sources.orientation_value.clone(),
            paper_text_path: sources.paper_text_path.into(),
            document_bundle_path: sources.document_bundle_path.into(),
            source_path: sources.source_path.into(),
            paper_type: sources.paper_type.into(),
            survey_hint: sources.survey_hint.into(),
            context_template: config.parallel_context_template.clone(),
            variables: (*variables).clone(),
            extra_inputs: (*extra_inputs).clone(),
            extra_input_sources: (*extra_input_sources).clone(),
            write_dir: write_dir.map(str::to_string),
            context_cache_enabled: config.context_cache.enabled,
            context_pool: PreparedContextPool::with_author_note(*author_note),
            specialist_steps: config
                .steps
                .iter()
                .filter(|step| {
                    step.output_schema
                        .as_ref()
                        .is_some_and(crate::auto_review::is_specialist_schema)
                })
                .map(|step| step.id.clone())
                .collect(),
            workers: Arc::new(Semaphore::new(settings.max_workers.max(1) as usize)),
            output_budget: OutputBudget::default(),
        }
    }

    /// What a step may select from, given the outputs it can see.
    pub(super) fn artifacts<'a>(
        &'a self,
        outputs: &'a Arc<Vec<StepOutput>>,
    ) -> ArtifactRuntime<'a> {
        ArtifactRuntime {
            orientation_path: &self.orientation_path,
            paper_text_path: &self.paper_text_path,
            document_bundle_path: &self.document_bundle_path,
            source_path: &self.source_path,
            extra_inputs: &self.extra_inputs,
            extra_input_sources: &self.extra_input_sources,
            outputs,
            run_artifact_dir: self.write_dir.as_deref(),
            context_pool: &self.context_pool,
        }
    }
}
