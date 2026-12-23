//! The marks as the author sees them, with the versions that kept the meaning.
//! The record holds document text, not positions: the copy the steps read opens
//! with an inventory the saved document lacks, so places are found again in the
//! saved one when the list is published.
use super::{marked, reports, Mark, Marked, Passage};
use crate::models::{DocumentEdit, EditBrief, EditSection, EditSet, EditVersion, StepOutput};
use crate::pipeline::analyzers::prose::{page_at, passages};
use crate::pipeline::analyzers::{UpstreamReport, REPORT_MARKDOWN_KEY};
use crate::pipeline::editorial::product::{source_hash, text_at};
use crate::pipeline::editorial::v2::merge::{has_words, passage as passage_at, Folded};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::HashMap;

/// Marks the record this module writes, so a finished run is recognized.
const STAGE: &str = "prose-marks-v1";
const SCHEMA_VERSION: u32 = 2;

#[derive(Debug, Default, Deserialize)]
struct Checked {
    decisions: Vec<Decision>,
}

#[derive(Debug, Default, Deserialize)]
struct Decision {
    version: String,
    decision: String,
    #[allow(dead_code)]
    reason: String,
}

#[derive(Debug, Deserialize, Serialize)]
struct Record {
    stage: String,
    set: EditSet,
}

fn edit(mark: &Mark, passage: &Passage, allowed: &HashMap<String, bool>) -> DocumentEdit {
    let versions: Vec<EditVersion> = mark
        .versions
        .iter()
        .filter(|version| allowed.get(&version.id) == Some(&true))
        .map(|version| EditVersion {
            id: version
                .id
                .rsplit('.')
                .next()
                .unwrap_or_default()
                .to_string(),
            kind: version.kind.clone(),
            text: version.text.clone(),
            original: version.original.clone(),
        })
        .collect();
    let page = passage.pages.get(mark.sentences.0).copied().flatten();
    let place: Vec<_> = [
        Some(passage.section.clone()).filter(|name| !name.is_empty()),
        page.map(|page| format!("p. {page}")),
    ]
    .into_iter()
    .flatten()
    .collect();
    DocumentEdit {
        id: mark.id.clone(),
        kind: mark.pattern.clone(),
        page,
        section: crate::pipeline::editorial::render::clip(&passage.section, 60),
        location: place.join(", "),
        // Readers of the first suggestion only, such as an older release.
        replacement: versions
            .iter()
            .find(|version| version.original.is_empty())
            .map(|version| version.text.clone())
            .unwrap_or_default(),
        original: mark.original.clone(),
        reason: mark.why.clone(),
        optional: !mark.strong,
        words: mark.words.clone(),
        versions: Some(versions),
        question: mark.question.clone(),
        ..Default::default()
    }
}

/// How many marks each main section has, in document order.
fn sections(passages: &[Passage], marks: &[Mark]) -> Vec<EditSection> {
    let mut sections: Vec<EditSection> = Vec::new();
    for passage in passages {
        let index = match sections
            .iter()
            .position(|section| section.name == passage.chapter)
        {
            Some(index) => index,
            None => {
                sections.push(EditSection {
                    name: passage.chapter.clone(),
                    ..Default::default()
                });
                sections.len() - 1
            }
        };
        for mark in marks.iter().filter(|mark| mark.paragraph == passage.number) {
            if mark.strong {
                sections[index].strong += 1;
            } else {
                sections[index].likely += 1;
            }
        }
    }
    sections
}

fn assemble(source: &str, mut marked: Marked, checked: Vec<(String, Checked)>) -> EditSet {
    let passages = passages::read(source);
    marked.note_missing(&checked, "The meaning of the versions wasn’t checked for");
    let allowed: HashMap<String, bool> = checked
        .into_iter()
        .flat_map(|(_, report)| report.decisions)
        .map(|decision| {
            (
                decision.version.trim().to_string(),
                decision.decision == "accept",
            )
        })
        .collect();
    let edits: Vec<DocumentEdit> = marked
        .marks
        .iter()
        .filter_map(|mark| Some(edit(mark, passages.get(mark.paragraph - 1)?, &allowed)))
        .collect();
    let mut repeats = crate::pipeline::analyzers::prose::repeated_sentences(source);
    for row in &mut repeats {
        row.edit = edits
            .iter()
            .find(|edit| has_words(&edit.original, &row.text))
            .map(|edit| edit.id.clone())
            .unwrap_or_default();
    }
    EditSet {
        schema_version: SCHEMA_VERSION,
        sections: sections(&passages, &marked.marks),
        edits,
        repeats,
        brief: EditBrief {
            title: passages::title(source).unwrap_or_default(),
            reviewed: marked.read,
            not_read: marked.not_read,
            caveats: marked.notes,
            ..Default::default()
        },
        ..Default::default()
    }
}

/// The last step's product, with the report as Markdown.
pub(super) fn publish(source: &str, upstream: &[UpstreamReport]) -> Result<Value, String> {
    let set = assemble(source, marked(upstream)?, reports::<Checked>(upstream));
    let markdown = crate::pipeline::editorial::render::report(&set)?;
    let record = Record {
        stage: STAGE.into(),
        set,
    };
    let mut value = super::to_value(&record)?;
    value[REPORT_MARKDOWN_KEY] = json!(markdown);
    Ok(value)
}

/// The place in the saved document that `edit` means, of possibly several.
fn locate(document: &str, folded: &Folded, edit: &DocumentEdit) -> Option<(usize, usize)> {
    let places = folded.find(document, &edit.original);
    let place = match &places[..] {
        [only] => only,
        several => {
            let mut on_page = several
                .iter()
                .filter(|place| edit.page.is_some() && page_at(document, place.start) == edit.page);
            let first = on_page.next()?;
            if on_page.next().is_some() {
                return None;
            }
            first
        }
    };
    Some((place.start, place.end))
}

/// The list a finished run published, placed in its saved document.
pub(in super::super) fn from_outputs(
    outputs: &[StepOutput],
    brief: &Value,
    document: impl FnOnce() -> Option<String>,
) -> Option<EditSet> {
    let (step_id, record) = outputs
        .iter()
        .filter(|output| !output.skipped && output.raw_text.contains(STAGE))
        .filter_map(|output| {
            let record: Record = serde_json::from_str(&output.raw_text).ok()?;
            (record.stage == STAGE).then_some((output.step_id.clone(), record))
        })
        .next_back()?;
    let mut set = record.set;
    let document = document();
    if let Some(document) = &document {
        let folded = Folded::new(document);
        for edit in &mut set.edits {
            edit.span = locate(document, &folded, edit);
            // The document's own spacing, so the text it replaces is exact.
            if let Some((start, end)) = edit.span {
                edit.original = passage_at(document, &(start..end));
            }
        }
    }
    set.source_step_id = step_id;
    set.source_hash = source_hash(document.as_deref());
    set.brief.audience = text_at(brief, "/document/audience");
    Some(set)
}
