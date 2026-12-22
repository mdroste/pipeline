//! Leads: places an editor looks at first. Repeated text, sentences with two
//! or more signs of model-written prose, and signs the document uses more than
//! published papers do. Each is a mechanical match that an editor then judges.
use super::repeats::{all, words};
use super::signs;
use super::text::{Document, Sentence};
use super::{Lead, Part, Place, PARTS};
use std::collections::{BTreeMap, HashMap, HashSet};

/// The most leads one editor has to answer, and how many can be repetition.
const MAX_PER_PART: usize = 24;
const MAX_REPEATS: usize = 10;
const REPETITION: &str = "Repetition";
const MAX_PLACES: usize = 6;
const MAX_QUOTE_CHARS: usize = 320;
/// Fewer uses than this are not a habit, whatever their rate.
const HABIT: usize = 5;

fn quote(text: &str) -> String {
    if text.chars().count() <= MAX_QUOTE_CHARS {
        return text.to_string();
    }
    let cut: String = text.chars().take(MAX_QUOTE_CHARS).collect();
    let end = cut.rfind(' ').unwrap_or(cut.len());
    format!("{}…", &cut[..end])
}

fn place(sentence: &Sentence) -> Place {
    Place {
        page: sentence.page,
        quote: quote(&sentence.text),
    }
}

struct Gather<'a> {
    parts: &'a [Part],
    /// Leads by part, the most useful kinds first.
    found: BTreeMap<usize, Vec<Lead>>,
}

impl Gather<'_> {
    fn part_of(&self, offset: usize) -> usize {
        self.parts
            .iter()
            .position(|part| {
                part.ranges
                    .iter()
                    .any(|range| (range.start..range.end).contains(&offset))
            })
            .unwrap_or(0)
    }

    /// The first and last part that `places` fall in.
    fn span(&self, places: &[&Sentence]) -> (usize, usize) {
        let parts = places.iter().map(|place| self.part_of(place.start));
        (parts.clone().min().unwrap_or(0), parts.max().unwrap_or(0))
    }

    fn add(&mut self, part: usize, kind: &str, note: String, places: &[&Sentence]) {
        let row = self.found.entry(part).or_default();
        let repeats = row.iter().filter(|lead| lead.kind == REPETITION).count();
        if places.is_empty()
            || row.len() >= MAX_PER_PART
            || (kind == REPETITION && repeats >= MAX_REPEATS)
        {
            return;
        }
        row.push(Lead {
            id: String::new(),
            part: self
                .parts
                .get(part)
                .map_or(PARTS[0], |part| part.part.as_str())
                .into(),
            kind: kind.into(),
            note,
            places: places
                .iter()
                .take(MAX_PLACES)
                .map(|sentence| place(sentence))
                .collect(),
        });
    }

    /// One lead for each part that has some of `matches`.
    fn split(&mut self, kind: &str, note: &str, matches: &[&Sentence]) {
        let mut by_part: BTreeMap<usize, Vec<&Sentence>> = BTreeMap::new();
        for sentence in matches {
            by_part
                .entry(self.part_of(sentence.start))
                .or_default()
                .push(sentence);
        }
        for (part, places) in by_part {
            let more = places.len().saturating_sub(MAX_PLACES);
            let note = if more > 0 {
                format!("{note} {more} more like these are not listed.")
            } else {
                note.to_string()
            };
            self.add(part, kind, note, &places);
        }
    }
}

/// Pairs of long sentences that share most of their three-word runs without
/// being the same sentence.
fn near_repeats<'a>(sentences: &[&'a Sentence]) -> Vec<(&'a Sentence, &'a Sentence)> {
    const MIN_WORDS: usize = 12;
    const SHARED: f64 = 0.6;
    /// Three-word runs this common say nothing about a pair.
    const COMMON: usize = 24;
    let runs: Vec<HashSet<String>> = sentences
        .iter()
        .map(|sentence| {
            let words = words(&sentence.text);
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
            let same = words(&sentences[first].text) == words(&sentences[second].text);
            (ratio >= SHARED && !same).then_some((first, second, ratio))
        })
        .collect();
    pairs.sort_by(|a, b| {
        b.2.total_cmp(&a.2)
            .then_with(|| (a.0, a.1).cmp(&(b.0, b.1)))
    });
    // One pair for each sentence, so a family of variants is one lead or two.
    let mut used = HashSet::new();
    pairs
        .into_iter()
        .filter(|(first, second, _)| used.insert(*first) && used.insert(*second))
        .map(|(first, second, _)| (sentences[first], sentences[second]))
        .collect()
}

/// Sentences that start a "First, ... Second, ..." run.
fn enumerations<'a>(sentences: &[&'a Sentence]) -> Vec<&'a Sentence> {
    let opens = |sentence: &Sentence, word: &str| {
        words(&sentence.text)
            .first()
            .is_some_and(|first| first == word)
    };
    sentences
        .iter()
        .enumerate()
        .filter(|(index, sentence)| {
            opens(sentence, "first")
                && sentences[index + 1..]
                    .iter()
                    .take(8)
                    .any(|next| opens(next, "second"))
        })
        .map(|(_, sentence)| *sentence)
        .collect()
}

/// Signs the document uses more than nearly every published paper does.
fn habits(gather: &mut Gather, prose: &[&Sentence]) {
    let words: usize = prose
        .iter()
        .map(|sentence| sentence.text.split_whitespace().count())
        .sum();
    let found: Vec<Vec<usize>> = prose
        .iter()
        .map(|sentence| signs::find(&sentence.text))
        .collect();
    for (index, sign) in signs::SIGNS.iter().enumerate() {
        let matches: Vec<&Sentence> = prose
            .iter()
            .zip(&found)
            .filter(|(_, found)| found.contains(&index))
            .map(|(sentence, _)| *sentence)
            .collect();
        let rate = 1_000.0 * matches.len() as f64 / words.max(1) as f64;
        let (median, high) = sign.published;
        if matches.len() < HABIT || rate <= high {
            continue;
        }
        let note = format!(
            "The document has {} in {} sentences, {rate:.1} for every 1,000 words. Published papers have about {median:.1}, and few have more than {high:.1}.",
            sign.name,
            matches.len()
        );
        gather.split("Habit", &note, &matches);
    }
}

/// Sentences with two or more signs, those with the most first.
fn marked(document: &Document) -> Vec<(&Sentence, Vec<usize>)> {
    let mut found: Vec<_> = document
        .sentences
        .iter()
        .map(|sentence| (sentence, signs::find(&sentence.text)))
        .filter(|(_, signs)| signs.len() > 1)
        .collect();
    found.sort_by_key(|(_, signs)| std::cmp::Reverse(signs.len()));
    found
}

pub(super) fn gather(document: &Document, parts: &[Part]) -> Vec<Lead> {
    let prose: Vec<&Sentence> = document.prose().collect();
    let mut gather = Gather {
        parts,
        found: BTreeMap::new(),
    };
    // Repetition goes whole to one editor: the opening's when the claim is
    // stated there, since that statement is the one to keep.
    let mut copied = Vec::new();
    for repeat in all(prose.iter().copied()) {
        let (part, last) = gather.span(&repeat.places);
        // An appendix restates propositions, so its copies are one lead.
        if (part, last) == (1, 2) {
            copied.push(repeat.places[0]);
            continue;
        }
        let times = repeat.places.len();
        let note = if repeat.following > 0 {
            format!(
                "This sentence and the {} after it appear {times} times word for word.",
                repeat.following
            )
        } else {
            format!("This sentence appears {times} times word for word.")
        };
        gather.add(part, REPETITION, note, &repeat.places);
    }
    if !copied.is_empty() {
        let note = format!(
            "The back matter repeats {} from the body word for word. These are the body's copies. Restated propositions are fine.",
            if copied.len() == 1 { "a passage".into() } else { format!("{} passages", copied.len()) }
        );
        gather.add(1, REPETITION, note, &copied);
    }
    for (first, second) in near_repeats(&prose)
        .into_iter()
        .filter(|(first, second)| gather.span(&[*first, *second]) != (1, 2))
        .take(6)
        .collect::<Vec<_>>()
    {
        let (part, _) = gather.span(&[first, second]);
        gather.add(
            part,
            REPETITION,
            "These two sentences say nearly the same thing.".into(),
            &[first, second],
        );
    }
    habits(&mut gather, &prose);
    let runs = enumerations(&prose);
    if runs.len() > 1 {
        gather.split(
            "Habit",
            &format!(
                "The document builds {} passages as First, Second, Third. These start one.",
                runs.len()
            ),
            &runs,
        );
    }
    // Notes are meant to stand alone. Only a run of three or more is a lead.
    for repeat in all(document.sentences.iter().filter(|sentence| sentence.note))
        .into_iter()
        .filter(|repeat| repeat.places.len() > 2)
        .take(3)
    {
        let part = gather.part_of(repeat.places[0].start);
        let note = format!(
            "{} exhibit notes share this sentence. Self-contained notes may need it.",
            repeat.places.len()
        );
        gather.add(part, REPETITION, note, &repeat.places);
    }
    for (sentence, found) in marked(document) {
        let names: Vec<_> = found
            .iter()
            .map(|index| signs::SIGNS[*index].name)
            .collect();
        let part = gather.part_of(sentence.start);
        gather.add(
            part,
            "Marked sentence",
            format!("It has {}.", names.join(", and ")),
            &[sentence],
        );
    }
    gather
        .found
        .into_values()
        .flatten()
        .enumerate()
        .map(|(index, lead)| Lead {
            id: format!("L{}", index + 1),
            ..lead
        })
        .collect()
}
