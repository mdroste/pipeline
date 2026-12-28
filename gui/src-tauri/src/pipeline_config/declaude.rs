//! Deslopify's workflow (profile ID `declaude`). A reader judges every paragraph
//! of the document: does it read as AI? Inside the ones that do, a second reader
//! names each sentence's habit, a writer offers other ways to put the sentences
//! that have one, and a checker rejects what changes their meaning.
//!
//! Asking for a verdict on everything is the point. A reader asked to list what
//! sounds like a language model stops after a few dozen sentences, however many
//! there are, and says nothing about the rest. Judging, naming, and writing never
//! share a call: a model asked to improve what it finds finds things to improve.
//!
//! The IDs of the two reading steps start with `declaude_find`, which Match my
//! writing goes by. The model-free steps between the others are bookkeeping,
//! which `editorial::v3` does.
//!
//! `v1`, `v2`, and `v3` are the workflows it replaced.

use super::{
    AnalyzerSpec, ArtifactSelector, ForEach, ForEachArtifact, InputSlot, MergeConfig, Phase,
    PrimaryArtifactPart, ProfileData, StepConfig, StepContext, StepKind,
};
use crate::pipeline::editorial::v3 as prose;

#[cfg(test)]
mod dispatch_tests;
mod schemas;
#[cfg(test)]
mod tests;
mod v1;
mod v2;
mod v3;

pub(super) use v1::first_declaude_profile;
pub(super) use v2::second_declaude_profile;
pub(super) use v3::third_declaude_profile;

pub(super) const DECLAUDE_ID: &str = "declaude";
const PARTS: &str = "declaude_parts";
const READ: &str = "declaude_find_read";
const VERDICTS: &str = "declaude_verdicts";
const HABITS: &str = "declaude_find_habits";
const MARKS: &str = "declaude_marks";
const REWRITE: &str = "declaude_rewrite";
const VERSIONS: &str = "declaude_versions";
const MEANING: &str = "declaude_meaning";
const LIST: &str = "declaude_list";

/// The named input for a draft from before, which nobody has to give.
const EARLIER: &str = "earlier_draft";

/// About as many words as one reader gets. A longer document has more parts,
/// up to the limit, and then longer ones. The limit counts the reader test.
const PART_WORDS: usize = 6_000;
const MAX_PARTS: u32 = 16;
/// The most batches of a dozen or so marks, or of ten or so paragraphs.
const MAX_BATCHES: u32 = 20;
/// A model-free step that reads the document and the reports of `producers`.
fn screen(id: &str, label: &str, analyzer: &str, producers: &[&str]) -> StepConfig {
    let mut step = StepConfig {
        id: id.into(),
        label: label.into(),
        kind: StepKind::Analyzer,
        analyzer: Some(AnalyzerSpec {
            id: analyzer.into(),
            version: 1,
            options: serde_json::Value::Null,
        }),
        phase: Phase::Sequential,
        context: StepContext {
            include: vec![ArtifactSelector::Primary {
                parts: vec![PrimaryArtifactPart::Text],
            }],
            ..Default::default()
        },
        ..Default::default()
    };
    v1::add_reports(&mut step, producers);
    step
}

/// A model step that runs once per item of `list` and sees nothing else, so no
/// call gets the whole document.
fn each(
    id: &str,
    label: &str,
    prompt: String,
    schema: serde_json::Value,
    (producer, pointer, max): (&str, &str, u32),
) -> StepConfig {
    StepConfig {
        id: id.into(),
        label: label.into(),
        prompt,
        phase: Phase::Parallel,
        for_each: Some(ForEach {
            glob: String::new(),
            max,
            artifact: Some(ForEachArtifact {
                step: producer.into(),
                pointer: pointer.into(),
            }),
        }),
        output_schema: Some(schema),
        ..Default::default()
    }
}

/// `steps` as Deslopify, with the list of edits as the report.
fn publishing(steps: Vec<StepConfig>) -> ProfileData {
    let mut profile = ProfileData::new(
        "Deslopify",
        steps,
        MergeConfig {
            enabled: false,
            prompt: String::new(),
            agents: vec![],
        },
    );
    profile.orientation_schema = None;
    profile.parallel_context_template = "{step_prompt}\n\n{output_format}\n".into();
    profile.extraction.input_mode = "document".into();
    profile.outputs.primary_step = LIST.into();
    profile
}

pub(super) fn declaude_profile() -> ProfileData {
    let mut parts = screen(PARTS, "Number the paragraphs", prose::FIND, &[]);
    if let Some(analyzer) = parts.analyzer.as_mut() {
        analyzer.options = serde_json::json!({
            "part_words": PART_WORDS,
            "reader_test": true,
        });
    }
    let mut verdicts = screen(
        VERDICTS,
        "Match the verdicts",
        prose::VERDICTS,
        &[PARTS, READ],
    );
    if let Some(analyzer) = verdicts.analyzer.as_mut() {
        analyzer.options = serde_json::json!({ "earlier_draft": EARLIER });
    }
    let mut profile = publishing(vec![
        parts,
        each(
            READ,
            "Read every paragraph",
            include_str!("../../prompts/declaude/read.md").into(),
            prose::schemas::readings(),
            (PARTS, "/parts", MAX_PARTS),
        ),
        verdicts,
        each(
            HABITS,
            "Name the habits",
            include_str!("../../prompts/declaude/habits.md").into(),
            prose::schemas::habits(),
            (VERDICTS, "/batches", MAX_BATCHES),
        ),
        screen(MARKS, "Check the habits", prose::MARKS, &[VERDICTS, HABITS]),
        each(
            REWRITE,
            "Write suggestions",
            include_str!("../../prompts/declaude/rewrite.md").into(),
            prose::schemas::versions(),
            (MARKS, "/batches", MAX_BATCHES),
        ),
        screen(
            VERSIONS,
            "Check numbers and references",
            prose::VERSIONS,
            &[MARKS, REWRITE],
        ),
        each(
            MEANING,
            "Check the meaning",
            include_str!("../../prompts/declaude/meaning.md").into(),
            prose::schemas::compared(),
            (VERSIONS, "/batches", MAX_BATCHES),
        ),
        screen(
            LIST,
            "Write the report",
            prose::REPORT,
            &[VERDICTS, VERSIONS, MEANING],
        ),
    ]);
    profile.extraction.extra_inputs = vec![InputSlot {
        key: EARLIER.into(),
        label: "Earlier draft".into(),
        ..Default::default()
    }];
    profile
}
