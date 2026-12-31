//! Which of the writers' versions stand, and the batches the checkers get.
use super::facts::{fixed, holds_a_fact};
use super::marks::span;
use super::{habits, item, marked, reports, said_elsewhere, Mark, Marked, Passage, Version, BATCH};
use crate::pipeline::analyzers::prose::{added_slip, passages};
use crate::pipeline::analyzers::UpstreamReport;
use crate::pipeline::editorial::v2::merge::Folded;
use crate::pipeline::editorial::v2::numbers;
use serde::Deserialize;
use std::collections::HashSet;
use std::sync::LazyLock;

const MAX_VERSIONS: usize = 3;

#[derive(Debug, Default, Deserialize)]
struct Written {
    marks: Vec<WrittenMark>,
}

#[derive(Debug, Default, Deserialize)]
struct WrittenMark {
    id: String,
    versions: Vec<WrittenVersion>,
    question: String,
}

#[derive(Debug, Default, Deserialize)]
pub(super) struct WrittenVersion {
    pub kind: String,
    pub text: String,
    /// The neighboring sentence that a joined version also replaces.
    pub also_replaces: String,
    /// Where the document says what a finished caveat now says.
    pub source: String,
}

/// Whether `needed` has something `given` lacks, counting copies.
fn lacks(needed: Vec<String>, mut given: Vec<String>) -> bool {
    needed
        .into_iter()
        .any(|part| match given.iter().position(|other| *other == part) {
            Some(index) => {
                given.swap_remove(index);
                false
            }
            None => true,
        })
}

/// Whether a note's mark follows `sentence` anywhere the document has it. The
/// passages leave out a mark that comes after the stop, so a sentence can't
/// show its own note, and deleting it would leave the note to the one before.
fn has_note(source: &str, folded: &Folded, sentence: &str) -> bool {
    static NOTE: LazyLock<regex::Regex> = LazyLock::new(|| {
        // On the same line or the next: a paragraph that opens with a mark is
        // a footnote's own text.
        regex::Regex::new(
            r"^[ \t~}]*(?:\r?\n[ \t]*)?(?:\$\s*\^[^$]{1,12}\$|\\(?:footnote|endnote|thanks))",
        )
        .expect("valid note pattern")
    });
    folded
        .find(source, sentence)
        .iter()
        .any(|at| NOTE.is_match(&source[at.end..]))
}

/// "we" or "I", when the document uses one and hardly ever the other.
pub(super) fn person(source: &str) -> Option<&'static str> {
    let (singular, plural) = (says_i(source), says_we(source));
    if plural > 5 && singular * 10 < plural {
        Some("we")
    } else if singular > 5 && plural * 10 < singular {
        Some("I")
    } else {
        None
    }
}

fn says_i(text: &str) -> usize {
    static I: LazyLock<regex::Regex> =
        LazyLock::new(|| regex::Regex::new(r"\bI (?:[a-z]|’|')|\b[Mm]y\b").expect("valid"));
    I.find_iter(text).count()
}

fn says_we(text: &str) -> usize {
    static WE: LazyLock<regex::Regex> =
        LazyLock::new(|| regex::Regex::new(r"\b(?:[Ww]e|[Oo]ur|[Uu]s)\b").expect("valid"));
    WE.find_iter(text).count()
}

/// The version as the author would see it, or None when Pipeline can tell it
/// is wrong without judging its meaning.
pub(super) fn accept(
    mark: &Mark,
    written: &WrittenVersion,
    passage: &Passage,
    source: &str,
    person: Option<&str>,
) -> Option<Version> {
    let text = written
        .text
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    let mut original = mark.original.clone();
    let mut widened = String::new();
    if !written.also_replaces.trim().is_empty() {
        // Only the sentence on either side, so the two make one passage.
        let at = Folded::new(&passage.text)
            .find(&passage.text, &written.also_replaces)
            .into_iter()
            .map(|at| passage.touching(&at))
            .find(|at| at.end == mark.sentences.0 || at.start == mark.sentences.1)?;
        let both = at.start.min(mark.sentences.0)..at.end.max(mark.sentences.1);
        original = passage.quote(&both).to_string();
        widened.clone_from(&original);
    }
    let kind = if text.is_empty() {
        "cut"
    } else {
        written.kind.trim()
    };
    if kind == "join" && !text.is_empty() && widened.is_empty() {
        // Its text has the neighbor's words, which the document would then have
        // twice.
        return None;
    }
    if kind == "finish it" {
        // The document has to say it somewhere other than in the sentence
        // being finished.
        let quote = written.source.trim();
        let elsewhere = Folded::new(source).find(source, quote);
        if quote.split_whitespace().count() < 3
            || elsewhere.is_empty()
            || shares(&mark.original, quote)
        {
            return None;
        }
    }
    if !text.is_empty() {
        let known = numbers(&format!("{} {}", passage.text, written.source));
        let kept = numbers(&text);
        if text == original
            || numbers(&original)
                .iter()
                .any(|number| !kept.contains(number))
            || kept.iter().any(|number| !known.contains(number))
            || lacks(fixed(&original), fixed(&text))
            || added_slip(&original, &text).is_some()
            || (person == Some("we") && says_i(&text) > says_i(&original))
            || (person == Some("I") && says_we(&text) > says_we(&original))
        {
            return None;
        }
    } else if !widened.is_empty() || (habits::known(&mark.pattern) && holds_a_fact(&mark.original))
    {
        // Deleting the sentence beside it too is a different suggestion, and
        // one that takes a fact with it is not a cut.
        return None;
    }
    Some(Version {
        id: String::new(),
        kind: kind.to_string(),
        text,
        certain: false,
        original: widened,
    })
}

/// Whether one of the two holds the other's words.
fn shares(a: &str, b: &str) -> bool {
    let (a, b) = (Folded::new(a), Folded::new(b));
    a.has(&b) || b.has(&a)
}

fn describe(mark: &Mark, passages: &[Passage]) -> String {
    let versions: Vec<_> = mark
        .versions
        .iter()
        .map(|version| {
            let replaces = if version.original.is_empty() {
                String::new()
            } else {
                format!(" [replaces both: {}]", version.original)
            };
            let text = if version.text.is_empty() {
                "[delete the sentence]"
            } else {
                &version.text
            };
            format!("  {} ({}){replaces}: {text}", version.id, version.kind)
        })
        .collect();
    format!(
        "## {}\nParagraph: {}\nSentence: {}\nMarked words: {}{}\nVersions:\n{}",
        mark.id,
        passages[mark.paragraph - 1].text,
        mark.original,
        mark.words.join(" … "),
        said_elsewhere(mark, passages),
        versions.join("\n")
    )
}

pub(super) fn screen(
    source: &str,
    upstream: &[UpstreamReport],
    limit: usize,
) -> Result<Marked, String> {
    let mut marked = marked(upstream)?;
    let passages = passages::read(source);
    let folded = Folded::new(source);
    let person = person(source);
    let mut dropped = 0;
    let reports = reports::<Written>(upstream);
    marked.note_missing(&reports, "No versions were written for");
    let taken: Vec<_> = marked
        .marks
        .iter()
        .map(|mark| (mark.id.clone(), mark.paragraph, mark.sentences))
        .collect();
    // The sentences that joins offered so far take in.
    let mut joined = Vec::new();
    let mut answered = HashSet::new();
    for (_, report) in reports {
        for written in report.marks {
            let Some(mark) = marked
                .marks
                .iter_mut()
                .find(|mark| mark.id == written.id.trim())
            else {
                continue;
            };
            answered.insert(mark.id.clone());
            let Some(passage) = passages.get(mark.paragraph - 1) else {
                continue;
            };
            // Two choices must never change the same sentence, whether another
            // mark is on it or another join takes it in.
            let clashes = |version: &Version| {
                let Some(at) = passage.text.find(&version.original) else {
                    return true;
                };
                let both = passage.touching(&(at..at + version.original.len()));
                !version.original.is_empty()
                    && taken
                        .iter()
                        .chain(&joined)
                        .any(|(id, paragraph, (start, end))| {
                            *id != mark.id
                                && *paragraph == mark.paragraph
                                && *start < both.end
                                && both.start < *end
                        })
            };
            let mut versions: Vec<Version> = Vec::new();
            for candidate in &written.versions {
                match accept(mark, candidate, passage, source, person)
                    .filter(|version| !clashes(version))
                {
                    Some(version)
                        if versions.len() < MAX_VERSIONS
                            && !versions.iter().any(|kept| kept.text == version.text) =>
                    {
                        versions.push(version);
                    }
                    Some(_) => {}
                    None => dropped += 1,
                }
            }
            if habits::EMPTY.contains(&mark.pattern.as_str())
                && versions.iter().all(|version| !version.text.is_empty())
                && !holds_a_fact(&mark.original)
                && !has_note(source, &folded, &mark.original)
            {
                versions.truncate(MAX_VERSIONS - 1);
                versions.push(Version {
                    kind: "cut".into(),
                    ..Default::default()
                });
            }
            if habits::known(&mark.pattern) {
                // Deleting is the quickest fix, and leaves only the author's words.
                versions.sort_by_key(|version| !version.text.is_empty());
            }
            for version in versions
                .iter()
                .filter(|version| !version.original.is_empty())
            {
                if let Some(at) = passage.text.find(&version.original) {
                    let both = passage.touching(&(at..at + version.original.len()));
                    joined.push((mark.id.clone(), mark.paragraph, (both.start, both.end)));
                }
            }
            for (index, version) in versions.iter_mut().enumerate() {
                version.id = format!("{}.{}", mark.id, index + 1);
            }
            mark.versions = versions;
            mark.question = written.question.trim().to_string();
        }
    }
    // A document can have more marks than the writers take, and a call can fail.
    for mark in &mut marked.marks {
        mark.unwritten = mark.versions.is_empty() && !answered.contains(&mark.id);
    }
    if dropped > 0 {
        marked.notes.push(format!(
            "{} left out by Pipeline’s checks on numbers, references, formulas, and sources.",
            if dropped == 1 {
                "1 version was".into()
            } else {
                format!("{dropped} versions were")
            },
        ));
    }
    let with: Vec<&Mark> = marked
        .marks
        .iter()
        .filter(|mark| mark.versions.iter().any(|version| !version.certain))
        .collect();
    let size = BATCH.max(with.len().div_ceil(limit.max(1)));
    marked.batches = with
        .chunks(size)
        .map(|batch| {
            let rows: Vec<_> = batch.iter().map(|mark| describe(mark, &passages)).collect();
            item(span(batch), rows.join("\n\n"))
        })
        .collect();
    Ok(marked)
}
