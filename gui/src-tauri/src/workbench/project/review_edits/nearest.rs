//! Where a paragraph is, or was, when the LaTeX no longer has it word for
//! word. It says where to look and never what to change, so it can settle for
//! the likeliest place where a plan has to be sure. The paragraph's own words
//! count first, then what comes before and after it.

use super::tokens::{Kind, Token};
use super::{Corpus, File, Reading};
use serde::Serialize;
use std::collections::HashMap;
use std::ops::Range;

/// Words on each side of a paragraph that tell where it belongs, and the
/// fewest that do so alone.
const BESIDE: usize = 60;
const TELLING: usize = 15;
/// Paragraphs of the source whose words are compared in order.
const MAX_CANDIDATES: usize = 12;
/// The fewest words of a passage that tell where it is, and the most that are
/// compared.
const MIN_WORDS: usize = 5;
const MAX_WORDS: usize = 600;
// Likeness runs from 0 to 1. Unrelated paragraphs of one paper stay below
// about 0.2, and unrelated surroundings below 0.3.
/// From here on the two read the same but for a formula or a number.
const SAME: f32 = 0.85;
/// Enough to be the paragraph, whatever is around it.
const ALIKE: f32 = 0.45;
/// Enough when no other paragraph comes near it.
const ALONE: f32 = 0.3;
/// Enough when what is around it is there too.
const RELATED: f32 = 0.15;
/// Enough of one side to be what is beside the paragraph.
const FOLLOWS: f32 = 0.5;

/// How the place differs from the paragraph the Review read.
#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum Near {
    /// The paragraph there reads differently now.
    Reworded,
    /// The paragraph is gone, and this is where it was.
    Missing,
    /// Others read the same, and nothing tells which is meant.
    Several,
}

pub(super) struct Nearest {
    pub file: usize,
    /// The byte its first word is at.
    pub start: usize,
    /// None when it reads the same.
    pub near: Option<Near>,
    pub score: f32,
}

/// One word of the source or of a passage, with the byte it is at.
struct Word {
    text: String,
    at: usize,
}

/// The words of `tokens` in the order they are written, a formula's letters
/// and numbers among them.
fn words(tokens: &[Token]) -> Vec<Word> {
    let mut words: Vec<Word> = tokens
        .iter()
        .filter(|token| matches!(token.kind, Kind::Word | Kind::Math))
        .flat_map(|token| {
            token
                .key
                .split(|c: char| !c.is_alphanumeric())
                .filter(|run| !run.is_empty())
                .map(|run| Word {
                    text: run.to_lowercase(),
                    at: token.start,
                })
        })
        .collect();
    // A footnote's text is read after everything else in its file.
    words.sort_by_key(|word| word.at);
    words
}

/// Lines that begin something else without an empty line before them.
fn begins(line: &str) -> bool {
    [
        "\\begin",
        "\\end",
        "\\item",
        "\\caption",
        "\\section",
        "\\subsection",
        "\\subsubsection",
        "\\paragraph",
        "\\input",
        "\\include",
    ]
    .iter()
    .any(|command| line.starts_with(command))
}

/// The bytes of each paragraph of a file.
fn paragraphs(file: &File) -> Vec<Range<usize>> {
    let mut found: Vec<Range<usize>> = Vec::new();
    let mut open = false;
    let mut at = 0;
    for line in file.clean.split_inclusive('\n') {
        let range = at..at + line.len();
        at = range.end;
        let text = line.trim_start();
        if text.is_empty() {
            // A line that is all comment doesn't end a paragraph.
            open &= file.raw[range].contains('%');
        } else if open && !begins(text) {
            found.last_mut().expect("an open paragraph").end = range.end;
        } else {
            found.push(range);
            open = true;
        }
    }
    found
}

/// A paragraph of the source, among the words of its file.
struct Block {
    file: usize,
    words: Range<usize>,
}

struct Weights {
    of: HashMap<String, f32>,
    other: f32,
}

impl Weights {
    /// A word counts for more the fewer paragraphs have it.
    fn new(files: &[Vec<Word>], blocks: &[Block]) -> Self {
        let mut counts: HashMap<&str, usize> = HashMap::new();
        for block in blocks {
            let mut here: Vec<&str> = files[block.file][block.words.clone()]
                .iter()
                .map(|word| word.text.as_str())
                .collect();
            here.sort_unstable();
            here.dedup();
            for word in here {
                *counts.entry(word).or_default() += 1;
            }
        }
        let weight = |count: usize| (1.0 + blocks.len() as f32 / count as f32).ln();
        Self {
            of: counts
                .into_iter()
                .map(|(word, count)| (word.to_string(), weight(count)))
                .collect(),
            other: weight(1),
        }
    }

    fn of(&self, word: &str) -> f32 {
        self.of.get(word).copied().unwrap_or(self.other)
    }

    fn all(&self, words: &[Word]) -> f32 {
        words.iter().map(|word| self.of(&word.text)).sum()
    }

    /// The weight of the words two texts share, in any order.
    fn loosely(&self, a: &[Word], b: &[Word]) -> f32 {
        let mut left: HashMap<&str, usize> = HashMap::new();
        for word in b {
            *left.entry(&word.text).or_default() += 1;
        }
        a.iter()
            .filter(|word| match left.get_mut(word.text.as_str()) {
                Some(count) if *count > 0 => {
                    *count -= 1;
                    true
                }
                _ => false,
            })
            .map(|word| self.of(&word.text))
            .sum()
    }

    /// The most weight two texts share in the same order.
    fn in_order(&self, a: &[Word], b: &[Word]) -> f32 {
        let mut row = vec![0.0_f32; b.len() + 1];
        for word in a {
            let weight = self.of(&word.text);
            let mut corner = 0.0;
            for (at, other) in b.iter().enumerate() {
                let above = row[at + 1];
                row[at + 1] = if word.text == other.text {
                    corner + weight
                } else {
                    above.max(row[at])
                };
                corner = above;
            }
        }
        row[b.len()]
    }

    /// How much of `side` is in `there`, from 0 to 1. Too few words say
    /// nothing.
    fn beside(&self, side: &[Word], there: &[Word]) -> f32 {
        if side.len() < 5 {
            return 0.0;
        }
        self.in_order(side, there) / self.all(side)
    }
}

/// How alike a passage and a paragraph are. What the passage lacks counts for
/// less, since a paragraph can hold more than the passage quotes.
fn alike(shared: f32, passage: f32, paragraph: f32) -> f32 {
    shared
        / (0.8 * passage + 0.2 * paragraph)
            .max(shared)
            .max(f32::EPSILON)
}

/// The word of `there` that `passage` starts at, by the first words in a row
/// that the two share. Words that were put another way count from there.
fn start(passage: &[Word], there: &[Word]) -> usize {
    let same = |i: usize, j: usize| (0..3).all(|k| passage[i + k].text == there[j + k].text);
    for i in 0..passage.len().saturating_sub(2) {
        for j in 0..there.len().saturating_sub(2) {
            if same(i, j) {
                return j.saturating_sub(i);
            }
        }
    }
    0
}

/// The paper's paragraphs, and how well each place goes with what is around a
/// passage.
struct Paper {
    files: Vec<Vec<Word>>,
    blocks: Vec<Block>,
    weights: Weights,
}

/// How well the text around a passage goes with that around a paragraph.
#[derive(Clone, Copy)]
struct Sides {
    /// What is before the passage, with what is before the paragraph.
    before: f32,
    /// What is after the passage, with the paragraph and what follows it.
    from: f32,
    /// What is after the passage, with what follows the paragraph.
    after: f32,
}

impl Sides {
    fn around(self) -> f32 {
        (self.before + self.after) / 2.0
    }
}

impl Paper {
    fn new(corpus: &Corpus) -> Self {
        let files: Vec<Vec<Word>> = corpus
            .files
            .iter()
            .map(|file| words(&corpus.tokens[file.tokens.clone()]))
            .collect();
        let mut blocks = Vec::new();
        for (index, file) in corpus.files.iter().enumerate() {
            let at = |byte: usize| files[index].partition_point(|word| word.at < byte);
            blocks.extend(paragraphs(file).into_iter().filter_map(|bytes| {
                let words = at(bytes.start)..at(bytes.end);
                (!words.is_empty()).then_some(Block { file: index, words })
            }));
        }
        let weights = Weights::new(&files, &blocks);
        Self {
            files,
            blocks,
            weights,
        }
    }

    fn words(&self, block: &Block) -> &[Word] {
        &self.files[block.file][block.words.clone()]
    }

    fn sides(&self, before: &[Word], after: &[Word]) -> Vec<Sides> {
        // Reading a PDF can leave words out.
        let reach = BESIDE * 3 / 2;
        let side = |block: &Block| {
            let all = &self.files[block.file];
            let Range { start, end } = block.words;
            let on = |at: usize| &all[at..(at + reach).min(all.len())];
            let ends = &all[start.saturating_sub(reach)..start];
            Sides {
                before: self.weights.beside(before, ends),
                from: self.weights.beside(after, on(start)),
                after: self.weights.beside(after, on(end)),
            }
        };
        self.blocks.iter().map(side).collect()
    }

    /// The paragraphs most like `passage`, best first, each with how alike they
    /// are.
    fn likest(&self, passage: &[Word], sides: &[Sides]) -> Vec<(usize, f32)> {
        let whole = self.weights.all(passage);
        let like = |index: usize, shared: fn(&Weights, &[Word], &[Word]) -> f32| {
            let there = self.words(&self.blocks[index]);
            let shared = shared(&self.weights, passage, there);
            alike(shared, whole, self.weights.all(there))
        };
        let sort = |found: &mut Vec<(usize, f32)>| {
            let total = |(index, own): &(usize, f32)| own + sides[*index].around() / 2.0;
            found.sort_by(|a, b| total(b).total_cmp(&total(a)));
        };
        let mut found: Vec<(usize, f32)> = (0..self.blocks.len())
            .map(|index| (index, like(index, Weights::loosely)))
            .collect();
        sort(&mut found);
        found.truncate(MAX_CANDIDATES);
        for (index, own) in &mut found {
            *own = like(*index, Weights::in_order);
        }
        sort(&mut found);
        found
    }

    /// The paragraph that a passage which isn't in the paper came before.
    fn gap(sides: &[Sides], before: usize, after: usize) -> Option<usize> {
        let best = |of: fn(&Sides) -> f32| sides.iter().map(of).fold(0.0, f32::max);
        // The text around a paragraph can be there while only a heading or a
        // formula is between.
        let both = |side: &Sides| side.before.min(side.from.max(side.after));
        let most = best(both);
        if most >= FOLLOWS {
            return sides.iter().position(|side| both(side) >= most - 0.05);
        }
        let (ends, starts) = (best(|side| side.before), best(|side| side.from));
        if before >= TELLING && ends >= FOLLOWS && ends >= starts {
            return sides.iter().position(|side| side.before >= ends - 0.05);
        }
        (after >= TELLING && starts >= FOLLOWS)
            .then(|| sides.iter().rposition(|side| side.from >= starts - 0.05))?
    }
}

/// The likeliest place of a passage the source doesn't have as it is.
pub(super) fn nearest(corpus: &Corpus, change: &Reading) -> Option<Nearest> {
    let mut passage = words(&change.old.tokens);
    passage.truncate(MAX_WORDS);
    if passage.len() < MIN_WORDS {
        return None;
    }
    let paper = Paper::new(corpus);
    let side = |words: &[String]| -> Vec<Word> {
        let word = |text: &String| Word {
            text: text.clone(),
            at: 0,
        };
        words.iter().map(word).collect()
    };
    let [before, after] = &change.beside;
    let before = side(&before[before.len().saturating_sub(BESIDE)..]);
    let after = side(&after[..after.len().min(BESIDE)]);
    let sides = paper.sides(&before, &after);
    let found = paper.likest(&passage, &sides);
    let place = |index: usize, word: usize, near: Option<Near>, score: f32| {
        let block: &Block = &paper.blocks[index];
        Nearest {
            file: block.file,
            start: paper.words(block)[word].at,
            near,
            score,
        }
    };

    let (index, own) = *found.first()?;
    let around = sides[index].around();
    let next = found[1..].iter().map(|other| other.1).fold(0.0, f32::max);
    if own >= ALIKE || own >= ALONE && own >= next * 1.5 || own >= RELATED && around >= FOLLOWS {
        let copy =
            |other: &(usize, f32)| own - other.1 < 0.02 && around - sides[other.0].around() < 0.1;
        let near = if found[1..].iter().any(copy) {
            Some(Near::Several)
        } else {
            (own < SAME).then_some(Near::Reworded)
        };
        let word = start(&passage, paper.words(&paper.blocks[index]));
        return Some(place(index, word, near, own));
    }
    let index = Paper::gap(&sides, before.len(), after.len())?;
    Some(place(index, 0, Some(Near::Missing), 0.0))
}

#[cfg(test)]
mod tests;
