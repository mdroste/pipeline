//! Which of the readers' marks stand, and the batches the writers get.
use super::{counted, item, reports, Mark, Marked, Parts, Passage, BATCH, MAX_SENTENCES};
use crate::pipeline::analyzers::prose::{passages, signs_in};
use crate::pipeline::analyzers::UpstreamReport;
use crate::pipeline::editorial::v2::merge::Folded;
use serde::Deserialize;
use std::ops::Range;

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

/// Joins `mark` to one it shares a sentence with, or says it can't.
fn join(kept: &mut Mark, mark: Mark, passages: &[Passage]) -> bool {
    let start = kept.sentences.0.min(mark.sentences.0);
    let end = kept.sentences.1.max(mark.sentences.1);
    if end - start > MAX_SENTENCES {
        // The stronger of the two stays as it is.
        if mark.strong && !kept.strong {
            *kept = mark;
        }
        return false;
    }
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
    kept.sentences = (start, end);
    kept.original = passages[kept.paragraph - 1]
        .quote(&(start..end))
        .to_string();
    true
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

fn describe(mark: &Mark, passage: &Passage) -> String {
    format!(
        "## {}\nParagraph: {}\nMarked: {}\nWords that give it away: {}\nPattern: {}\nWhat it has to say: {}",
        mark.id,
        passage.text,
        mark.original,
        mark.words.join(" … "),
        mark.pattern,
        mark.says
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
    let found = reports::<Found>(upstream);
    let mut marks: Vec<Mark> = Vec::new();
    let mut result = Marked::default();
    let mut unfound = 0;
    for (name, start, end) in &parts.ranges {
        let part = passages
            .get(*start..*end)
            .ok_or("The document changed while the review was running")?;
        let Some((_, report)) = found.iter().find(|(item, _)| item == name) else {
            result.not_read.push(name.clone());
            continue;
        };
        let before = marks.len();
        for candidate in &report.marks {
            let Some(mark) = accept(part, candidate) else {
                unfound += 1;
                continue;
            };
            let shared = marks[before..].iter_mut().find(|kept| {
                kept.paragraph == mark.paragraph
                    && kept.sentences.0 < mark.sentences.1
                    && mark.sentences.0 < kept.sentences.1
            });
            match shared {
                Some(kept) => {
                    join(kept, mark, &passages);
                }
                None => marks.push(mark),
            }
        }
        result.read.push(format!(
            "{name}: {}, {} marked",
            counted(part.len(), "paragraph"),
            marks.len() - before
        ));
    }
    if found.is_empty() {
        return Err("No part of the document was read".into());
    }
    marks.sort_by_key(|mark| (mark.paragraph, mark.sentences));
    for (index, mark) in marks.iter_mut().enumerate() {
        mark.id = format!("M{}", index + 1);
    }
    if unfound > 0 {
        result.notes.push(format!(
            "{} left out because the document doesn’t have the words quoted.",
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
            let rows: Vec<_> = batch
                .iter()
                .map(|mark| describe(mark, &passages[mark.paragraph - 1]))
                .collect();
            item(
                span(batch),
                format!("{opening}MARKED SENTENCES\n\n{}", rows.join("\n\n")),
            )
        })
        .collect();
    result.marks = marks;
    Ok(result)
}

/// "Marks 1–12", as the progress view names a batch.
pub(super) fn span(batch: &[&Mark]) -> String {
    let number = |mark: &Mark| mark.id.trim_start_matches('M').to_string();
    match batch {
        [first, .., last] => format!("Marks {}–{}", number(first), number(last)),
        [only] => format!("Mark {}", number(only)),
        [] => String::new(),
    }
}
