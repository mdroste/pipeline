//! Finds where a passage is in the source and pairs their words. Small
//! differences are allowed, since reading a PDF splits words and a citation
//! prints something the source doesn't spell out.

use super::tokens::{Kind, Token};
use std::collections::HashMap;
use std::ops::Range;

/// Words in the runs that suggest where to look.
const GRAM: usize = 3;
/// Occurrences of one run worth looking at.
const MAX_PLACES: usize = 60;
const MAX_CANDIDATES: usize = 8;

/// What became of one token of the passage.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Fate {
    /// This source token says the same.
    Same(usize),
    /// This source token stands in its place but reads differently.
    Near(usize),
    /// Printed by this citation, cross-reference, or macro.
    Inside(usize),
    Lost,
}

impl Fate {
    pub fn at(self) -> Option<usize> {
        match self {
            Self::Same(at) | Self::Near(at) | Self::Inside(at) => Some(at),
            Self::Lost => None,
        }
    }
}

#[derive(Clone, Debug)]
pub(super) struct Match {
    pub fates: Vec<Fate>,
    /// The source tokens it covers.
    pub span: Range<usize>,
    pub cost: f32,
}

/// The cost of a passage token the source doesn't have, or the reverse.
fn missing(kind: Kind) -> f32 {
    match kind {
        Kind::Word | Kind::Math => 1.0,
        Kind::Mark | Kind::Reference | Kind::Macro => 0.6,
        Kind::Note => 0.1,
        Kind::Break => 4.0,
    }
}

/// The cost of taking a passage token for part of what `source` prints, if it
/// could be.
fn printed_by(source: &Token, passage: &Token) -> Option<f32> {
    let word = passage.kind == Kind::Word;
    let number = word && passage.key.starts_with(|c: char| c.is_ascii_digit());
    match source.kind {
        Kind::Reference => Some(match passage.kind {
            Kind::Mark => 0.05,
            // "Smith and Jones 2020", "A1"; ordinary words are not a citation.
            Kind::Word
                if number
                    || passage.key.starts_with(char::is_uppercase)
                    || ["and", "et", "al", "e", "g", "see", "de", "van", "von"]
                        .contains(&passage.key.as_str()) =>
            {
                0.05
            }
            _ => 0.6,
        }),
        Kind::Macro => Some(if number || passage.kind != Kind::Word {
            0.05
        } else {
            0.3
        }),
        Kind::Math => Some(0.4),
        _ => None,
    }
}

fn paired(source: &Token, passage: &Token) -> f32 {
    if source.same(passage) {
        return 0.0;
    }
    match (source.kind, passage.kind) {
        (Kind::Word, Kind::Word) if source.key.eq_ignore_ascii_case(&passage.key) => 0.3,
        (Kind::Word, Kind::Word) => 1.0,
        (Kind::Mark, Kind::Mark) => 0.7,
        (Kind::Math, Kind::Math) => 0.5,
        _ => f32::INFINITY,
    }
}

/// How a cell's cost was reached.
#[derive(Clone, Copy)]
enum Step {
    Start,
    Pair,
    /// The source has a token the passage doesn't.
    Skip,
    /// The passage has a token the source doesn't.
    Lose,
    /// The token is the last of those a citation or macro prints.
    Printed,
}

/// The likeliest reading of `passage` within `source`, whose first token has
/// index `offset`. It may start and end anywhere in the source.
pub(super) fn align(passage: &[Token], source: &[Token], offset: usize) -> Option<Match> {
    let (n, m) = (passage.len(), source.len());
    if n == 0 || m == 0 {
        return None;
    }
    let at = |i: usize, j: usize| i * (m + 1) + j;
    let size = (n + 1) * (m + 1);
    let mut costs = vec![f32::INFINITY; size];
    let mut steps = vec![Step::Start; size];
    // The cost when token `i` is printed by source token `j`, and whether the
    // token before it is too.
    let mut printed = vec![(f32::INFINITY, false); size];
    costs[..=m].fill(0.0);
    for i in 1..=n {
        let token = &passage[i - 1];
        for j in 1..=m {
            let from = &source[j - 1];
            if let Some(cost) = printed_by(from, token) {
                let (enter, stay) = (costs[at(i - 1, j - 1)], printed[at(i - 1, j)].0);
                printed[at(i, j)] = (enter.min(stay) + cost, stay < enter);
            }
            let choices = [
                (costs[at(i - 1, j - 1)] + paired(from, token), Step::Pair),
                (printed[at(i, j)].0, Step::Printed),
                (costs[at(i, j - 1)] + missing(from.kind), Step::Skip),
                (costs[at(i - 1, j)] + missing(token.kind) + 0.01, Step::Lose),
            ];
            let best = choices
                .into_iter()
                .min_by(|a, b| a.0.total_cmp(&b.0))
                .expect("four choices");
            (costs[at(i, j)], steps[at(i, j)]) = best;
        }
    }
    let end = (1..=m).min_by(|a, b| costs[at(n, *a)].total_cmp(&costs[at(n, *b)]))?;
    let mut fates = vec![Fate::Lost; n];
    let (mut i, mut j) = (n, end);
    while i > 0 {
        match steps[at(i, j)] {
            Step::Start => return None,
            Step::Pair => {
                (i, j) = (i - 1, j - 1);
                fates[i] = if source[j].same(&passage[i]) {
                    Fate::Same(offset + j)
                } else {
                    Fate::Near(offset + j)
                };
            }
            Step::Printed => loop {
                let stay = printed[at(i, j)].1;
                i -= 1;
                fates[i] = Fate::Inside(offset + j - 1);
                if !stay {
                    j -= 1;
                    break;
                }
            },
            Step::Lose => i -= 1,
            Step::Skip => j -= 1,
        }
    }
    let found = fates.iter().filter_map(|fate| fate.at());
    let (first, last) = (found.clone().min()?, found.max()?);
    Some(Match {
        fates,
        span: first..last + 1,
        cost: costs[at(n, end)],
    })
}

/// Where runs of words occur in the source.
pub(super) struct Index(HashMap<Vec<String>, Vec<usize>>);

fn words(tokens: &[Token]) -> Vec<(usize, &str)> {
    tokens
        .iter()
        .enumerate()
        .filter(|(_, token)| token.kind == Kind::Word)
        .map(|(at, token)| (at, token.key.as_str()))
        .collect()
}

fn gram(words: &[(usize, &str)]) -> Vec<String> {
    words.iter().map(|(_, word)| word.to_lowercase()).collect()
}

impl Index {
    pub fn new(source: &[Token]) -> Self {
        let mut places: HashMap<Vec<String>, Vec<usize>> = HashMap::new();
        for run in words(source).windows(GRAM) {
            places.entry(gram(run)).or_default().push(run[0].0);
        }
        Self(places)
    }

    /// Stretches of the source that share the most runs with `passage`.
    pub fn candidates(&self, passage: &[Token], length: usize) -> Vec<Range<usize>> {
        let mut starts = Vec::new();
        for run in words(passage).windows(GRAM) {
            let places = self.0.get(&gram(run)).map_or(&[][..], Vec::as_slice);
            if places.len() <= MAX_PLACES {
                starts.extend(places.iter().map(|at| *at as i64 - run[0].0 as i64));
            }
        }
        starts.sort_unstable();
        let slack = 12 + passage.len() as i64 / 3;
        let mut groups: Vec<(usize, i64, i64)> = Vec::new();
        for start in starts {
            match groups.last_mut() {
                Some((count, _, last)) if start - *last <= slack => {
                    *count += 1;
                    *last = start;
                }
                _ => groups.push((1, start, start)),
            }
        }
        groups.sort_by_key(|(count, first, _)| (std::cmp::Reverse(*count), *first));
        groups.truncate(MAX_CANDIDATES);
        groups
            .into_iter()
            .map(|(_, first, last)| {
                let from = (first - slack).max(0) as usize;
                let to = (last + passage.len() as i64 + slack).max(0) as usize;
                from.min(length)..to.min(length)
            })
            .collect()
    }
}
