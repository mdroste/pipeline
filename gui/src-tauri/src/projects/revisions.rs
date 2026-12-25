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
mod tests;
