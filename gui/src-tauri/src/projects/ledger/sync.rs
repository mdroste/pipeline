//! Brings a collection's issue list up to date with its reviews.
use super::scan::{bounded_text, issue_id, scan_project, Unscanned};
use super::{
    ledger_path, limits, load_ledger_from, matching, now, separate, ProjectIssue,
    ProjectIssueLedger, ProjectIssueOccurrence, LEDGER_SCHEMA_VERSION, MAX_WARNINGS,
    MAX_WARNING_BYTES,
};
use std::collections::{HashMap, HashSet};
use std::path::Path;

pub(super) fn derived_status(occurrences: &[ProjectIssueOccurrence]) -> String {
    let latest = occurrences.last();
    match latest.map(|occurrence| occurrence.annotation_status.as_str()) {
        Some("reject") => "dismissed".to_string(),
        Some("done") => "addressed".to_string(),
        _ if occurrences
            .iter()
            .take(occurrences.len().saturating_sub(1))
            .any(|occurrence| occurrence.annotation_status == "done") =>
        {
            "regressed".to_string()
        }
        _ => "open".to_string(),
    }
}

type SeenOrder = ((Option<chrono::DateTime<chrono::Utc>>, String), String);

/// Oldest review first, by the instant it was made.
pub(super) fn seen_order(occurrence: &ProjectIssueOccurrence) -> SeenOrder {
    (
        crate::runs::creation_order(&occurrence.observed_at),
        occurrence.key.clone(),
    )
}

pub(super) fn refresh_issue(issue: &mut ProjectIssue, changed: bool) {
    issue.occurrences.sort_by_cached_key(seen_order);
    if let Some(latest) = issue.occurrences.last() {
        issue.title = latest.title.clone();
        issue.severity = latest.severity.clone();
        issue.section = latest.section.clone();
    }
    if issue.decision_updated.is_empty() {
        issue.status = derived_status(&issue.occurrences);
    }
    if changed {
        issue.updated = now();
    }
}

pub(super) fn sync_ledger(
    mut ledger: ProjectIssueLedger,
    project_id: &str,
    occurrences: Vec<ProjectIssueOccurrence>,
    mut warnings: Vec<String>,
    unscanned: &Unscanned,
) -> ProjectIssueLedger {
    let mut available = occurrences
        .into_iter()
        .map(|occurrence| (occurrence.key.clone(), occurrence))
        .collect::<HashMap<_, _>>();
    let mut issues = Vec::new();
    for mut issue in ledger.issues.drain(..) {
        let previous = issue.occurrences.clone();
        let mut observed = false;
        issue.occurrences = previous
            .iter()
            .filter_map(|occurrence| match available.remove(&occurrence.key) {
                Some(fresh) => {
                    observed = true;
                    Some(fresh)
                }
                // A run that was not actually re-scanned keeps its last-known
                // occurrences: absence of evidence from an unread run is not a
                // re-scan result.
                None if unscanned.runs.contains(&occurrence.run_id) => Some(occurrence.clone()),
                None => None,
            })
            .collect();
        // A report in Trash can still be restored, so its finding stays active.
        let restorable = issue
            .occurrences
            .iter()
            .any(|occurrence| unscanned.trashed.contains(&occurrence.run_id));
        if issue.occurrences.is_empty() {
            // Every occurrence run is gone (purged or removed from the
            // project). Retain the last-known history instead of silently
            // dropping the user's status, decision, and note.
            issue.occurrences = previous.clone();
        }
        let archived = !observed && !restorable;
        let changed = issue.occurrences != previous || issue.archived != archived;
        issue.archived = archived;
        refresh_issue(&mut issue, changed);
        issues.push(issue);
    }

    let mut pending = available.into_values().collect::<Vec<_>>();
    pending.sort_by_cached_key(seen_order);
    let mut used = issues
        .iter()
        .map(|issue| issue.id.clone())
        .collect::<HashSet<_>>();
    let mut matches = matching::IssueIndex::default();
    if !pending.is_empty() {
        for (index, issue) in issues.iter().enumerate() {
            for item in &issue.occurrences {
                matches.add(item, index);
            }
        }
    }
    for occurrence in pending {
        let existing = matches.assign(&occurrence, issues.len());
        if let Some(index) = existing {
            let issue = &mut issues[index];
            if issue.status == "addressed"
                && !issue.decision_updated.is_empty()
                && reopens(issue, &occurrence)
            {
                issue.status = "regressed".into();
            }
            issues[index].occurrences.push(occurrence);
            // A fresh observation reactivates an archived issue.
            issues[index].archived = false;
            refresh_issue(&mut issues[index], true);
            continue;
        }
        let id = issue_id(project_id, &occurrence.key, &used);
        used.insert(id.clone());
        let created = occurrence.observed_at.clone();
        let mut issue = ProjectIssue {
            id,
            title: occurrence.title.clone(),
            severity: occurrence.severity.clone(),
            section: occurrence.section.clone(),
            status: "open".to_string(),
            note: String::new(),
            created: created.clone(),
            updated: created,
            decision_updated: String::new(),
            archived: false,
            occurrences: vec![occurrence],
        };
        refresh_issue(&mut issue, false);
        issues.push(issue);
    }
    drop(matches);
    limits::fit_within_limits(&mut issues, &mut warnings);
    issues.sort_by_cached_key(|issue| {
        (
            std::cmp::Reverse(
                issue
                    .occurrences
                    .last()
                    .map(|occurrence| crate::runs::creation_order(&occurrence.observed_at)),
            ),
            issue.title.clone(),
        )
    });
    ledger.project_id = project_id.to_string();
    ledger.schema_version = LEDGER_SCHEMA_VERSION;
    ledger.updated = now();
    ledger.issues = issues;
    ledger.warnings = warnings;
    ledger
}

/// Only a genuinely later review of other document content can reopen a
/// completed revision. Importing an old report, re-reading the same run, or
/// re-running a review of the same document cannot. Without a known hash on
/// either side, the time rule alone decides.
fn reopens(issue: &ProjectIssue, occurrence: &ProjectIssueOccurrence) -> bool {
    let later = chrono::DateTime::parse_from_rfc3339(&occurrence.observed_at)
        .ok()
        .zip(chrono::DateTime::parse_from_rfc3339(&issue.decision_updated).ok())
        .is_some_and(|(review, decision)| review > decision);
    let same_document = !occurrence.document_hash.is_empty()
        && issue
            .occurrences
            .iter()
            .any(|seen| seen.document_hash == occurrence.document_hash);
    later && !same_document
}

pub(super) fn push_warning(warnings: &mut Vec<String>, warning: String) {
    if warnings.len() < MAX_WARNINGS {
        warnings.push(bounded_text(&warning, MAX_WARNING_BYTES));
    }
}

pub(super) fn sync_project_issue_ledger_in(
    projects_dir: &Path,
    project_id: &str,
) -> Result<ProjectIssueLedger, String> {
    let snapshot = super::super::load_project_from(projects_dir, project_id)?;
    let (occurrences, warnings, unscanned) = scan_project(&snapshot);
    let _lock = super::super::lock_projects(projects_dir)?;
    let current = super::super::load_project_from(projects_dir, project_id)?;
    if current.run_ids != snapshot.run_ids {
        return Err(
            "Project runs changed while the issue ledger was refreshing; retry.".to_string(),
        );
    }
    let current = load_ledger_from(projects_dir, project_id)?;
    let mut separated = current.clone();
    let split = separate::separate_counted_findings(&mut separated, separate::finished_at);
    let ledger = sync_ledger(separated, project_id, occurrences, warnings, &unscanned);
    // Opening project home refreshes every linked collection; only a real
    // change is worth a rewrite and fsync.
    if !ledger_changed(projects_dir, &current, &ledger) {
        return Ok(current);
    }
    separate::save(projects_dir, &ledger, split)?;
    Ok(ledger)
}

fn ledger_changed(
    projects_dir: &Path,
    current: &ProjectIssueLedger,
    next: &ProjectIssueLedger,
) -> bool {
    current.schema_version != next.schema_version
        || current.counters_separated != next.counters_separated
        || current.issues != next.issues
        || current.warnings != next.warnings
        || !ledger_path(projects_dir, &next.project_id).is_ok_and(|path| path.exists())
}
