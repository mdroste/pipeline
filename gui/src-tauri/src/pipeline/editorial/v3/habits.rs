//! The habits a sentence can have, from the dated list in `habits.json`, and
//! what the step that names them returned as marks. A habit is a reason to
//! edit, never the reason a paragraph was flagged. What a chat window leaves
//! behind is found here too, everywhere in the document, without a model.
use super::marks::placed;
use super::verdicts::Verdicts;
use super::{counted, paragraph_number, reports, Mark, Marked, Passage, Version};
use crate::models::{StepOutput, Verdict};
use crate::pipeline::analyzers::prose::leftovers;
use crate::pipeline::analyzers::UpstreamReport;
use crate::pipeline::editorial::v2::merge::Folded;
use serde::Deserialize;
use std::collections::HashSet;
use std::sync::LazyLock;

/// A sentence with no habit.
pub(super) const FINE: &str = "fine";
/// Text a chat window added around what the author asked for.
pub(super) const LEFTOVER: &str = "Chat leftover";
pub(super) const SAID_ALREADY: &str = "Said already";
/// Habits of a sentence that tells the reader nothing, so deleting it is one of
/// the choices, whether or not the writer thought of it, unless a fact goes too.
pub(super) const EMPTY: [&str; 2] = ["Empty caveat", SAID_ALREADY];

#[derive(Deserialize)]
struct List {
    habits: Vec<Habit>,
}

#[derive(Deserialize)]
struct Habit {
    name: String,
    /// Fewer than this in a document aren't reported.
    #[serde(default)]
    least: usize,
}

static HABITS: LazyLock<Vec<Habit>> = LazyLock::new(|| {
    serde_json::from_str::<List>(include_str!("../../../../prompts/declaude/habits.json"))
        .expect("valid habit list")
        .habits
});

pub(crate) fn names() -> Vec<&'static str> {
    HABITS.iter().map(|habit| habit.name.as_str()).collect()
}

/// Whether `pattern` is one of these, and not a pattern of an earlier workflow.
pub(super) fn known(pattern: &str) -> bool {
    pattern == LEFTOVER || HABITS.iter().any(|habit| habit.name == pattern)
}

#[derive(Debug, Deserialize)]
struct Named {
    sentences: Vec<NamedSentence>,
}

#[derive(Debug, Deserialize)]
struct NamedSentence {
    paragraph: String,
    sentence: i64,
    habit: String,
    words: String,
    why: String,
    says: String,
}

fn accept(named: &NamedSentence, passages: &[Passage]) -> Option<Mark> {
    let passage = passages.get(paragraph_number(&named.paragraph)?.checked_sub(1)?)?;
    let index = usize::try_from(named.sentence).ok()?.checked_sub(1)?;
    passage.sentences.get(index)?;
    let original = passage.quote(&(index..index + 1)).to_string();
    let words = Folded::new(&original)
        .find(&original, &named.words)
        .into_iter()
        .next()?;
    Some(placed(
        Mark {
            paragraph: passage.number,
            sentences: (index, index + 1),
            words: vec![original[words].to_string()],
            original,
            pattern: named.habit.clone(),
            strong: true,
            why: named.why.trim().to_string(),
            says: named.says.trim().to_string(),
            ..Default::default()
        },
        passages,
    ))
}

/// What a chat window left, with its deletion as the only version. A mark is
/// that text alone: the rest of its sentence is the author's.
pub(super) fn leftovers(passages: &[Passage]) -> Vec<Mark> {
    let mut marks = Vec::new();
    for passage in passages {
        for index in 0..passage.sentences.len() {
            let start = passage.sentences[index].start;
            for found in leftovers::find(passage.quote(&(index..index + 1))) {
                let mut first = index;
                // “Certainly!” is a sentence of its own.
                if found.start == 0
                    && index > 0
                    && leftovers::agrees(passage.quote(&(index - 1..index)))
                {
                    first -= 1;
                }
                let from = if first < index {
                    passage.sentences[first].start
                } else {
                    start + found.start
                };
                let original = passage.text[from..start + found.end].to_string();
                marks.push(Mark {
                    paragraph: passage.number,
                    sentences: (first, index + 1),
                    words: vec![original.clone()],
                    original,
                    pattern: LEFTOVER.into(),
                    strong: true,
                    why: "A chat window added this.".into(),
                    says: "Nothing".into(),
                    versions: vec![Version {
                        kind: "cut".into(),
                        certain: true,
                        ..Default::default()
                    }],
                    ..Default::default()
                });
            }
        }
    }
    marks
}

/// The paragraphs a reader answered for, with a habit or without, of those
/// that read as AI.
fn checked<'a>(named: impl Iterator<Item = &'a Named>, verdicts: &Verdicts) -> Vec<usize> {
    let mut numbers: Vec<usize> = named
        .flat_map(|named| &named.sentences)
        .filter_map(|sentence| paragraph_number(&sentence.paragraph))
        .filter(|number| verdicts.is(*number, Verdict::Ai))
        .collect();
    numbers.sort_unstable();
    numbers.dedup();
    numbers
}

/// The same for a finished review whose record doesn't say, from the answers
/// it saved. None when it saved none, and then nothing is known.
pub(super) fn checked_in(outputs: &[StepOutput]) -> Option<HashSet<usize>> {
    let named: Vec<Named> = outputs
        .iter()
        .filter(|output| !output.skipped)
        .filter_map(|output| serde_json::from_str(&output.raw_text).ok())
        .collect();
    (!named.is_empty()).then(|| {
        named
            .iter()
            .flat_map(|named| &named.sentences)
            .filter_map(|sentence| paragraph_number(&sentence.paragraph))
            .collect()
    })
}

/// The marks in the paragraphs `verdicts` sent on, in document order.
pub(super) fn marks(
    verdicts: &Verdicts,
    upstream: &[UpstreamReport],
    passages: &[Passage],
) -> Marked {
    let mut result = Marked {
        batches: verdicts.batches.clone(),
        ..Default::default()
    };
    let named = reports::<Named>(upstream);
    result.note_missing(&named, "No habits were named for");
    result.batches.clear();
    result.checked = checked(named.iter().map(|(_, named)| named), verdicts);
    let mut marks = if verdicts.test.passed {
        leftovers(passages)
    } else {
        Vec::new()
    };
    let mut taken: HashSet<(usize, usize)> = marks
        .iter()
        .flat_map(|mark| (mark.sentences.0..mark.sentences.1).map(|at| (mark.paragraph, at)))
        .collect();
    let mut unfound = 0;
    for sentence in named
        .iter()
        .flat_map(|(_, named)| &named.sentences)
        .filter(|sentence| sentence.habit != FINE)
    {
        match accept(sentence, passages) {
            // Only what was sent, and each sentence once.
            Some(mark)
                if verdicts.is(mark.paragraph, Verdict::Ai)
                    && taken.insert((mark.paragraph, mark.sentences.0)) =>
            {
                marks.push(mark)
            }
            Some(_) => {}
            None => unfound += 1,
        }
    }
    for habit in HABITS.iter().filter(|habit| habit.least > 1) {
        if marks
            .iter()
            .filter(|mark| mark.pattern == habit.name)
            .count()
            < habit.least
        {
            marks.retain(|mark| mark.pattern != habit.name);
        }
    }
    if unfound > 0 {
        result.notes.push(format!(
            "{} left out because the sentence doesn’t have the words given for it.",
            if unfound == 1 {
                "1 habit was".into()
            } else {
                format!("{} were", counted(unfound, "habit"))
            }
        ));
    }
    marks.sort_by_key(|mark| (mark.paragraph, mark.sentences));
    result.marks = marks;
    result
}
