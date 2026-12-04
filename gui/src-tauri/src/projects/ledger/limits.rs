//! Keeps a refreshed ledger within the limits its validator enforces, so a
//! long-lived project drops its oldest history instead of failing to refresh.

use super::{push_warning, refresh_issue, ProjectIssue};
use super::{MAX_LEDGER_ISSUES, MAX_LEDGER_OCCURRENCES};
use std::collections::HashSet;

fn occurrence_count(issues: &[ProjectIssue]) -> usize {
    issues.iter().map(|issue| issue.occurrences.len()).sum()
}

fn over_limits(issues: &[ProjectIssue]) -> bool {
    issues.len() > MAX_LEDGER_ISSUES || occurrence_count(issues) > MAX_LEDGER_OCCURRENCES
}

fn last_seen(issue: &ProjectIssue) -> &str {
    issue
        .occurrences
        .last()
        .map_or("", |occurrence| occurrence.observed_at.as_str())
}

/// `issues` must list existing issues before the ones this refresh created,
/// in creation order, so that new issues past the limit are the ones left out.
pub(super) fn fit_within_limits(issues: &mut Vec<ProjectIssue>, warnings: &mut Vec<String>) {
    if !over_limits(issues) {
        return;
    }
    // 1. Archived issues the user never decided on or annotated, oldest first.
    let mut disposable = issues
        .iter()
        .filter(|issue| {
            issue.archived && issue.decision_updated.is_empty() && issue.note.is_empty()
        })
        .map(|issue| (last_seen(issue).to_string(), issue.id.clone()))
        .collect::<Vec<_>>();
    disposable.sort();
    let mut issue_total = issues.len();
    let mut occurrence_total = occurrence_count(issues);
    let mut dropped = HashSet::new();
    for (_, id) in disposable {
        if issue_total <= MAX_LEDGER_ISSUES && occurrence_total <= MAX_LEDGER_OCCURRENCES {
            break;
        }
        if let Some(issue) = issues.iter().find(|issue| issue.id == id) {
            issue_total -= 1;
            occurrence_total -= issue.occurrences.len();
            dropped.insert(id);
        }
    }
    if !dropped.is_empty() {
        issues.retain(|issue| !dropped.contains(&issue.id));
        push_warning(
            warnings,
            format!(
                "Removed {} old archived issues without a decision or note to keep the ledger within its limits.",
                dropped.len()
            ),
        );
    }
    // 2. Stop adding new issues at the cap.
    if issues.len() > MAX_LEDGER_ISSUES {
        let skipped = issues.len() - MAX_LEDGER_ISSUES;
        issues.truncate(MAX_LEDGER_ISSUES);
        push_warning(
            warnings,
            format!(
                "{skipped} issues were not added because the ledger holds at most {MAX_LEDGER_ISSUES} issues."
            ),
        );
    }
    // 3. Drop the oldest occurrences, keeping each issue's latest one. Every
    // issue keeps one, and the issue cap is below the occurrence cap, so this
    // always fits.
    let excess = occurrence_count(issues).saturating_sub(MAX_LEDGER_OCCURRENCES);
    if excess == 0 {
        return;
    }
    let mut older = issues
        .iter()
        .flat_map(|issue| {
            let keep = issue.occurrences.len().saturating_sub(1);
            issue.occurrences[..keep]
                .iter()
                .map(|occurrence| (occurrence.observed_at.clone(), occurrence.key.clone()))
        })
        .collect::<Vec<_>>();
    older.sort();
    let removed = older
        .into_iter()
        .take(excess)
        .map(|(_, key)| key)
        .collect::<HashSet<_>>();
    for issue in issues.iter_mut() {
        let before = issue.occurrences.len();
        issue
            .occurrences
            .retain(|occurrence| !removed.contains(&occurrence.key));
        if issue.occurrences.len() != before {
            refresh_issue(issue, false);
        }
    }
    push_warning(
        warnings,
        format!(
            "Removed the {} oldest issue occurrences because the ledger holds at most {MAX_LEDGER_OCCURRENCES}.",
            removed.len()
        ),
    );
}
