//! Deslopify's workflow (profile ID `declaude`). One step marks sentences that
//! sound written by a language model, one writes versions of them, and one checks
//! what each version keeps. They never share a call: a model asked to improve
//! what it finds finds things to improve. Each runs once per part of the document
//! or batch of sentences, and `editorial::v3` screens what passes between them.
//!
//! `v1` and `v2` are the workflows it replaced.

use super::*;
use crate::pipeline::editorial::v3;

#[cfg(test)]
mod dispatch_tests;
mod schemas;
#[cfg(test)]
mod tests;
mod v1;
mod v2;

pub(super) use v1::first_declaude_profile;
pub(super) use v2::second_declaude_profile;

pub(super) const DECLAUDE_ID: &str = "declaude";
const PARTS: &str = "declaude_parts";
const FIND: &str = "declaude_find";
const MARKS: &str = "declaude_marks";
const REWRITE: &str = "declaude_rewrite";
const VERSIONS: &str = "declaude_versions";
const MEANING: &str = "declaude_meaning";
const LIST: &str = "declaude_list";

/// The most parts a long document is divided into, and the most batches of a
/// dozen or so marks.
const MAX_PARTS: u32 = 40;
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
    prompt: &str,
    schema: serde_json::Value,
    (producer, pointer, max): (&str, &str, u32),
) -> StepConfig {
    StepConfig {
        id: id.into(),
        label: label.into(),
        prompt: prompt.into(),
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

pub(super) fn declaude_profile() -> ProfileData {
    let steps = vec![
        screen(PARTS, "Divide the document", v3::FIND, &[]),
        each(
            FIND,
            "Find sentences",
            include_str!("../../prompts/declaude/find.md"),
            v3::schemas::marks(),
            (PARTS, "/parts", MAX_PARTS),
        ),
        screen(MARKS, "Check what was found", v3::MARKS, &[PARTS, FIND]),
        each(
            REWRITE,
            "Write new versions",
            include_str!("../../prompts/declaude/rewrite.md"),
            v3::schemas::versions(),
            (MARKS, "/batches", MAX_BATCHES),
        ),
        screen(
            VERSIONS,
            "Check the versions",
            v3::VERSIONS,
            &[MARKS, REWRITE],
        ),
        each(
            MEANING,
            "Check the meaning",
            include_str!("../../prompts/declaude/meaning.md"),
            v3::schemas::decisions(),
            (VERSIONS, "/batches", MAX_BATCHES),
        ),
        screen(LIST, "Write the report", v3::REPORT, &[VERSIONS, MEANING]),
    ];
    let mut profile = ProfileData::new(
        "Deslopify",
        steps,
        MergeConfig {
            enabled: false,
            prompt: String::new(),
            agents: vec![],
        },
    );
    profile.orientation_prompt = include_str!("../../prompts/declaude/orientation.md").into();
    profile.orientation_schema = Some(schemas::document_schema());
    profile.parallel_context_template = "{step_prompt}\n\n{output_format}\n".into();
    profile.extraction.input_mode = "document".into();
    profile.outputs.primary_step = LIST.into();
    profile
}
