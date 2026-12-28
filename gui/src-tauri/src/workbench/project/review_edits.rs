//! Turns the edits a researcher accepted in a Review into proposed changes to
//! the LaTeX a project holds. Nothing here writes a file: a plan carries each
//! file's new text, which the app puts in a private copy for Assistant edits.
//!
//! - `accepted` lists the places the accepted edits change in the document.
//! - `tokens` reads LaTeX and text from its PDF into the same words.
//! - `dollars` tells formulas from amounts of money.
//! - `align` finds a passage in the source.
//! - `rewrite` writes only the words that differ, or says why it can't.
//! - `after` tells what would lose its sentence when one is taken out.
//! - `printed` tells a number that a reference or macro prints from one that is
//!   spelled out.
//! - `done` notices an edit that the LaTeX already has.
//! - `typed` writes the signs an author typed as LaTeX.
//! - `own` puts in a whole paragraph the author wrote as LaTeX, and gives them
//!   the LaTeX to write it from.
//! - `missing` says what such a paragraph no longer has.
//! - `nearest` finds where to look when the LaTeX reads differently.
//! - `paper` picks the LaTeX to look in and reads it.

mod accepted;
mod after;
mod align;
mod dollars;
mod done;
mod missing;
mod nearest;
mod own;
mod paper;
mod printed;
mod rewrite;
mod tokens;
mod typed;

pub use accepted::{accepted_changes, passage, AcceptedChange};
pub use nearest::Near;
pub use paper::{paragraph_source, review_edit_plan, EditPlan, ParagraphSource};
pub use rewrite::Reason;

use super::map::tex::without_comments;
use align::{align, Fate, Index, Match};
use done::{Among, Old};
use nearest::nearest;
use rewrite::{hanging, last_first, rewrite, Source, Splice, Text};
use serde::Serialize;
use std::borrow::Cow;
use std::collections::HashMap;
use std::ops::Range;
use tokens::{Kind, Token};
use typed::{as_tex, is_plain, needs_latex};

/// Words of the surrounding text that tell copies of a passage apart.
const CONTEXT: usize = 15;

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Placed {
    pub edit: String,
    pub place: usize,
    pub path: String,
    pub line: usize,
    /// What a paragraph in the author's own wording no longer has.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub missing: Vec<String>,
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
    /// How many changes the files already have. They are neither proposed
    /// again nor left to make.
    pub done: usize,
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

    /// The words right around a passage and those right around `span`, before
    /// and after.
    fn around(&self, change: &Reading, span: &Range<usize>) -> [(Vec<String>, Vec<String>); 2] {
        let before = span.start.saturating_sub(CONTEXT * 2)..span.start;
        let after = span.end..(span.end + CONTEXT * 2).min(self.tokens.len());
        [(&change.before, before), (&change.after, after)]
            .map(|(here, there)| (words(here).collect(), words(&self.tokens[there]).collect()))
    }

    /// How much of the text right around a passage is right around `span`
    /// too, from 0 to 1. The words have to come in the same order.
    fn surroundings(&self, change: &Reading, span: &Range<usize>) -> f32 {
        let (mut shared, mut total) = (0, 0);
        for (here, there) in self.around(change, span) {
            total += here.len();
            shared += in_order(&here, &there);
        }
        shared as f32 / total.max(5) as f32
    }

    /// Whether `span`, where the words `differing` read otherwise, is still the
    /// place `change` means and not a sentence much like it: the text matches
    /// on both sides, and doesn't differ there in the same words.
    fn is_the_place(&self, change: &Reading, span: &Range<usize>, differing: &[String]) -> bool {
        // The document can have the other sentence right beside this one.
        let there: Vec<String> = words(&self.tokens[span.clone()]).collect();
        let passage: Vec<String> = words(&change.old.tokens).collect();
        let [before, after] = &change.beside;
        let next = |beside: &[String], seen: &[String]| {
            !seen.is_empty() && in_order(seen, beside) >= in_order(seen, &passage)
        };
        if next(before, &there[there.len().saturating_sub(before.len())..])
            || next(after, &there[..after.len().min(there.len())])
        {
            return false;
        }
        let sides = self.around(change, span);
        let telling = |word: &&String| word.chars().count() > 3;
        sides.iter().map(|(here, _)| here.len()).sum::<usize>() >= 5
            && sides.iter().all(|(here, there)| {
                in_order(here, there) * 5 >= here.len() * 3
                    && !differing
                        .iter()
                        .filter(telling)
                        .any(|word| here.contains(word) && !there.contains(word))
            })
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
        let mut windows = self.index.candidates(passage, self.tokens.len());
        while let Some(window) = windows.pop() {
            let Some(reading) = align(passage, &self.tokens[window.clone()], window.start) else {
                continue;
            };
            // With another word or stop there, or "schools" for "Schools", the
            // sentence starts before or goes on after the match.
            let anchored = |index: usize| match reading.fates[index] {
                Fate::Lost => false,
                Fate::Near(at) if passage[index].kind != Kind::Math => {
                    let (here, there) = (&passage[index].key, &self.tokens[at].key);
                    here.eq_ignore_ascii_case(there) && here.chars().next() == there.chars().next()
                }
                _ => true,
            };
            // The text of a file's footnotes comes after all the rest, so a
            // match that runs into one isn't one stretch of the file.
            let note = |token: &Token| token.kind == Kind::Break && token.key == "note";
            if reading.cost > allowed
                || !anchored(0)
                || !anchored(passage.len() - 1)
                || self.tokens[reading.span.clone()].iter().any(note)
            {
                continue;
            }
            // A copy can be right beside it.
            let beside = [
                window.start..reading.span.start,
                reading.span.end..window.end,
            ];
            windows.extend(beside.into_iter().filter(|w| w.len() * 2 > passage.len()));
            // A window can cut a place in two, and has a worse reading of it.
            let same = found.iter_mut().find(|other| {
                other.span.start < reading.span.end && reading.span.start < other.span.end
            });
            match same {
                Some(other) if other.cost <= reading.cost => {}
                Some(other) => *other = reading,
                None => found.push(reading),
            }
        }
        // A passage that says the same comes before any that nearly does.
        let (mut same, mut near) = (Vec::new(), Vec::new());
        for reading in found {
            match reading.differing(passage, &self.tokens) {
                None => same.push(reading),
                Some(words) if self.is_the_place(change, &reading.span, &words) => {
                    near.push(reading);
                }
                Some(_) => {}
            }
        }
        let found = if same.is_empty() { near } else { same };
        // The others match only through what a citation or a macro prints.
        let mut exact = found.iter().filter(|reading| reading.cost < 0.01);
        let only = exact.next().filter(|_| exact.next().is_none()).cloned();
        match self.meant(change, found, |reading| reading.span.clone()) {
            Some(Err(Reason::Several)) if change.copies == 1 => only.ok_or(Reason::Several),
            meant => meant.unwrap_or(Err(Reason::NotFound)),
        }
    }

    /// Which of the places found the change means, by what is around each.
    /// None when there is no place at all.
    fn meant<T>(
        &self,
        change: &Reading,
        found: Vec<T>,
        span: impl Fn(&T) -> Range<usize>,
    ) -> Option<Result<T, Reason>> {
        let mut scored: Vec<(f32, T)> = found
            .into_iter()
            .map(|place| (self.surroundings(change, &span(&place)), place))
            .collect();
        scored.sort_by(|a, b| b.0.total_cmp(&a.0));
        if let [first, second, ..] = &scored[..] {
            if first.0 - second.0 < 0.2 {
                return Some(Err(Reason::Several));
            }
        }
        let (score, best) = scored.into_iter().next()?;
        // The other copies may be gone, and this one not the one meant.
        Some(if change.copies > 1 && score < 0.35 {
            Err(Reason::NotFound)
        } else {
            Ok(best)
        })
    }

    /// The tokens of file `index` in the bytes `range`, which has some.
    fn tokens_in(&self, index: usize, range: &Range<usize>) -> Range<usize> {
        let inside = |at: &usize| {
            let token = &self.tokens[*at];
            range.start <= token.start && token.end <= range.end
        };
        let mut all = self.files[index].tokens.clone();
        let start = all.find(inside).unwrap_or(all.end);
        start..(start..all.end).find(|at| !inside(at)).unwrap_or(all.end)
    }

    /// The splices that put the author's own LaTeX where the file has `source`,
    /// with the file they are for and where the passage starts in it. None are
    /// needed when the file already has it.
    fn own(
        &self,
        change: &Reading,
        source: &str,
        new: &str,
        among: &Among,
    ) -> Result<(usize, usize, Vec<Splice>), Reason> {
        let found = self
            .files
            .iter()
            .enumerate()
            .flat_map(|(index, file)| {
                own::find(file.raw, &file.clean, source)
                    .into_iter()
                    .map(move |found| (index, found))
            })
            .collect::<Vec<_>>();
        let span = |(index, found): &(usize, own::Found)| self.tokens_in(*index, &found.range());
        let copies = found.iter().map(span).collect();
        let found = self
            .meant(change, found, span)
            .unwrap_or(Err(Reason::Changed));
        let old = found.as_ref().map_err(|reason| *reason).map(|found| Old {
            span: span(found),
            faults: 0,
            copies,
        });
        if self.has(change, &old, true, among)? {
            return Ok((0, 0, Vec::new()));
        }
        let (index, found) = found?;
        let splices = own::replace(self.files[index].raw, &found, source, new)?;
        Ok((index, found.range().start, splices))
    }

    /// The splices that turn the passage into the suggestion for it. None are
    /// needed when the file already has it.
    fn suggested(
        &self,
        change: &Reading,
        tex: bool,
        among: &Among,
    ) -> Result<(usize, usize, Vec<Splice>), Reason> {
        let found = self.find(change);
        let old = found.as_ref().map_err(|reason| *reason).map(|found| Old {
            span: found.span.clone(),
            faults: self.faults(&change.old.tokens, found),
            copies: self.copies(&change.old.tokens, found),
        });
        if self.has(change, &old, tex, among)? {
            return Ok((0, 0, Vec::new()));
        }
        let found = found?;
        let index = self.file_of(&found)?;
        let file = &self.files[index];
        let source = Source {
            raw: file.raw,
            clean: &file.clean,
            tokens: &self.tokens,
            formulas: &self.formulas,
        };
        let mut splices = rewrite(&source, &change.old, &change.new, &found, tex, change.whole)?;
        splices.retain(|splice| file.raw[splice.range.clone()] != splice.text);
        Ok((index, self.tokens[found.span.start].start, splices))
    }

    /// The LaTeX of a paragraph that the document prints just as it is written.
    /// Only that can give way to LaTeX typed from the document's text, which has
    /// no citation, formula, or emphasis to keep.
    fn plain(&self, change: &Reading) -> Result<String, Reason> {
        let found = self.find(change)?;
        let file = &self.files[self.file_of(&found)?];
        let end = hanging(file.raw, &self.tokens, found.span.end - 1);
        let start = self.tokens[found.span.start].start;
        let text = own::shown(file.raw, &file.clean, start..end)?;
        let plain = self.faults(&change.old.tokens, &found) == 0 && is_plain(&text);
        plain.then_some(text).ok_or(Reason::Formatting)
    }

    /// The file that has all of `found`.
    fn file_of(&self, found: &Match) -> Result<usize, Reason> {
        self.files
            .iter()
            .position(|file| {
                file.tokens.contains(&found.span.start)
                    && file.tokens.contains(&(found.span.end - 1))
            })
            .ok_or(Reason::NotFound)
    }
}

/// The words in `tokens`, without the marks between them.
fn words(tokens: &[Token]) -> impl Iterator<Item = String> + '_ {
    tokens
        .iter()
        .filter(|token| token.kind == Kind::Word)
        .map(|token| token.key.to_lowercase())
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
    /// All the words that are known on each side.
    beside: [Vec<String>; 2],
    copies: usize,
    whole: bool,
}

/// Reads text of the document: LaTeX when that is what the Review read.
fn read(text: &str, tex: bool) -> Vec<Token> {
    if tex {
        tokens::tex(&without_comments(text))
    } else {
        tokens::readable(text)
    }
}

impl<'a> Reading<'a> {
    /// `new` is the text to put in, as LaTeX where the passage was read as that.
    fn new(change: &'a AcceptedChange, new: &'a str, tex: bool) -> Self {
        // A footnote quoted with its number is found without it.
        let unnumbered = |raw: &'a str| {
            let mut tokens = read(raw, tex);
            if tokens.len() > 1 && tokens[0].kind == Kind::Note {
                tokens.remove(0);
            }
            Text { raw, tokens }
        };
        // The text of the footnotes in it comes after all the rest.
        let notes = |tokens: &[Token]| {
            let note = |token: &Token| token.kind == Kind::Break && token.key == "note";
            tokens.iter().position(note).unwrap_or(tokens.len())
        };
        let beside = |text: &str| {
            let mut tokens = read(text, tex);
            tokens.truncate(notes(&tokens));
            tokens
        };
        let mut before = beside(&change.before);
        let mut after = beside(&change.after);
        let all = [&before, &after].map(|tokens| words(tokens).collect());
        before.drain(..before.len().saturating_sub(CONTEXT));
        after.truncate(CONTEXT);
        let (mut old, mut new) = (unnumbered(&change.original), unnumbered(new));
        // A footnote's own text goes where its command does, so a passage that
        // quotes the command is found by the text around it.
        let (outside, kept) = (notes(&old.tokens), notes(&new.tokens));
        let same = |(a, b): (&Token, &Token)| a.kind == b.kind && a.key == b.key;
        if new.tokens.is_empty()
            || old.tokens.len() - outside == new.tokens.len() - kept
                && old.tokens[outside..]
                    .iter()
                    .zip(&new.tokens[kept..])
                    .all(same)
        {
            old.tokens.truncate(outside);
            new.tokens.truncate(kept);
        }
        Self {
            old,
            new,
            before,
            after,
            beside: all,
            copies: change.copies,
            whole: change.whole,
        }
    }

    /// Takes off the "Notes:" that a figure's or table's notes start with, which
    /// is often printed by their environment. False when there is none.
    fn without_label(&mut self) -> bool {
        let [word, mark, _, ..] = &self.old.tokens[..] else {
            return false;
        };
        let label = matches!(
            word.key.to_lowercase().as_str(),
            "note" | "notes" | "source" | "sources"
        ) && matches!(mark.key.as_str(), ":" | ".");
        if label {
            self.old.tokens.drain(..2);
        }
        label
    }
}

/// What the author's own wording for a paragraph no longer has.
fn lacking(
    change: &AcceptedChange,
    reading: &Reading,
    source: Option<&str>,
    tex: bool,
) -> Vec<String> {
    let Some(source) = source else {
        return missing::missing(&change.keep, &reading.old, &reading.old, &reading.new);
    };
    let text = |raw| Text {
        raw,
        tokens: read(raw, true),
    };
    let old = Text {
        raw: &change.original,
        tokens: read(&change.original, tex),
    };
    missing::missing(&change.keep, &old, &text(source), &text(reading.new.raw))
}

/// Where a passage is in the paper's files, and the LaTeX it has there.
#[derive(Debug, Clone, PartialEq)]
pub struct Located {
    pub path: String,
    /// The line its first word is on, counted from 1.
    pub line: usize,
    /// For the author to write from, when it can be shown whole.
    pub text: Result<String, Reason>,
    /// Set when this is only the likeliest place.
    pub near: Option<Near>,
    /// How likely it is, from 0 to 1.
    pub score: f32,
}

/// Find a passage in `files`, or the likeliest place when they don't have it as
/// it is.
pub fn locate(
    files: &[(String, String)],
    change: &AcceptedChange,
    tex: bool,
) -> Result<Located, Reason> {
    let corpus = Corpus::new(files);
    let mut reading = Reading::new(change, "", tex);
    let line = |file: &File, at: usize| file.raw[..at].matches('\n').count() + 1;
    let mut found = corpus.find(&reading);
    if found.is_err() && reading.without_label() {
        found = corpus.find(&reading);
    }
    let found = match found {
        Ok(found) => found,
        Err(reason) => {
            let place = nearest(&corpus, &reading).ok_or(reason)?;
            let file = &corpus.files[place.file];
            return Ok(Located {
                path: file.path.to_string(),
                line: line(file, place.start),
                text: Err(reason),
                near: place.near,
                score: place.score,
            });
        }
    };
    let file = &corpus.files[corpus.file_of(&found)?];
    let (first, last) = (found.span.start, found.span.end - 1);
    let start = corpus.tokens[first].start;
    // With its last footnotes, for the author to keep them where they belong.
    let end = hanging(file.raw, &corpus.tokens, last);
    Ok(Located {
        path: file.path.to_string(),
        line: line(file, start),
        text: own::shown(file.raw, &file.clean, start..end),
        near: None,
        score: 1.0,
    })
}

/// The LaTeX a passage has in `files`, for the author to write from.
#[cfg(test)]
pub fn source_of(
    files: &[(String, String)],
    change: &AcceptedChange,
    tex: bool,
) -> Result<String, Reason> {
    locate(files, change, tex)?.text
}

/// A footnote that is left without text goes with its command. `notes` are the
/// footnotes of the file.
fn without_empty_notes(
    file: &File,
    notes: impl Iterator<Item = Range<usize>>,
    splices: &mut Vec<Splice>,
) {
    for note in notes {
        let touches = |splice: &Splice| {
            splice.range.start < note.end && note.start < splice.range.end
                || note.contains(&splice.range.start) && splice.range.start > note.start
        };
        let (touching, others): (Vec<Splice>, Vec<Splice>) =
            splices.iter().cloned().partition(touches);
        let inside =
            |splice: &Splice| note.start < splice.range.start && splice.range.end < note.end;
        if touching.is_empty() || !touching.iter().all(inside) {
            continue;
        }
        let mut text = file.raw[note.clone()].to_string();
        for splice in last_first(touching.iter()) {
            let range = splice.range.start - note.start..splice.range.end - note.start;
            text.replace_range(range, &splice.text);
        }
        let text = without_comments(&text);
        if text
            .split_once('{')
            .is_none_or(|(_, rest)| rest.trim() != "}")
        {
            continue;
        }
        *splices = others;
        // What comes next, which may have changed too.
        let next = splices
            .iter()
            .filter(|splice| splice.range.start == note.end)
            .find_map(|splice| splice.text.chars().next())
            .or_else(|| file.raw[note.end..].chars().next());
        splices.push(without_note(file, note, next));
    }
}

/// Takes out the footnote at `note`. A comment that ends the line before it, as
/// in "2015.%", hides the space that is left.
fn without_note(file: &File, note: Range<usize>, next: Option<char>) -> Splice {
    let blank = [' ', '\t', '\r'];
    let above = file.raw[..note.start]
        .trim_end_matches(blank)
        .strip_suffix('\n')
        .unwrap_or_default();
    let start = file.clean[..above.len()].trim_end_matches(blank).len();
    let comment = &above[start.min(above.len())..];
    if !comment.starts_with('%') {
        return Splice {
            range: note,
            text: String::new(),
        };
    }
    let text = match next {
        _ if comment.trim_end_matches(blank) == "%" => String::new(),
        Some('\n' | '\r') => format!(" {comment}"),
        Some(next) if next.is_whitespace() => format!(" {comment}\n"),
        _ => format!("{comment}\n"),
    };
    Splice {
        range: start..note.end,
        text,
    }
}

/// The file with every change in it. None leaves an empty line that wasn't
/// there, which would start a paragraph.
fn changed(raw: &str, mut splices: Vec<Splice>) -> String {
    splices.sort_by_key(|splice| (splice.range.start, splice.range.end));
    let blank = [' ', '\t'];
    let mut out = String::with_capacity(raw.len());
    // A change emptied this line, or began it.
    let mut empty = false;
    let push = |out: &mut String, piece: &str, empty: bool| {
        let next = piece.trim_start_matches(blank);
        if empty && next.starts_with(['\n', '\r']) {
            if let Some(line) = out.trim_end_matches(blank).strip_suffix('\n') {
                out.truncate(line.trim_end_matches('\r').len());
            }
        }
        out.push_str(piece);
        next.is_empty()
    };
    let mut at = 0;
    for Splice { range, text } in &splices {
        empty &= push(&mut out, &raw[at..range.start], empty);
        let gone = &raw[range.clone()];
        empty = if push(&mut out, text, empty) {
            empty || !gone.is_empty() && !gone.ends_with('\n')
        } else {
            text.ends_with('\n')
        };
        at = range.end;
    }
    push(&mut out, &raw[at..], empty);
    out
}

/// Work out each change's place in `files`. `tex` says the Review read LaTeX
/// rather than a PDF or Word file.
pub fn plan(files: &[(String, String)], changes: &[AcceptedChange], tex: bool) -> Plan {
    let corpus = Corpus::new(files);
    let mut plan = Plan::default();
    // For each file, the splices that go in and the change each belongs to.
    let mut splices: Vec<Vec<(usize, Splice)>> = vec![Vec::new(); corpus.files.len()];
    let mut placed: Vec<Option<(usize, usize)>> = vec![None; changes.len()];
    let mut refused: Vec<Option<Reason>> = vec![None; changes.len()];
    let mut missing: Vec<Vec<String>> = vec![Vec::new(); changes.len()];
    for (number, change) in changes.iter().enumerate() {
        let among = Among {
            changes,
            number,
            tex,
        };
        // A Review of LaTeX showed the author the LaTeX itself.
        let mut source = change
            .source
            .as_deref()
            .or_else(|| (tex && change.whole).then_some(&*change.original))
            .map(Cow::Borrowed);
        let mut refusal = None;
        if !tex
            && source.is_none()
            && needs_latex(&change.replacement, &change.original, change.whole)
        {
            // The text of a PDF can't have what this says put into it.
            let text = if change.whole {
                corpus.plain(&Reading::new(change, "", tex))
            } else {
                Err(Reason::Formatting)
            };
            refusal = text.as_ref().err().copied();
            source = Some(Cow::Owned(text.unwrap_or_default()));
        }
        let latex = source
            .as_deref()
            .or_else(|| tex.then_some(&*change.original));
        let new = match latex.map(|latex| as_tex(&change.replacement, latex, &corpus.formulas)) {
            Some(Err(reason)) => {
                refused[number] = Some(refusal.unwrap_or(reason));
                continue;
            }
            // All of it is a comment.
            Some(Ok(new))
                if !tex
                    && !new.is_empty()
                    && change.source.is_none()
                    && without_comments(&new).trim().is_empty() =>
            {
                refused[number] = Some(Reason::Formatting);
                continue;
            }
            Some(Ok(new)) => Cow::Owned(new),
            None => Cow::Borrowed(&*change.replacement),
        };
        let reading = Reading::new(change, &new, tex);
        let made = match (refusal, source.as_deref()) {
            (Some(reason), _) => match corpus.has(&reading, &Err(reason), true, &among) {
                Ok(true) => Ok((0, 0, Vec::new())),
                _ => Err(reason),
            },
            (None, Some(source)) => corpus.own(&reading, source, &new, &among),
            (None, None) => corpus.suggested(&reading, tex, &among),
        };
        if made.as_ref().is_ok_and(|(_, _, made)| made.is_empty()) {
            plan.done += 1;
            continue;
        }
        if change.whole {
            missing[number] = lacking(change, &reading, source.as_deref(), tex);
        }
        let result = made.and_then(|(index, start, made)| {
            let file = &corpus.files[index];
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
                missing: std::mem::take(&mut missing[number]),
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
    for (file, splices) in corpus.files.iter().zip(splices) {
        if splices.is_empty() {
            continue;
        }
        let notes = corpus.tokens[file.tokens.clone()]
            .iter()
            .filter(|token| token.kind == Kind::Break && token.key == "note")
            .map(|token| token.start..token.end);
        let mut splices = splices.into_iter().map(|(_, splice)| splice).collect();
        without_empty_notes(file, notes, &mut splices);
        plan.files.push(EditedFile {
            path: file.path.to_string(),
            content: changed(file.raw, splices),
        });
    }
    plan
}

#[cfg(test)]
mod own_tests;
#[cfg(test)]
mod place_tests;
#[cfg(test)]
mod tests;
