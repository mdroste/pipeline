//! The editorial contract of 1.8.3, still run by workflows copied from it. Each
//! editor has one part of the
//! document and the scan's leads for it. The host names edits, finds their
//! passages, merges the editors' lists, and settles overlaps, so no model
//! call does bookkeeping and a slip in it never repeats one. A separate call
//! then accepts or rejects each change against its passage.

mod context;
pub(super) mod merge;
pub(crate) mod schemas;

pub(super) use context::numbers;
pub(crate) use context::Context;
pub(super) use merge::{merge, Merged};

use crate::models::{DocumentEdit, EditBrief, EditChange, EditQuestion, EditSet, StepOutput};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{HashMap, HashSet};

/// An editor's step is this and its part of the document.
pub(crate) const EDITOR_PREFIX: &str = "declaude_edit_";

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Coverage {
    pub reviewed: Vec<String>,
    /// Text the editor did not get to. Only this makes a review partial.
    pub not_read: Vec<String>,
    pub caveats: Vec<String>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Change {
    pub location: String,
    pub original: String,
    /// What the passage has to say, which the editor writes before the new
    /// text so that it starts from the point and not from the old sentence.
    #[serde(default)]
    pub point: String,
    pub prefix: String,
    pub suffix: String,
    /// Empty to delete the passage.
    pub replacement: String,
    /// The claims and qualifiers the change keeps, for the checker.
    pub keeps: Vec<String>,
    /// Where a deleted claim is still made, quoted.
    pub said_elsewhere: Vec<String>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Proposal {
    pub title: String,
    pub kind: String,
    pub priority: String,
    pub reason: String,
    pub leads: Vec<String>,
    /// Its changes only work as a set, such as a note and its mark.
    pub together: bool,
    pub changes: Vec<Change>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Answer {
    pub lead: String,
    pub outcome: String,
    pub reason: String,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Question {
    pub location: String,
    pub original: String,
    pub question: String,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Edits {
    pub stage: String,
    pub coverage: Coverage,
    pub leads: Vec<Answer>,
    pub edits: Vec<Proposal>,
    pub questions: Vec<Question>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Decision {
    pub change: String,
    pub decision: String,
    pub reason: String,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Verdicts {
    pub stage: String,
    pub decisions: Vec<Decision>,
    pub caveats: Vec<String>,
}

/// One editor's accepted record and the part it edited.
pub(super) struct Record {
    pub part: String,
    pub edits: Edits,
}

/// The part an editor's step has, from its ID. A step with another ID, such
/// as one added to a copy, edits the whole document.
pub(super) fn part_of(step_id: &str) -> String {
    let base = step_id.split('/').next().unwrap_or(step_id);
    base.strip_prefix(EDITOR_PREFIX).unwrap_or(base).to_string()
}

/// The editors' records among a run's outputs, in the workflow's order.
pub(super) fn records(outputs: &[StepOutput]) -> Vec<Record> {
    let mut records: Vec<Record> = outputs
        .iter()
        .filter(|output| !output.skipped && output.raw_text.contains(super::EDITS_V2))
        .filter_map(|output| {
            Some(Record {
                part: part_of(&output.step_id),
                edits: serde_json::from_str::<Edits>(&output.raw_text).ok()?,
            })
        })
        .filter(|record| record.edits.stage == super::EDITS_V2)
        .collect();
    let order = |record: &Record| {
        crate::pipeline::analyzers::prose::PARTS
            .iter()
            .position(|part| *part == record.part)
            .unwrap_or(usize::MAX)
    };
    // Editors finish in any order; ids and overlaps must not depend on it.
    records.sort_by(|a, b| order(a).cmp(&order(b)).then_with(|| a.part.cmp(&b.part)));
    records
}

/// The edits a checker accepted, as the reader shows them.
pub(super) fn build(
    step_id: &str,
    records: &[Record],
    merged: &Merged,
    verdicts: &Verdicts,
    brief: &Value,
    source: Option<&str>,
) -> EditSet {
    use super::product::{place, source_hash, text_at, MAX_TITLE_CHARS};
    let page_of = |start: usize| {
        source.and_then(|text| crate::pipeline::analyzers::prose::page_at(text, start))
    };
    let folded = source.map(merge::Folded::new);
    let checks: HashMap<&str, &Decision> = verdicts
        .decisions
        .iter()
        .map(|decision| (decision.change.as_str(), decision))
        .collect();
    let mut edits: Vec<DocumentEdit> = merged
        .edits
        .iter()
        .filter_map(|edit| {
            let accepted: Vec<_> = edit
                .changes
                .iter()
                .filter_map(|change| {
                    let check = checks.get(change.id.as_str())?;
                    (check.decision == "accept").then_some((change, *check))
                })
                .collect();
            if edit.together && accepted.len() < edit.changes.len() {
                return None;
            }
            let mut kept = accepted.into_iter();
            let (first, check) = kept.next()?;
            let (section, stated) = place(&first.location);
            Some(DocumentEdit {
                id: edit.id.clone(),
                title: super::render::clip(edit.title.trim_end_matches('.'), MAX_TITLE_CHARS),
                kind: edit.kind.clone(),
                page: first
                    .span
                    .as_ref()
                    .and_then(|span| page_of(span.start))
                    .or(stated),
                section,
                location: first.location.clone(),
                original: first.original.clone(),
                replacement: first.replacement.clone(),
                reason: edit.reason.clone(),
                check: check.reason.clone(),
                optional: edit.priority != "recommended",
                together: edit.together && edit.changes.len() > 1,
                requires: Vec::new(),
                retained: first.said_elsewhere(source, folded.as_ref()),
                span: first.span.as_ref().map(|span| (span.start, span.end)),
                more: kept
                    .map(|(change, _)| {
                        let (section, stated) = place(&change.location);
                        EditChange {
                            page: change
                                .span
                                .as_ref()
                                .and_then(|span| page_of(span.start))
                                .or(stated),
                            section,
                            original: change.original.clone(),
                            replacement: change.replacement.clone(),
                            span: change.span.as_ref().map(|span| (span.start, span.end)),
                        }
                    })
                    .collect(),
                ..Default::default()
            })
        })
        .collect();
    edits.sort_by_key(|edit| edit.span.map_or(usize::MAX, |(start, _)| start));

    let mut repeats = source
        .map(crate::pipeline::analyzers::prose::repeated_sentences)
        .unwrap_or_default();
    for row in &mut repeats {
        // The edit that changes a copy, first one that is about the repetition.
        row.edit = edits
            .iter()
            .filter(|edit| {
                std::iter::once(&edit.original)
                    .chain(edit.more.iter().map(|change| &change.original))
                    .any(|original| merge::has_words(original, &row.text))
            })
            .min_by_key(|edit| edit.kind != schemas::KINDS[0])
            .map(|edit| edit.id.clone())
            .unwrap_or_default();
    }

    let mut seen = HashSet::new();
    let questions = records
        .iter()
        .flat_map(|record| &record.edits.questions)
        .filter(|item| seen.insert(item.original.trim()))
        .map(|item| {
            let (section, stated) = place(&item.location);
            let pages: Vec<_> = source
                .iter()
                .flat_map(|text| text.match_indices(item.original.trim()))
                .filter_map(|(at, _)| page_of(at))
                .collect();
            // The editor's page picks one of several copies.
            let page = stated.filter(|page| pages.is_empty() || pages.contains(page));
            EditQuestion {
                page: page.or(pages.first().copied()),
                section,
                original: item.original.clone(),
                question: item.question.clone(),
            }
        })
        .collect();
    let gather = |lines: &dyn Fn(&Coverage) -> &Vec<String>| {
        let mut seen = HashSet::new();
        records
            .iter()
            .flat_map(|record| lines(&record.edits.coverage))
            .filter(|line| seen.insert(line.trim().to_lowercase()))
            .cloned()
            .collect::<Vec<_>>()
    };
    let mut caveats = gather(&|coverage| &coverage.caveats);
    caveats.extend(merged.dropped.iter().cloned());
    EditSet {
        schema_version: super::product::SCHEMA_VERSION,
        source_step_id: step_id.to_string(),
        source_hash: source_hash(source),
        edits,
        repeats,
        questions,
        sections: Vec::new(),
        reading: None,
        brief: EditBrief {
            title: String::new(),
            audience: text_at(brief, "/document/audience"),
            style: text_at(brief, "/style_target"),
            reviewed: gather(&|coverage| &coverage.reviewed),
            not_read: gather(&|coverage| &coverage.not_read),
            caveats,
        },
    }
}

/// The edit list of a finished run of this contract.
pub(super) fn from_outputs(
    outputs: &[StepOutput],
    brief: &Value,
    document: impl FnOnce() -> Option<String>,
) -> Option<EditSet> {
    let (step_id, verdicts) = outputs
        .iter()
        .filter(|output| !output.skipped && output.raw_text.contains(super::VERIFIED_V2))
        .filter_map(|output| {
            let verdicts = serde_json::from_str::<Verdicts>(&output.raw_text).ok()?;
            (verdicts.stage == super::VERIFIED_V2).then_some((output.step_id.as_str(), verdicts))
        })
        .next_back()?;
    let records = records(outputs);
    if records.is_empty() {
        return None;
    }
    let document = document();
    let merged = merge(document.as_deref(), &records);
    Some(build(
        step_id,
        &records,
        &merged,
        &verdicts,
        brief,
        document.as_deref(),
    ))
}

#[cfg(test)]
mod tests;
