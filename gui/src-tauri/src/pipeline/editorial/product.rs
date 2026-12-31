//! The edit list a finished review publishes. It is derived from the validated
//! consolidation and verification records alone, so a run saved before this
//! product existed gets the same list when it is opened.
use super::{Candidates, Verification, STAGES};
use crate::models::{DocumentEdit, EditBrief, EditQuestion, EditSet, RetainedPassage, StepOutput};
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::sync::LazyLock;

pub(super) const SCHEMA_VERSION: u32 = 1;
pub(super) const MAX_TITLE_CHARS: usize = 120;

static PAGE: LazyLock<regex::Regex> =
    LazyLock::new(|| regex::Regex::new(r"\bpp?\.\s*(\d+)").expect("valid page pattern"));

/// "Section 3.1, p. 17, first paragraph" as its section and page.
pub(super) fn place(location: &str) -> (String, Option<u32>) {
    let page = PAGE
        .captures(location)
        .and_then(|found| found[1].parse().ok());
    let section = location
        .split(',')
        .map(str::trim)
        .find(|part| !part.is_empty() && !PAGE.is_match(part))
        .unwrap_or_default();
    (super::render::clip(section, 60), page)
}

pub(crate) fn source_hash(source: Option<&str>) -> String {
    source
        .map(|text| crate::sha256::hex(text.as_bytes()))
        .unwrap_or_default()
}

pub(super) fn text_at(brief: &Value, pointer: &str) -> String {
    brief
        .pointer(pointer)
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

pub(super) struct Records<'a> {
    pub step_id: &'a str,
    /// The initial editors' records, then the consolidation.
    pub upstream: &'a [Candidates],
    pub candidates: &'a Candidates,
    pub verification: &'a Verification,
    pub brief: &'a Value,
    /// The document's readable text, when it is at hand.
    pub source: Option<&'a str>,
}

pub(super) fn build(records: &Records) -> EditSet {
    let Records {
        source,
        brief,
        verification,
        ..
    } = *records;
    let locate =
        |anchor: &super::Anchor| source.and_then(|text| super::validate::anchor(text, anchor).ok());
    let page_of = |start: usize| {
        source.and_then(|text| crate::pipeline::analyzers::prose::page_at(text, start))
    };
    let checks: HashMap<_, _> = verification
        .decisions
        .iter()
        .filter(|decision| decision.decision == "accept")
        .map(|decision| (decision.candidate_id.as_str(), decision))
        .collect();
    let mut edits: Vec<_> = records
        .candidates
        .edits
        .iter()
        .filter_map(|edit| {
            let check = checks.get(edit.id.as_str())?;
            let span = locate(&edit.anchor);
            let (section, stated_page) = place(&edit.location);
            Some(DocumentEdit {
                id: edit.id.clone(),
                // The first contract's editors didn't name their edits.
                title: String::new(),
                kind: String::new(),
                page: span
                    .as_ref()
                    .and_then(|span| page_of(span.start))
                    .or(stated_page),
                section,
                location: edit.location.clone(),
                original: edit.anchor.original.clone(),
                replacement: edit.replacement.clone(),
                reason: edit.reason.clone(),
                check: check.reason.clone(),
                optional: edit.priority != "recommended",
                together: false,
                requires: edit.requires.clone(),
                retained: edit
                    .retained_at
                    .iter()
                    .map(|anchor| RetainedPassage {
                        page: locate(anchor).and_then(|span| page_of(span.start)),
                        text: anchor.original.clone(),
                    })
                    .collect(),
                span: span.map(|span| (span.start, span.end)),
                ..Default::default()
            })
        })
        .collect();
    // Stable, so records without a source keep the order the editor chose.
    edits.sort_by_key(|edit| edit.span.map_or(usize::MAX, |(start, _)| start));

    let mut seen = HashSet::new();
    let questions = records
        .upstream
        .iter()
        .flat_map(|set| &set.unresolved)
        .chain(&verification.unresolved)
        // Each stage restates the questions it carries forward; the passage
        // identifies them, and the first wording is the editor's own.
        .filter(|item| seen.insert(item.original.trim()))
        .map(|item| {
            let (section, stated_page) = place(&item.location);
            let page = source
                .and_then(|text| text.find(&item.original))
                .and_then(page_of);
            EditQuestion {
                page: page.or(stated_page),
                section,
                original: item.original.clone(),
                question: item.issue.clone(),
            }
        })
        .collect();

    let mut reviewed: Vec<String> = Vec::new();
    for section in records
        .upstream
        .iter()
        .filter(|set| set.stage == STAGES[0])
        .flat_map(|set| &set.coverage.reviewed)
    {
        if !reviewed.contains(section) {
            reviewed.push(section.clone());
        }
    }
    EditSet {
        schema_version: SCHEMA_VERSION,
        source_step_id: records.step_id.to_string(),
        source_hash: source_hash(source),
        edits,
        repeats: source
            .map(crate::pipeline::analyzers::prose::repeated_sentences)
            .unwrap_or_default(),
        questions,
        sections: Vec::new(),
        reading: None,
        brief: EditBrief {
            title: String::new(),
            audience: text_at(brief, "/document/audience"),
            style: text_at(brief, "/style_target"),
            reviewed,
            not_read: Vec::new(),
            // The last stage carries every earlier caveat forward.
            caveats: verification.coverage.limitations.clone(),
        },
    }
}

/// Says which paragraphs that read as AI had their sentences checked, in a
/// list a run saved before lists said so, from the answers the run kept. Only
/// the list in hand changes: nothing saved is written again.
pub fn say_what_was_checked(set: &mut EditSet, outputs: &[StepOutput]) {
    super::v3::say_what_was_checked(set, outputs);
}

/// The edit list of a finished run, or `None` when its workflow made none or
/// its verification did not finish. `document` is the run's saved readable
/// text, read only when needed. The editors' own copy of it opens with a
/// structural preamble, so passages are found by exact match rather than by
/// fingerprint, and one that isn't there exactly once gets no span.
pub fn from_outputs(
    outputs: &[StepOutput],
    brief: &Value,
    document: impl FnOnce() -> Option<String>,
) -> Option<EditSet> {
    let mut document = Some(document);
    if let Some(set) = super::v3::from_outputs(outputs, brief, || document.take()?()) {
        return Some(set);
    }
    let document = document?;
    if outputs
        .iter()
        .any(|output| output.raw_text.contains(super::VERIFIED_V2))
    {
        return super::v2::from_outputs(outputs, brief, document);
    }
    let mut upstream = Vec::new();
    let mut verified = None;
    for output in outputs.iter().filter(|output| !output.skipped) {
        // A cheap test first: other workflows' outputs can be large.
        if !STAGES.iter().any(|stage| output.raw_text.contains(stage)) {
            continue;
        }
        if let Ok(set) = serde_json::from_str::<Candidates>(&output.raw_text) {
            if STAGES[..2].contains(&set.stage.as_str()) {
                upstream.push(set);
            }
        } else if let Ok(record) = serde_json::from_str::<Verification>(&output.raw_text) {
            if record.stage == STAGES[2] {
                verified = Some((output.step_id.as_str(), record));
            }
        }
    }
    let (step_id, verification) = verified?;
    let candidates = upstream
        .iter()
        .rfind(|set| set.stage == STAGES[1] && set.source_hash == verification.source_hash)?;
    let document = document();
    Some(build(&Records {
        step_id,
        upstream: &upstream,
        candidates,
        verification: &verification,
        brief,
        source: document.as_deref(),
    }))
}
