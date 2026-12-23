//! Finds every proposed change in the document and joins the editors' lists
//! into one set that can be applied together. What can't be found, or what
//! would undo another change, is left out and said so; nothing is rewritten.
use super::Record;
use crate::models::RetainedPassage;
use crate::pipeline::analyzers::prose::{page_at, page_mark_length};
use std::ops::Range;

#[derive(Clone, Debug)]
pub(in super::super) struct Located {
    /// "opening-3.1": the editor, its third edit, that edit's first change.
    pub id: String,
    pub location: String,
    /// The document's own text, whatever small slips the quotation had.
    pub original: String,
    pub replacement: String,
    pub keeps: Vec<String>,
    pub elsewhere: Vec<String>,
    /// None only when the document's text is not at hand.
    pub span: Option<Range<usize>>,
}

impl Located {
    /// Where the document has `quote` outside the passage this changes.
    pub fn copy_elsewhere(&self, source: &str, folded: &Folded, quote: &str) -> Option<usize> {
        let changed = self.span.clone().unwrap_or_default();
        folded
            .find(source, quote)
            .iter()
            .find(|copy| !overlaps(copy, &changed))
            .map(|copy| copy.start)
    }

    /// The passages the editor says still make the claim.
    pub fn said_elsewhere(
        &self,
        source: Option<&str>,
        folded: Option<&Folded>,
    ) -> Vec<RetainedPassage> {
        self.elsewhere
            .iter()
            .map(|quote| RetainedPassage {
                page: source.zip(folded).and_then(|(text, folded)| {
                    page_at(text, self.copy_elsewhere(text, folded, quote)?)
                }),
                text: quote.clone(),
            })
            .collect()
    }
}

#[derive(Clone, Debug)]
pub(in super::super) struct MergedEdit {
    pub id: String,
    pub title: String,
    pub kind: String,
    pub priority: String,
    pub reason: String,
    /// Kept or left out as a set.
    pub together: bool,
    pub changes: Vec<Located>,
}

#[derive(Clone, Debug, Default)]
pub(in super::super) struct Merged {
    pub edits: Vec<MergedEdit>,
    /// What was left out, for Details.
    pub dropped: Vec<String>,
}

/// Whether `passage` has the words of `sentence`, whatever its spacing and
/// punctuation.
pub(in super::super) fn has_words(passage: &str, sentence: &str) -> bool {
    let key = |text: &str| {
        text.chars()
            .filter(|c| c.is_alphanumeric())
            .flat_map(char::to_lowercase)
            .collect::<String>()
    };
    key(passage).contains(&key(sentence))
}

/// The document's own words at `span`, without the mark of a page they cross.
pub(in super::super) fn passage(source: &str, span: &Range<usize>) -> String {
    let text = &source[span.clone()];
    let Some((at, length)) = text
        .match_indices("<!--")
        .find_map(|(at, _)| Some((at, page_mark_length(&text[at..])?)))
    else {
        return text.to_string();
    };
    let after = passage(source, &(span.start + at + length..span.end));
    format!("{} {}", text[..at].trim_end(), after.trim_start())
}

/// The text with runs of spaces, page marks, and typographic variants made
/// alike, and the source offset of each of its bytes.
pub(in super::super) struct Folded {
    text: String,
    offsets: Vec<usize>,
}

impl Folded {
    pub fn new(source: &str) -> Self {
        let mut text = String::with_capacity(source.len());
        let mut offsets = Vec::with_capacity(source.len() + 1);
        let mut resume = 0;
        for (at, character) in source.char_indices() {
            if at < resume {
                continue;
            }
            let mark = (character == '<')
                .then(|| page_mark_length(&source[at..]))
                .flatten();
            resume = at + mark.unwrap_or_default();
            let folded = match character {
                c if c.is_whitespace() || mark.is_some() => {
                    if text.ends_with(' ') {
                        continue;
                    }
                    ' '
                }
                '“' | '”' | '„' => '"',
                '‘' | '’' | '‚' => '\'',
                '–' | '—' | '‐' | '‑' | '−' => '-',
                other => other,
            };
            text.push(folded);
            offsets.extend(std::iter::repeat_n(at, folded.len_utf8()));
        }
        offsets.push(source.len());
        Self { text, offsets }
    }

    /// Whether this text has the words of `other`.
    pub fn has(&self, other: &Folded) -> bool {
        let other = other.text.trim();
        !other.is_empty() && self.text.contains(other)
    }

    /// Every place `quote` occurs, as spans of the source.
    pub fn find(&self, source: &str, quote: &str) -> Vec<Range<usize>> {
        let quote = Folded::new(quote.trim()).text;
        if quote.is_empty() {
            return Vec::new();
        }
        self.text
            .match_indices(&quote)
            .map(|(at, _)| {
                let last = self.offsets[at + quote.len() - 1];
                let end = last + source[last..].chars().next().map_or(0, char::len_utf8);
                self.offsets[at]..end
            })
            .collect()
    }
}

/// The one place in the document a change means, or None if it isn't clear.
fn locate(source: &str, folded: &Folded, change: &super::Change) -> Option<Range<usize>> {
    let places = folded.find(source, &change.original);
    if places.len() <= 1 {
        return places.into_iter().next();
    }
    // The text around it, then the page it was said to be on, tell copies of
    // a repeated sentence apart.
    let near = |place: &&Range<usize>| {
        let before = Folded::new(&source[..place.start]).text;
        let after = Folded::new(&source[place.end..]).text;
        let prefix = Folded::new(change.prefix.trim()).text;
        let suffix = Folded::new(change.suffix.trim()).text;
        (!prefix.is_empty() || !suffix.is_empty())
            && before.trim_end().ends_with(prefix.trim())
            && after.trim_start().starts_with(suffix.trim())
    };
    let around: Vec<_> = places.iter().filter(near).collect();
    if let [place] = around[..] {
        return Some(place.clone());
    }
    let (_, page) = super::super::product::place(&change.location);
    let on_page: Vec<_> = places
        .iter()
        .filter(|place| page.is_some() && page_at(source, place.start) == page)
        .collect();
    match on_page[..] {
        [place] => Some(place.clone()),
        _ => None,
    }
}

fn overlaps(a: &Range<usize>, b: &Range<usize>) -> bool {
    a.start < b.end && b.start < a.end
}

pub(in super::super) fn merge(source: Option<&str>, records: &[Record]) -> Merged {
    let folded = source.map(Folded::new);
    let mut merged = Merged::default();
    let mut unfound = 0;
    let mut overlapping = 0;
    // Recommended edits claim their passages before optional ones.
    let mut order: Vec<(usize, &Record, usize)> = Vec::new();
    for record in records {
        for (index, proposal) in record.edits.edits.iter().enumerate() {
            order.push((
                usize::from(proposal.priority != "recommended"),
                record,
                index,
            ));
        }
    }
    order.sort_by_key(|(rank, _, _)| *rank);
    let mut taken: Vec<Range<usize>> = Vec::new();
    // A deletion that relies on another passage keeps that passage.
    let mut relied_on: Vec<Range<usize>> = Vec::new();
    for (_, record, index) in order {
        let proposal = &record.edits.edits[index];
        let id = format!("{}-{}", record.part, index + 1);
        let mut changes = Vec::new();
        let claimed = (taken.len(), relied_on.len());
        let left_out = unfound + overlapping;
        for (number, change) in proposal.changes.iter().enumerate() {
            let span = match (source, &folded) {
                (Some(source), Some(folded)) => {
                    let Some(span) = locate(source, folded, change) else {
                        unfound += 1;
                        continue;
                    };
                    let deletes = change.replacement.trim().is_empty();
                    // Each copy the deletion points to that stays as it is.
                    let mut elsewhere = Vec::new();
                    let mut lost = false;
                    for quote in change.said_elsewhere.iter().filter(|_| deletes) {
                        let mut copies = folded.find(source, quote);
                        copies.retain(|copy| !overlaps(copy, &span));
                        let any = !copies.is_empty();
                        copies.retain(|copy| !taken.iter().any(|other| overlaps(other, copy)));
                        lost |= any && copies.is_empty();
                        elsewhere.extend(copies.into_iter().next());
                    }
                    if lost
                        || taken.iter().any(|other| overlaps(other, &span))
                        || (deletes && relied_on.iter().any(|other| overlaps(other, &span)))
                    {
                        overlapping += 1;
                        continue;
                    }
                    if source[span.clone()] == *change.replacement {
                        continue;
                    }
                    taken.push(span.clone());
                    relied_on.extend(elsewhere);
                    Some(span)
                }
                _ => None,
            };
            changes.push(Located {
                id: format!("{id}.{}", number + 1),
                location: change.location.clone(),
                original: match (source, &span) {
                    (Some(source), Some(span)) => passage(source, span),
                    _ => change.original.clone(),
                },
                replacement: change.replacement.trim().to_string(),
                keeps: change.keeps.clone(),
                elsewhere: change.said_elsewhere.clone(),
                span,
            });
        }
        if proposal.together && unfound + overlapping > left_out {
            // The rest would leave half of a move or a note without its mark.
            taken.truncate(claimed.0);
            relied_on.truncate(claimed.1);
            continue;
        }
        if !changes.is_empty() {
            merged.edits.push(MergedEdit {
                id,
                title: proposal.title.trim().to_string(),
                kind: proposal.kind.clone(),
                priority: proposal.priority.clone(),
                reason: proposal.reason.clone(),
                together: proposal.together,
                changes,
            });
        }
    }
    let counted = |count: usize, one: &str, many: &str| match count {
        0 => None,
        1 => Some(format!("1 {one}")),
        _ => Some(format!("{count} {many}")),
    };
    merged.dropped.extend(counted(
        unfound,
        "suggestion was left out because its passage could not be found in the document.",
        "suggestions were left out because their passages could not be found in the document.",
    ));
    merged.dropped.extend(counted(
        overlapping,
        "suggestion was left out because another edit changes the same text.",
        "suggestions were left out because another edit changes the same text.",
    ));
    merged
}

/// The quotations of an editor's record that aren't in the document.
pub(super) fn unmatched<'a>(source: &str, record: &'a super::Edits) -> (usize, Vec<&'a str>) {
    let folded = Folded::new(source);
    let changes: Vec<_> = record
        .edits
        .iter()
        .flat_map(|proposal| &proposal.changes)
        .collect();
    let missing = changes
        .iter()
        .filter(|change| locate(source, &folded, change).is_none())
        .map(|change| change.original.as_str())
        .collect();
    (changes.len(), missing)
}

/// The document with every located change made. Later spans go first, so
/// earlier offsets hold.
pub(super) fn apply(source: &str, merged: &Merged) -> String {
    let mut changes: Vec<_> = merged
        .edits
        .iter()
        .flat_map(|edit| &edit.changes)
        .filter_map(|change| Some((change.span.clone()?, change.replacement.as_str())))
        .collect();
    changes.sort_by_key(|(span, _)| std::cmp::Reverse(span.start));
    let mut result = source.to_string();
    for (mut span, replacement) in changes {
        // A deleted sentence takes the space after it along.
        if replacement.is_empty() && result[span.end..].starts_with(' ') {
            span.end += 1;
        }
        result.replace_range(span, replacement);
    }
    result
}
