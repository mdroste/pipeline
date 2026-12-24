//! Separates findings that earlier releases joined only because two reviews
//! gave them the same number.
//!
//! Until `matching` recognized counters such as `confirmed-1`, a new finding
//! joined whichever earlier finding carried the same number, took over its
//! title and inherited its decision. This splits such an entry by title, once
//! for each ledger, before its first refresh.
//!
//! The decision and note stay with the finding that was on screen when the
//! decision was made. The others become undecided findings of their own. When
//! two findings could have been on screen, both stay under the decision and
//! only the rest leave.
//!
//! Combining two findings by hand leaves no record on the entry, so an entry is
//! split only when the earlier matching alone explains every observation in it.
//! An entry is also left alone when its note belongs to no known decision, or
//! when its times can't be read. Its status never changes: whether "regressed"
//! came from an unrelated finding or from the researcher can't be told.
//!
//! The list as it was before the split stays beside it, in
//! `projects/ledgers/<id>.before-split.json`, and moves and goes with it.
//! `counters_separated` on the ledger then keeps a later merge by hand from
//! being split. An older release drops that field when it saves the ledger, and
//! the entries it mixed are separated the next time.

use super::matching::{earlier_source_key, normalize_identity, semantic_key, stable_source_key};
use super::{
    ensure_ledger_dir, issue_id, ledger_path, now, refresh_issue, save_beside, saved_ledger,
    write_ledger_to, ProjectIssue, ProjectIssueLedger, ProjectIssueOccurrence, MERGED_NOTE,
};
use chrono::{DateTime, FixedOffset};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

type Moment = DateTime<FixedOffset>;

/// How much later than its decision an entry is stamped in one save.
const ONE_SAVE: chrono::Duration = chrono::Duration::seconds(5);

/// `finished` says when a review's findings appeared, if that is still known.
/// Returns whether anything was split.
pub(super) fn separate_counted_findings(
    ledger: &mut ProjectIssueLedger,
    finished: impl Fn(&str) -> Option<Moment>,
) -> bool {
    if ledger.counters_separated {
        return false;
    }
    ledger.counters_separated = true;
    let mut used = ledger
        .issues
        .iter()
        .map(|issue| issue.id.clone())
        .collect::<HashSet<_>>();
    let mut separated = Vec::new();
    for issue in &mut ledger.issues {
        for occurrences in split(issue, &finished) {
            let id = issue_id(&ledger.project_id, &occurrences[0].key, &used);
            used.insert(id.clone());
            let created = occurrences[0].observed_at.clone();
            let mut other = ProjectIssue {
                id,
                title: String::new(),
                severity: String::new(),
                section: String::new(),
                status: String::new(),
                note: String::new(),
                created: created.clone(),
                updated: created,
                decision_updated: String::new(),
                archived: issue.archived,
                occurrences,
            };
            refresh_issue(&mut other, false);
            separated.push(other);
        }
    }
    let split = !separated.is_empty();
    ledger.issues.extend(separated);
    split
}

/// The ledger as it was before the last split.
pub(in crate::projects) fn before_split_path(
    projects_dir: &Path,
    project_id: &str,
) -> Result<PathBuf, String> {
    let name = format!("{project_id}.before-split.json");
    Ok(ledger_path(projects_dir, project_id)?.with_file_name(name))
}

/// Saves a ledger that this module may just have split. The saved one is
/// copied first, so a split that went wrong can be looked up and undone.
pub(super) fn save(
    projects_dir: &Path,
    ledger: &ProjectIssueLedger,
    split: bool,
) -> Result<(), String> {
    if split {
        if let Some(bytes) = saved_ledger(projects_dir, &ledger.project_id)? {
            let copy = before_split_path(projects_dir, &ledger.project_id)?;
            save_beside(&ensure_ledger_dir(projects_dir)?, &copy, &bytes)?;
        }
    }
    write_ledger_to(projects_dir, ledger)
}

/// When this review finished, for `separate_counted_findings`.
pub(super) fn finished_at(run_id: &str) -> Option<Moment> {
    let manifest = crate::runs::load_manifest(run_id).ok()?;
    let seconds = i64::try_from(manifest.duration_secs).ok()?;
    parse(&manifest.created)?.checked_add_signed(chrono::Duration::try_seconds(seconds)?)
}

fn parse(value: &str) -> Option<Moment> {
    DateTime::parse_from_rfc3339(value).ok()
}

/// Reduces `issue` to what its decision can have been about and returns the
/// observations of each other finding. Changes nothing when in doubt.
fn split(
    issue: &mut ProjectIssue,
    finished: &impl Fn(&str) -> Option<Moment>,
) -> Vec<Vec<ProjectIssueOccurrence>> {
    let decided = !issue.decision_updated.is_empty();
    if issue.occurrences.len() < 2
        || issue.note.contains(MERGED_NOTE)
        || (!decided && !issue.note.is_empty())
    {
        return Vec::new();
    }
    let mut occurrences = issue.occurrences.clone();
    occurrences.sort_by_cached_key(super::seen_order);
    let groups = groups(&occurrences);
    if groups.iter().all(|group| *group == groups[0]) || !joined_automatically(&occurrences) {
        return Vec::new();
    }
    let kept = if decided {
        decided_about(issue, &occurrences, &groups, finished)
    } else {
        groups.last().copied().into_iter().collect()
    };
    if kept.is_empty() || groups.iter().all(|group| kept.contains(group)) {
        return Vec::new();
    }
    let mut others = Vec::<(usize, Vec<ProjectIssueOccurrence>)>::new();
    issue.occurrences.clear();
    for (occurrence, group) in occurrences.into_iter().zip(groups) {
        if kept.contains(&group) {
            issue.occurrences.push(occurrence);
        } else if let Some((_, other)) = others.iter_mut().find(|(other, _)| *other == group) {
            other.push(occurrence);
        } else {
            others.push((group, vec![occurrence]));
        }
    }
    issue.updated = now();
    refresh_issue(issue, true);
    others.into_iter().map(|(_, other)| other).collect()
}

/// The finding a decision was about: the newest one on screen when it was
/// made. That is the newest from a review that had finished, unless the list
/// had not been refreshed since. A later `updated` allows for that but doesn't
/// show it, because an upgrade or a review leaving the project moves it too, so
/// both findings are returned then. Empty when the times can't be read.
fn decided_about(
    issue: &ProjectIssue,
    occurrences: &[ProjectIssueOccurrence],
    groups: &[usize],
    finished: &impl Fn(&str) -> Option<Moment>,
) -> HashSet<usize> {
    let seen = occurrences
        .iter()
        .map(|occurrence| finished(&occurrence.run_id).or_else(|| parse(&occurrence.observed_at)))
        .collect::<Option<Vec<_>>>();
    let (Some(decision), Some(seen)) = (parse(&issue.decision_updated), seen) else {
        return HashSet::new();
    };
    let earlier = (0..occurrences.len())
        .filter(|index| seen[*index] <= decision)
        .collect::<Vec<_>>();
    let Some(&newest) = earlier.last() else {
        return HashSet::new();
    };
    let before = earlier
        .iter()
        .rev()
        .find(|index| occurrences[**index].run_id != occurrences[newest].run_id);
    let changed = parse(&issue.updated)
        .is_none_or(|updated| updated.signed_duration_since(decision) > ONE_SAVE);
    let Some(&before) = before.filter(|_| changed) else {
        return HashSet::from([groups[newest]]);
    };
    HashSet::from([groups[before], groups[newest]])
}

/// Labels the observations of one finding alike: the same title in any section,
/// or the same descriptive ID.
fn groups(occurrences: &[ProjectIssueOccurrence]) -> Vec<usize> {
    let mut labels = Vec::<usize>::with_capacity(occurrences.len());
    let mut known = HashMap::<String, usize>::new();
    for (index, occurrence) in occurrences.iter().enumerate() {
        let title = format!("title\0{}", normalize_identity(&occurrence.title));
        let id = stable_source_key(occurrence).map(|key| format!("id\0{key}"));
        let keys = std::iter::once(title).chain(id).collect::<Vec<_>>();
        let mut label = index;
        for key in &keys {
            let Some(found) = known.get(key).copied() else {
                continue;
            };
            if label != index && label != found {
                // This observation shows that two labels are one finding.
                for item in labels.iter_mut().chain(known.values_mut()) {
                    if *item == found {
                        *item = label;
                    }
                }
            } else {
                label = found;
            }
        }
        labels.push(label);
        for key in keys {
            known.insert(key, label);
        }
    }
    labels
}

/// Whether each observation, in order, would have joined an earlier one by the
/// matching used when the entry was made. Two findings combined by hand fail
/// this, because the second of them once started an entry of its own.
fn joined_automatically(occurrences: &[ProjectIssueOccurrence]) -> bool {
    let mut known = HashSet::new();
    occurrences.iter().enumerate().all(|(index, occurrence)| {
        let source = earlier_source_key(occurrence).map(|key| format!("id\0{key}"));
        let title = semantic_key(occurrence).map(|key| format!("title\0{key}"));
        let keys = source.into_iter().chain(title).collect::<Vec<_>>();
        let joins = index == 0 || keys.iter().any(|key| known.contains(key));
        known.extend(keys);
        joins
    })
}

#[cfg(test)]
#[path = "separate_tests.rs"]
mod tests;
