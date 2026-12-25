//! Each Workspace project document has one Revision list: a review collection
//! marked with its `RevisionListKey`. Reviews of project-folder files that are
//! not linked to a saved document share one list, named after the project.
//! Tracking finds the list by its key and appends newly finished reviews. It
//! never adopts, extends or edits a collection the researcher made, and a
//! review stays in the first of the project's lists that tracked it. The ids
//! of reviews later moved to Trash stay in the list, so Trash, automatic
//! retention and restore never reset or duplicate decisions. Never remove them
//! from runs/ when a review is trashed.
//!
//! Upgrade rule: lists made by Track findings in 1.8.1, or by automatic
//! grouping before lists were keyed, carry no key. When a document has no list
//! yet, an unmarked collection is adopted if it has their shape (no
//! description, name ending in " findings"), at least one review and at least
//! half of its remaining reviews belong to this document, and every remaining
//! review belongs to the project. Reviews missing from history are ignored.
//! If several qualify, the earliest becomes the list. The others' reviews,
//! decisions and notes are copied into it, and they stay as ordinary
//! collections. A new list is created only when every collection file is
//! readable, because an unreadable file might be the document's list.
//! Overview and Reviews can open concurrently, so all of this runs under the
//! project lock.

use super::{
    create_locked, ledger, list_projects_from, lock_projects, projects_dir,
    validate_revision_list_key, validate_text, write_project_to, Project, RevisionListKey,
    MAX_PROJECT_RUNS,
};
use std::collections::HashSet;
use std::fs;
use std::path::Path;

const MAX_PROJECT_REVIEWS: usize = 20_000;
const UNREADABLE: &str = "Some saved reviews could not be read. Retry before adding new findings.";

#[tauri::command]
pub async fn track_project_reviews(
    name: String,
    run_ids: Vec<String>,
    workspace_id: String,
    document_id: Option<String>,
    project_run_ids: Option<Vec<String>>,
) -> Result<Vec<Project>, String> {
    tokio::task::spawn_blocking(move || {
        if run_ids.len() > MAX_PROJECT_RUNS {
            return Err("Too many reviews for one revision list".into());
        }
        let key = RevisionListKey {
            workspace_id,
            document_id: document_id.unwrap_or_default(),
        };
        validate_revision_list_key(&key)?;
        let project_run_ids = project_run_ids.unwrap_or_default();
        if project_run_ids.len() > MAX_PROJECT_REVIEWS {
            return Err("Too many reviews in this project".into());
        }
        let mut project = HashSet::new();
        for id in project_run_ids {
            crate::runs::validate_run_id(&id)?;
            project.insert(id);
        }
        let mut finished = Vec::new();
        for id in run_ids {
            crate::runs::validate_run_id(&id)?;
            project.insert(id.clone());
            // A review moved to Trash since the list was read is skipped.
            if crate::runs::load_manifest(&id)
                .is_ok_and(|manifest| matches!(manifest.status.as_str(), "done" | "degraded"))
            {
                finished.push(id);
            }
        }
        let runs = crate::runs::runs_dir().ok();
        // Unknown means present, so an unreadable store never widens adoption.
        let live = |id: &str| {
            runs.as_ref()
                .is_none_or(|dir| fs::symlink_metadata(dir.join(id)).is_ok())
        };
        let scope = Scope {
            group: finished,
            project,
            live: &live,
        };
        Ok(track_in(&projects_dir()?, &key, &name, scope)?
            .into_iter()
            .collect())
    })
    .await
    .map_err(|e| format!("Could not track project reviews: {e}"))?
}

struct Scope<'a> {
    /// This document's finished reviews.
    group: Vec<String>,
    /// Every review of the project, whatever its document or status.
    project: HashSet<String>,
    /// Whether a review is still in history (not in Trash or purged).
    live: &'a dyn Fn(&str) -> bool,
}

fn track_in(
    dir: &Path,
    key: &RevisionListKey,
    name: &str,
    scope: Scope,
) -> Result<Option<Project>, String> {
    let _lock = lock_projects(dir)?;
    let listed = list_projects_from(dir)?;
    let mut ids = scope.group.clone();
    ids.sort();
    ids.dedup();
    let claimed = listed
        .projects
        .iter()
        .filter(|p| {
            p.revision_list
                .as_ref()
                .is_some_and(|other| other.workspace_id == key.workspace_id && other != key)
        })
        .flat_map(|p| p.run_ids.iter())
        .collect::<HashSet<_>>();
    let owned = listed
        .projects
        .iter()
        .filter(|p| p.revision_list.as_ref() == Some(key))
        .min_by(|a, b| a.created.cmp(&b.created).then_with(|| a.id.cmp(&b.id)))
        .cloned();
    let mut list = match owned {
        Some(list) => list,
        None if !listed.warnings.is_empty() => return Err(UNREADABLE.into()),
        None => match adopt(dir, key, name, &ids, &scope, &listed.projects)? {
            Some(list) => list,
            None => {
                let fresh = ids
                    .into_iter()
                    .filter(|id| !claimed.contains(id))
                    .collect::<Vec<_>>();
                if fresh.is_empty() {
                    return Ok(None);
                }
                let (name, description) = validate_text(name, "")?;
                let list = create_locked(dir, name, description, fresh, Some(key.clone()))?;
                return Ok(Some(list));
            }
        },
    };
    let present = list.run_ids.iter().cloned().collect::<HashSet<_>>();
    let missing = ids
        .into_iter()
        .filter(|id| !present.contains(id) && !claimed.contains(id))
        .collect::<Vec<_>>();
    if !missing.is_empty() {
        if list.run_ids.len() + missing.len() > MAX_PROJECT_RUNS {
            return Err("This revision list has reached its review limit".into());
        }
        list.run_ids.extend(missing);
        list.updated = chrono::Local::now().to_rfc3339();
        write_project_to(dir, &list)?;
    }
    Ok(Some(list))
}

/// Adopts the unmarked lists earlier releases made for this document.
fn adopt(
    dir: &Path,
    key: &RevisionListKey,
    name: &str,
    ids: &[String],
    scope: &Scope,
    projects: &[Project],
) -> Result<Option<Project>, String> {
    let group = ids.iter().map(String::as_str).collect::<HashSet<_>>();
    let mut candidates = projects
        .iter()
        .filter(|p| earlier_list(p, &group, scope))
        .collect::<Vec<_>>();
    candidates.sort_by(|a, b| a.created.cmp(&b.created).then_with(|| a.id.cmp(&b.id)));
    let Some((first, rest)) = candidates.split_first() else {
        return Ok(None);
    };
    let mut list = (*first).clone();
    for other in rest {
        for id in &other.run_ids {
            if !list.run_ids.contains(id) {
                list.run_ids.push(id.clone());
            }
        }
    }
    if list.run_ids.len() > MAX_PROJECT_RUNS {
        return Err("This revision list has reached its review limit".into());
    }
    let sources = rest.iter().map(|p| p.id.clone()).collect::<Vec<_>>();
    ledger::absorb_ledgers(dir, &list.id, &sources)?;
    if key.document_id.is_empty() {
        list.name = validate_text(name, "")?.0;
    }
    list.revision_list = Some(key.clone());
    list.updated = chrono::Local::now().to_rfc3339();
    write_project_to(dir, &list)?;
    Ok(Some(list))
}

fn earlier_list(project: &Project, group: &HashSet<&str>, scope: &Scope) -> bool {
    let shaped = project.revision_list.is_none()
        && project.description.is_empty()
        && (project.name.ends_with(" findings") || project.name == "findings");
    if !shaped {
        return false;
    }
    let remaining = project
        .run_ids
        .iter()
        .map(String::as_str)
        .filter(|id| group.contains(id) || (scope.live)(id))
        .collect::<Vec<_>>();
    let inside = remaining.iter().filter(|id| group.contains(*id)).count();
    inside > 0
        && inside * 2 >= remaining.len()
        && remaining.iter().all(|id| scope.project.contains(*id))
}

#[cfg(test)]
mod tests {
    use super::super::{
        create_project_in, delete_project_in, load_project_from, set_project_run_in,
        ProjectIssueLedger,
    };
    use super::*;

    fn key(document: &str) -> RevisionListKey {
        RevisionListKey {
            workspace_id: "ws".into(),
            document_id: document.into(),
        }
    }

    fn track(
        dir: &Path,
        document: &str,
        group: &[&str],
        gone: &[&str],
    ) -> Result<Option<Project>, String> {
        let live = |id: &str| !gone.contains(&id);
        let group = group.iter().map(|id| id.to_string()).collect::<Vec<_>>();
        let scope = Scope {
            project: group.iter().cloned().collect(),
            group,
            live: &live,
        };
        track_in(dir, &key(document), "Draft findings", scope)
    }

    fn collections(dir: &Path) -> Vec<Project> {
        list_projects_from(dir).unwrap().projects
    }

    fn write_ledger(dir: &Path, id: &str, issues: serde_json::Value) {
        fs::create_dir_all(dir.join("ledgers")).unwrap();
        let ledger = serde_json::json!({
            "schema_version": 2, "project_id": id, "updated": "2026-08-01T00:00:00Z",
            "issues": issues,
        });
        fs::write(
            ledger::ledger_path(dir, id).unwrap(),
            serde_json::to_vec(&ledger).unwrap(),
        )
        .unwrap();
    }

    fn read_ledger(dir: &Path, id: &str) -> ProjectIssueLedger {
        serde_json::from_slice(&fs::read(ledger::ledger_path(dir, id).unwrap()).unwrap()).unwrap()
    }

    fn decided(id: &str, key: &str, run: &str, status: &str, note: &str) -> serde_json::Value {
        serde_json::json!({
            "id": id, "title": "Missing proof", "severity": "high", "section": "Theory",
            "status": status, "note": note, "created": "2026-08-01T00:00:00Z",
            "updated": "2026-08-02T00:00:00Z", "decision_updated": "2026-08-02T00:00:00Z",
            "occurrences": [{
                "key": key, "run_id": run, "issue_id": "f1", "observed_at": "2026-08-01T00:00:00Z",
                "profile_id": "p", "profile_name": "P", "input_name": "paper.pdf",
                "input_mode": "document", "input_interpretation": "document",
                "step_id": "s", "step_label": "S", "title": "Missing proof", "severity": "high",
                "section": "Theory", "body": "Details"
            }],
        })
    }

    #[test]
    fn trashed_reports_keep_the_same_list_and_its_decisions() {
        let root = tempfile::tempdir().unwrap();
        let dir = root.path();
        let list = track(dir, "paper", &["a", "b"], &[]).unwrap().unwrap();
        assert_eq!(list.revision_list, Some(key("paper")));
        write_ledger(
            dir,
            &list.id,
            serde_json::json!([decided("issue-1", "occ-1", "a", "addressed", "Done")]),
        );
        let before = read_ledger(dir, &list.id);
        // Report a moved to Trash, then a new review c finished.
        let next = track(dir, "paper", &["b", "c"], &["a"]).unwrap().unwrap();
        assert_eq!(next.id, list.id);
        assert_eq!(next.run_ids, ["a", "b", "c"]);
        assert_eq!(collections(dir).len(), 1);
        assert_eq!(read_ledger(dir, &list.id), before);
        // Restoring a changes nothing and creates no second list.
        let restored = track(dir, "paper", &["a", "b", "c"], &[]).unwrap().unwrap();
        assert_eq!(restored, next);
        assert_eq!(collections(dir).len(), 1);
    }

    #[test]
    fn retention_after_a_finished_review_leaves_the_list_unchanged() {
        let root = tempfile::tempdir().unwrap();
        let dir = root.path();
        let list = track(dir, "", &["a", "b", "c"], &[]).unwrap().unwrap();
        // Review d finishes; history limits then move a and b to Trash.
        let next = track(dir, "", &["c", "d"], &["a", "b"]).unwrap().unwrap();
        assert_eq!(next.id, list.id);
        assert_eq!(next.run_ids, ["a", "b", "c", "d"]);
        assert_eq!(collections(dir).len(), 1);
    }

    #[test]
    fn collections_the_researcher_made_are_never_adopted_or_extended() {
        let root = tempfile::tempdir().unwrap();
        let dir = root.path();
        let curated = create_project_in(dir, "Submitted version", "").unwrap();
        set_project_run_in(dir, &curated.id, "a", true, false).unwrap();
        let described = create_project_in(dir, "Referee findings", "For the editor").unwrap();
        set_project_run_in(dir, &described.id, "a", true, false).unwrap();
        let mixed = create_project_in(dir, "Paper findings", "").unwrap();
        for id in ["a", "deck"] {
            set_project_run_in(dir, &mixed.id, id, true, false).unwrap();
        }
        let before = collections(dir);
        let list = track(dir, "paper", &["a", "b"], &[]).unwrap().unwrap();
        assert_eq!(list.run_ids, ["a", "b"]);
        for collection in before {
            assert_eq!(load_project_from(dir, &collection.id).unwrap(), collection);
        }
        // Another project's list is never used either.
        let other = RevisionListKey {
            workspace_id: "other".into(),
            document_id: "paper".into(),
        };
        let live = |_: &str| true;
        let scope = Scope {
            group: vec!["a".into()],
            project: HashSet::from(["a".to_string()]),
            live: &live,
        };
        let separate = track_in(dir, &other, "Draft findings", scope)
            .unwrap()
            .unwrap();
        assert_ne!(separate.id, list.id);
    }

    #[test]
    fn earlier_lists_are_adopted_once_and_duplicates_merged() {
        let root = tempfile::tempdir().unwrap();
        let dir = root.path();
        // Track findings made the first list; a reset after a report went to
        // Trash made the second, where the researcher kept working.
        let first = create_project_in(dir, "Paper findings", "").unwrap();
        let second = create_project_in(dir, "Paper findings", "").unwrap();
        for (id, run) in [(&first.id, "a"), (&first.id, "b"), (&second.id, "b")] {
            set_project_run_in(dir, id, run, true, false).unwrap();
        }
        set_project_run_in(dir, &second.id, "c", true, false).unwrap();
        write_ledger(
            dir,
            &first.id,
            serde_json::json!([decided("issue-1", "occ-1", "b", "dismissed", "Earlier")]),
        );
        let mut newer = decided("issue-2", "occ-1", "b", "addressed", "Later");
        newer["decision_updated"] = "2026-08-09T00:00:00Z".into();
        write_ledger(dir, &second.id, serde_json::json!([newer]));
        let untouched = load_project_from(dir, &second.id).unwrap();
        let second_ledger = read_ledger(dir, &second.id);

        let list = track(dir, "paper", &["b", "c", "d"], &["a"])
            .unwrap()
            .unwrap();
        assert_eq!(list.id, first.id);
        assert_eq!(list.revision_list, Some(key("paper")));
        assert_eq!(list.name, "Paper findings");
        assert_eq!(list.run_ids, ["a", "b", "c", "d"]);
        let issue = &read_ledger(dir, &first.id).issues[0];
        assert_eq!(issue.status, "addressed");
        assert_eq!(issue.note, "Earlier\n\nLater");
        assert_eq!(load_project_from(dir, &second.id).unwrap(), untouched);
        assert_eq!(read_ledger(dir, &second.id), second_ledger);
        // Later tracking finds the list by its key; nothing is adopted again.
        let again = track(dir, "paper", &["b", "c", "d", "e"], &["a"])
            .unwrap()
            .unwrap();
        assert_eq!(again.id, first.id);
        assert_eq!(collections(dir).len(), 2);
    }

    #[test]
    fn a_folder_list_is_named_after_the_project_and_keeps_a_later_linked_review() {
        let root = tempfile::tempdir().unwrap();
        let dir = root.path();
        let legacy = create_project_in(dir, "main.pdf findings", "").unwrap();
        set_project_run_in(dir, &legacy.id, "a", true, false).unwrap();
        let live = |_: &str| true;
        let scope = Scope {
            group: vec!["a".into()],
            project: HashSet::from(["a".to_string()]),
            live: &live,
        };
        let folder = track_in(dir, &key(""), "Minimum wage findings", scope)
            .unwrap()
            .unwrap();
        assert_eq!(folder.id, legacy.id);
        assert_eq!(folder.name, "Minimum wage findings");
        // Review a is later linked to a saved paper: it stays in the folder
        // list, and the paper's list starts with its own reviews only.
        assert_eq!(track(dir, "paper", &["a"], &[]).unwrap(), None);
        let paper = track(dir, "paper", &["a", "e"], &[]).unwrap().unwrap();
        assert_eq!(paper.run_ids, ["e"]);
        assert_eq!(load_project_from(dir, &folder.id).unwrap().run_ids, ["a"]);
    }

    #[test]
    fn an_unreadable_collection_blocks_only_a_new_list() {
        let root = tempfile::tempdir().unwrap();
        let dir = root.path();
        let list = track(dir, "paper", &["a"], &[]).unwrap().unwrap();
        fs::write(dir.join("broken.json"), b"not-json").unwrap();
        let next = track(dir, "paper", &["a", "b"], &[]).unwrap().unwrap();
        assert_eq!(
            (next.id, next.run_ids),
            (list.id, vec!["a".into(), "b".into()])
        );
        assert_eq!(track(dir, "deck", &["c"], &[]).unwrap_err(), UNREADABLE);
    }

    #[test]
    fn a_revision_list_cannot_be_trashed_or_edited_by_hand() {
        let root = tempfile::tempdir().unwrap();
        let dir = root.path();
        let list = track(dir, "paper", &["a"], &[]).unwrap().unwrap();
        assert!(delete_project_in(dir, &list.id).is_err());
        assert!(set_project_run_in(dir, &list.id, "b", true, false).is_err());
        assert!(set_project_run_in(dir, &list.id, "a", false, false).is_err());
        assert_eq!(load_project_from(dir, &list.id).unwrap(), list);
    }
}
