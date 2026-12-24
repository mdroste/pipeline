//! The document's paragraphs in order, numbered for readers that mark
//! sentences and divided into parts one reader can take in. The numbering
//! depends only on the text, so later steps find the same paragraph again.
use super::leftovers;
use super::parts::{divide, is_introduction, name};
use super::repeats::alike;
use super::text::{Document, Heading, Sentence};
use std::collections::HashMap;
use std::ops::Range;
use std::sync::LazyLock;

/// About as much prose as one reader gets, unless the workflow says. A longer
/// document has more parts, up to the step's limit, and then longer ones.
pub(crate) const PART_WORDS: usize = 2_500;
/// Fewer words than this are a label or a fragment, not a paragraph to judge.
const MIN_WORDS: usize = 6;
const BACK: &str = "Figures, tables, and appendices";

/// "Figure 4" or "Table A2" at the start of a caption or heading.
static EXHIBIT: LazyLock<regex::Regex> = LazyLock::new(|| {
    regex::Regex::new(r"^[#*\s]*((?:Figure|Table|Exhibit) [A-Z]{0,2}\.?\d+[A-Za-z]?)\b")
        .expect("valid exhibit pattern")
});

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Passage {
    /// From 1, in document order.
    pub number: usize,
    /// Its sentences with single spaces, without the page breaks and
    /// footnotes that interrupt them.
    pub text: String,
    /// Where each sentence is in `text`, and the page it starts on.
    pub sentences: Vec<Range<usize>>,
    pub pages: Vec<Option<u32>>,
    /// The nearest heading, or the exhibit a note belongs to.
    pub section: String,
    /// The top-level section, for counting.
    pub chapter: String,
    /// A table's or figure's note.
    pub note: bool,
    pub footnote: bool,
}

impl Passage {
    pub fn words(&self) -> usize {
        self.text.split_whitespace().count()
    }

    /// The sentences that `range` of `text` touches.
    pub fn touching(&self, range: &Range<usize>) -> Range<usize> {
        let first = self
            .sentences
            .iter()
            .position(|sentence| sentence.end > range.start)
            .unwrap_or(self.sentences.len());
        let last = self
            .sentences
            .iter()
            .rposition(|sentence| sentence.start < range.end)
            .map_or(first, |index| index + 1);
        first..last.max(first)
    }

    /// The text of the sentences in `sentences`.
    pub fn quote(&self, sentences: &Range<usize>) -> &str {
        match self.sentences.get(sentences.clone()) {
            Some([first, .., last]) => &self.text[first.start..last.end],
            Some([only]) => &self.text[only.clone()],
            _ => "",
        }
    }
}

/// Legal and personal text that nobody should reword.
fn is_set_text(heading: &str, text: &str) -> bool {
    let heading = heading.to_lowercase();
    text.contains('@')
        || ["acknowledg", "funding", "declaration", "disclosure"]
            .iter()
            .any(|word| heading.contains(word))
}

/// The level of the document's main sections: the highest that repeats.
fn main_level(headings: &[Heading]) -> usize {
    (1..=6)
        .find(|level| headings.iter().filter(|h| h.level == *level).count() > 1)
        .unwrap_or(1)
}

struct Places<'a> {
    source: &'a str,
    document: &'a Document,
    level: usize,
    /// Where the first numbered section starts, when something precedes it.
    body: Option<usize>,
    /// Where exhibits and appendices start.
    back: usize,
    has_introduction: bool,
}

impl Places<'_> {
    fn heading_before(&self, at: usize, level: usize) -> Option<&Heading> {
        self.document
            .headings
            .iter()
            .rfind(|heading| heading.start < at && heading.level <= level)
    }

    /// The exhibit whose caption or heading comes last before `at`.
    fn exhibit_before(&self, at: usize) -> Option<String> {
        self.document
            .exhibits
            .iter()
            .copied()
            .chain(self.document.headings.iter().map(|heading| heading.start))
            .filter(|start| *start < at)
            .filter_map(|start| {
                let line = self.source[start..].lines().next()?;
                Some((start, EXHIBIT.captures(line)?[1].to_string()))
            })
            .max_by_key(|(start, _)| *start)
            .map(|(_, name)| name)
    }

    /// The abstract's heading often covers the introduction too, when reading
    /// the document lost the introduction's own.
    fn unnamed_introduction(&self, at: usize) -> bool {
        !self.has_introduction && self.body.is_some_and(|body| at < body)
    }

    fn section(&self, at: usize, note: bool, first: bool) -> String {
        if note {
            return self.exhibit_before(at).unwrap_or_else(|| "Notes".into());
        }
        let heading = self.heading_before(at, 6);
        // Past the conclusion an exhibit says more than the last heading does.
        if at >= self.back
            && heading.is_none_or(|h| h.start < self.back || EXHIBIT.is_match(&h.text))
        {
            return self.exhibit_before(at).unwrap_or_default();
        }
        let Some(heading) = heading else {
            return if self.unnamed_introduction(at) {
                "Introduction".into()
            } else {
                String::new()
            };
        };
        if self.unnamed_introduction(at) && !(first && name(heading) == "abstract") {
            return "Introduction".into();
        }
        heading.text.clone()
    }

    fn chapter(&self, at: usize) -> String {
        if at >= self.back {
            return BACK.into();
        }
        if self.unnamed_introduction(at) {
            return "Abstract and introduction".into();
        }
        self.heading_before(at, self.level)
            .map(|heading| heading.text.clone())
            .unwrap_or_else(|| "Opening".into())
    }
}

/// The document's title: a top heading that comes before every other, or what
/// LaTeX's `\title` holds. None when the reader of the file lost it.
pub(crate) fn title(source: &str) -> Option<String> {
    static LATEX: LazyLock<regex::Regex> = LazyLock::new(|| {
        regex::Regex::new(r"\\title\s*(?:\[[^\]]*\])?\{((?:[^{}]|\{[^{}]*\})*)\}")
            .expect("valid title pattern")
    });
    static COMMAND: LazyLock<regex::Regex> = LazyLock::new(|| {
        regex::Regex::new(r"\\(?:thanks|footnote)\s*\{[^{}]*\}|\\\\|\\[a-zA-Z]+\*?|[{}]")
            .expect("valid command pattern")
    });
    let found = match LATEX.captures(source) {
        Some(found) => COMMAND.replace_all(&found[1], " ").into_owned(),
        None => {
            let headings = Document::read(source).headings;
            let first = headings.first().filter(|heading| heading.level == 1)?;
            let part = name(first);
            if first.text.starts_with(|c: char| c.is_ascii_digit())
                || part == "abstract"
                || is_introduction(first)
            {
                return None;
            }
            first.text.clone()
        }
    };
    let words: Vec<_> = found.split_whitespace().collect();
    // The mark of a note of thanks isn't part of the title.
    let title = words.join(" ");
    let title = title.trim_end_matches(['*', '†', '‡', '~', ' ']);
    (!title.is_empty()).then(|| title.to_string())
}

pub(crate) fn read(source: &str) -> Vec<Passage> {
    let document = Document::read(source);
    let parts = divide(&document, source);
    let places = Places {
        source,
        document: &document,
        level: main_level(&document.headings),
        body: parts
            .get(1)
            .and_then(|part| part.ranges.first())
            .map(|range| range.start),
        back: parts
            .iter()
            .find(|part| part.part == super::PARTS[2])
            .and_then(|part| part.ranges.first())
            .map_or(document.end, |range| range.start),
        has_introduction: document.headings.iter().any(is_introduction),
    };
    let mut sentences: Vec<(&Sentence, bool)> = document
        .sentences
        .iter()
        .map(|sentence| (sentence, false))
        .chain(document.footnotes.iter().map(|sentence| (sentence, true)))
        .collect();
    // A paragraph's own sentences stay together where a footnote cut it.
    let mut starts = std::collections::HashMap::new();
    for (sentence, _) in &sentences {
        let start = starts.entry(sentence.paragraph).or_insert(sentence.start);
        *start = (*start).min(sentence.start);
    }
    sentences.sort_by_key(|(sentence, _)| (starts[&sentence.paragraph], sentence.start));

    let mut passages: Vec<Passage> = Vec::new();
    let mut last_section = usize::MAX;
    for group in sentences.chunk_by(|(a, _), (b, _)| a.paragraph == b.paragraph) {
        let (head, footnote) = group[0];
        let under = places
            .heading_before(head.start, 6)
            .map_or(0, |heading| heading.start);
        let first = under != last_section;
        last_section = under;
        let mut passage = Passage {
            section: places.section(head.start, head.note, first),
            chapter: places.chapter(head.start),
            note: head.note,
            footnote,
            ..Default::default()
        };
        for (sentence, _) in group {
            if !passage.text.is_empty() {
                passage.text.push(' ');
            }
            let start = passage.text.len();
            let words: Vec<_> = sentence.text.split_whitespace().collect();
            passage.text.push_str(&words.join(" "));
            passage.sentences.push(start..passage.text.len());
            passage.pages.push(sentence.page);
        }
        let heading = places
            .heading_before(head.start, 6)
            .map_or("", |heading| heading.text.as_str());
        let label = passage.words() < MIN_WORDS && leftovers::find(&passage.text).is_empty();
        if label || is_set_text(heading, &passage.text) {
            continue;
        }
        passage.number = passages.len() + 1;
        passages.push(passage);
    }
    passages
}

/// Whether a passage is behind the paper's own text, with the exhibits and
/// appendices.
pub(crate) fn is_back(passage: &Passage) -> bool {
    passage.chapter == BACK
}

/// Sentences that another paragraph said first in nearly the same words, each as
/// its paragraph's number and its place in it. Exhibit notes repeat on purpose.
pub(crate) fn near_copies(passages: &[Passage]) -> HashMap<(usize, usize), (usize, usize)> {
    let (mut places, mut texts) = (Vec::new(), Vec::new());
    for passage in passages.iter().filter(|passage| !passage.note) {
        for (index, sentence) in passage.sentences.iter().enumerate() {
            places.push((passage.number, index));
            texts.push(&passage.text[sentence.clone()]);
        }
    }
    let mut copies = HashMap::new();
    for (first, second, _) in alike(&texts) {
        let (earlier, later) = (places[first.min(second)], places[first.max(second)]);
        if earlier.0 != later.0 {
            copies.entry(later).or_insert(earlier);
        }
    }
    copies
}

/// Consecutive runs of `passages` of about `words` words, at most `limit` of
/// them, as index ranges. A part ends at a new section when it is nearly full.
pub(crate) fn parts(passages: &[Passage], limit: usize, words: usize) -> Vec<Range<usize>> {
    let total: usize = passages.iter().map(Passage::words).sum();
    let limit = limit.max(1);
    let size = words.max(total.div_ceil(limit));
    let mut parts: Vec<Range<usize>> = Vec::new();
    let mut start = 0;
    let mut words = 0;
    for (index, passage) in passages.iter().enumerate() {
        words += passage.words();
        let ends_section = passages
            .get(index + 1)
            .is_none_or(|next| next.section != passage.section);
        if words >= size || (ends_section && words * 4 >= size * 3) {
            parts.push(start..index + 1);
            start = index + 1;
            words = 0;
        }
    }
    if start < passages.len() {
        match parts.last_mut() {
            // A short end reads better with the part before it.
            Some(last) if words * 4 < size => last.end = passages.len(),
            _ => parts.push(start..passages.len()),
        }
    }
    while parts.len() > limit {
        let last = parts.pop().expect("more parts than the limit");
        parts.last_mut().expect("a limit of at least one").end = last.end;
    }
    parts
}
