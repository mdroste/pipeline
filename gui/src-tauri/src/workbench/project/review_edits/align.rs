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

/// What comes before the number of a cross-reference.
pub(super) const NAMES: [&str; 12] = [
    "figure",
    "figures",
    "fig",
    "table",
    "tables",
    "section",
    "sections",
    "equation",
    "equations",
    "eq",
    "appendix",
    "footnote",
];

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

/// One token as part of a word or number: a point or a sign counts only before
/// a digit.
fn spelled(tokens: &[Token], at: usize) -> String {
    let number = |at: usize| {
        tokens
            .get(at)
            .is_some_and(|token| token.key.starts_with(|c: char| c.is_ascii_digit()))
    };
    match tokens[at].kind {
        Kind::Word => tokens[at].key.to_lowercase(),
        // `$-$2` has its sign in a formula.
        Kind::Mark | Kind::Math
            if number(at + 1) && matches!(tokens[at].key.as_str(), "." | "-") =>
        {
            tokens[at].key.clone()
        }
        _ => String::new(),
    }
}

/// The numbers in `text`, as runs of digits.
fn numbers(text: &str) -> Vec<&str> {
    text.split(|c: char| !c.is_ascii_digit())
        .filter(|run| !run.is_empty())
        .collect()
}

/// Whether `source` can't stand for the `printed` tokens: a formula with other
/// numbers, a citation of another year, or words that neither a citation nor
/// the command itself has.
fn prints_otherwise(source: &Token, printed: &[Token]) -> bool {
    let text: String = printed
        .iter()
        .map(|token| format!("{} ", token.key))
        .collect();
    if source.kind == Kind::Math {
        return numbers(&text).concat() != numbers(&source.key).concat();
    }
    let key = source.key.to_lowercase();
    let ordinary = |token: &Token| {
        let word = token.key.to_lowercase();
        token.kind == Kind::Word
            && printed_by(source, token).is_none_or(|cost| cost > 0.1)
            && !key.contains(&word)
            && !NAMES.contains(&word.as_str())
    };
    let years = |text: &str| -> Vec<String> {
        let year = |run: &&str| run.len() == 4 && (run.starts_with("19") || run.starts_with("20"));
        numbers(text)
            .into_iter()
            .filter(year)
            .map(str::to_string)
            .collect()
    };
    let (said, cited) = (years(&text), years(&source.key));
    printed.iter().any(ordinary)
        || (source.kind == Kind::Reference
            && !said.is_empty()
            && !cited.is_empty()
            && !said.iter().any(|year| cited.contains(year)))
}

impl Match {
    /// The words and numbers of `passage` that the source has otherwise, or
    /// None when the two say the same. A word that reading the document split
    /// or joined is the same word. The number a macro prints can't be told, so
    /// it is no difference. One inside a formula or a citation adds no word, nor
    /// does a sentence that starts earlier or goes on in the source.
    pub fn differing(&self, passage: &[Token], source: &[Token]) -> Option<Vec<String>> {
        let mut differs = false;
        let near = |fate: Option<&Fate>| match fate {
            Some(Fate::Near(at)) => Some(&source[*at]),
            _ => None,
        };
        // "schools" for "Schools", or a comma for the stop.
        let mut unlike = near(self.fates.first())
            .is_some_and(|first| first.key.eq_ignore_ascii_case(&passage[0].key))
            || near(self.fates.last()).is_some_and(|last| last.kind == Kind::Mark);
        let mut words = Vec::new();
        // What each side has between two places where they agree.
        let (mut here, mut there) = (Vec::new(), String::new());
        let mut next = self.span.start;
        let mut note = false;
        let mut settle = |here: &mut Vec<String>, there: &mut String, note: &mut bool| {
            let said = here.concat();
            // A note's number printed in the text: "in the region.6 Yet".
            let number = *note
                && there.is_empty()
                && said.len() < 4
                && said.bytes().all(|b| b.is_ascii_digit());
            *note = false;
            if said != *there && !number {
                differs = true;
                words.append(here);
            }
            here.clear();
            there.clear();
        };
        let mut index = 0;
        while index < passage.len() {
            let fate = self.fates[index];
            let Some(at) = fate.at() else {
                here.push(spelled(passage, index));
                index += 1;
                continue;
            };
            for skipped in next..at {
                there.push_str(&spelled(source, skipped));
                note |= source[skipped].kind == Kind::Note;
            }
            next = at + 1;
            let mut end = index + 1;
            match fate {
                Fate::Near(_) if source[at].kind != Kind::Math => {
                    here.push(spelled(passage, index));
                    there.push_str(&spelled(source, at));
                }
                Fate::Same(_) => settle(&mut here, &mut there, &mut note),
                _ => {
                    settle(&mut here, &mut there, &mut note);
                    while self.fates.get(end) == Some(&Fate::Inside(at)) {
                        end += 1;
                    }
                    unlike |= prints_otherwise(&source[at], &passage[index..end]);
                }
            }
            index = end;
        }
        settle(&mut here, &mut there, &mut note);
        (differs || unlike).then_some(words)
    }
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
            let mut choices = [
                (costs[at(i - 1, j - 1)] + paired(from, token), Step::Pair),
                (printed[at(i, j)].0, Step::Printed),
                (costs[at(i, j - 1)] + missing(from.kind), Step::Skip),
                (costs[at(i - 1, j)] + missing(token.kind) + 0.01, Step::Lose),
            ];
            if !from.same(token) {
                // A passage starts with its first word, and not with a new one
                // after it.
                choices.swap(0, 2);
            }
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
