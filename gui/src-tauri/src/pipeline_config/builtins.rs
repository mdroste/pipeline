//! The workflows that ship with the app, and how a stock copy receives newer text
//! without touching what a researcher changed.

use super::{
    declaude_profile, first_declaude_profile, profiles_dir, prompts, read_profile_file,
    restore_profile_bytes, second_declaude_profile, third_declaude_profile, AnalyzerSpec,
    ArtifactSelector, ExtractionConfig, MergeConfig, Phase, PipelineConfig, PrimaryArtifactPart,
    ProfileData, ProfileSummary, StepArtifactPart, StepConfig, StepContext, StepKind, DECLAUDE_ID,
};
use std::path::Path;

impl Default for MergeConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            prompt: prompts::load_prompt("merge").unwrap_or_default(),
            agents: vec![],
        }
    }
}

pub(super) fn default_steps() -> Vec<StepConfig> {
    let mut validate = prompt_step(
        "validate_feedback",
        "Validate Feedback",
        Phase::Sequential,
        &[],
        "validate_feedback",
    );
    validate.enabled = false;
    configure_artifact_flow(
        vec![
            prompt_step(
                "contribution",
                "Contribution",
                Phase::Parallel,
                &["WebSearch"],
                "contribution",
            ),
            prompt_step(
                "technical",
                "Technical Correctness",
                Phase::Parallel,
                &[],
                "technical",
            ),
            prompt_step(
                "empirical",
                "Empirical Strategy",
                Phase::Parallel,
                &[],
                "empirical",
            ),
            prompt_step(
                "consistency",
                "Internal Consistency",
                Phase::Parallel,
                &[],
                "consistency",
            ),
            prompt_step(
                "exposition",
                "Exposition & Framing",
                Phase::Parallel,
                &[],
                "exposition",
            ),
            prompt_step(
                "editor_synthesis",
                "Consolidate Issues",
                Phase::Sequential,
                &[],
                "editor_synthesis",
            ),
            validate,
        ],
        "document",
        &["validate_feedback"],
    )
}

/// Stock Paper Review (Full) profile.
///
/// Retired from the built-in catalog (Automatic Paper Review covers papers), but
/// retained because the v7 shared-context migration fingerprints prior stock
/// variants byte-for-byte. Its step prompts remain shipped defaults.
pub(super) fn full_review_profile(validate_enabled: bool) -> ProfileData {
    let mut steps = default_steps();
    if let Some(step) = steps.iter_mut().find(|step| step.id == "validate_feedback") {
        step.enabled = validate_enabled;
    }
    let mut profile = ProfileData::new("Paper Review (Full)", steps, MergeConfig::default());
    profile.context_cache.enabled = true;
    profile
}

fn adaptive_review_profile(
    name: &str,
    steps: Vec<StepConfig>,
    orientation_prompt: String,
    orientation_schema: serde_json::Value,
) -> ProfileData {
    // The stock designs have two closing steps. Persist their edges as
    // ordinary selectors so copies can change either step or its inputs.
    let [.., collect, publish] = steps.as_slice() else {
        unreachable!("missing review steps")
    };
    let (collector, publisher) = (collect.id.clone(), publish.id.clone());
    let reader = if crate::findings::review::stage(collect) == Some(crate::findings::review::CHECK)
    {
        &collector
    } else {
        &publisher
    };
    let mut steps = configure_artifact_flow(steps, "document", &[reader]);
    steps
        .last_mut()
        .unwrap()
        .context
        .include
        .retain(|selector| match selector {
            ArtifactSelector::Step { step, .. } => step == &collector,
            _ => true,
        });
    let mut profile = ProfileData::new(name, steps, MergeConfig::default());
    profile.context_cache.enabled = true;
    profile.outputs.primary_step = publisher.clone();
    profile.outputs.findings_step = publisher;
    profile.orientation_prompt = orientation_prompt;
    profile.orientation_schema = Some(orientation_schema);
    profile
}

/// Paper Review adds the specialists selected during orientation to three
/// fixed reviewers. Checkers and the editor receive their reports in turn.
pub(super) fn auto_review_profile() -> ProfileData {
    let mut profile = adaptive_review_profile(
        "Paper Review",
        crate::auto_review::paper_steps(),
        crate::auto_review::orientation_prompt(),
        crate::auto_review::orientation_schema(),
    );
    // The checking step must see each model's original comments.
    profile.merge.enabled = false;
    profile
}

/// Faster adaptive paper review: two core reviewers, 1–2 subject specialists,
/// 1–2 method specialists, consolidation, and validation.
pub(super) fn quick_auto_review_profile() -> ProfileData {
    adaptive_review_profile(
        "Paper Review (Fast)",
        crate::auto_review::quick_steps(),
        crate::auto_review::orientation_prompt(),
        crate::auto_review::quick_orientation_schema(),
    )
}

/// Slide Review uses the original reviewers on PDF, PowerPoint, or Beamer decks. The
/// router is told the input is a deck, and the schema pins the slide-deck
/// genre, whose host-owned context is injected into every step at run time.
pub(super) fn slide_review_profile() -> ProfileData {
    adaptive_review_profile(
        "Slide Review",
        crate::auto_review::steps(),
        crate::auto_review::slide_orientation_prompt(),
        crate::auto_review::slide_orientation_schema(),
    )
}

/// The stock router prompt and orientation schema for an adaptive built-in.
/// Any other profile, including a custom copy, gets Paper Review's pair.
pub fn adaptive_orientation_defaults(profile_id: &str) -> (String, serde_json::Value) {
    use crate::auto_review as auto;
    match profile_id {
        PAPER_REVIEW_FAST_ID => (auto::orientation_prompt(), auto::quick_orientation_schema()),
        SLIDE_REVIEW_ID => (
            auto::slide_orientation_prompt(),
            auto::slide_orientation_schema(),
        ),
        _ => (auto::orientation_prompt(), auto::orientation_schema()),
    }
}

pub(super) fn defaults() -> PipelineConfig {
    auto_review_profile().into()
}

pub(crate) const PAPER_REVIEW_ID: &str = "auto-paper-review";
pub(crate) const PAPER_REVIEW_FAST_ID: &str = "auto-paper-review-fast";
pub(crate) const SLIDE_REVIEW_ID: &str = "slide-review";
pub(crate) const GRANT_REVIEW_ID: &str = "grant-review";
pub(crate) const PANGRAM_CHECK_ID: &str = "pangram-check";

/// The built-in workflows. They are read-only: they can't be saved,
/// renamed, or deleted, and every launch rewrites their files to the shipped
/// definition. A researcher changes one by duplicating it. One added here may
/// take the ID of a workflow a researcher has: `migrations/adoption.rs`.
pub(super) const BUILTIN_PROFILES: &[&str] = &[
    PAPER_REVIEW_ID,
    SLIDE_REVIEW_ID,
    GRANT_REVIEW_ID,
    DECLAUDE_ID,
    PANGRAM_CHECK_ID,
];

/// One step, which sends the text and keeps Pangram's answer. A PDF is read on
/// this computer, so the paper goes to Pangram and nobody else.
fn pangram_check_profile() -> ProfileData {
    let step = StepConfig {
        id: "pangram_check".into(),
        label: "Pangram Check".into(),
        kind: StepKind::Analyzer,
        analyzer: Some(AnalyzerSpec {
            id: crate::pangram::ANALYZER.into(),
            version: 1,
            options: serde_json::json!({ "network": true }),
        }),
        phase: Phase::Sequential,
        ..Default::default()
    };
    let mut profile = ProfileData::new("Pangram Check", vec![step], MergeConfig::default());
    profile.merge.enabled = false;
    profile.orientation_schema = None;
    profile.outputs.primary_step = "pangram_check".into();
    profile.extraction.method = "local".into();
    profile.extraction.input_mode = "document".into();
    profile
}

/// The shipped definition of a built-in, or `None` for any other ID.
pub(super) fn builtin_stock(id: &str) -> Option<ProfileData> {
    match id {
        PAPER_REVIEW_ID => Some(auto_review_profile()),
        SLIDE_REVIEW_ID => Some(slide_review_profile()),
        GRANT_REVIEW_ID => Some(grant_review_profile()),
        DECLAUDE_ID => Some(declaude_profile()),
        PANGRAM_CHECK_ID => Some(pangram_check_profile()),
        _ => None,
    }
}

/// Text built-ins shipped with before a rename that kept their ID, and the
/// text that replaced it. Declaude became Deslopify in its name, prompts, and
/// orientation schema; no migration rewrites a saved copy, so an untouched one
/// from 1.7.1 or earlier still says Declaude. The former text must not occur
/// in the current definition, or a stock copy would stop matching.
const FORMER_STOCK_TEXT: &[(&str, &str, &str)] = &[(DECLAUDE_ID, "Declaude", "Deslopify")];

/// `text` as built-in `id` ships it now.
fn with_current_text(id: &str, text: &str) -> String {
    let mut text = text.to_string();
    for &(former_id, former, current) in FORMER_STOCK_TEXT {
        if former_id == id {
            text = text.replace(former, current);
        }
    }
    text
}

/// Bring every string value of a saved built-in to its current text. Object
/// keys are field and property names, not shipped text, and stay as they are.
fn update_former_text(id: &str, value: &mut serde_json::Value) {
    match value {
        serde_json::Value::String(text) => *text = with_current_text(id, text),
        serde_json::Value::Array(items) => {
            for item in items {
                update_former_text(id, item);
            }
        }
        serde_json::Value::Object(fields) => {
            for field in fields.values_mut() {
                update_former_text(id, field);
            }
        }
        _ => {}
    }
}

/// Whether `name` is, or was, the shipped display name of built-in `id`.
fn is_stock_name(id: &str, name: &str, stock: &ProfileData) -> bool {
    with_current_text(id, name) == stock.name
}

/// Whether a saved copy of built-in `id` is its shipped definition, allowing
/// for text it shipped with before a rename.
pub(super) fn matches_stock(id: &str, profile: &ProfileData, stock: &ProfileData) -> bool {
    match (serde_json::to_value(profile), serde_json::to_value(stock)) {
        (Ok(mut saved), Ok(stock)) => {
            update_former_text(id, &mut saved);
            // A pre-refresh Paper Review in a backup or an installation
            // upgrading to read-only designs is still a shipped definition.
            saved == stock
                || (id == DECLAUDE_ID
                    && [
                        first_declaude_profile(),
                        second_declaude_profile(),
                        third_declaude_profile(),
                    ]
                    .into_iter()
                    .any(|former| serde_json::to_value(former).ok().as_ref() == Some(&saved)))
                || (id == PAPER_REVIEW_ID && {
                    let mut previous = adaptive_review_profile(
                        "Paper Review",
                        crate::auto_review::grouped_paper_steps(),
                        crate::auto_review::orientation_prompt(),
                        crate::auto_review::orientation_schema(),
                    );
                    previous.merge.enabled = false;
                    serde_json::to_value(previous).ok().as_ref() == Some(&saved)
                })
                || (id == PAPER_REVIEW_ID && {
                    let mut previous = adaptive_review_profile(
                        "Paper Review",
                        crate::auto_review::legacy_paper_steps(),
                        crate::auto_review::orientation_prompt(),
                        crate::auto_review::orientation_schema(),
                    );
                    previous.merge.enabled = false;
                    serde_json::to_value(previous).ok().as_ref() == Some(&saved)
                })
                || (id == PAPER_REVIEW_ID
                    && serde_json::to_value(adaptive_review_profile(
                        "Paper Review",
                        crate::auto_review::steps(),
                        crate::auto_review::orientation_prompt(),
                        crate::auto_review::orientation_schema(),
                    ))
                    .as_ref()
                    .ok()
                        == Some(&saved))
        }
        _ => false,
    }
}

/// A customized copy of built-in `id`, named so it can be told apart from the
/// built-in in every design list. A name the researcher chose is kept.
pub(super) fn customized_copy(
    id: &str,
    mut profile: ProfileData,
    stock: &ProfileData,
) -> ProfileData {
    if is_stock_name(id, &profile.name, stock) {
        profile.name = format!("{} (customized)", stock.name);
    }
    profile
}

/// The error for a change to a built-in, which only a copy can take.
pub(super) fn builtin_read_only_error(name: &str) -> String {
    format!("“{name}” is a built-in workflow and can't be changed. Duplicate it to make a copy you can edit.")
}

/// Rewrite every built-in file that differs from its shipped definition.
/// Built-ins can't be saved, so a difference is an older release's definition
/// (or a hand edit) and the shipped one replaces it.
pub(super) fn refresh_builtin_profiles(profiles: &Path) -> Result<(), String> {
    for id in BUILTIN_PROFILES {
        let Some(stock) = builtin_stock(id) else {
            continue;
        };
        let path = profiles.join(format!("{id}.json"));
        let current = read_profile_file(&path)
            .ok()
            .and_then(|content| serde_json::from_str::<serde_json::Value>(&content).ok());
        let shipped = serde_json::to_value(&stock).map_err(|e| format!("Serialize error: {e}"))?;
        if current.as_ref() == Some(&shipped) {
            continue;
        }
        let json =
            serde_json::to_string_pretty(&stock).map_err(|e| format!("Serialize error: {e}"))?;
        restore_profile_bytes(&path, json.as_bytes()).map_err(|e| {
            format!(
                "Failed to write {}: {e}",
                crate::external_path::display_path(&path)
            )
        })?;
    }
    Ok(())
}

/// Built-ins that existed before the version-marked catalog migrations below.
/// Those upgrades apply only to these; a built-in added later (Slide Review)
/// is always created in the current format and must never be replayed.
pub(super) const MIGRATED_BUILTIN_PROFILES: &[&str] =
    &[PAPER_REVIEW_ID, PAPER_REVIEW_FAST_ID, GRANT_REVIEW_ID];

pub(super) fn builtin_primary_readers(id: &str) -> &'static [&'static str] {
    match id {
        PAPER_REVIEW_ID | PAPER_REVIEW_FAST_ID | SLIDE_REVIEW_ID => &["auto_validate"],
        _ => &[],
    }
}

/// A built-in whose ID and stock display name changed without changing its
/// definition. Unlike a retirement, the user's file (edits included) moves to
/// the new ID once, and the old ID keeps resolving while no file claims it.
pub(super) struct RenamedBuiltin {
    pub old_id: &'static str,
    pub id: &'static str,
    pub old_name: &'static str,
    pub name: &'static str,
}

pub(super) const RENAMED_BUILTIN_PROFILES: &[RenamedBuiltin] = &[
    RenamedBuiltin {
        old_id: "auto-review",
        id: PAPER_REVIEW_ID,
        old_name: "Automatic Paper Review (Full)",
        name: "Paper Review",
    },
    RenamedBuiltin {
        old_id: "auto-review-quick",
        id: PAPER_REVIEW_FAST_ID,
        old_name: "Automatic Paper Review (Quick)",
        name: "Paper Review (Fast)",
    },
];

/// The current ID for a profile reference that may predate a rename. Durable
/// references (Task chains, missions, CLI scripts) keep working, but a file
/// that has since claimed the old ID always wins.
pub(super) fn resolve_renamed_profile_id<'a>(profiles: &Path, id: &'a str) -> &'a str {
    let unclaimed = |id: &str| !profiles.join(format!("{id}.json")).exists();
    let id = match RENAMED_BUILTIN_PROFILES
        .iter()
        .find(|renamed| renamed.old_id == id)
    {
        Some(renamed) if unclaimed(id) => renamed.id,
        _ => id,
    };
    match RESOLVED_RETIRED_PROFILES
        .iter()
        .find(|(retired, _)| *retired == id)
    {
        Some((_, replacement)) if unclaimed(id) => replacement,
        _ => id,
    }
}

/// Retired built-ins whose ID still resolves, while no file claims it, to the
/// built-in that replaced it. Paper Review (Fast) is the first: Task chains
/// and scripts that name it keep running, as Paper Review.
pub(super) const RESOLVED_RETIRED_PROFILES: &[(&str, &str)] =
    &[(PAPER_REVIEW_FAST_ID, PAPER_REVIEW_ID)];

/// The last shipped definition of a retired built-in in
/// `RESOLVED_RETIRED_PROFILES`, with the built-in that replaced it.
pub(super) fn retired_builtin_stock(id: &str) -> Option<(ProfileData, &'static str)> {
    match id {
        PAPER_REVIEW_FAST_ID => Some((quick_auto_review_profile(), PAPER_REVIEW_ID)),
        _ => None,
    }
}

/// Profiles shipped by earlier releases that were removed from the catalog.
/// A version marker makes the archival a one-time migration, so users may
/// later create custom profiles that happen to reuse one of these IDs.
pub(super) const RETIRED_BUILTIN_PROFILES: &[(&str, &str)] = &[
    ("empirical", "deep-review"),
    ("quick-code-review", "deep-review"),
    ("revision-response", "deep-review"),
    ("thesis-review", "deep-review"),
    ("rubric-grading", "deep-review"),
    ("codebase-review", "deep-review"),
];

/// Built-ins retired after the v3 catalog migration had already shipped.
/// These need their own marker so existing installations archive them too.
pub(super) const V9_RETIRED_BUILTIN_PROFILES: &[(&str, &str)] = &[
    ("deep-code-review", "deep-review"),
    ("replication-audit", "deep-review"),
];

/// Paper Review (Full) and (Quick) retired in favor of Automatic Paper Review,
/// since renamed Paper Review. Their step prompts remain shipped defaults
/// (`prompts/*.md`), usable from the editor's insertable defaults and prompt
/// overrides. The replacement swap must run after the v3/v9 swaps so chains
/// like `deep-code-review → deep-review → auto-paper-review` resolve fully.
pub(super) const V15_RETIRED_BUILTIN_PROFILES: &[(&str, &str)] = &[
    ("deep-review", PAPER_REVIEW_ID),
    ("quick-review", PAPER_REVIEW_FAST_ID),
];

pub(super) fn profile_summary(id: String, profile: &ProfileData) -> ProfileSummary {
    ProfileSummary {
        builtin: BUILTIN_PROFILES.contains(&id.as_str()),
        id,
        name: profile.name.clone(),
        step_count: profile.steps.len(),
        invalid: None,
    }
}

/// Step whose prompt is a named compiled-in default. Enabled, no agents.
pub(super) fn prompt_step(
    id: &str,
    label: &str,
    phase: Phase,
    tools: &[&str],
    prompt_name: &str,
) -> StepConfig {
    StepConfig {
        id: id.into(),
        label: label.into(),
        prompt: prompts::load_prompt(prompt_name).unwrap_or_default(),
        enabled: true,
        phase,
        tools: tools.iter().map(|t| t.to_string()).collect(),
        agents: vec![],
        ..Default::default()
    }
}

pub(super) fn primary_selector(input_mode: &str) -> Option<ArtifactSelector> {
    match input_mode {
        "none" => None,
        "folder" => Some(ArtifactSelector::Primary {
            parts: vec![PrimaryArtifactPart::Text, PrimaryArtifactPart::Source],
        }),
        _ => Some(ArtifactSelector::Primary {
            parts: vec![
                PrimaryArtifactPart::Text,
                PrimaryArtifactPart::Structure,
                PrimaryArtifactPart::Visuals,
                PrimaryArtifactPart::Source,
            ],
        }),
    }
}

/// Give shipped and newly-created profiles an explicit dataflow. Parallel
/// analyses receive the primary input and survey. Sequential steps receive
/// all earlier reports; a sequential step that declares Read additionally
/// receives the primary input for evidence verification.
pub(super) fn configure_artifact_flow(
    mut steps: Vec<StepConfig>,
    input_mode: &str,
    primary_readers: &[&str],
) -> Vec<StepConfig> {
    let primary = primary_selector(input_mode);
    let mut prior = Vec::<String>::new();
    for step in &mut steps {
        let mut include = Vec::new();
        let verifies_primary =
            step.phase == Phase::Parallel || primary_readers.contains(&step.id.as_str());
        if verifies_primary {
            if let Some(selector) = primary.clone() {
                include.push(selector);
            }
        }
        include.push(ArtifactSelector::Survey);
        if step.phase == Phase::Sequential {
            include.extend(prior.iter().map(|producer| ArtifactSelector::Step {
                step: producer.clone(),
                parts: vec![StepArtifactPart::Report],
                glob: String::new(),
            }));
        }
        step.after.clear();
        step.context.include = include;
        // Read and Write are derived from the selected artifact view and the
        // producer-owned output directory. They are not profile permissions.
        step.tools
            .retain(|tool| !matches!(tool.as_str(), "Read" | "Write"));
        if step.enabled {
            prior.push(step.id.clone());
        }
    }
    steps
}

/// Domain-neutral profile scaffold: generic wrapper + generic survey prompt.
/// Folder-input profiles get the folder survey, which explores the tree with
/// the Read tool instead of surveying the file inventory text.
pub(super) fn generic_profile(
    name: &str,
    steps: Vec<StepConfig>,
    extraction: ExtractionConfig,
    primary_readers: &[&str],
) -> ProfileData {
    let survey = if extraction.input_mode == "folder" {
        "orientation_folder"
    } else {
        "orientation_generic"
    };
    let steps = configure_artifact_flow(steps, &extraction.input_mode, primary_readers);
    let mut profile = ProfileData::new(name, steps, MergeConfig::default());
    profile.orientation_prompt = prompts::load_prompt(survey).unwrap_or_default();
    profile.orientation_schema = crate::orientation_contract::schema_for_prompt_name(survey);
    profile.extraction = extraction;
    profile.parallel_context_template = generic_parallel_template();
    profile
}

/// Write a built-in profile file if it doesn't exist yet.
pub(super) fn write_builtin_if_missing(path: &Path, profile: &ProfileData) -> Result<(), String> {
    if path.exists() {
        return Ok(());
    }
    let json =
        serde_json::to_string_pretty(profile).map_err(|e| format!("Serialize error: {e}"))?;
    restore_profile_bytes(path, json.as_bytes()).map_err(|e| {
        format!(
            "Failed to write {}: {e}",
            crate::external_path::display_path(path)
        )
    })
}

/// Stock Grant Proposal Review — document input, panel-reviewer framing.
pub(super) fn grant_review_profile() -> ProfileData {
    const GRANT_TAXONOMY: [&str; 4] = [
        "Aims and Significance",
        "Feasibility and Design",
        "Internal Consistency",
        "Panel Readability",
    ];
    let mut profile = generic_profile(
        "Grant Proposal Review",
        vec![
            prompt_step(
                "grant_aims",
                "Aims & Contribution",
                Phase::Parallel,
                &["WebSearch"],
                "grant_aims",
            ),
            prompt_step(
                "grant_feasibility",
                "Feasibility & Design",
                Phase::Parallel,
                &[],
                "grant_feasibility",
            ),
            prompt_step(
                "grant_clarity",
                "Panel Readability",
                Phase::Parallel,
                &[],
                "grant_clarity",
            ),
            prompt_step(
                "grant_consistency",
                "Internal Consistency",
                Phase::Parallel,
                &[],
                "grant_consistency",
            ),
            prompt_step(
                "grant_synthesis",
                "Consolidate Feedback",
                Phase::Sequential,
                &[],
                "grant_synthesis",
            ),
            prompt_step(
                "grant_validate",
                "Validate Feedback",
                Phase::Sequential,
                &["WebSearch"],
                "grant_validate",
            ),
        ],
        ExtractionConfig::default(),
        &["grant_validate"],
    );
    for step in &mut profile.steps {
        if step.phase == Phase::Parallel {
            step.output_schema = Some(crate::auto_review::specialist_schema());
        }
    }
    if let Some(synthesis) = profile
        .steps
        .iter_mut()
        .find(|step| step.id == "grant_synthesis")
    {
        synthesis.output_schema = Some(serde_json::json!({
            "type": "object",
            crate::pipeline::structured::SCHEMA_REFERENCE_KEY: "findings-v2",
            crate::pipeline::structured::FINDINGS_TAXONOMY_KEY: GRANT_TAXONOMY,
        }));
        synthesis.dependency_policy.required = vec![
            "grant_aims".into(),
            "grant_feasibility".into(),
            "grant_clarity".into(),
            "grant_consistency".into(),
        ];
    }
    if let Some(validate) = profile
        .steps
        .iter_mut()
        .find(|step| step.id == "grant_validate")
    {
        validate.context.include.retain(|selector| match selector {
            ArtifactSelector::Step { step, .. } => step == "grant_synthesis",
            _ => true,
        });
        validate.output_schema = Some(serde_json::json!({
            "type": "object",
            crate::pipeline::structured::SCHEMA_REFERENCE_KEY: "findings-v2-validation",
            crate::pipeline::structured::FINDINGS_TAXONOMY_KEY: GRANT_TAXONOMY,
            crate::pipeline::structured::PRESERVE_FINDINGS_KEY: "grant_synthesis",
        }));
        validate.dependency_policy.required = vec!["grant_synthesis".into()];
    }
    profile.outputs.primary_step = "grant_validate".to_string();
    profile.outputs.findings_step = "grant_validate".to_string();
    profile.orientation_prompt = prompts::load_prompt("orientation_grant").unwrap_or_default();
    profile.orientation_schema =
        crate::orientation_contract::schema_for_prompt_name("orientation_grant");
    profile
}

/// Built-in profiles created on first run.
pub(super) fn create_builtin_profiles() -> Result<(), String> {
    let profiles = profiles_dir()?;
    for id in BUILTIN_PROFILES {
        let path = profiles.join(format!("{id}.json"));
        if path.exists() {
            continue;
        }
        if let Some(stock) = builtin_stock(id) {
            write_builtin_if_missing(&path, &stock)?;
        }
    }
    Ok(())
}

/// Default parallel-step context template, with user override applied from
/// ~/.pipeline/prompts/parallel_context.md if present.
///
/// This is the paper-review wrapper — it remains the fallback default because
/// the built-in profiles and all pre-generalization profiles assume it.
pub fn default_parallel_template() -> String {
    prompts::load_prompt("parallel_context").unwrap_or_default()
}

/// Generic (domain-neutral) parallel-step context template.
pub fn generic_parallel_template() -> String {
    prompts::load_prompt("parallel_context_generic").unwrap_or_default()
}

/// Starter steps for a brand-new profile: one parallel step to replace and a
/// generic consolidation step. New profiles are domain-neutral; the paper
/// machinery lives in the built-in review profiles.
pub(super) fn generic_starter_steps() -> Vec<StepConfig> {
    vec![
        StepConfig {
            id: "analysis".into(),
            label: "Analysis".into(),
            prompt: "Replace this with instructions for the step. It receives only the \
                     artifacts selected in this step's context."
                .into(),
            enabled: true,
            phase: Phase::Parallel,
            tools: vec![],
            agents: vec![],
            ..Default::default()
        },
        StepConfig {
            id: "synthesis".into(),
            label: "Synthesize".into(),
            prompt: "Consolidate the selected upstream reports into a single report. Merge \
                     duplicate findings, resolve contradictions, and order by importance.\n\n\
                     {prior_outputs}"
                .into(),
            enabled: true,
            phase: Phase::Sequential,
            tools: vec![],
            agents: vec![],
            context: StepContext {
                include: vec![ArtifactSelector::Step {
                    step: "analysis".into(),
                    parts: vec![StepArtifactPart::Report],
                    glob: String::new(),
                }],
                ..Default::default()
            },
            ..Default::default()
        },
    ]
}
