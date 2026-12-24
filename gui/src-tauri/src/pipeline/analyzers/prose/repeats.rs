//! Sentences and passages a document repeats word for word. Counting them
//! finds a headline claim restated across sections that no single editor
//! compared, and text copied between the body and an appendix.
use super::text::{Document, Sentence};
use crate::models::RepeatedSentence;
use std::collections::{HashMap, HashSet};

/// Shorter sentences repeat by chance ("See Section 2 for details.").
const MIN_WORDS: usize = 8;
const MAX_ROWS: usize = 6;

/// Letters and digits in lower case, so punctuation and spacing don't matter.
pub(super) fn words(sentence: &str) -> Vec<String> {
    sentence
        .split(|c: char| !c.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .map(str::to_lowercase)
        .collect()
}

/// Pairs of long sentences that share most of their three-word runs, word for
/// word copies included, with the share. The closest come first.
pub(super) fn alike(sentences: &[&str]) -> Vec<(usize, usize, f64)> {
    const MIN_WORDS: usize = 12;
    const SHARED: f64 = 0.6;
    /// Three-word runs this common say nothing about a pair.
    const COMMON: usize = 24;
    let runs: Vec<HashSet<String>> = sentences
        .iter()
        .map(|sentence| {
            let words = words(sentence);
            if words.len() < MIN_WORDS {
                return HashSet::new();
            }
            words.windows(3).map(|run| run.join(" ")).collect()
        })
        .collect();
    let mut postings: HashMap<&str, Vec<usize>> = HashMap::new();
    for (index, set) in runs.iter().enumerate() {
        for run in set {
            postings.entry(run).or_default().push(index);
        }
    }
    let mut shared: HashMap<(usize, usize), usize> = HashMap::new();
    for at in postings.values().filter(|at| at.len() <= COMMON) {
        for (position, first) in at.iter().enumerate() {
            for second in &at[position + 1..] {
                *shared.entry((*first, *second)).or_default() += 1;
            }
        }
    }
    let mut pairs: Vec<(usize, usize, f64)> = shared
        .into_iter()
        .filter_map(|((first, second), count)| {
            let ratio = count as f64 / runs[first].len().min(runs[second].len()) as f64;
            (ratio >= SHARED).then_some((first, second, ratio))
        })
        .collect();
    pairs.sort_by(|a, b| {
        b.2.total_cmp(&a.2)
            .then_with(|| (a.0, a.1).cmp(&(b.0, b.1)))
    });
    pairs
}

/// Text that appears more than once: where each copy starts, and how many
/// more sentences follow in every copy.
pub(super) struct Repeat<'a> {
    pub places: Vec<&'a Sentence>,
    pub following: usize,
}

/// Every repeat of a sentence long enough to count, the most frequent first
/// and otherwise in document order. Copies that run on together are one.
pub(super) fn all<'a>(sentences: impl Iterator<Item = &'a Sentence>) -> Vec<Repeat<'a>> {
    let mut order: Vec<Vec<(usize, &Sentence)>> = Vec::new();
    let mut found: HashMap<String, usize> = HashMap::new();
    for (position, sentence) in sentences.enumerate() {
        let words = words(&sentence.text);
        if words.len() < MIN_WORDS {
            continue;
        }
        let index = *found.entry(words.join(" ")).or_insert_with(|| {
            order.push(Vec::new());
            order.len() - 1
        });
        order[index].push((position, sentence));
    }
    let mut repeats: Vec<(Repeat, Vec<usize>)> = Vec::new();
    for group in order.into_iter().filter(|group| group.len() > 1) {
        let at: Vec<usize> = group.iter().map(|(position, _)| *position).collect();
        // A short sentence between two copies doesn't end a passage.
        let continues = repeats.iter_mut().rev().take(4).find(|(_, last)| {
            last.len() == at.len()
                && last
                    .iter()
                    .zip(&at)
                    .all(|(last, next)| (1..=2).contains(&next.saturating_sub(*last)))
        });
        if let Some((repeat, last)) = continues {
            repeat.following += at[0] - last[0];
            *last = at;
        } else {
            repeats.push((
                Repeat {
                    places: group.into_iter().map(|(_, sentence)| sentence).collect(),
                    following: 0,
                },
                at,
            ));
        }
    }
    let mut repeats: Vec<Repeat> = repeats.into_iter().map(|(repeat, _)| repeat).collect();
    repeats.sort_by_key(|repeat| std::cmp::Reverse((repeat.places.len(), repeat.following)));
    repeats
}

/// Repeated text outside exhibit notes, which repeat on purpose.
pub(crate) fn find(source: &str) -> Vec<RepeatedSentence> {
    all(Document::read(source).prose())
        .into_iter()
        .take(MAX_ROWS)
        .map(|repeat| RepeatedSentence {
            text: repeat.places[0].text.clone(),
            count: repeat.places.len() as u32,
            following: repeat.following as u32,
            pages: repeat
                .places
                .iter()
                .filter_map(|sentence| sentence.page)
                .collect(),
            edit: String::new(),
        })
        .collect()
}
