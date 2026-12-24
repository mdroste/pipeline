//! Per-refresh lookup. Multiple occurrences on one issue count as one match.
//! Include archived issues so a new observation can reactivate them.
//!
//! A finding's ID joins two reviews only when it describes the finding. Reviews
//! number many findings themselves (`confirmed-1`, `local-3`, `group-2-9`), and
//! each review starts again at one, so such an ID says nothing about another
//! review. Those findings are matched by title and section.
use super::{HashMap, ProjectIssueOccurrence};

#[derive(Default)]
pub(super) struct IssueIndex {
    source: HashMap<String, Option<usize>>,
    semantic: HashMap<String, Option<usize>>,
}

impl IssueIndex {
    pub(super) fn add(&mut self, item: &ProjectIssueOccurrence, index: usize) {
        self.insert(stable_source_key(item), semantic_key(item), index);
    }

    fn insert(&mut self, source: Option<String>, semantic: Option<String>, index: usize) {
        for (map, key) in [(&mut self.source, source), (&mut self.semantic, semantic)] {
            if let Some(key) = key {
                map.entry(key)
                    .and_modify(|prior| {
                        if *prior != Some(index) {
                            *prior = None;
                        }
                    })
                    .or_insert(Some(index));
            }
        }
    }

    /// Record the assignment before the next pending occurrence is examined.
    pub(super) fn assign(&mut self, item: &ProjectIssueOccurrence, next: usize) -> Option<usize> {
        let source = stable_source_key(item);
        let semantic = semantic_key(item);
        let existing = source
            .as_ref()
            .and_then(|key| self.source.get(key).copied().flatten())
            .or_else(|| {
                semantic
                    .as_ref()
                    .and_then(|key| self.semantic.get(key).copied().flatten())
            });
        self.insert(source, semantic, existing.unwrap_or(next));
        existing
    }
}

pub(super) fn normalize_identity(value: &str) -> String {
    let mut output = String::new();
    let mut spacing = false;
    for character in value.chars().flat_map(char::to_lowercase) {
        if character.is_alphanumeric() {
            if spacing && !output.is_empty() {
                output.push(' ');
            }
            output.push(character);
            spacing = false;
        } else {
            spacing = true;
        }
    }
    output
}

pub(super) fn semantic_key(occurrence: &ProjectIssueOccurrence) -> Option<String> {
    let title = normalize_identity(&occurrence.title);
    let section = normalize_identity(&occurrence.section);
    let words = title.split_whitespace().count();
    if title.len() < 8 || (section.is_empty() && words < 4) {
        return None;
    }
    Some(format!("{title}\0{section}"))
}

pub(super) fn stable_source_key(occurrence: &ProjectIssueOccurrence) -> Option<String> {
    source_key(occurrence, counter_id)
}

/// The key used before counters were recognized, for `separate`.
pub(super) fn earlier_source_key(occurrence: &ProjectIssueOccurrence) -> Option<String> {
    source_key(occurrence, generic_ordinal_id)
}

fn source_key(occurrence: &ProjectIssueOccurrence, counter: fn(&str) -> bool) -> Option<String> {
    let explicit = normalize_identity(&occurrence.source_key);
    // A producer's own key can be a rule number such as CWE-79, which names
    // the same rule in every review.
    let (issue_id, counter): (_, fn(&str) -> bool) = if explicit.is_empty() {
        (normalize_identity(&occurrence.issue_id), counter)
    } else {
        (explicit, generic_ordinal_id)
    };
    if issue_id.len() < 3 || issue_id.chars().all(is_digit) || counter(&issue_id) {
        return None;
    }
    Some(format!(
        "{}\0{}\0{}",
        normalize_identity(&occurrence.profile_id),
        normalize_identity(&occurrence.step_id),
        issue_id
    ))
}

/// Words that name a finding without describing it.
const COUNTED: [&str; 8] = [
    "issue", "finding", "item", "problem", "comment", "warning", "defect", "todo",
];

fn is_digit(character: char) -> bool {
    character.is_ascii_digit()
}

fn generic_ordinal_id(value: &str) -> bool {
    let mut words = value.split_whitespace();
    let Some(prefix) = words.next() else {
        return true;
    };
    COUNTED.contains(&prefix) && words.all(|word| word.chars().all(is_digit))
}

/// Whether a normalized ID only counts: a word followed by nothing but numbers
/// (`confirmed 1`, `group 2 9`), short codes (`f12`, `r3 f2`), or an ID that
/// ends by numbering a finding (`review issue 3`, `finding b`). One word such as
/// `endogeneity` is an identity.
fn counter_id(value: &str) -> bool {
    let words = value.split_whitespace().collect::<Vec<_>>();
    let numbered = words.len() > 1 && words[1..].iter().all(|word| number(word));
    let codes = words.iter().all(|word| number(word) || short_code(word));
    let ends_numbered = matches!(words[..], [.., name, last]
        if COUNTED.contains(&name) && (number(last) || (last.len() == 1 && last.is_ascii())));
    numbered || codes || ends_numbered || numbered_reference(&words) || generic_ordinal_id(value)
}

/// How reviews before this release named what the reference check found: by
/// place in the bibliography or in its list of limits.
fn numbered_reference(words: &[&str]) -> bool {
    match words {
        ["reference", place, _, ..] => number(place),
        ["references", "duplicate", first, second] => number(first) && number(second),
        ["references", "limitation", place] | ["references", "not", "checked", place] => {
            number(place)
        }
        _ => false,
    }
}

/// Digits, with any `x` that tells apart two equal numbers in one review.
fn number(word: &str) -> bool {
    let digits = word.trim_end_matches('x');
    !digits.is_empty() && digits.chars().all(is_digit)
}

/// Up to three letters and a number, such as `f12`, or `finding12`.
fn short_code(word: &str) -> bool {
    let code = word.trim_start_matches(|character: char| character.is_ascii_lowercase());
    let letters = &word[..word.len() - code.len()];
    number(code) && (letters.len() <= 3 || COUNTED.contains(&letters))
}

#[cfg(test)]
mod parity {
    use super::super::{empty_ledger, sync_ledger, tests::occurrence, ProjectIssue, Unscanned};
    use super::*;
    fn matching_issue_index(
        issues: &[ProjectIssue],
        occurrence: &ProjectIssueOccurrence,
    ) -> Option<usize> {
        if let Some(source_key) = stable_source_key(occurrence) {
            let matches = issues
                .iter()
                .enumerate()
                .filter(|(_, issue)| {
                    issue
                        .occurrences
                        .iter()
                        .filter_map(stable_source_key)
                        .any(|candidate| candidate == source_key)
                })
                .map(|(index, _)| index)
                .collect::<Vec<_>>();
            if matches.len() == 1 {
                return matches.first().copied();
            }
        }
        let key = semantic_key(occurrence)?;
        let matches = issues
            .iter()
            .enumerate()
            .filter(|(_, issue)| {
                issue
                    .occurrences
                    .iter()
                    .filter_map(semantic_key)
                    .any(|candidate| candidate == key)
            })
            .map(|(index, _)| index)
            .collect::<Vec<_>>();
        (matches.len() == 1).then(|| matches[0])
    }

    #[test]
    fn index_matches_distinct_issues_including_collisions() {
        let mut issues = Vec::new();
        let mut index = IssueIndex::default();
        for i in 0..350 {
            let mut item = occurrence(
                &format!("key-{i}"),
                "run",
                &format!("Missing result for group {}", i % 87),
                "paper",
                "document",
            );
            item.source_key = if i % 7 == 0 {
                "issue 1".into()
            } else {
                format!("item-key-{}", i % 111)
            };
            if i % 13 == 0 {
                item.title = "short".into();
            }
            if i % 11 == 0 {
                item.section.clear();
            }
            let expected = matching_issue_index(&issues, &item);
            assert_eq!(index.assign(&item, issues.len()), expected);
            if let Some(j) = expected {
                issues[j].occurrences.push(item);
            } else {
                let mut ledger = sync_ledger(
                    empty_ledger("p"),
                    "p",
                    vec![item],
                    vec![],
                    &Unscanned::default(),
                );
                issues.push(ledger.issues.remove(0));
            }
        }
    }

    #[test]
    fn a_counter_is_told_from_an_identity() {
        for id in [
            "confirmed-1",
            "local-3",
            "local-3x",
            "group-2-9",
            "group-2-9xx",
            "lead_4",
            "issue",
            "issue-1",
            "confirmed-1#2",
            "finding12",
            "F12",
            "R3-2",
            "R1-F3",
            "f12x",
            "review-issue-3",
            "group-2-finding-3",
            "finding-B",
            "reference-12-not_found",
            "reference-3-expression_of_concern",
            "references-duplicate-3-9",
            "references-limitation-1",
            "references-not-checked-2",
        ] {
            assert!(counter_id(&normalize_identity(id)), "{id}");
        }
        for id in [
            "endogeneity",
            "weak-instrument",
            "table-4-clusters",
            "2sls-weak-instrument",
            "low-r2",
            "covid19",
            "theory-issue",
            "group-2-attrition",
            "wage-p90-10-ratio",
            "methods-F2",
            "selection-issue",
            "reference-key-lee2019-not_found",
            "reference-key-12-not_found",
            "references-duplicate-key-lee2019-key-lee-2020",
            "references-limitation-no-bibliography",
        ] {
            assert!(!counter_id(&normalize_identity(id)), "{id}");
        }
    }
}
