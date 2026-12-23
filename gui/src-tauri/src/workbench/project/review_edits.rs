//! Turns the edits a researcher accepted in a Review into proposed changes to
//! the LaTeX a project holds. Nothing here writes a file: a plan carries each
//! file's new text, which the app puts in a private copy for Assistant edits.
//!
//! - `tokens` reads LaTeX and text from its PDF into the same words.
//! - `align` finds a passage in the source.
//! - `rewrite` writes only the words that differ, or says why it can't.
//! - `paper` picks the LaTeX to look in and reads it.

mod align;
mod paper;
mod rewrite;
mod tokens;

pub use paper::{review_edit_plan, EditPlan};
pub use rewrite::Reason;

use super::map::tex::without_comments;
use align::{align, Fate, Index, Match};
use rewrite::{rewrite, Source, Splice, Text};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::ops::Range;
use tokens::{Kind, Token};

/// Words of the surrounding text that tell copies of a passage apart.
const CONTEXT: usize = 15;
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
}

/// The places the accepted edits change, with the text the author chose and the
/// text around it in the document the Review read.
pub fn accepted_changes(
    set: &crate::models::EditSet,
    document: Option<&str>,
    accepted: &[crate::models::EditChoice],
) -> Vec<AcceptedChange> {
    // Positions count only in the text they were taken from.
    let document = document.unwrap_or_default();
    let current =
        set.source_hash == crate::pipeline::editorial::product::source_hash(Some(document));
    let around = |span: Option<(usize, usize)>, original: &str| {
        let span = span
            .filter(|(start, end)| current && document.get(*start..*end).is_some())
            .or_else(|| {
                let start = document.find(original)?;
                Some((start, start + original.len()))
            });
        let Some((start, end)) = span else {
            return Default::default();
        };
        let mut from = start.saturating_sub(SURROUNDING);
        while !document.is_char_boundary(from) {
            from -= 1;
        }
        let mut to = (end + SURROUNDING).min(document.len());
        while !document.is_char_boundary(to) {
            to += 1;
        }
        (
            document[from..start].to_string(),
            document[end..to].to_string(),
        )
    };
    let mut changes = Vec::new();
    for edit in set.edits.iter().filter_map(|edit| edit.chosen(accepted)) {
        let first = (edit.page, &edit.original, &edit.replacement, edit.span);
        let more = edit.more.iter().map(|change| {
            (
                change.page,
                &change.original,
                &change.replacement,
                change.span,
            )
        });
        for (place, (page, original, replacement, span)) in
            std::iter::once(first).chain(more).enumerate()
        {
            let (before, after) = around(span, original);
            changes.push(AcceptedChange {
                edit: edit.id.clone(),
                place,
                page,
                original: original.clone(),
                replacement: replacement.clone(),
                before,
                after,
                copies: document.matches(original.as_str()).count().max(1),
                together: edit.together,
            });
        }
    }
    changes
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Placed {
    pub edit: String,
    pub place: usize,
    pub path: String,
    pub line: usize,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Unplaced {
    pub edit: String,
    pub place: usize,
    pub page: Option<u32>,
    pub reason: Reason,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EditedFile {
    pub path: String,
    pub content: String,
}

#[derive(Debug, Clone, Default)]
pub struct Plan {
    /// Only the files that change.
    pub files: Vec<EditedFile>,
    pub placed: Vec<Placed>,
    pub unplaced: Vec<Unplaced>,
}

struct File<'a> {
    path: &'a str,
    raw: &'a str,
    clean: String,
    /// Its tokens among everyone's.
    tokens: Range<usize>,
}

/// The paper's files as one run of tokens.
struct Corpus<'a> {
    files: Vec<File<'a>>,
    tokens: Vec<Token>,
    index: Index,
    formulas: HashMap<String, String>,
}

impl<'a> Corpus<'a> {
    fn new(files: &'a [(String, String)]) -> Self {
        let mut tokens = Vec::new();
        let mut formulas = HashMap::new();
        let files = files
            .iter()
            .map(|(path, raw)| {
                let clean = without_comments(raw);
                let start = tokens.len();
                tokens.extend(tokens::tex(&clean));
                let end = tokens.len();
                for token in &tokens[start..] {
                    if token.kind == Kind::Math && raw[token.start..].starts_with('$') {
                        formulas
                            .entry(token.key.clone())
                            .or_insert_with(|| raw[token.start..token.end].to_string());
                    }
                }
                // No passage runs from one file into the next.
                tokens.push(Token {
                    kind: Kind::Break,
                    key: String::new(),
                    start: clean.len(),
                    end: clean.len(),
                });
                File {
                    path,
                    raw,
                    clean,
                    tokens: start..end,
                }
            })
            .collect();
        let index = Index::new(&tokens);
        Self {
            files,
            tokens,
            index,
            formulas,
        }
    }

    fn file(&self, token: usize) -> Option<usize> {
        self.files
            .iter()
            .position(|file| file.tokens.contains(&token))
    }

    /// How much of the text right around a passage is right around `span`
    /// too, from 0 to 1. The words have to come in the same order.
    fn surroundings(&self, change: &Reading, span: &Range<usize>) -> f32 {
        let words = |tokens: &[Token]| -> Vec<String> {
            tokens
                .iter()
                .filter(|token| token.kind == Kind::Word)
                .map(|token| token.key.to_lowercase())
                .collect()
        };
        let last = self.tokens.len();
        let pairs = [
            (
                &change.before,
                span.start.saturating_sub(CONTEXT * 2)..span.start,
            ),
            (&change.after, span.end..(span.end + CONTEXT * 2).min(last)),
        ];
        let (mut shared, mut total) = (0, 0);
        for (context, range) in pairs {
            let (here, there) = (words(context), words(&self.tokens[range]));
            total += here.len();
            shared += in_order(&here, &there);
        }
        shared as f32 / total.max(5) as f32
    }

    /// The one place in the source that `change` means.
    fn find(&self, change: &Reading) -> Result<Match, Reason> {
        let passage = &change.old.tokens;
        let allowed = if passage.len() < 6 {
            0.0
        } else {
            0.5 + passage.len() as f32 * 0.06
        };
        let mut found: Vec<Match> = Vec::new();
        for window in self.index.candidates(passage, self.tokens.len()) {
            let Some(reading) = align(passage, &self.tokens[window.clone()], window.start) else {
                continue;
            };
            let anchored = |fate: Option<&Fate>| !matches!(fate, None | Some(Fate::Lost));
            if reading.cost <= allowed
                && anchored(reading.fates.first())
                && anchored(reading.fates.last())
                && !found.iter().any(|other| other.span == reading.span)
            {
                found.push(reading);
            }
        }
        let mut scored: Vec<(f32, Match)> = found
            .into_iter()
            .map(|reading| (self.surroundings(change, &reading.span), reading))
            .collect();
        scored.sort_by(|a, b| b.0.total_cmp(&a.0));
        let (score, best) = match &scored[..] {
            [] => return Err(Reason::NotFound),
            [only] => only,
            [first, second, ..] if first.0 - second.0 >= 0.2 => first,
            _ => return Err(Reason::Several),
        };
        // The other copies may be gone, and this one not the one meant.
        if change.copies > 1 && *score < 0.35 {
            return Err(Reason::NotFound);
        }
        Ok(best.clone())
    }
}

/// The most words two lists share in the same order.
fn in_order(a: &[String], b: &[String]) -> usize {
    let mut row = vec![0; b.len() + 1];
    for word in a {
        let mut corner = 0;
        for (at, other) in b.iter().enumerate() {
            let above = row[at + 1];
            row[at + 1] = if word == other {
                corner + 1
            } else {
                above.max(row[at])
            };
            corner = above;
        }
    }
    row[b.len()]
}

/// A change with both of its texts read.
struct Reading<'a> {
    old: Text<'a>,
    new: Text<'a>,
    before: Vec<Token>,
    after: Vec<Token>,
    copies: usize,
}

fn last(tokens: Vec<Token>) -> Vec<Token> {
    let from = tokens.len().saturating_sub(CONTEXT);
    tokens[from..].to_vec()
}

/// Work out each change's place in `files`. `tex` says the Review read LaTeX
/// rather than a PDF or Word file.
pub fn plan(files: &[(String, String)], changes: &[AcceptedChange], tex: bool) -> Plan {
    let corpus = Corpus::new(files);
    let read = |text: &str| {
        if tex {
            tokens::tex(&without_comments(text))
        } else {
            tokens::readable(text)
        }
    };
    // A footnote quoted with its number is found without it.
    let unnumbered = |text: &str| {
        let mut tokens = read(text);
        if tokens.len() > 1 && tokens[0].kind == Kind::Note {
            tokens.remove(0);
        }
        tokens
    };
    let mut plan = Plan::default();
    // For each file, the splices that go in and the change each belongs to.
    let mut splices: Vec<Vec<(usize, Splice)>> = vec![Vec::new(); corpus.files.len()];
    let mut placed: Vec<Option<(usize, usize)>> = vec![None; changes.len()];
    let mut refused: Vec<Option<Reason>> = vec![None; changes.len()];
    for (number, change) in changes.iter().enumerate() {
        let reading = Reading {
            old: Text {
                raw: &change.original,
                tokens: unnumbered(&change.original),
            },
            new: Text {
                raw: &change.replacement,
                tokens: unnumbered(&change.replacement),
            },
            before: last(read(&change.before)),
            after: read(&change.after).into_iter().take(CONTEXT).collect(),
            copies: change.copies,
        };
        let result = corpus.find(&reading).and_then(|found| {
            let index = corpus.file(found.span.start).ok_or(Reason::NotFound)?;
            let file = &corpus.files[index];
            if !file.tokens.contains(&(found.span.end - 1)) {
                return Err(Reason::NotFound);
            }
            let source = Source {
                raw: file.raw,
                clean: &file.clean,
                tokens: &corpus.tokens,
                formulas: &corpus.formulas,
            };
            let made = rewrite(&source, &reading.old, &reading.new, &found, tex)?;
            let start = corpus.tokens[found.span.start].start;
            let taken = &mut splices[index];
            let mut fresh = Vec::new();
            for mut splice in made {
                // Neighboring deletions can both claim the space between them.
                for (_, other) in taken.iter() {
                    let shared = splice.range.start.max(other.range.start)
                        ..splice.range.end.min(other.range.end);
                    if shared.start >= shared.end
                        || !(splice.text.is_empty() && other.text.is_empty())
                        || !file.raw[shared.clone()].trim().is_empty()
                    {
                        continue;
                    }
                    if other.range.start <= splice.range.start {
                        splice.range.start = shared.end;
                    } else {
                        splice.range.end = shared.start;
                    }
                }
                let clash = |other: &Splice| {
                    splice.range.start < other.range.end && other.range.start < splice.range.end
                        || splice.range == other.range
                };
                match taken.iter().find(|(_, other)| clash(other)) {
                    // Taking out what is already gone changes nothing.
                    Some((_, other))
                        if splice.text.is_empty()
                            && other.text.is_empty()
                            && other.range.start <= splice.range.start
                            && splice.range.end <= other.range.end => {}
                    Some(_) => return Err(Reason::Overlap),
                    None => fresh.push((number, splice)),
                }
            }
            taken.extend(fresh);
            Ok((index, start))
        });
        match result {
            Ok(place) => placed[number] = Some(place),
            Err(reason) => refused[number] = Some(reason),
        }
    }
    // Half of a set is worse than none of it.
    for (number, change) in changes.iter().enumerate() {
        let broken = change.together
            && changes
                .iter()
                .zip(&refused)
                .any(|(other, reason)| other.edit == change.edit && reason.is_some());
        if broken && placed[number].take().is_some() {
            refused[number] = changes
                .iter()
                .zip(&refused)
                .find(|(other, reason)| other.edit == change.edit && reason.is_some())
                .and_then(|(_, reason)| *reason);
            for file in &mut splices {
                file.retain(|(owner, _)| *owner != number);
            }
        }
    }
    for (number, change) in changes.iter().enumerate() {
        if let Some((index, at)) = placed[number] {
            let file = &corpus.files[index];
            plan.placed.push(Placed {
                edit: change.edit.clone(),
                place: change.place,
                path: file.path.to_string(),
                line: file.raw[..at].matches('\n').count() + 1,
            });
        } else if let Some(reason) = refused[number] {
            plan.unplaced.push(Unplaced {
                edit: change.edit.clone(),
                place: change.place,
                page: change.page,
                reason,
            });
        }
    }
    for (file, mut splices) in corpus.files.iter().zip(splices) {
        if splices.is_empty() {
            continue;
        }
        splices.sort_by_key(|(_, splice)| std::cmp::Reverse(splice.range.start));
        let mut content = file.raw.to_string();
        for (_, splice) in splices {
            content.replace_range(splice.range, &splice.text);
        }
        plan.files.push(EditedFile {
            path: file.path.to_string(),
            content,
        });
    }
    plan
}

#[cfg(test)]
mod tests;
