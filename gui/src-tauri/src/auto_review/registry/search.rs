//! Deterministic lexical retrieval. Exclusion text is returned for judgment,
//! but never scored as positive evidence that a role is relevant.
use super::{cards, RoutingCard};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::LazyLock;

fn boundary(text: &str, index: usize) -> usize {
    let mut index = index.min(text.len());
    while !text.is_char_boundary(index) {
        index -= 1;
    }
    index
}

fn terms(text: &str) -> BTreeSet<String> {
    text.split(|c: char| !c.is_alphanumeric())
        .filter_map(|word| {
            let mut word = word.to_lowercase();
            if word.len() < 3
                || [
                    "the", "and", "for", "with", "from", "that", "this", "are", "when", "which",
                    "paper", "research", "review", "method", "methods", "general", "central",
                    "claims", "using", "used", "study", "analysis",
                ]
                .contains(&word.as_str())
            {
                return None;
            }
            if word.len() > 5 && word.ends_with('s') {
                word.pop();
            }
            Some(word)
        })
        .collect()
}

struct SearchEntry {
    terms: BTreeSet<String>,
    title: BTreeSet<String>,
}

pub(super) fn rank(
    queries: &[String],
    kind: &str,
    group: &str,
    limit: usize,
) -> Vec<&'static RoutingCard> {
    static INDEX: LazyLock<(Vec<SearchEntry>, BTreeMap<String, usize>)> = LazyLock::new(|| {
        let entries = cards()
            .iter()
            .map(|card| SearchEntry {
                terms: terms(&format!(
                    "{} {} {} {}",
                    card.id, card.label, card.group_label, card.description
                )),
                title: terms(&format!("{} {}", card.id, card.label)),
            })
            .collect::<Vec<_>>();
        let mut frequencies = BTreeMap::new();
        for entry in &entries {
            for term in &entry.terms {
                *frequencies.entry(term.clone()).or_insert(0) += 1;
            }
        }
        (entries, frequencies)
    });
    let query_terms = queries.iter().map(|q| terms(q)).collect::<Vec<_>>();
    let mut ranked = cards()
        .iter()
        .enumerate()
        .filter(|(_, card)| {
            (kind.is_empty() || card.kind == kind) && (group.is_empty() || card.group == group)
        })
        .map(|(index, card)| {
            let entry = &INDEX.0[index];
            let score = query_terms
                .iter()
                .map(|query| {
                    query
                        .intersection(&entry.terms)
                        .map(|term| {
                            let idf = ((cards().len() + 1) as f64 / (INDEX.1[term] + 1) as f64)
                                .ln()
                                + 1.0;
                            idf * if entry.title.contains(term) { 2.0 } else { 1.0 }
                        })
                        .sum::<f64>()
                        / (query.len().max(1) as f64).sqrt()
                })
                .fold(0.0, f64::max);
            (card, score)
        })
        .collect::<Vec<_>>();
    ranked.sort_by(|(a, sa), (b, sb)| sb.total_cmp(sa).then_with(|| a.id.cmp(b.id)));
    ranked
        .into_iter()
        .take(limit)
        .map(|(card, _)| card)
        .collect()
}

const FRONT_MATTER_BYTES: usize = 12_000;
const METHODS_PASSAGE_BYTES: usize = 6_000;

/// Words that mark a methods-like section heading, matched as whole words.
const METHODS_HEADING_WORDS: &[&str] = &[
    "method",
    "methods",
    "methodology",
    "empirical",
    "identification",
    "model",
    "models",
    "modeling",
    "modelling",
    "data",
    "experiment",
    "experiments",
    "experimental",
    "proof",
    "proofs",
    "estimation",
];

/// Strip a Markdown, decimal (`3.`, `4.2`) or roman (`IV.`) section marker
/// and report whether one was present.
fn strip_section_marker(line: &str) -> (bool, &str) {
    if let Some(rest) = line.strip_prefix('#') {
        return (true, rest.trim_start_matches('#').trim_start());
    }
    let marker_len = line
        .find(char::is_whitespace)
        .filter(|&end| end > 0)
        .unwrap_or(0);
    let marker = line[..marker_len].trim_end_matches('.');
    let decimal = !marker.is_empty()
        && marker.split('.').all(|part| {
            !part.is_empty() && part.len() <= 3 && part.bytes().all(|b| b.is_ascii_digit())
        });
    let roman = marker.len() <= 5
        && line[..marker_len].ends_with('.')
        && !marker.is_empty()
        && marker.bytes().all(|b| b"IVXLC".contains(&b));
    if decimal || roman {
        (true, line[marker_len..].trim_start())
    } else {
        (false, line)
    }
}

/// A short line that reads as a section heading and names a methods-like
/// topic. Hard-wrapped body sentences that merely mention data or a model
/// do not qualify.
pub(super) fn is_methods_heading(line: &str) -> bool {
    let line = line.trim();
    if line.is_empty() || line.len() > 80 {
        return false;
    }
    let (marked, title) = strip_section_marker(line);
    if !title.chars().next().is_some_and(char::is_uppercase)
        || title.ends_with([',', ';'])
        || (!marked && title.ends_with('.'))
    {
        return false;
    }
    let words = title
        .split(|c: char| !c.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .collect::<Vec<_>>();
    if !words
        .iter()
        .any(|word| METHODS_HEADING_WORDS.contains(&word.to_lowercase().as_str()))
    {
        return false;
    }
    if marked {
        return true;
    }
    // Unmarked headings are title case or all caps: every word longer than
    // a short connective starts with a capital letter.
    words
        .iter()
        .filter(|word| word.chars().count() > 3)
        .all(|word| word.chars().next().is_some_and(char::is_uppercase))
}

/// Front matter plus independent methods passages reduces bibliography and
/// long-introduction bias. The caller supplies its bounded document sample.
pub(super) fn document_queries(text: &str) -> Vec<String> {
    let mut queries = vec![text[..boundary(text, FRONT_MATTER_BYTES)].to_owned()];
    let mut offset = 0;
    // Passages start past the front matter and never overlap one another.
    let mut covered = FRONT_MATTER_BYTES;
    for line in text.split_inclusive('\n') {
        if offset >= covered && is_methods_heading(line) {
            let end = boundary(text, offset + METHODS_PASSAGE_BYTES);
            queries.push(text[offset..end].to_owned());
            covered = end;
            if queries.len() == 9 {
                break;
            }
        }
        offset += line.len();
    }
    // A compact stratified passage retains a route to late interdisciplinary
    // evidence even when the extractor did not recognize section headings.
    for fraction in [1, 2, 3] {
        let start = boundary(text, text.len() * fraction / 4);
        let end = boundary(text, start + 4_000);
        queries.push(text[start..end].to_owned());
    }
    queries
}
