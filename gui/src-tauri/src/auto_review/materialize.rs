//! Host-only workflow skeleton construction and selected-role materialization.
use super::assets::{CORE_CONSISTENCY, CORE_CONTRIBUTION, CORE_EXPOSITION, SYNTHESIS, VALIDATE};
use super::catalog::{GENRES, METHODS, RESEARCH_ARTICLE_GENRE, SUBJECTS};
use super::prompts::{method_prompt, subject_prompt, with_document_genre, with_routing_context};
use super::schemas::specialist_schema;
use super::selection::validate_review_plan;
use super::AUTO_REVIEW_CONTRACT;
use crate::pipeline_config::{
    ArtifactSelector, Phase, PipelineConfig, StepArtifactPart, StepConfig,
};

fn base_step(id: &str, label: &str, prompt: String, tools: &[&str]) -> StepConfig {
    StepConfig {
        id: id.to_string(),
        label: label.to_string(),
        prompt,
        enabled: true,
        phase: Phase::Parallel,
        tools: tools.iter().map(|tool| (*tool).to_string()).collect(),
        agents: Vec::new(),
        ..Default::default()
    }
}

/// Slide Review and earlier saved designs use the original category-based steps.
pub fn steps() -> Vec<StepConfig> {
    let mut steps = vec![
        base_step(
            "auto_contribution",
            "Contribution & Literature",
            CORE_CONTRIBUTION.to_string(),
            &["WebSearch"],
        ),
        base_step(
            "auto_consistency",
            "Claims & Consistency",
            CORE_CONSISTENCY.to_string(),
            &["WebSearch"],
        ),
        base_step(
            "auto_exposition",
            "Exposition & Architecture",
            CORE_EXPOSITION.to_string(),
            &["WebSearch"],
        ),
    ];
    for step in &mut steps {
        step.output_schema = Some(specialist_schema());
    }
    // Both terminal steps reference the live canonical findings contract
    // (`structured::SCHEMA_REFERENCE_KEY`), so saved profiles stay compact and
    // pick up host contract improvements without a migration.
    let mut synthesis = base_step(
        "auto_synthesis",
        "Consolidate Feedback",
        SYNTHESIS.to_string(),
        &["WebSearch"],
    );
    synthesis.phase = Phase::Sequential;
    synthesis.output_schema = Some(serde_json::json!({
        "type": "object",
        crate::pipeline::structured::SCHEMA_REFERENCE_KEY: "findings-v2",
        crate::pipeline::structured::FINDINGS_TAXONOMY_KEY: crate::findings::CATEGORIES,
    }));
    steps.push(synthesis);
    let mut validate = base_step(
        "auto_validate",
        "Validate Feedback",
        VALIDATE.to_string(),
        &["WebSearch"],
    );
    validate.phase = Phase::Sequential;
    // Validation filters and repairs the consolidated product; the host
    // enforces that every surviving finding keeps its exact input id and
    // relative order (see `structured::PRESERVE_FINDINGS_KEY`).
    validate.output_schema = Some(serde_json::json!({
        "type": "object",
        crate::pipeline::structured::SCHEMA_REFERENCE_KEY: "findings-v2-validation",
        crate::pipeline::structured::FINDINGS_TAXONOMY_KEY: crate::findings::CATEGORIES,
        crate::pipeline::structured::PRESERVE_FINDINGS_KEY: "auto_synthesis",
    }));
    steps.push(validate);
    steps
}

fn paper_reader(id: &str, label: &str, prompt: &str, mode: &str, tools: &[&str]) -> StepConfig {
    use crate::findings::review;
    use crate::pipeline::structured::SCHEMA_REFERENCE_KEY;
    let mut step = base_step(id, label, prompt.into(), tools);
    step.output_schema = Some(serde_json::json!({
        "type": "object", SCHEMA_REFERENCE_KEY: review::COMMENTS, review::MODE: mode
    }));
    step
}

pub fn paper_steps() -> Vec<StepConfig> {
    use crate::findings::review;
    let [mut check, rank] = paper_editors();
    check.output_schema.as_mut().unwrap()[review::MODE] = serde_json::json!("selective");
    vec![
        // Specialists inherit the first reader's compact context and tool access.
        paper_reader(
            "auto_consistency",
            "Claims & Consistency",
            include_str!("../../prompts/auto_review/core/claims_exposition.md"),
            "compact",
            &[],
        ),
        paper_reader(
            "independent_read",
            "Independent Challenge",
            include_str!("../../prompts/auto_review/challenge.md"),
            "challenge",
            &[],
        ),
        paper_reader(
            "auto_contribution",
            "Contribution & Literature",
            include_str!("../../prompts/auto_review/source_evidence.md"),
            "sources",
            &["WebSearch"],
        ),
        check,
        rank,
    ]
}

// Earlier stock design. Keep its serialized shape for backup recognition.
pub(crate) fn grouped_paper_steps() -> Vec<StepConfig> {
    let mut steps = steps();
    steps.retain(|step| step.phase == Phase::Parallel);
    steps.extend(paper_editors());
    steps
}

fn paper_editors() -> [StepConfig; 2] {
    use crate::findings::review;
    use crate::pipeline::structured::SCHEMA_REFERENCE_KEY;
    let mut check = base_step(
        "auto_synthesis",
        "Check Related Comments",
        include_str!("../../prompts/auto_review/check_comments.md").into(),
        &["WebSearch"],
    );
    check.phase = Phase::Sequential;
    check.output_schema = Some(serde_json::json!({
        "type": "object", SCHEMA_REFERENCE_KEY: review::CHECK, review::SIZE: 14
    }));
    let mut rank = base_step(
        "auto_validate",
        "Rank Findings",
        include_str!("../../prompts/auto_review/rank_findings.md").into(),
        &[],
    );
    rank.phase = Phase::Sequential;
    rank.output_schema = Some(serde_json::json!({
        "type": "object", SCHEMA_REFERENCE_KEY: review::RANK
    }));
    [check, rank]
}

/// Recognize unedited stock copies in backups without replacing user designs.
pub(crate) fn legacy_paper_steps() -> Vec<StepConfig> {
    let mut steps = steps();
    for step in &mut steps {
        let validation = match step.id.as_str() {
            "auto_synthesis" => false,
            "auto_validate" => true,
            _ => continue,
        };
        step.prompt = if validation {
            include_str!("../../prompts/auto_review/paper_validate.md")
        } else {
            include_str!("../../prompts/auto_review/paper_synthesis.md")
        }
        .to_owned();
        step.output_schema = Some(crate::findings::paper::schema(validation));
    }
    steps
}

/// Quick keeps the Full workflow's consistency, exposition, consolidation,
/// and validation passes while omitting the contribution/literature pass.
pub fn quick_steps() -> Vec<StepConfig> {
    steps()
        .into_iter()
        .filter(|step| step.id != "auto_contribution")
        .collect()
}

fn current_specialist_step(id: &str) -> Option<StepConfig> {
    let mut step = if let Some(specialist) = SUBJECTS.iter().find(|specialist| specialist.id == id)
    {
        base_step(
            specialist.id,
            specialist.label,
            subject_prompt(specialist),
            &["WebSearch"],
        )
    } else {
        let specialist = METHODS.iter().find(|specialist| specialist.id == id)?;
        base_step(
            specialist.id,
            specialist.label,
            method_prompt(specialist),
            &["WebSearch"],
        )
    };
    step.output_schema = Some(specialist_schema());
    Some(step)
}

/// Return an owned copy of a current adaptive-review specialist for manual
/// insertion in an editable workflow. The caller receives no reference back
/// to the host-owned catalog, so later edits cannot mutate suite defaults.
pub fn copyable_specialist_step(id: &str) -> Option<StepConfig> {
    current_specialist_step(id)
}

fn specialist_step(id: &str) -> Option<StepConfig> {
    current_specialist_step(id)
}

pub(crate) fn uses_auto_review_contract(config: &PipelineConfig) -> bool {
    config
        .orientation_schema
        .as_ref()
        .and_then(|schema| schema.get("x-pipeline-contract"))
        .and_then(serde_json::Value::as_str)
        == Some(AUTO_REVIEW_CONTRACT)
}

/// The core reviewer whose artifact access and model choices specialists inherit.
pub(crate) fn specialist_donor(config: &PipelineConfig) -> Option<&StepConfig> {
    config
        .steps
        .iter()
        .find(|step| step.enabled && step.phase == Phase::Parallel && step.kind.is_model())
}

/// The models this run's specialists use, as a copy of their donor step: the
/// review's own specialist choice when it made one, else the donor's.
pub(crate) fn specialist_policy(
    config: &PipelineConfig,
    settings: &crate::settings::Settings,
) -> Option<StepConfig> {
    let mut step = specialist_donor(config)?.clone();
    if let Some(models) = &settings.specialist_models {
        set_models(&mut step, models);
    }
    Some(step)
}

fn set_models(step: &mut StepConfig, models: &crate::settings::StepModels) {
    step.model.clear();
    step.effort.clear();
    step.agents = models.agents.clone();
    step.model_overrides = models.model_overrides.clone();
    step.effort_overrides = models.effort_overrides.clone();
}

/// Gives the specialists `materialize_config` added to `materialized` the
/// models this review chose for them. The workflow's own steps keep theirs.
pub(crate) fn apply_specialist_models(
    materialized: &mut PipelineConfig,
    workflow: &PipelineConfig,
    settings: &crate::settings::Settings,
) {
    let Some(models) = &settings.specialist_models else {
        return;
    };
    for step in &mut materialized.steps {
        if !workflow.steps.iter().any(|saved| saved.id == step.id) {
            set_models(step, models);
        }
    }
}

/// The error for a saved step that has the ID of a catalog specialist, which
/// would collide with that specialist whenever the router selects it.
fn reserved_step_id_error(step: &StepConfig, specialist: &str) -> String {
    format!(
        "The workflow step \"{}\" has the ID '{}', which Auto Review uses for its \
         \"{specialist}\" specialist. Remove this step and add it again under a different \
         name, then start the review again.",
        step.label, step.id
    )
}

/// Cheap structural preflight for auto-contract configs, run before the
/// orientation call: materialization needs one enabled Parallel core step as
/// the artifact/agent donor for specialists, and no saved step may use a
/// specialist's ID. Discovering either only after a full orientation call
/// wastes the call.
pub fn validate_auto_review_preflight(config: &PipelineConfig) -> Result<(), String> {
    if !uses_auto_review_contract(config) {
        return Ok(());
    }
    if let Some((step, specialist)) = config
        .steps
        .iter()
        .find_map(|step| super::catalog::label_for(&step.id).map(|label| (step, label)))
    {
        return Err(reserved_step_id_error(step, specialist));
    }
    if specialist_donor(config).is_some() {
        Ok(())
    } else {
        Err(
            "Auto Review needs at least one enabled parallel core step (it defines the \
             specialists' artifact access). Enable one of the core reviews in the workflow \
             editor before running."
                .to_string(),
        )
    }
}

/// Expand an Automatic Paper Review skeleton into one run-specific workflow
/// after the combined orientation/classification call has returned. The model
/// supplies IDs only; every executable property comes from the host-owned
/// catalog.
pub fn materialize_config(
    config: &PipelineConfig,
    orientation: &serde_json::Value,
) -> Result<PipelineConfig, String> {
    if !uses_auto_review_contract(config) {
        return Ok(config.clone());
    }
    let plan = orientation
        .get("review_plan")
        .and_then(serde_json::Value::as_object)
        .ok_or_else(|| "Auto-review orientation is missing review_plan".to_string())?;
    // The plan itself must be valid, but the configured exact agent count is
    // an orientation-time constraint. A saved plan remains resumable after
    // the user changes that setting.
    validate_review_plan(orientation)?;
    let selected_ids = plan
        .get("subject_specialist_ids")
        .and_then(serde_json::Value::as_array)
        .into_iter()
        .flatten()
        .chain(
            plan.get("method_specialist_ids")
                .and_then(serde_json::Value::as_array)
                .into_iter()
                .flatten(),
        )
        .filter_map(serde_json::Value::as_str)
        .collect::<Vec<_>>();
    // The validated per-selection reasons are foregrounded in each
    // materialized prompt so the specialist starts from the claim that
    // triggered its selection.
    let selection_reasons = plan
        .get("selection_notes")
        .and_then(serde_json::Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|note| {
            let id = note.get("id").and_then(serde_json::Value::as_str)?;
            let reason = note.get("reason").and_then(serde_json::Value::as_str)?;
            let references = note
                .get("references")
                .and_then(serde_json::Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(serde_json::Value::as_str)
                .take(3)
                .collect::<Vec<_>>();
            let reason = if references.is_empty() {
                reason.to_string()
            } else {
                format!("Document references: {}. {reason}", references.join(", "))
            };
            Some((id, reason))
        })
        .collect::<std::collections::HashMap<_, _>>();

    let mut materialized = config.clone();
    // Preflight rejects these before orientation; a saved orientation reused
    // by a rerun is checked again here.
    if let Some(step) = materialized
        .steps
        .iter()
        .find(|step| selected_ids.contains(&step.id.as_str()))
    {
        let specialist = super::catalog::label_for(&step.id).unwrap_or(&step.id);
        return Err(reserved_step_id_error(step, specialist));
    }

    let donor = specialist_donor(config).ok_or_else(|| {
        "Auto Review needs at least one enabled parallel core step to define specialist artifact access"
            .to_string()
    })?;
    let core_ids = materialized
        .steps
        .iter()
        .filter(|step| step.enabled && step.phase == Phase::Parallel && step.kind.is_model())
        .map(|step| step.id.clone())
        .collect::<Vec<_>>();
    let mut selected_steps = Vec::with_capacity(selected_ids.len());
    for id in &selected_ids {
        let mut step = specialist_step(id)
            .ok_or_else(|| format!("Auto-review selected unknown specialist '{id}'"))?;
        if let Some(reason) = selection_reasons.get(*id) {
            step.prompt = with_routing_context(&step.prompt, reason);
        }
        step.context = donor.context.clone();
        if crate::findings::review::mode(donor) == Some("compact") {
            step.output_schema = donor.output_schema.clone();
        }
        // The catalog describes possible tools; the editable donor authorizes them.
        step.tools.retain(|tool| donor.tools.contains(tool));
        // Specialists mirror the core reviewers' agent/model configuration, so
        // an explicit per-step multi-agent selection in the saved profile (or
        // the one-run Parallel override, which rewrites every Parallel step)
        // reaches the adaptive steps too. Empty lists still materialize from
        // the role-level Settings defaults afterwards.
        step.agents = donor.agents.clone();
        step.model = donor.model.clone();
        step.effort = donor.effort.clone();
        step.model_overrides = donor.model_overrides.clone();
        step.effort_overrides = donor.effort_overrides.clone();
        selected_steps.push(step);
    }

    let insertion = materialized
        .steps
        .iter()
        .position(|step| step.phase == Phase::Sequential)
        .unwrap_or(materialized.steps.len());
    materialized
        .steps
        .splice(insertion..insertion, selected_steps);

    use crate::findings::review;
    if materialized
        .steps
        .iter()
        .any(|s| review::stage(s) == Some(review::CHECK))
    {
        for step in &mut materialized.steps {
            if review::stage(step) == Some(review::CHECK) {
                if step.dependency_policy.required.is_empty()
                    && step.dependency_policy.quorum.is_empty()
                {
                    step.dependency_policy.required = review::reports(step)
                        .filter(|id| core_ids.iter().any(|core| core == id))
                        .map(str::to_string)
                        .collect();
                }
                for id in &selected_ids {
                    step.context.include.push(ArtifactSelector::Step {
                        step: id.to_string(),
                        parts: vec![StepArtifactPart::Report],
                        glob: String::new(),
                    });
                    step.dependency_policy.quorum.push(id.to_string());
                }
                step.dependency_policy.minimum_successes += selected_ids.len().min(2) as u32;
            }
        }
    } else {
        let synthesis = materialized
            .steps
            .iter_mut()
            .find(|step| step.id == "auto_synthesis")
            .ok_or_else(|| "Auto Review needs the 'auto_synthesis' step".to_string())?;
        synthesis.dependency_policy.required = core_ids;
        synthesis.dependency_policy.quorum =
            selected_ids.iter().map(|id| (*id).to_string()).collect();
        synthesis.dependency_policy.minimum_successes =
            std::cmp::min(2, synthesis.dependency_policy.quorum.len()) as u32;
        for id in &selected_ids {
            synthesis.context.include.push(ArtifactSelector::Step {
                step: (*id).to_string(),
                parts: vec![StepArtifactPart::Report],
                glob: String::new(),
            });
        }
        let validate = materialized
            .steps
            .iter_mut()
            .find(|step| step.id == "auto_validate")
            .ok_or_else(|| "Auto Review needs the 'auto_validate' step".to_string())?;
        validate.dependency_policy.required = vec!["auto_synthesis".to_string()];
    }

    // A validated non-article genre classification becomes shared context:
    // the host-owned genre paragraph is injected into every enabled step —
    // core reviewers, specialists, consolidation, and validation alike — so
    // the whole panel judges the manuscript as what it claims to be. Plans
    if let Some(genre_id) = plan
        .get("genre")
        .and_then(serde_json::Value::as_str)
        .filter(|id| *id != RESEARCH_ARTICLE_GENRE)
    {
        let genre = GENRES
            .iter()
            .find(|genre| genre.id == genre_id)
            .ok_or_else(|| format!("Auto-review orientation names unknown genre '{genre_id}'"))?;
        // A Pipeline check makes no model call, so it has no prompt to extend.
        for step in materialized
            .steps
            .iter_mut()
            .filter(|step| step.enabled && step.kind.is_model())
        {
            step.prompt = with_document_genre(&step.prompt, genre);
        }
    }
    Ok(materialized)
}
