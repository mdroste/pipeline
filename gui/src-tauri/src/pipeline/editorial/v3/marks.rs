//! Which marks stand, and the batches the writers get.
use super::verdicts::{importance, verdicts, Verdicts};
use super::{
    counted, habits, item, reports, said_elsewhere, Mark, Marked, Parts, Passage, BATCH,
    MAX_SENTENCES,
};
use crate::models::Verdict;
use crate::pipeline::analyzers::prose::{passages, signs_in};
use crate::pipeline::analyzers::UpstreamReport;
use crate::pipeline::editorial::v2::merge::Folded;
use serde::Deserialize;
use std::ops::Range;
use std::sync::LazyLock;

/// The most marks a batch grows to when a document has more than its writers
/// would take at `BATCH` each.
const FULL_BATCH: usize = 18;
/// Unmarked passages that show how the document reads elsewhere.
const EXAMPLES: usize = 3;
/// With fewer of the author's own than this, they show a passage and not a voice.
const MIN_EXAMPLES: usize = 2;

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
/// numbers, which the author never sees. "P90" is a percentile in many papers,
/// so a number counts only when the paragraph itself has none like it.
pub(super) fn placed(mut mark: Mark, passages: &[Passage]) -> Mark {
    static NUMBER: LazyLock<regex::Regex> =
        LazyLock::new(|| regex::Regex::new(r"\bP(\d+)\b").expect("valid paragraph pattern"));
    // Brackets or quotation marks around the number alone go with it: "[P5]
    // says it" names a page as "P5 says it" does. Other punctuation before it,
    // the first group, is the reason's own.
    static OPENS: LazyLock<regex::Regex> = LazyLock::new(|| {
        regex::Regex::new(
            r#"^(\W*?)(?:\[P(\d+)\]|\(P(\d+)\)|“P(\d+)”|"P(\d+)"|‘P(\d+)’|'P(\d+)'|P(\d+)\b)"#,
        )
        .expect("valid opening pattern")
    });
    let named = |found: &regex::Captures| {
        let number = found.iter().skip(2).flatten().next()?;
        let number: usize = number.as_str().parse().ok()?;
        passages.get(number.checked_sub(1)?)
    };
    let percentiles = passages
        .get(mark.paragraph - 1)
        .is_some_and(|passage| NUMBER.is_match(&passage.text));
    if percentiles {
        return mark;
    }
    if mark.pattern == habits::SAID_ALREADY {
        // The prompt asks for the place first. Usually it is the sentence
        // before, and then no paragraph is named.
        mark.elsewhere = OPENS
            .captures(&mark.why)
            .and_then(|found| Some(named(&found)?.number))
            .filter(|number| *number != mark.paragraph);
    }
    let why = OPENS.replace(&mark.why, |found: &regex::Captures| {
        let name = match named(found) {
            Some(passage) if passage.number == mark.paragraph => "This paragraph".into(),
            Some(passage) => match passage.pages.first().copied().flatten() {
                Some(page) => format!("Page {page}"),
                None if !passage.section.is_empty() => format!("“{}”", passage.section),
                None => "Another paragraph".into(),
            },
            None => return found[0].to_string(),
        };
        format!("{}{name}", &found[1])
    });
    mark.why = why.into_owned();
    mark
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
}

/// Passages that show the writers how the document reads elsewhere. With
/// verdicts, only ones that read as the author's own, and none at all when
/// there is hardly one: AI prose is no voice to follow. Without, ones nobody
/// marked that have the fewest signs.
fn examples<'a>(
    passages: &'a [Passage],
    marks: &[Mark],
    verdicts: Option<&Verdicts>,
) -> Vec<&'a Passage> {
    let mut plain: Vec<_> = passages
        .iter()
        .filter(|passage| {
            !passage.note
                && !passage.footnote
                && (60..=220).contains(&passage.words())
                && passage.text.matches('$').count() <= 4
                && !marks.iter().any(|mark| mark.paragraph == passage.number)
                && verdicts.is_none_or(|verdicts| verdicts.is(passage.number, Verdict::Clear))
        })
        .map(|passage| {
            // A verdict settles it. The signs only stand in for one.
            let signs: usize = match verdicts {
                Some(_) => 0,
                None => (0..passage.sentences.len())
                    .map(|index| signs_in(passage.quote(&(index..index + 1))))
                    .sum(),
            };
            (signs * 1_000 / passage.words(), passage)
        })
        .collect();
    plain.sort_by_key(|(signs, passage)| (*signs, passage.number));
    if verdicts.is_some() && plain.len() < MIN_EXAMPLES {
        return Vec::new();
    }
    plain.truncate(EXAMPLES);
    plain.into_iter().map(|(_, passage)| passage).collect()
}

fn describe(mark: &Mark, passages: &[Passage]) -> String {
    let (words, pattern) = if habits::known(&mark.pattern) {
        ("Words that show it", "Habit")
    } else {
        ("Words that give it away", "Pattern")
    };
    format!(
        "## {}\nParagraph: {}\nMarked: {}\n{words}: {}\n{pattern}: {}\nWhat it has to say: {}{}",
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
    if let Some(verdicts) = verdicts(upstream) {
        let result = habits::marks(&verdicts, upstream, &passages);
        return Ok(batched(result, &passages, limit, Some(&verdicts)));
    }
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
            // A longer mark can take in several, and no sentence gets two.
            let mut mark = mark;
            while let Some(index) = marks[before..].iter().position(|kept| {
                kept.paragraph == mark.paragraph
                    && kept.sentences.0 < mark.sentences.1
                    && mark.sentences.0 < kept.sentences.1
            }) {
                let mut kept = marks.remove(before + index);
                join(&mut kept, mark, &passages);
                mark = kept;
            }
            marks.push(mark);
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
    result.marks = marks;
    Ok(batched(result, &passages, limit, None))
}

/// `result` with its marks numbered and divided among the writers. `verdicts`
/// says which passages read as the author's own, when a reader judged them.
fn batched(
    mut result: Marked,
    passages: &[Passage],
    limit: usize,
    verdicts: Option<&Verdicts>,
) -> Marked {
    let mut marks = std::mem::take(&mut result.marks);
    for (index, mark) in marks.iter_mut().enumerate() {
        mark.id = format!("M{}", index + 1);
    }

    // Strong marks get a writer first when there are more than all can take, and
    // among those the ones an author gets to first.
    let waiting = marks.iter().filter(|mark| mark.versions.is_empty()).count();
    let size = BATCH.max(waiting.div_ceil(limit.max(1))).min(FULL_BATCH);
    let mut order: Vec<&Mark> = marks
        .iter()
        .filter(|mark| mark.versions.is_empty())
        .collect();
    order.sort_by_key(|mark| (!mark.strong, importance(&passages[mark.paragraph - 1])));
    let room = size * limit;
    let left = order.split_off(room.min(order.len()));
    if !left.is_empty() {
        result.notes.push(format!(
            "{} no suggested versions: the review writes them for up to {room}.",
            match left[..] {
                [only] if !only.strong => "1 likely mark has".into(),
                [_] => "1 mark has".into(),
                _ => format!("{} marks have", left.len()),
            }
        ));
    }
    order.sort_by_key(|mark| (mark.paragraph, mark.sentences));
    let examples: Vec<_> = examples(passages, &marks, verdicts)
        .into_iter()
        .map(|passage| passage.text.as_str())
        .collect();
    let mut opening = String::new();
    if !examples.is_empty() {
        opening = format!(
            "{} FROM THE SAME DOCUMENT\n\n{}\n\n",
            if verdicts.is_some() {
                "PASSAGES"
            } else {
                "UNMARKED PASSAGES"
            },
            examples.join("\n\n")
        );
    }
    result.batches = order
        .chunks(size)
        .map(|batch| {
            let rows: Vec<_> = batch.iter().map(|mark| describe(mark, passages)).collect();
            item(
                span(batch),
                format!("{opening}MARKED SENTENCES\n\n{}", rows.join("\n\n")),
            )
        })
        .collect();
    result.marks = marks;
    result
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
