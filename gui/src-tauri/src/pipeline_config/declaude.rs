//! Deslopify's workflow (profile ID `declaude`). While the document is planned,
//! a text scan divides it and lists leads. Up to three editors, one for each
//! part, then propose edits in parallel, and a checker accepts or rejects each
//! change. The host joins the editors' lists, so there is no combining step.
//! An editor whose part the scan didn't find is skipped.
//!
//! `v1` is the workflow it replaced.

use super::*;
use crate::pipeline::analyzers::prose::PARTS;
use crate::pipeline::editorial::v2::EDITOR_PREFIX;

#[cfg(test)]
mod dispatch_tests;
mod schemas;
#[cfg(test)]
mod tests;
mod v1;

pub(super) use v1::first_declaude_profile;

pub(super) const DECLAUDE_ID: &str = "declaude";
const CHECKER: &str = "declaude_check";
const CONTRACT: &str = include_str!("../../prompts/declaude/contract.md");
const ORIENTATION: &str = include_str!("../../prompts/declaude/orientation.md");
const EDITOR: &str = include_str!("../../prompts/declaude/editor.md");
const CHECK: &str = include_str!("../../prompts/declaude/checker.md");
/// What each part's editor is called, in the order of `PARTS`.
const LABELS: [&str; 3] = [
    "Edit the opening and conclusion",
    "Edit the body",
    "Edit exhibits and appendices",
];

fn editor_id(part: &str) -> String {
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
        },
        output_schema: Some(crate::pipeline::editorial::v2::schemas::verdicts()),
        ..Default::default()
    };
    let editors = PARTS.map(editor_id);
    v1::add_reports(&mut step, &editors.each_ref().map(String::as_str));
    step.dependency_policy.required = vec![editors[0].clone()];
    step
}

pub(super) fn declaude_profile() -> ProfileData {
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
    profile.parallel_context_template = include_str!("../../prompts/declaude/context.md").into();
    profile.extraction.input_mode = "document".into();
    profile.outputs.primary_step = CHECKER.into();
    profile
}
