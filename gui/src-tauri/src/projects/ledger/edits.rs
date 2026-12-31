//! A researcher's changes to one issue, and merging several into one.
use super::sync::{derived_status, refresh_issue};
use super::{
    load_ledger_from, now, separate, valid_status, write_ledger_to, ProjectIssue,
    ProjectIssueLedger, MAX_NOTE_BYTES, MERGED_NOTE,
};
use std::collections::HashSet;
use std::path::Path;

pub(super) fn update_project_issue_in(
    dir: &Path,
    project_id: &str,
    issue_id: &str,
    status: String,
    note: String,
    expected_updated: Option<String>,
) -> Result<ProjectIssueLedger, String> {
    let _lock = super::super::lock_projects(dir)?;
    let _ = super::super::load_project_from(dir, project_id)?;
    if note.len() > MAX_NOTE_BYTES {
        return Err(format!(
            "Project issue note cannot exceed {MAX_NOTE_BYTES} bytes"
        ));
    }
    let mut ledger = load_ledger_from(dir, project_id)?;
    let issue = ledger
        .issues
        .iter_mut()
        .find(|issue| issue.id == issue_id)
        .ok_or("Project issue no longer exists")?;
    ensure_unchanged(issue, expected_updated.as_deref())?;
    issue.note = note.trim().to_string();
    if status == "automatic" {
        issue.decision_updated.clear();
        issue.status = derived_status(&issue.occurrences);
    } else if valid_status(&status) {
        issue.status = status;
        issue.decision_updated = now();
    } else {
        return Err("Invalid project issue status".to_string());
    }
    issue.updated = now();
    ledger.updated = issue.updated.clone();
    write_ledger_to(dir, &ledger)?;
    Ok(ledger)
}

/// A caller that read the issue passes its `updated` token, so a decision or
/// note saved elsewhere since then is never overwritten.
fn ensure_unchanged(issue: &ProjectIssue, expected_updated: Option<&str>) -> Result<(), String> {
    if expected_updated.is_some_and(|previous| previous != issue.updated) {
        return Err(
            "This finding changed elsewhere. Reload the findings before editing it again.".into(),
        );
    }
    Ok(())
}

pub(super) fn merge_project_issues_in(
    dir: &Path,
    project_id: &str,
    source_issue_id: &str,
    target_issue_id: &str,
    [expected_source, expected_target]: [Option<String>; 2],
) -> Result<ProjectIssueLedger, String> {
    if source_issue_id == target_issue_id {
        return Err("Choose two different project issues to combine".to_string());
    }
    let _lock = super::super::lock_projects(dir)?;
    let _ = super::super::load_project_from(dir, project_id)?;
    let mut ledger = load_ledger_from(dir, project_id)?;
    // First, so the next refresh cannot take this merge for a mixed entry.
    let split = separate::separate_counted_findings(&mut ledger, separate::finished_at);
    let source_index = ledger
        .issues
        .iter()
        .position(|issue| issue.id == source_issue_id)
        .ok_or("Source project issue no longer exists")?;
    let source = ledger.issues.remove(source_index);
    ensure_unchanged(&source, expected_source.as_deref())?;
    let target = ledger
        .issues
        .iter_mut()
        .find(|issue| issue.id == target_issue_id)
        .ok_or("Target project issue no longer exists")?;
    ensure_unchanged(target, expected_target.as_deref())?;
    let mut keys = target
        .occurrences
        .iter()
        .map(|occurrence| occurrence.key.clone())
        .collect::<HashSet<_>>();
    target.occurrences.extend(
        source
            .occurrences
            .into_iter()
            .filter(|occurrence| keys.insert(occurrence.key.clone())),
    );
    if target.note.is_empty() {
        target.note = source.note;
    } else if !source.note.is_empty() && target.note != source.note {
        let combined = format!("{}\n\n{MERGED_NOTE}{}", target.note, source.note);
        if combined.len() > MAX_NOTE_BYTES {
            return Err(format!(
                "The combined note exceeds {MAX_NOTE_BYTES} bytes. Shorten the notes before combining these findings."
            ));
        }
        target.note = combined;
    }
    if target.decision_updated.is_empty() && !source.decision_updated.is_empty() {
        target.status = source.status;
        target.decision_updated = source.decision_updated;
    }
    refresh_issue(target, true);
    ledger.updated = now();
    separate::save(dir, &ledger, split)?;
    Ok(ledger)
}
