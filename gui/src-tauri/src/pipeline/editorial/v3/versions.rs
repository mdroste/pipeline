//! Which of the writers' versions stand, and the batches the checkers get.
use super::marks::span;
use super::{
    item, marked, reports, said_elsewhere, Mark, Marked, Passage, Version, BATCH, REPEATED_CAVEAT,
};
use crate::pipeline::analyzers::prose::{added_slip, passages};
use crate::pipeline::analyzers::UpstreamReport;
use crate::pipeline::editorial::v2::merge::Folded;
use crate::pipeline::editorial::v2::numbers;
use serde::Deserialize;
use std::sync::LazyLock;

const MAX_VERSIONS: usize = 3;
/// Marks on a sentence that tells the reader nothing. Deleting it is one of the
/// choices, whether or not the writer thought of it, unless a fact goes with it.
const EMPTY: [&str; 3] = ["Stranded caveat", "Unasked defense", REPEATED_CAVEAT];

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

/// Citations, cross-references, footnotes, and formulas: LaTeX commands with a
/// key, marks a PDF prints as "??", bracketed citations, and math.
static FIXED: LazyLock<regex::Regex> = LazyLock::new(|| {
    regex::Regex::new(
        r"\\(?:[a-zA-Z]*cite[a-zA-Z]*|[a-zA-Z]*ref)\*?(?:\[[^\]]*\])*\{[^}]*\}|\\footnote\b|\$[^$]+\$|\?\?+|\(\?\)",
    )
    .expect("valid reference pattern")
});

/// "$250,000" and "\$5 million": a dollar sign that opens no formula.
static CURRENCY: LazyLock<regex::Regex> = LazyLock::new(|| {
    regex::Regex::new(r"\\?\$(\d[\d,.]*(?:[KMB]\b)?)([\s,;:.)\]–—-]|$)")
        .expect("valid currency pattern")
});

fn fixed(text: &str) -> Vec<String> {
    let text = CURRENCY.replace_all(text, "$1$2");
    let mut found: Vec<String> = FIXED
        .find_iter(&text)
        .map(|part| part.as_str().split_whitespace().collect())
        .collect();
    found.sort();
    found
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

/// Whether deleting `text` takes a number, a citation, a footnote, or a formula
/// with it. A cross-reference alone is no loss.
pub(super) fn holds_a_fact(text: &str) -> bool {
    !numbers(text).is_empty()
        || fixed(text)
            .iter()
            .any(|part| !part.contains("ref") && !part.starts_with("??"))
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
            || (person == Some("we") && says_i(&text) > 0)
            || (person == Some("I") && says_we(&text) > says_we(&original))
        {
            return None;
        }
    } else if !widened.is_empty() {
        // Deleting the sentence beside it too is a different suggestion.
        return None;
    }
    Some(Version {
        id: String::new(),
        kind: kind.to_string(),
        text,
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
    let person = person(source);
    let mut dropped = 0;
    let reports = reports::<Written>(upstream);
    marked.note_missing(&reports, "No versions were written for");
    let taken: Vec<_> = marked
        .marks
        .iter()
        .map(|mark| (mark.id.clone(), mark.paragraph, mark.sentences))
        .collect();
    for (_, report) in reports {
        for written in report.marks {
            let Some(mark) = marked
                .marks
                .iter_mut()
                .find(|mark| mark.id == written.id.trim())
            else {
                continue;
            };
            let Some(passage) = passages.get(mark.paragraph - 1) else {
                continue;
            };
            // Two choices must never change the same sentence.
            let clashes = |version: &Version| {
                let Some(at) = passage.text.find(&version.original) else {
                    return true;
                };
                let both = passage.touching(&(at..at + version.original.len()));
                !version.original.is_empty()
                    && taken.iter().any(|(id, paragraph, (start, end))| {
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
            if EMPTY.contains(&mark.pattern.as_str())
                && versions.iter().all(|version| !version.text.is_empty())
                && !holds_a_fact(&mark.original)
            {
                versions.truncate(MAX_VERSIONS - 1);
                versions.push(Version {
                    kind: "cut".into(),
                    ..Default::default()
                });
            }
            for (index, version) in versions.iter_mut().enumerate() {
                version.id = format!("{}.{}", mark.id, index + 1);
            }
            mark.versions = versions;
            mark.question = written.question.trim().to_string();
        }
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
        .filter(|mark| !mark.versions.is_empty())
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
