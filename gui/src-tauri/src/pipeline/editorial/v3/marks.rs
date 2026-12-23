//! Which of the readers' marks stand, and the batches the writers get.
use super::{
    counted, item, reports, said_elsewhere, Mark, Marked, Parts, Passage, BATCH, MAX_SENTENCES,
    REPEATED_CAVEAT,
};
use crate::pipeline::analyzers::prose::{passages, signs_in};
use crate::pipeline::analyzers::UpstreamReport;
use crate::pipeline::editorial::v2::merge::Folded;
use serde::Deserialize;
use std::collections::BTreeSet;
use std::ops::Range;
use std::sync::LazyLock;

/// The most marks a batch grows to when a document has more than its writers
/// would take at `BATCH` each.
const FULL_BATCH: usize = 18;
/// Unmarked passages that show how the document reads elsewhere.
const EXAMPLES: usize = 3;

#[derive(Debug, Default, Deserialize)]
struct Found {
    marks: Vec<FoundMark>,
}

#[derive(Debug, Default, Deserialize)]
pub(super) struct FoundMark {
    pub paragraph: String,
    pub quote: String,
    pub words: String,
    pub pattern: String,
    pub strength: String,
    pub why: String,
    pub says: String,
}

/// Where `passage` has the words of `quote`, whatever its spacing.
fn place(passage: &Passage, quote: &str) -> Option<Range<usize>> {
    Folded::new(&passage.text)
        .find(&passage.text, quote)
        .into_iter()
        .next()
}

/// The mark a reader meant, or None when the document doesn't bear it out.
pub(super) fn accept(part: &[Passage], found: &FoundMark) -> Option<Mark> {
    let number: String = found
        .paragraph
        .chars()
        .filter(char::is_ascii_digit)
        .collect();
    let number: Option<usize> = number.parse().ok();
    // The stated paragraph first: the same sentence may be in several.
    let (passage, at) = part
        .iter()
        .filter(|passage| Some(passage.number) == number)
        .chain(part)
        .find_map(|passage| Some((passage, place(passage, &found.quote)?)))?;
    let sentences = passage.touching(&at);
    if sentences.is_empty() || sentences.len() > MAX_SENTENCES {
        return None;
    }
    let original = passage.quote(&sentences).to_string();
    let words = Folded::new(&original)
        .find(&original, &found.words)
        .into_iter()
        .next()?;
    Some(Mark {
        paragraph: passage.number,
        sentences: (sentences.start, sentences.end),
        words: vec![original[words].to_string()],
        original,
        pattern: found.pattern.trim().to_string(),
        strong: found.strength == "strong",
        why: found.why.trim().to_string(),
        says: found.says.trim().to_string(),
        ..Default::default()
    })
}

/// `mark`, with the pages or sections its reason names in place of paragraph
/// numbers, which the author never sees. A repeated caveat has to name the
/// paragraph that keeps the limit, or it is None.
fn placed(mut mark: Mark, passages: &[Passage]) -> Option<Mark> {
    static NUMBER: LazyLock<regex::Regex> =
        LazyLock::new(|| regex::Regex::new(r"\bP(\d+)\b").expect("valid paragraph pattern"));
    let named = |found: &regex::Captures| {
        let number: usize = found[1].parse().ok()?;
        passages.get(number.checked_sub(1)?)
    };
    if mark.pattern == REPEATED_CAVEAT {
        let first = named(&NUMBER.captures(&mark.why)?)?.number;
        if first == mark.paragraph {
            return None;
        }
        mark.elsewhere = Some(first);
    }
    let why = NUMBER.replace_all(&mark.why, |found: &regex::Captures| match named(found) {
        Some(passage) if passage.number == mark.paragraph => "this paragraph".into(),
        Some(passage) => match passage.pages.first().copied().flatten() {
            Some(page) => format!("page {page}"),
            None if !passage.section.is_empty() => format!("“{}”", passage.section),
            None => "another paragraph".into(),
        },
        None => "another paragraph".into(),
    });
    let mut letters = why.chars();
    mark.why = letters
        .next()
        .map(|first| first.to_uppercase().chain(letters).collect())
        .unwrap_or_default();
    Some(mark)
}

/// The accepted `marks`, each with the search that made it, as marks that share
/// no sentence. What two searches both stop at is strong, whatever each says.
fn joined(mut marks: Vec<(&str, Mark)>, passages: &[Passage]) -> Vec<Mark> {
    marks.sort_by_key(|(_, mark)| (mark.paragraph, mark.sentences));
    let mut kept: Vec<(&str, Mark)> = Vec::new();
    for (search, mut mark) in marks {
        match kept.last_mut().filter(|(_, last)| {
            last.paragraph == mark.paragraph && mark.sentences.0 < last.sentences.1
        }) {
            Some((first, last)) => {
                if *first != search {
                    last.strong = true;
                    mark.strong = true;
                }
                join(last, mark, passages);
            }
            None => kept.push((search, mark)),
        }
    }
    kept.into_iter().map(|(_, mark)| mark).collect()
}

/// Joins `mark` to one it shares a sentence with. When the two are too long for
/// one mark, the stronger stays as it is.
fn join(kept: &mut Mark, mark: Mark, passages: &[Passage]) {
    let start = kept.sentences.0.min(mark.sentences.0);
    let end = kept.sentences.1.max(mark.sentences.1);
    if end - start > MAX_SENTENCES {
        if mark.strong && !kept.strong {
            *kept = mark;
        }
        return;
    }
    let elsewhere = kept.elsewhere.or(mark.elsewhere);
    let mut words = std::mem::take(&mut kept.words);
    for more in &mark.words {
        if !words.iter().any(|known| known.contains(more.as_str())) {
            words.push(more.clone());
        }
    }
    if mark.strong && !kept.strong {
        *kept = mark;
    }
    kept.words = words;
    kept.elsewhere = elsewhere;
    kept.sentences = (start, end);
    kept.original = passages[kept.paragraph - 1]
        .quote(&(start..end))
        .to_string();
}

/// Passages nobody marked that read most like ordinary writing.
fn examples<'a>(passages: &'a [Passage], marks: &[Mark]) -> Vec<&'a Passage> {
    let mut plain: Vec<_> = passages
        .iter()
        .filter(|passage| {
            !passage.note
                && !passage.footnote
                && (60..=220).contains(&passage.words())
                && passage.text.matches('$').count() <= 4
                && !marks.iter().any(|mark| mark.paragraph == passage.number)
        })
        .map(|passage| {
            let signs: usize = (0..passage.sentences.len())
                .map(|index| signs_in(passage.quote(&(index..index + 1))))
                .sum();
            (signs * 1_000 / passage.words(), passage)
        })
        .collect();
    plain.sort_by_key(|(signs, passage)| (*signs, passage.number));
    plain.truncate(EXAMPLES);
    plain.into_iter().map(|(_, passage)| passage).collect()
}

fn describe(mark: &Mark, passages: &[Passage]) -> String {
    format!(
        "## {}\nParagraph: {}\nMarked: {}\nWords that give it away: {}\nPattern: {}\nWhat it has to say: {}{}",
        mark.id,
        passages[mark.paragraph - 1].text,
        mark.original,
        mark.words.join(" … "),
        mark.pattern,
        mark.says,
        said_elsewhere(mark, passages)
    )
}

pub(super) fn screen(
    source: &str,
    upstream: &[UpstreamReport],
    limit: usize,
) -> Result<Marked, String> {
    let passages = passages::read(source);
    let parts = reports::<Parts>(upstream)
        .into_iter()
        .find(|(_, parts)| !parts.ranges.is_empty())
        .map(|(_, parts)| parts)
        .ok_or("The list of parts is missing")?;
    // Every search's marks, by the search and the part it read.
    let found: Vec<(&str, &str, Found)> = upstream
        .iter()
        .filter_map(|report| {
            let found = serde_json::from_value(report.value.clone()).ok()?;
            Some((report.step.as_str(), report.item.as_deref()?, found))
        })
        .collect();
    let searches: BTreeSet<&str> = found.iter().map(|(search, ..)| *search).collect();
    let mut marks: Vec<Mark> = Vec::new();
    let mut result = Marked::default();
    let mut unfound = 0;
    for (name, start, end) in &parts.ranges {
        let part = passages
            .get(*start..*end)
            .ok_or("The document changed while the review was running")?;
        let reports: Vec<_> = found.iter().filter(|(_, item, _)| item == name).collect();
        if reports.is_empty() {
            result.not_read.push(name.clone());
            continue;
        }
        let missing = searches.len().saturating_sub(reports.len());
        if missing > 0 {
            result.notes.push(format!(
                "{name}: {} didn’t finish.",
                if missing == 1 {
                    "1 search".into()
                } else {
                    format!("{missing} searches")
                }
            ));
        }
        let mut accepted = Vec::new();
        for (search, _, report) in reports {
            for candidate in &report.marks {
                match accept(part, candidate).and_then(|mark| placed(mark, &passages)) {
                    Some(mark) => accepted.push((*search, mark)),
                    None => unfound += 1,
                }
            }
        }
        let accepted = joined(accepted, &passages);
        result.read.push(format!(
            "{name}: {}, {} marked",
            counted(part.len(), "paragraph"),
            accepted.len()
        ));
        marks.extend(accepted);
    }
    if found.is_empty() {
        return Err("No part of the document was read".into());
    }
    for (index, mark) in marks.iter_mut().enumerate() {
        mark.id = format!("M{}", index + 1);
    }
    if unfound > 0 {
        result.notes.push(format!(
            "{} left out because the document doesn’t have what they quote.",
            if unfound == 1 {
                "1 mark was".into()
            } else {
                format!("{unfound} marks were")
            }
        ));
    }

    // Strong marks get a writer first when there are more than all can take.
    let size = BATCH
        .max(marks.len().div_ceil(limit.max(1)))
        .min(FULL_BATCH);
    let mut order: Vec<&Mark> = marks.iter().collect();
    order.sort_by_key(|mark| !mark.strong);
    let room = size * limit;
    if order.len() > room {
        result.notes.push(format!(
            "{} no suggested versions: the review writes them for up to {room}.",
            if order.len() - room == 1 {
                "1 likely mark has".into()
            } else {
                format!("{} marks have", order.len() - room)
            }
        ));
        order.truncate(room);
    }
    order.sort_by_key(|mark| (mark.paragraph, mark.sentences));
    let examples: Vec<_> = examples(&passages, &marks)
        .into_iter()
        .map(|passage| passage.text.as_str())
        .collect();
    let mut opening = String::new();
    if !examples.is_empty() {
        opening = format!(
            "UNMARKED PASSAGES FROM THE SAME DOCUMENT\n\n{}\n\n",
            examples.join("\n\n")
        );
    }
    result.batches = order
        .chunks(size)
        .map(|batch| {
            let rows: Vec<_> = batch.iter().map(|mark| describe(mark, &passages)).collect();
            item(
                span(batch),
                format!("{opening}MARKED SENTENCES\n\n{}", rows.join("\n\n")),
            )
        })
        .collect();
    result.marks = marks;
    Ok(result)
}

/// "Sentences 1–12", as the run page names a batch.
pub(super) fn span(batch: &[&Mark]) -> String {
    let number = |mark: &Mark| mark.id.trim_start_matches('M').to_string();
    match batch {
        [first, .., last] => format!("Sentences {}–{}", number(first), number(last)),
        [only] => format!("Sentence {}", number(only)),
        [] => String::new(),
    }
}
