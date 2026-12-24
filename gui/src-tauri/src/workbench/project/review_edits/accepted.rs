//! The places the accepted edits change in the document the Review read, each
//! with what is around it: a passage can be there more than once.

use crate::models::{DocumentEdit, EditChoice, EditSet, ReadParagraph};
use serde::{Deserialize, Serialize};

/// The bytes of the document on each side that hold at least that many.
const SURROUNDING: usize = 400;

/// One place an accepted edit changes, copied from a finished Review.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AcceptedChange {
    pub edit: String,
    /// Its position among the edit's places, from 0.
    pub place: usize,
    #[serde(default)]
    pub page: Option<u32>,
    pub original: String,
    pub replacement: String,
    /// The document's text on each side.
    pub before: String,
    pub after: String,
    /// How often the document has the passage.
    pub copies: usize,
    /// The edit's places only work as a set.
    #[serde(default)]
    pub together: bool,
    /// It is a whole paragraph in the author's own wording.
    #[serde(default)]
    pub whole: bool,
    /// The LaTeX that wording was written from.
    #[serde(default)]
    pub source: Option<String>,
    /// What a whole paragraph had to keep, as the document prints it.
    #[serde(default)]
    pub keep: Vec<String>,
}

fn single_spaced(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// The document a Review read, to find the places of its edits in.
struct Reviewed<'a> {
    set: &'a EditSet,
    text: &'a str,
    /// The text whatever its line breaks, to count copies in.
    flat: String,
    /// The edits' positions are for this text.
    current: bool,
}

impl<'a> Reviewed<'a> {
    fn new(set: &'a EditSet, document: Option<&'a str>) -> Self {
        let text = document.unwrap_or_default();
        Self {
            set,
            text,
            flat: single_spaced(text),
            current: set.source_hash
                == crate::pipeline::editorial::product::source_hash(Some(text)),
        }
    }

    fn paragraphs(&self) -> &[ReadParagraph] {
        self.set.reading.as_ref().map_or(&[], |r| &r.paragraphs)
    }

    /// How often the document has a passage.
    fn copies(&self, original: &str) -> usize {
        if original.is_empty() {
            return 1;
        }
        // Its paragraphs leave out what interrupts them in the document.
        let read = self.paragraphs().iter();
        let read = read.map(|paragraph| paragraph.text.matches(original).count());
        let flat = self.flat.matches(&single_spaced(original)).count();
        flat.max(read.sum()).max(1)
    }

    /// The document's text on each side of a passage. Without a position it
    /// says nothing of a passage that is there more than once.
    fn around(
        &self,
        span: Option<(usize, usize)>,
        original: &str,
        copies: usize,
    ) -> Option<(String, String)> {
        let document = self.text;
        let (start, end) = span
            .filter(|(start, end)| self.current && document.get(*start..*end).is_some())
            .or_else(|| {
                let start = document.find(original).filter(|_| copies == 1)?;
                Some((start, start + original.len()))
            })?;
        let mut from = start.saturating_sub(SURROUNDING);
        while !document.is_char_boundary(from) {
            from -= 1;
        }
        let mut to = (end + SURROUNDING).min(document.len());
        while !document.is_char_boundary(to) {
            to += 1;
        }
        Some((
            document[from..start].to_string(),
            document[end..to].to_string(),
        ))
    }

    /// The same from paragraph `number`, which has the passage, and those next
    /// to it.
    fn in_paragraph(&self, number: u32, original: &str) -> Option<(String, String)> {
        let at = usize::try_from(number).ok()?.checked_sub(1)?;
        let paragraph = self.paragraphs().get(at)?;
        let (before, after) = paragraph.text.split_once(original)?;
        if after.contains(original) {
            return None;
        }
        // A footnote is listed after its paragraph, and isn't next to it.
        let near = |other: &&ReadParagraph| other.footnote == paragraph.footnote;
        let last = self.paragraphs()[..at].iter().rfind(near);
        let next = self.paragraphs()[at + 1..].iter().find(near);
        Some((
            format!("{}\n\n{before}", last.map_or("", |last| &last.text)),
            format!("{after}\n\n{}", next.map_or("", |next| &next.text)),
        ))
    }

    /// Every place `edit` changes.
    fn places(&self, edit: &DocumentEdit) -> Vec<AcceptedChange> {
        let first = (edit.page, &edit.original, &edit.replacement, edit.span);
        let more = edit.more.iter().map(|change| {
            (
                change.page,
                &change.original,
                &change.replacement,
                change.span,
            )
        });
        std::iter::once(first)
            .chain(more)
            .enumerate()
            .map(|(place, (page, original, replacement, span))| {
                let copies = self.copies(original);
                let paragraph = edit.paragraph.filter(|_| place == 0);
                let (before, after) = self
                    .around(span, original, copies)
                    .or_else(|| self.in_paragraph(paragraph?, original))
                    .unwrap_or_default();
                AcceptedChange {
                    edit: edit.id.clone(),
                    place,
                    page,
                    original: original.clone(),
                    replacement: replacement.clone(),
                    before,
                    after,
                    copies,
                    together: edit.together,
                    whole: edit.whole,
                    source: None,
                    keep: edit.keep.clone(),
                }
            })
            .collect()
    }
}

/// The places the accepted edits change, with the text the author chose and the
/// text around it in the document the Review read. A paragraph the author wrote
/// anew takes the place of every edit inside it.
pub fn accepted_changes(
    set: &EditSet,
    document: Option<&str>,
    accepted: &[EditChoice],
) -> Vec<AcceptedChange> {
    let reviewed = Reviewed::new(set, document);
    let chosen: Vec<DocumentEdit> = set
        .edits
        .iter()
        .filter_map(|edit| edit.chosen(accepted))
        .collect();
    let rewritten: Vec<Option<u32>> = chosen
        .iter()
        .filter(|edit| edit.whole)
        .map(|edit| edit.paragraph)
        .collect();
    chosen
        .iter()
        .filter(|edit| {
            edit.whole || edit.paragraph.is_none() || !rewritten.contains(&edit.paragraph)
        })
        .flat_map(|edit| {
            let mut changes = reviewed.places(edit);
            let source = accepted
                .iter()
                .find(|choice| choice.edit == edit.id && choice.text.is_some())
                .and_then(|choice| choice.source.clone());
            if let Some(change) = changes.first_mut() {
                change.source = source.filter(|source| !source.trim().is_empty());
            }
            changes
        })
        .collect()
}

/// The passage `id` names, to find in the LaTeX before the author writes.
pub fn passage(set: &EditSet, document: Option<&str>, id: &str) -> Option<AcceptedChange> {
    let edit = set.edits.iter().find(|edit| edit.id == id)?;
    Reviewed::new(set, document).places(edit).into_iter().next()
}
