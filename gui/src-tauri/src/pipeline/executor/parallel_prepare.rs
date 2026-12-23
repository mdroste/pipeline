//! Owned wave inputs and blocking preparation, admitted by the provider semaphore.
use super::artifact_context::{
    prepare_selected_shared_context, resolve_artifact_context, ArtifactRuntime,
    ResolvedArtifactContext,
};
use super::outputs::effective_output_schema;
use super::paths::step_write_dir;
use super::prompts::{
    append_evidence_retrieval_guidance, append_shared_context_note,
    build_parallel_prompt_with_context, output_format_block, tools_with_write, SHARED_SURVEY_HINT,
};
use super::units::Unit;
use crate::models::StepOutput;
use crate::output::new_report_nonce;
use crate::pipeline::context_cache::{PreparedContext, PreparedContextPool};
use crate::pipeline_config::StepConfig;
use std::{collections::HashMap, sync::Arc};

pub(super) struct WaveInputs {
    pub orientation_path: String,
    pub orientation_value: serde_json::Value,
    pub paper_text_path: String,
    pub document_bundle_path: String,
    pub source_path: String,
    pub paper_type: String,
    pub survey_hint: String,
    pub context_template: String,
    pub variables: HashMap<String, String>,
    pub extra_inputs: HashMap<String, String>,
    pub extra_input_sources: HashMap<String, String>,
    pub prior_outputs: Arc<Vec<StepOutput>>,
    pub write_dir: Option<String>,
    pub context_cache_enabled: bool,
    pub shared_context_pool: PreparedContextPool,
    /// By step, how many of the wave's calls start from the same material.
    pub readers: HashMap<String, usize>,
}

/// Counts, for each step, the calls of its wave that open the same way: the
/// same selected material, instructions, tools, models and response schema.
/// Fan-out steps make several such calls themselves.
pub(super) fn count_readers(steps: &[&StepConfig]) -> HashMap<String, usize> {
    let opening = |step: &StepConfig| {
        serde_json::json!([
            step.context,
            crate::findings::review::mode(step) == Some("sources"),
            step.system_prompt,
            step.tools,
            step.agents,
            step.model,
            step.model_overrides,
            step.effort,
            step.effort_overrides,
            effective_output_schema(step).ok().flatten()
        ])
    };
    let openings: Vec<_> = steps.iter().map(|step| opening(step)).collect();
    steps
        .iter()
        .zip(&openings)
        .map(|(step, mine)| {
            let readers = steps
                .iter()
                .zip(&openings)
                .filter(|(_, other)| *other == mine)
                .map(|(step, _)| 1 + usize::from(step.for_each.is_some()))
                .sum();
            (step.id.clone(), readers)
        })
        .collect()
}

pub(super) struct PreparedUnit {
    pub output_schema: Option<serde_json::Value>,
    pub resolved: ResolvedArtifactContext,
    pub shared_context: Option<Arc<PreparedContext>>,
    pub task_write_dir: Option<String>,
    pub tools: Vec<String>,
    pub report_nonce: String,
    pub prompt: String,
}

impl WaveInputs {
    pub fn prepare(
        &self,
        step: &StepConfig,
        unit: &Unit,
        step_key: &str,
        app: &crate::emit::EventBus,
    ) -> Result<PreparedUnit, String> {
        let Self {
            orientation_path,
            orientation_value,
            paper_text_path,
            document_bundle_path,
            source_path,
            paper_type,
            survey_hint,
            context_template,
            variables,
            extra_inputs,
            extra_input_sources,
            prior_outputs,
            write_dir,
            context_cache_enabled,
            shared_context_pool,
            readers,
        } = self;
        let write_dir = write_dir.as_deref();
        let context_cache_enabled = *context_cache_enabled;
        let output_schema = effective_output_schema(step)?;
        let mut resolved = resolve_artifact_context(
            step,
            ArtifactRuntime {
                orientation_path,
                paper_text_path,
                document_bundle_path,
                source_path,
                extra_inputs,
                extra_input_sources,
                outputs: prior_outputs,
                run_artifact_dir: write_dir,
                context_pool: shared_context_pool,
            },
        )?;
        resolved.log_warnings(app);
        // File fan-out stages the matched file into the artifact view and
        // binds its path; artifact fan-out binds the element text itself.
        let item_path = match unit.item.as_deref() {
            Some(item) => resolved.stage_current_item(item)?,
            None => unit.inline_item.clone().unwrap_or_default(),
        };
        let shared_context = prepare_selected_shared_context(
            app,
            context_cache_enabled,
            step,
            &mut resolved,
            orientation_value,
            shared_context_pool,
        );
        if let Some(shared) = &shared_context {
            // A step without a schema still answers in the text one.
            let text_schema = output_schema
                .is_none()
                .then(crate::output::text_artifact_schema);
            shared.expect_readers(
                output_schema.as_ref().or(text_schema.as_ref()),
                readers.get(&step.id).copied().unwrap_or(1),
            );
        }
        let task_write_dir = step_write_dir(write_dir, step_key)?;
        // A step that gets its item's text and selects nothing has nothing to
        // open, and shouldn't be told to look.
        let reads = unit.item.is_some() || !step.context.include.is_empty();
        let tools = tools_with_write(
            &step.tools,
            reads && !resolved.read_dirs.is_empty(),
            resolved.has_visuals,
            task_write_dir.as_deref(),
        );
        let report_nonce = new_report_nonce()?;
        let output_format = output_format_block(
            task_write_dir.as_deref(),
            &report_nonce,
            output_schema.as_ref(),
        );
        let mut prompt = build_parallel_prompt_with_context(
            step,
            if resolved.includes_survey {
                paper_type
            } else {
                ""
            },
            &resolved.orientation_path,
            match (resolved.includes_survey, &shared_context) {
                (false, _) => "",
                (true, Some(_)) => SHARED_SURVEY_HINT,
                (true, None) => survey_hint,
            },
            &resolved.paper_text_path,
            &resolved.document_bundle_path,
            &resolved.source_path,
            context_template,
            &output_format,
            resolved.artifact_root.as_deref(),
            variables,
            &resolved.extra_inputs,
            &item_path,
        )?;
        crate::safety::push_str_limited(
            &mut prompt,
            &format!("\n\n{}", resolved.manifest),
            crate::safety::MAX_EXPANDED_PROMPT_BYTES,
            "Parallel artifact context",
        )?;
        // Research deliberately receives only selected passages, so do not
        // claim the entire extraction is present in its shared context.
        let prompt = match shared_context
            .as_ref()
            .filter(|_| crate::findings::review::mode(step) != Some("sources"))
        {
            Some(shared) => append_shared_context_note(
                prompt,
                resolved.includes_primary_text,
                resolved.includes_survey,
                shared.compact(),
            )?,
            None => prompt,
        };
        let prompt = append_evidence_retrieval_guidance(prompt, &tools)?;
        Ok(PreparedUnit {
            output_schema,
            resolved,
            shared_context,
            task_write_dir,
            tools,
            report_nonce,
            prompt,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The reviewers of a real Paper Review, with the specialists a plan adds.
    #[test]
    fn a_paper_reviews_readers_and_specialists_open_the_same_way() {
        let mut config = crate::pipeline_config::workflow_template().unwrap().config;
        config.steps = crate::auto_review::paper_steps();
        config.orientation_schema = Some(crate::auto_review::orientation_schema());
        let plan = serde_json::json!({
            "metadata": {"title": "A paper", "authors": [], "date": "", "paper_type": "mixed",
                "page_count": 0, "has_appendix": true, "has_online_appendix": false},
            "review_plan": {
                "primary_domain": "economics", "subject": "public finance",
                "paper_forms": ["causal_empirical"], "methods": ["panel"],
                "subject_specialist_ids": ["subject_economics_public_finance"],
                "method_specialist_ids": ["difference_in_differences", "economic_model_logic"],
                "genre": "research_article",
                "selection_notes": [
                    {"id": "subject_economics_public_finance", "reason": "Tax incidence."},
                    {"id": "difference_in_differences", "reason": "The main design."},
                    {"id": "economic_model_logic", "reason": "The model."}
                ],
                "routing_uncertainty": []
            },
            "sections": [], "formal_results": [], "tables_figures": [], "notation": [],
            "stated_contribution": "A contribution.", "key_references": [],
            "extraction_quality_notes": []
        });
        let config = crate::auto_review::materialize_config(&config, &plan).unwrap();
        let wave: Vec<_> = config
            .steps
            .iter()
            .filter(|step| step.phase == crate::pipeline_config::Phase::Parallel)
            .collect();
        let readers = count_readers(&wave);
        for step in [
            "auto_consistency",
            "subject_economics_public_finance",
            "difference_in_differences",
            "economic_model_logic",
        ] {
            assert_eq!(readers[step], 4, "{step}: {readers:?}");
        }
        // One answers in a schema of its own, the other starts from excerpts.
        assert_eq!(readers["independent_read"], 1);
        assert_eq!(readers["auto_contribution"], 1);
    }

    #[test]
    fn a_step_that_repeats_over_items_shares_with_itself() {
        let step = |id: &str| StepConfig {
            id: id.into(),
            ..Default::default()
        };
        let mut repeated = step("repeated");
        repeated.for_each =
            Some(serde_json::from_value(serde_json::json!({"glob":"*.md"})).unwrap());
        let mut other_model = step("other_model");
        other_model.model = "different".into();
        repeated.prompt = "Its own task".into();
        let readers = count_readers(&[&repeated, &other_model]);
        assert_eq!((readers["repeated"], readers["other_model"]), (2, 1));
    }
}
