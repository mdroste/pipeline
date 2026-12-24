//! An earlier draft of the paper, when the author gives one. It is the only
//! record of where wording came from: a paragraph that mostly stood there
//! already is said to, whatever its verdict, and one that was written over can
//! go back to what it was. A match is by wording, and the author decides.
use super::Passage;
use crate::pipeline::analyzers::prose::passages;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};

/// Shares of a paragraph's four-word runs in the earlier draft above which it
/// stood there already.
const STOOD: f64 = 0.6;
/// How alike two paragraphs' words are for the older to be offered in place of
/// the newer. Set on paragraphs that models rewrote: at this value nine in ten
/// found their original, and none another paragraph of the same paper.
const ALIKE: f64 = 0.45;
/// Fewer words say too little to tell paragraphs apart.
const MIN_WORDS: usize = 25;

pub(super) struct Earlier {
    paragraphs: Vec<(Passage, Weights)>,
    runs: HashSet<String>,
    /// How many of the draft's paragraphs have each word.
    spread: HashMap<String, usize>,
}

/// A text's words by how much each says about it, scaled to length one.
type Weights = HashMap<String, f64>;

#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq)]
pub(super) struct Before {
    /// Most of the paragraph's wording was there.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub stood: bool,
    /// The paragraph that became this one, when it reads differently.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub text: String,
    /// How alike the two are, to choose among several that match it.
    #[serde(skip)]
    alike: f64,
}

/// Leaves each older paragraph to the one that is most like it: it became one
/// paragraph, not every one on its subject.
pub(super) fn settle<'a>(found: impl Iterator<Item = &'a mut Before>) {
    let mut best: HashMap<String, &'a mut Before> = HashMap::new();
    for before in found.filter(|before| !before.text.is_empty()) {
        match best.get_mut(&before.text) {
            Some(kept) if kept.alike >= before.alike => *before = Before::default(),
            Some(kept) => {
                **kept = Before::default();
                *kept = before;
            }
            None => {
                best.insert(before.text.clone(), before);
            }
        }
    }
}

fn words(text: &str) -> Vec<String> {
    text.split(|c: char| !c.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .map(str::to_lowercase)
        .collect()
}

fn runs(words: &[String]) -> impl Iterator<Item = String> + '_ {
    words.windows(4).map(|run| run.join(" "))
}

/// The share of a paragraph's runs that `there` has.
fn share(words: &[String], there: &HashSet<String>) -> f64 {
    let own: Vec<_> = runs(words).collect();
    let found = own.iter().filter(|run| there.contains(*run)).count();
    found as f64 / own.len().max(1) as f64
}

impl Earlier {
    /// The draft `source`, beside the paper as it is `now`.
    pub fn read(source: &str, now: &[Passage]) -> Self {
        let passages = passages::read(source);
        let standing: HashSet<String> = now
            .iter()
            .flat_map(|passage| runs(&words(&passage.text)).collect::<Vec<_>>())
            .collect();
        let mut earlier = Self {
            paragraphs: Vec::new(),
            runs: HashSet::new(),
            spread: HashMap::new(),
        };
        for passage in &passages {
            let words = words(&passage.text);
            earlier.runs.extend(runs(&words));
            for word in words.into_iter().collect::<HashSet<_>>() {
                *earlier.spread.entry(word).or_default() += 1;
            }
        }
        earlier.paragraphs = passages
            .into_iter()
            // One that the paper still has wasn't written over.
            .filter(|passage| {
                passage.words() >= MIN_WORDS && share(&words(&passage.text), &standing) < STOOD
            })
            .map(|passage| {
                let weights = earlier.weights(&passage.text);
                (passage, weights)
            })
            .collect();
        earlier
    }

    /// Words that few paragraphs have weigh most, so shared terms of the
    /// subject don't make two paragraphs alike.
    fn weights(&self, text: &str) -> Weights {
        let mut weights = Weights::new();
        for word in words(text) {
            *weights.entry(word).or_default() += 1.0;
        }
        let total = self.spread.values().max().copied().unwrap_or(0) as f64 + 2.0;
        for (word, weight) in &mut weights {
            let spread = self.spread.get(word).copied().unwrap_or(0) as f64 + 1.0;
            *weight = (1.0 + weight.ln()) * (total / spread).ln();
        }
        let length = weights
            .values()
            .map(|weight| weight * weight)
            .sum::<f64>()
            .sqrt();
        if length > 0.0 {
            weights.values_mut().for_each(|weight| *weight /= length);
        }
        weights
    }

    pub fn of(&self, passage: &Passage) -> Before {
        let own = words(&passage.text);
        if own.len() < MIN_WORDS {
            return Before::default();
        }
        if share(&own, &self.runs) >= STOOD {
            return Before {
                stood: true,
                ..Default::default()
            };
        }
        let mine = self.weights(&passage.text);
        let alike = |theirs: &Weights| -> f64 {
            mine.iter()
                .filter_map(|(word, weight)| Some(weight * theirs.get(word)?))
                .sum()
        };
        let best = self
            .paragraphs
            .iter()
            .filter(|(other, _)| other.note == passage.note)
            .map(|(other, weights)| (alike(weights), other))
            .max_by(|(a, _), (b, _)| a.total_cmp(b));
        match best {
            Some((alike, other)) if alike >= ALIKE => Before {
                stood: false,
                text: other.text.clone(),
                alike,
            },
            _ => Before::default(),
        }
    }
}
