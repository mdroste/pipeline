//! Per-refresh lookup. Multiple occurrences on one issue count as one match.
//! Include archived issues so a new observation can reactivate them.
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

fn normalize_identity(value: &str) -> String {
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

fn semantic_key(occurrence: &ProjectIssueOccurrence) -> Option<String> {
    let title = normalize_identity(&occurrence.title);
    let section = normalize_identity(&occurrence.section);
    let words = title.split_whitespace().count();
    if title.len() < 8 || (section.is_empty() && words < 4) {
        return None;
    }
    Some(format!("{title}\0{section}"))
}

fn stable_source_key(occurrence: &ProjectIssueOccurrence) -> Option<String> {
    let explicit = normalize_identity(&occurrence.source_key);
    let issue_id = if explicit.is_empty() {
        normalize_identity(&occurrence.issue_id)
    } else {
        explicit
    };
    if issue_id.len() < 3
        || issue_id.chars().all(|character| character.is_ascii_digit())
        || generic_ordinal_id(&issue_id)
    {
        return None;
    }
    Some(format!(
        "{}\0{}\0{}",
        normalize_identity(&occurrence.profile_id),
        normalize_identity(&occurrence.step_id),
        issue_id
    ))
}

fn generic_ordinal_id(value: &str) -> bool {
    let mut words = value.split_whitespace();
    let Some(prefix) = words.next() else {
        return true;
    };
    matches!(
        prefix,
        "issue" | "finding" | "item" | "problem" | "comment" | "warning" | "defect" | "todo"
    ) && words.all(|word| word.chars().all(|character| character.is_ascii_digit()))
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
}
