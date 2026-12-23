//! Deslopify's workflow (profile ID `declaude`). Several searches read the whole
//! document at once, each for a different kind of sentence that sounds written by
//! a language model. A writer offers versions of what they mark, and a checker
//! rejects the versions that change what a sentence says.
//!
//! One reader given every pattern looks hardest for the easiest one and misses
//! the rest, so each search has its own few. Finding and writing never share a
//! call: a model asked to improve what it finds finds things to improve.
//!
//! The model-free steps between them are bookkeeping, which `editorial::v3` does:
//! numbering paragraphs, joining the marks, and screening versions. No step reads
//! a document overview, so the workflow asks for none.
//!
//! `v1`, `v2`, and `v3` are the workflows it replaced.

use super::*;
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
const MARKS: &str = "declaude_marks";
const REWRITE: &str = "declaude_rewrite";
const VERSIONS: &str = "declaude_versions";
const MEANING: &str = "declaude_meaning";
const LIST: &str = "declaude_list";

/// What every search is told. `{kind}` becomes its own few patterns.
const SEARCH: &str = include_str!("../../prompts/declaude/find/search.md");

/// One search of the whole document.
struct Search {
    /// The IDs start alike, so the run page and Match my writing know them.
    id: &'static str,
    label: &'static str,
    kind: &'static str,
    /// As `kind` lists them.
    patterns: &'static [&'static str],
}

const SEARCHES: [Search; 4] = [
    Search {
        id: "declaude_find_defensive",
        label: "Defensive writing",
        kind: include_str!("../../prompts/declaude/find/defensive.md"),
        patterns: &[
            "Stranded caveat",
            "Unasked defense",
            "Extra hedge",
            prose::REPEATED_CAVEAT,
        ],
    },
    Search {
        id: "declaude_find_staging",
        label: "Staged writing",
        kind: include_str!("../../prompts/declaude/find/staging.md"),
        patterns: &["Denied alternative", "Staged contrast", "Closing verdict"],
    },
    Search {
        id: "declaude_find_jargon",
        label: "Needless jargon",
        kind: include_str!("../../prompts/declaude/find/jargon.md"),
        patterns: &[
            "Stand-in word",
            "Packed label",
            "Insider shorthand",
            "Dressed-up wording",
            "Hidden author",
        ],
    },
    Search {
        id: "declaude_find_commentary",
        label: "Commentary",
        kind: include_str!("../../prompts/declaude/find/commentary.md"),
        patterns: &["Narrated exhibit", "Trailing comment", "Echo"],
    },
];

/// A search takes in this many words at once, more than nearly any paper has.
/// A longer document is divided, into at most `MAX_PARTS`.
const PART_WORDS: usize = 40_000;
const MAX_PARTS: u32 = 10;
/// The most batches of a dozen or so marks.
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
        analyzer.options = serde_json::json!({ "part_words": PART_WORDS });
    }
    let mut steps = vec![parts];
    steps.extend(SEARCHES.iter().map(|search| {
        each(
            search.id,
            search.label,
            SEARCH.replace("{kind}", search.kind.trim()),
            prose::schemas::marks(search.patterns),
            (PARTS, "/parts", MAX_PARTS),
        )
    }));
    let mut found = vec![PARTS];
    found.extend(SEARCHES.iter().map(|search| search.id));
    steps.extend([
        screen(MARKS, "Join the marks", prose::MARKS, &found),
        each(
            REWRITE,
            "Write new versions",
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
            prose::schemas::decisions(),
            (VERSIONS, "/batches", MAX_BATCHES),
        ),
        screen(
            LIST,
            "Write the report",
            prose::REPORT,
            &[VERSIONS, MEANING],
        ),
    ]);
    publishing(steps)
}
