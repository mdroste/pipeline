//! What the reader made of every paragraph: its answers matched to the
//! document's paragraphs, the test that shows whether this model can tell AI
//! prose from human prose, and the paragraphs that go on to be edited.
//!
//! - A paragraph gets one of two results. How sure the reader was decides which
//!   and goes no further: it isn't how much of the paragraph a model wrote, so
//!   nothing ranks or picks wording by it.
//! - The reader also says who it thinks wrote a paragraph. One it gives to the
//!   authors doesn't read as AI, whatever its score: the reason it gave says
//!   why the writing is theirs.
//! - The test passages are one more item of the reading step, so the reader
//!   can't tell them from a part of the document, and the document's own
//!   paragraphs keep their numbers.
//! - A model that fails the test gives no verdicts, and nothing is edited.
use super::earlier::{settle, Before, Earlier};
use super::{counted, item, paragraph_number, reports, Parts, Passage};
use crate::models::{EditReading, ReadParagraph, ReaderTest, Verdict};
use crate::pipeline::analyzers::prose::passages;
use crate::pipeline::analyzers::UpstreamReport;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashMap;
use std::sync::LazyLock;

/// The item of the reading step that holds the test.
pub(super) const TEST: &str = "Test passages";
/// At this score and above a paragraph reads as AI. Set on economics paragraphs
/// of known origin, read by GPT-6.3 Astra and Claude Opus 5.6: of more than 300
/// human ones it flagged one. A new kind of model needs that test again.
const LINE: f64 = 35.0;
/// The label of a paragraph the reader takes for the authors' own. On the same
/// paragraphs GPT-6.3 Astra gave it to every human one and to none that a
/// model wrote or rewrote.
const AUTHORS: &str = "authors";
/// Shorter passages say too little to judge.
const MIN_WORDS: usize = 40;
/// Human test passages a reader may take for AI, and AI ones it has to find.
const MAX_HUMAN_WRONG: u32 = 1;
const MIN_AI_FOUND: u32 = 20;
/// Paragraphs one call of the second reader takes, and the most it grows to
/// when more read as AI than the step's calls take at `PARAGRAPHS` each.
const PARAGRAPHS: usize = 10;
const FULL_PARAGRAPHS: usize = 15;

#[derive(Deserialize)]
struct TestPassages {
    passages: Vec<TestPassage>,
}

#[derive(Deserialize)]
struct TestPassage {
    text: String,
    ai: bool,
}

static TEST_PASSAGES: LazyLock<Vec<TestPassage>> = LazyLock::new(|| {
    serde_json::from_str::<TestPassages>(include_str!(
        "../../../../prompts/declaude/test_passages.json"
    ))
    .expect("valid test passages")
    .passages
});

/// The test as an item for the reading step, laid out like a part.
pub(super) fn test_item() -> Value {
    let rows: Vec<_> = TEST_PASSAGES
        .iter()
        .enumerate()
        .map(|(index, passage)| format!("[P{}] {}", index + 1, passage.text))
        .collect();
    item(TEST.into(), rows.join("\n\n"))
}

#[derive(Debug, Deserialize)]
struct Read {
    paragraphs: Vec<ReadRow>,
}

#[derive(Debug, Clone, Deserialize)]
struct ReadRow {
    paragraph: String,
    score: f64,
    /// Who the reader thinks wrote it. Empty from a reader that wasn't asked.
    #[serde(default)]
    label: String,
    #[serde(default)]
    evidence: String,
    #[serde(default)]
    why: String,
}

impl ReadRow {
    /// A score just over the line with the authors' label is the reader
    /// unsure about a paragraph it takes for theirs.
    fn reads_as_ai(&self) -> bool {
        self.score >= LINE && self.label.trim() != AUTHORS
    }
}

/// The rows by paragraph number. One answered twice, or with no usable score,
/// is left out, as if it had no answer.
fn rows(read: Read) -> HashMap<usize, ReadRow> {
    let mut rows: HashMap<usize, Option<ReadRow>> = HashMap::new();
    for row in read.paragraphs {
        let Some(number) = paragraph_number(&row.paragraph) else {
            continue;
        };
        let usable = (0.0..=100.0).contains(&row.score);
        rows.entry(number)
            .and_modify(|kept| *kept = None)
            .or_insert(usable.then_some(row));
    }
    rows.into_iter()
        .filter_map(|(number, row)| Some((number, row?)))
        .collect()
}

/// This step's product. Its fields set it apart from the other steps' products,
/// which later steps recognize by shape.
#[derive(Clone, Debug, Default, Deserialize, Serialize)]
pub(super) struct Verdicts {
    pub verdicts: Vec<Reached>,
    pub test: ReaderTest,
    /// The paragraphs to edit, a few to each item of the next step.
    pub batches: Vec<Value>,
    /// Lines for Details: the parts that were read, those that weren't, and
    /// what else to say about them.
    pub parts_read: Vec<String>,
    pub parts_unread: Vec<String>,
    pub reading_notes: Vec<String>,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
pub(super) struct Reached {
    pub paragraph: usize,
    pub verdict: Verdict,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub quote: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub reason: String,
    /// What an earlier draft says about it.
    #[serde(default)]
    pub before: Before,
}

impl Verdicts {
    pub fn is(&self, paragraph: usize, verdict: Verdict) -> bool {
        paragraph
            .checked_sub(1)
            .and_then(|index| self.verdicts.get(index))
            .is_some_and(|reached| reached.verdict == verdict)
    }
}

/// The reading step's product among `upstream`, when the workflow has one.
pub(super) fn verdicts(upstream: &[UpstreamReport]) -> Option<Verdicts> {
    reports::<Verdicts>(upstream)
        .pop()
        .map(|(_, verdicts)| verdicts)
}

fn test(answers: Option<HashMap<usize, ReadRow>>) -> ReaderTest {
    let count = |ai: bool| {
        TEST_PASSAGES
            .iter()
            .filter(|passage| passage.ai == ai)
            .count() as u32
    };
    let mut test = ReaderTest {
        human: count(false),
        ai: count(true),
        ..Default::default()
    };
    let Some(answers) = answers.filter(|answers| !answers.is_empty()) else {
        return test;
    };
    test.finished = true;
    for (index, passage) in TEST_PASSAGES.iter().enumerate() {
        // A passage without an answer counts against the reader either way.
        let reads_as_ai = answers.get(&(index + 1)).map(ReadRow::reads_as_ai);
        match (passage.ai, reads_as_ai) {
            (false, Some(false)) | (true, Some(true)) => {}
            (false, _) => test.human_wrong += 1,
            (true, _) => test.ai_missed += 1,
        }
    }
    test.passed = test.human_wrong <= MAX_HUMAN_WRONG && test.ai - test.ai_missed >= MIN_AI_FOUND;
    test
}

/// Where an author would start: the front, the conclusion, the body in order,
/// and then what is behind it. `workOrder` in the interface's reading.ts reads a
/// heading the same way: "The Introduction of the Euro" is no front.
pub(super) fn importance(passage: &Passage) -> u8 {
    static WORD: LazyLock<regex::Regex> =
        LazyLock::new(|| regex::Regex::new(r"[\p{L}\p{N}]+|&").expect("valid word pattern"));
    static NUMBER: LazyLock<regex::Regex> =
        LazyLock::new(|| regex::Regex::new(r"^(?:\d+|[ivx]+)$").expect("valid number pattern"));
    if passage.note || passage.footnote || passages::is_back(passage) {
        return 3;
    }
    let name = passage.chapter.to_lowercase();
    let words: Vec<&str> = WORD
        .find_iter(&name)
        .map(|word| word.as_str())
        .skip_while(|word| NUMBER.is_match(word))
        .collect();
    let concludes = |word: &str| ["conclusion", "conclusions"].contains(&word);
    match words[..] {
        [] | ["opening"] | ["abstract"] | ["abstract", "and" | "&", "introduction"] => 0,
        ["introduction", "of" | "to", _, ..] => 2,
        ["introduction", ..] => 0,
        ["concluding", ..] => 1,
        [first, ..] if concludes(first) => 1,
        [.., last] if concludes(last) => 1,
        _ => 2,
    }
}

/// `passage` for the step that names habits, its sentences numbered. One that
/// the document says earlier comes with the sentence that says it.
fn numbered(
    passage: &Passage,
    copies: &HashMap<(usize, usize), (usize, usize)>,
    all: &[Passage],
) -> String {
    let mut text = format!("[P{}]", passage.number);
    let mut elsewhere = String::new();
    for index in 0..passage.sentences.len() {
        let sentence = passage.quote(&(index..index + 1));
        text.push_str(&format!("\n({}) {sentence}", index + 1));
        if let Some((number, at)) = copies.get(&(passage.number, index)) {
            elsewhere.push_str(&format!(
                "\nElsewhere, for sentence {}: [P{number}] {}",
                index + 1,
                all[number - 1].quote(&(*at..at + 1))
            ));
        }
    }
    text + &elsewhere
}

pub(super) fn reach(
    source: &str,
    earlier: Option<&str>,
    upstream: &[UpstreamReport],
    limit: usize,
) -> Result<Verdicts, String> {
    let passages = passages::read(source);
    let parts = reports::<Parts>(upstream)
        .into_iter()
        .find(|(_, parts)| !parts.ranges.is_empty())
        .map(|(_, parts)| parts)
        .ok_or("The list of parts is missing")?;
    let mut read: HashMap<String, HashMap<usize, ReadRow>> = reports::<Read>(upstream)
        .into_iter()
        .map(|(name, read)| (name, rows(read)))
        .collect();
    let test = test(read.remove(TEST));
    let earlier = earlier.map(|earlier| Earlier::read(earlier, &passages));
    let mut product = Verdicts {
        test,
        ..Default::default()
    };
    if !product.test.passed {
        return Ok(product);
    }
    if read.is_empty() {
        return Err("No part of the document was read".into());
    }
    for (name, start, end) in &parts.ranges {
        let part = passages
            .get(*start..*end)
            .ok_or("The document changed while the review was running")?;
        let answers = read.get(name);
        let mut unread = 0;
        for passage in part {
            let answer = answers.and_then(|answers| answers.get(&passage.number));
            let verdict = match answer {
                _ if passage.words() < MIN_WORDS => Verdict::Short,
                None => {
                    unread += 1;
                    Verdict::Unread
                }
                Some(row) if row.reads_as_ai() => Verdict::Ai,
                Some(_) => Verdict::Clear,
            };
            let (quote, reason) = match answer {
                Some(row) if verdict == Verdict::Ai => (row.evidence.trim(), row.why.trim()),
                _ => ("", ""),
            };
            product.verdicts.push(Reached {
                paragraph: passage.number,
                verdict,
                quote: quote.to_string(),
                reason: reason.to_string(),
                before: match &earlier {
                    Some(earlier) if verdict == Verdict::Ai => earlier.of(passage),
                    _ => Before::default(),
                },
            });
        }
        if answers.is_none() {
            product.parts_unread.push(name.clone());
            continue;
        }
        product
            .parts_read
            .push(format!("{name}: {}", counted(part.len(), "paragraph")));
        if unread > 0 {
            product.reading_notes.push(format!(
                "{name}: the reader gave no answer for {}.",
                counted(unread, "paragraph")
            ));
        }
    }

    settle(
        product
            .verdicts
            .iter_mut()
            .map(|reached| &mut reached.before),
    );

    // Every paragraph that reads as AI goes on to have its sentences checked.
    // A document with more than the step's calls can take gives up its notes
    // and appendices first, and then the end of its body.
    let mut edited: Vec<&Passage> = passages
        .iter()
        .filter(|passage| product.is(passage.number, Verdict::Ai))
        .collect();
    let flagged = edited.len();
    let calls = limit.max(1);
    let size = flagged.div_ceil(calls).clamp(PARAGRAPHS, FULL_PARAGRAPHS);
    edited.sort_by_key(|passage| (importance(passage), passage.number));
    edited.truncate(size * calls);
    if flagged > edited.len() {
        product.reading_notes.push(format!(
            "The review checks the sentences of up to {} of the {flagged} paragraphs that read as AI: the abstract, introduction, and conclusion first, then the paper’s own order, with notes and appendices last.",
            edited.len()
        ));
    }
    edited.sort_by_key(|passage| passage.number);
    let copies = passages::near_copies(&passages);
    product.batches = edited
        .chunks(size)
        .map(|batch| {
            let rows: Vec<_> = batch
                .iter()
                .map(|passage| numbered(passage, &copies, &passages))
                .collect();
            item(span(batch), rows.join("\n\n"))
        })
        .collect();
    Ok(product)
}

/// "Pages 3–7", or the sections when the document has no pages. The first
/// paragraph's number keeps two batches on the same pages apart.
fn span(batch: &[&Passage]) -> String {
    let page = |passage: &Passage| passage.pages.first().copied().flatten();
    let (first, last) = (batch[0], batch[batch.len() - 1]);
    match (page(first), page(last)) {
        (Some(from), Some(to)) if from == to => {
            format!("Page {from}, from paragraph {}", first.number)
        }
        (Some(from), Some(to)) => format!("Pages {from}–{to}, from paragraph {}", first.number),
        _ if first.number == last.number => format!("Paragraph {}", first.number),
        _ => format!("Paragraphs {}–{}", first.number, last.number),
    }
}

/// The reading as the author sees it. `checked` are the paragraphs whose
/// sentences a second reader went through.
pub(super) fn reading(verdicts: &Verdicts, passages: &[Passage], checked: &[usize]) -> EditReading {
    EditReading {
        test: verdicts.test.clone(),
        paragraphs: passages
            .iter()
            .zip(&verdicts.verdicts)
            .map(|(passage, reached)| ReadParagraph {
                number: passage.number as u32,
                chapter: passage.chapter.clone(),
                section: super::super::render::clip(&passage.section, 60),
                page: passage.pages.first().copied().flatten(),
                behind: importance(passage) == 3,
                footnote: passage.footnote,
                verdict: reached.verdict,
                quote: reached.quote.clone(),
                reason: reached.reason.clone(),
                checked: (reached.verdict == Verdict::Ai)
                    .then(|| checked.contains(&passage.number)),
                stood: reached.before.stood,
                text: passage.text.clone(),
            })
            .collect(),
    }
}
