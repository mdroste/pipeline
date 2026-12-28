//! Deslopify as release 1.8.3 shipped it. Workflows copied from it still run, and
//! an untouched installed copy has to be recognized as the built-in rather than
//! as someone's own. Nothing new is created from it.
//!
//! While the document is planned, a text scan divides it and lists leads. Up to
//! three editors, one for each part, propose edits in parallel, and a checker
//! accepts or rejects each change. An editor whose part the scan didn't find is
//! skipped.
use super::super::{
    ArtifactSelector, MergeConfig, Phase, PrimaryArtifactPart, ProfileData, RunCondition,
    StepConfig, StepContext,
};
use super::{schemas, v1};
use crate::pipeline::analyzers::prose::PARTS;
use crate::pipeline::editorial::v2::EDITOR_PREFIX;

pub(super) const CHECKER: &str = "declaude_check";
const CONTRACT: &str = include_str!("../../../prompts/declaude/v2/contract.md");
const ORIENTATION: &str = include_str!("../../../prompts/declaude/v2/orientation.md");
const EDITOR: &str = include_str!("../../../prompts/declaude/v2/editor.md");
const CHECK: &str = include_str!("../../../prompts/declaude/v2/checker.md");
/// What each part's editor is called, in the order of `PARTS`.
const LABELS: [&str; 3] = [
    "Edit the opening and conclusion",
    "Edit the body",
    "Edit exhibits and appendices",
];

pub(super) fn editor_id(part: &str) -> String {
    format!("{EDITOR_PREFIX}{part}")
}

fn editor_step(index: usize) -> StepConfig {
    let part = PARTS[index];
    let mut step = StepConfig {
        id: editor_id(part),
        label: LABELS[index].into(),
        prompt: EDITOR.into(),
        system_prompt: CONTRACT.into(),
        phase: Phase::Parallel,
        context: StepContext {
            include: v1::source_context(),
            ..Default::default()
        },
        output_schema: Some(crate::pipeline::editorial::v2::schemas::edits()),
        ..Default::default()
    };
    // The opening's editor always runs: a document without parts is its own.
    if index > 0 {
        step.run_if = Some(RunCondition::SurveyPath {
            pointer: format!("/{}/present", crate::pipeline::analyzers::prose::KEY),
            exists: None,
            equals: None,
            contains: Some(part.into()),
        });
    }
    step
}

fn checker_step() -> StepConfig {
    let mut step = StepConfig {
        id: CHECKER.into(),
        label: "Check the meaning".into(),
        prompt: CHECK.into(),
        system_prompt: String::new(),
        phase: Phase::Sequential,
        context: StepContext {
            include: vec![
                ArtifactSelector::Primary {
                    parts: vec![PrimaryArtifactPart::Text],
                },
                ArtifactSelector::Survey,
            ],
            ..Default::default()
        },
        output_schema: Some(crate::pipeline::editorial::v2::schemas::verdicts()),
        ..Default::default()
    };
    let editors = PARTS.map(editor_id);
    v1::add_reports(&mut step, &editors.each_ref().map(String::as_str));
    step.dependency_policy.required = vec![editors[0].clone()];
    step
}

pub(in crate::pipeline_config) fn second_declaude_profile() -> ProfileData {
    let mut steps: Vec<_> = (0..PARTS.len()).map(editor_step).collect();
    steps.push(checker_step());
    let mut profile = ProfileData::new(
        "Deslopify",
        steps,
        MergeConfig {
            enabled: false,
            prompt: String::new(),
            agents: vec![],
        },
    );
    profile.context_cache.enabled = true;
    profile.orientation_prompt = ORIENTATION.into();
    profile.orientation_schema = Some(schemas::brief_schema());
    profile.parallel_context_template =
        include_str!("../../../prompts/declaude/v2/context.md").into();
    profile.extraction.input_mode = "document".into();
    profile.outputs.primary_step = CHECKER.into();
    profile
}
