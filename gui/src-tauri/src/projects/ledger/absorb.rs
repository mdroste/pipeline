//! Copies decisions and notes from duplicate revision lists into the list a
//! project document adopts (see projects/revisions.rs). Earlier releases could
//! leave several collections for one document, each holding decisions the
//! researcher made. The duplicates' own files are never changed.
//!
//! An issue that shares an occurrence with one in the adopted ledger is the
//! same finding: the newer explicit decision wins and different notes are
//! combined. Other issues are carried over only when they hold a decision or
//! a note; the next refresh rebuilds everything else from the runs. Findings
//! that a list joined by number are separated before they are compared.

use super::{
    issue_id, limits, load_ledger_from, now, refresh_issue, separate, ProjectIssue,
    ProjectIssueLedger, MAX_NOTE_BYTES,
};
use std::collections::HashSet;
use std::path::Path;

pub(in crate::projects) fn absorb_ledgers(
    projects_dir: &Path,
    target_id: &str,
    source_ids: &[String],
) -> Result<(), String> {
    if source_ids.is_empty() {
        return Ok(());
    }
    let load = |id: &str| -> Result<(ProjectIssueLedger, bool), String> {
        let mut ledger = load_ledger_from(projects_dir, id)?;
        let split = separate::separate_counted_findings(&mut ledger, separate::finished_at);
        Ok((ledger, split))
    };
    let (mut target, split) = load(target_id)?;
    let mut changed = false;
    for source_id in source_ids {
        let (source, _) = load(source_id)?;
        for issue in source.issues {
            changed |= absorb_issue(&mut target, issue);
        }
    }
    if changed {
        limits::fit_within_limits(&mut target.issues, &mut target.warnings);
        target.updated = now();
        separate::save(projects_dir, &target, split)?;
    }
    Ok(())
}

fn absorb_issue(target: &mut ProjectIssueLedger, mut issue: ProjectIssue) -> bool {
    let known = target
        .issues
        .iter()
        .flat_map(|existing| existing.occurrences.iter().map(|o| o.key.clone()))
        .collect::<HashSet<_>>();
    let shared = issue
        .occurrences
        .iter()
        .find(|occurrence| known.contains(&occurrence.key))
        .map(|occurrence| occurrence.key.clone());
    let Some(shared) = shared else {
        if issue.decision_updated.is_empty() && issue.note.is_empty() {
            return false;
        }
        let used = target
            .issues
            .iter()
            .map(|existing| existing.id.clone())
            .collect::<HashSet<_>>();
        if used.contains(&issue.id) {
            let first = issue.occurrences.first().map(|o| o.key.clone());
            issue.id = issue_id(&target.project_id, &first.unwrap_or_default(), &used);
        }
        target.issues.push(issue);
        return true;
    };
    let Some(existing) = target
        .issues
        .iter_mut()
        .find(|existing| existing.occurrences.iter().any(|o| o.key == shared))
    else {
        return false;
    };
    let mut changed = false;
    if newer_decision(&issue, existing) {
        existing.status = issue.status.clone();
        existing.decision_updated = issue.decision_updated.clone();
        changed = true;
    }
    let note = issue.note.trim();
    if !note.is_empty() && !existing.note.contains(note) {
        let combined = if existing.note.is_empty() {
            note.to_string()
        } else {
            format!("{}\n\n{note}", existing.note)
        };
        if combined.len() <= MAX_NOTE_BYTES {
            existing.note = combined;
            changed = true;
        }
    }
    let fresh = issue
        .occurrences
        .into_iter()
        .filter(|occurrence| !known.contains(&occurrence.key))
        .collect::<Vec<_>>();
    if !fresh.is_empty() {
        existing.occurrences.extend(fresh);
        changed = true;
    }
    if changed {
        refresh_issue(existing, true);
    }
    changed
}

fn newer_decision(candidate: &ProjectIssue, current: &ProjectIssue) -> bool {
    if candidate.decision_updated.is_empty() {
        return false;
    }
    if current.decision_updated.is_empty() {
        return true;
    }
    let parse = |value: &str| chrono::DateTime::parse_from_rfc3339(value).ok();
    parse(&candidate.decision_updated)
        .zip(parse(&current.decision_updated))
        .is_some_and(|(candidate, current)| candidate > current)
}

#[cfg(test)]
mod tests {
    use super::super::tests::occurrence;
    use super::super::{empty_ledger, sync_ledger, write_ledger_to, Unscanned};
    use super::*;

    fn ledger_with(id: &str, keys: &[(&str, &str, &str)]) -> ProjectIssueLedger {
        let occurrences = keys
            .iter()
            .map(|(key, run, title)| {
                let mut item = occurrence(key, run, title, "Theory", "document");
                item.issue_id = format!("finding-{key}");
                item
            })
            .collect();
        sync_ledger(
            empty_ledger(id),
            id,
            occurrences,
            Vec::new(),
            &Unscanned::default(),
        )
    }

    #[test]
    fn duplicate_lists_contribute_newer_decisions_and_notes_once() {
        let root = tempfile::tempdir().unwrap();
        let dir = root.path();
        let mut kept = ledger_with(
            "kept",
            &[
                ("occ-shared", "run_b", "Missing proof"),
                ("occ-old", "run_a", "Unclear sample"),
            ],
        );
        let proof = kept
            .issues
            .iter()
            .position(|issue| issue.title == "Missing proof")
            .unwrap();
        kept.issues[proof].status = "dismissed".into();
        kept.issues[proof].decision_updated = "2026-08-06T00:00:00Z".into();
        kept.issues[proof].note = "Earlier note".into();
        write_ledger_to(dir, &kept).unwrap();

        let mut later = ledger_with(
            "later",
            &[
                ("occ-shared", "run_b", "Missing proof"),
                ("occ-new", "run_c", "Robustness table"),
                ("occ-plain", "run_c", "Typo in abstract"),
            ],
        );
        for issue in &mut later.issues {
            match issue.title.as_str() {
                "Missing proof" => {
                    issue.status = "addressed".into();
                    issue.decision_updated = "2026-08-09T00:00:00Z".into();
                    issue.note = "Fixed in section 3".into();
                }
                "Robustness table" => issue.note = "Ask coauthor".into(),
                _ => {}
            }
        }
        write_ledger_to(dir, &later).unwrap();

        absorb_ledgers(dir, "kept", &["later".into()]).unwrap();
        let merged = load_ledger_from(dir, "kept").unwrap();
        let proof = merged
            .issues
            .iter()
            .find(|issue| issue.title == "Missing proof")
            .unwrap();
        assert_eq!(proof.status, "addressed");
        assert_eq!(proof.note, "Earlier note\n\nFixed in section 3");
        assert_eq!(proof.occurrences.len(), 1);
        assert!(merged
            .issues
            .iter()
            .any(|issue| issue.title == "Robustness table" && issue.note == "Ask coauthor"));
        assert!(!merged
            .issues
            .iter()
            .any(|issue| issue.title == "Typo in abstract"));
        assert_eq!(load_ledger_from(dir, "later").unwrap(), later);

        // Adopting again changes nothing.
        absorb_ledgers(dir, "kept", &["later".into()]).unwrap();
        assert_eq!(load_ledger_from(dir, "kept").unwrap(), merged);
    }
}
