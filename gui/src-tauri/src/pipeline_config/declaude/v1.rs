//! Deslopify as releases through 1.8.2 shipped it. Workflows copied from it
//! still run, and an untouched installed copy has to be recognized as the
//! built-in rather than as someone's own. Nothing new is created from it.
//!
//! Three slots edit by subject, chosen in orientation; a model combines their
//! lists, and another verifies them.
use super::super::{
    ArtifactSelector, MergeConfig, Phase, PrimaryArtifactPart, ProfileData, RunCondition,
    StepArtifactPart, StepConfig, StepContext,
};
use super::schemas;

pub(super) const GENERAL_TOPIC: &str = "general_topic";
pub(super) const REFEREES: [&str; 3] = [
    "declaude_referee_1",
    "declaude_referee_2",
    "declaude_referee_3",
];
pub(super) const EDITOR: &str = "declaude_editor";
pub(super) const REPORT: &str = "declaude_report";
pub(super) const CONTRACT: &str = include_str!("../../../prompts/declaude/v1/contract.md");
const ORIENTATION: &str = include_str!("../../../prompts/declaude/v1/orientation.md");
const REVIEWER: &str = include_str!("../../../prompts/declaude/v1/reviewer.md");
const CONSOLIDATE: &str = include_str!("../../../prompts/declaude/v1/consolidate.md");
const VERIFY: &str = include_str!("../../../prompts/declaude/v1/verify.md");

pub(super) fn orientation_prompt() -> String {
    let mut prompt = ORIENTATION.to_string();
    prompt.push_str("\n\nALLOWED TOPIC REFEREES\n");
    prompt.push_str(&format!(
        "- {GENERAL_TOPIC}: General topic editor. Use when no listed subject fits.\n"
    ));
    for subject in crate::auto_review::SUBJECTS {
        prompt.push_str(&format!(
            "- {}: {}. {} Exclude when: {}\n",
            subject.id, subject.label, subject.routing_description, subject.routing_exclusions
        ));
    }
    prompt
}

pub(super) fn source_context() -> Vec<ArtifactSelector> {
    vec![
        ArtifactSelector::Primary {
            parts: vec![
                PrimaryArtifactPart::Text,
                PrimaryArtifactPart::Structure,
                PrimaryArtifactPart::Visuals,
                PrimaryArtifactPart::Source,
            ],
        },
        ArtifactSelector::Survey,
    ]
}

fn editorial_step(id: &str, label: &str, phase: Phase, prompt: String) -> StepConfig {
    StepConfig {
        id: id.into(),
        label: label.into(),
        prompt,
        system_prompt: CONTRACT.into(),
        phase,
        context: StepContext {
            include: source_context(),
            ..Default::default()
        },
        ..Default::default()
    }
}

pub(super) fn add_reports(step: &mut StepConfig, producers: &[&str]) {
    step.context
        .include
        .extend(producers.iter().map(|id| ArtifactSelector::Step {
            step: (*id).into(),
            parts: vec![StepArtifactPart::Report],
            glob: String::new(),
        }));
}

pub(in crate::pipeline_config) fn first_declaude_profile() -> ProfileData {
    let mut steps = Vec::new();
    let labels = [
        "Edit Document Prose",
        "Edit Second Subject (Optional)",
        "Edit Third Subject (Optional)",
    ];
    for (index, id) in REFEREES.iter().enumerate() {
        let mut step = editorial_step(
            id,
            labels[index],
            Phase::Parallel,
            format!(
                "Your assigned topic is the subject ID at /referees/{index} in the orientation map. \
                 Use its selection_notes and section map as context. {}\n\n{REVIEWER}",
                if index == 0 {
                    "Review prose throughout the available document."
                } else {
                    "Concentrate on passages where your topic expertise matters, including nearby context."
                }
            ),
        );
        if index > 0 {
            step.run_if = Some(RunCondition::SurveyPath {
                pointer: format!("/referees/{index}"),
                exists: Some(true),
                equals: None,
                contains: None,
            });
        }
        step.output_schema = Some(schemas::edits_schema());
        steps.push(step);
    }
    let mut editor = editorial_step(
        EDITOR,
        "Reconcile Proposed Edits",
        Phase::Sequential,
        CONSOLIDATE.into(),
    );
    add_reports(&mut editor, &REFEREES);
    editor.dependency_policy.required = vec![REFEREES[0].into()];
    editor.output_schema = Some(schemas::consolidated_schema());
    steps.push(editor);

    let mut report = editorial_step(
        REPORT,
        "Verify Meaning and Edit Interactions",
        Phase::Sequential,
        VERIFY.into(),
    );
    add_reports(&mut report, &REFEREES);
    add_reports(&mut report, &[EDITOR]);
    report.dependency_policy.required = vec![REFEREES[0].into(), EDITOR.into()];
    report.output_schema = Some(schemas::verification_schema());
    steps.push(report);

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
    profile.orientation_prompt = orientation_prompt();
    profile.orientation_schema = Some(schemas::orientation_schema());
    profile.parallel_context_template =
        include_str!("../../../prompts/declaude/v1/context.md").into();
    profile.extraction.input_mode = "document".into();
    profile.outputs.primary_step = REPORT.into();
    profile
}
