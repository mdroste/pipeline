//! Writing progress: the paper's word count on each day a reading saw it,
//! kept with the map's other memories in `{store}/project-map/{id}.json`.
//! Every reading of the map records today's count, so history begins when a
//! project is first read and needs no Git history. Days are local calendar
//! days, as the researcher counts them.

use super::inspect::{keep, kept, kept_turn};
use super::ProjectMapView;
use crate::workbench::store::{Store, WorkbenchError, WorkbenchResult};
use serde::Serialize;
use std::collections::BTreeMap;

/// Days of counts kept for one project.
const KEPT_DAYS: usize = 400;
/// Days of counts handed to the Dashboard.
const SHOWN_DAYS: usize = 120;
/// Projects one request may ask about.
pub const MAX_PROJECTS: usize = 100;

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct WritingProgress {
    pub workspace_id: String,
    /// Words on each recorded day, oldest first.
    pub days: BTreeMap<String, usize>,
}

fn today() -> String {
    chrono::Local::now().format("%Y-%m-%d").to_string()
}

/// Record today's count from a reading of the map. A failure loses one day's
/// count and nothing else.
pub fn record_words(store: &Store, workspace_id: &str, view: &ProjectMapView) {
    let day = today();
    let _turn = kept_turn();
    let mut kept = kept(store, workspace_id);
    let words = view.map.paper.as_ref().map(|paper| paper.words);
    let unchanged = kept.words_checked.as_deref() == Some(day.as_str())
        && words.is_none_or(|n| kept.words.get(&day) == Some(&n));
    if unchanged {
        return;
    }
    kept.words_checked = Some(day.clone());
    if let Some(n) = words {
        kept.words.insert(day, n);
        while kept.words.len() > KEPT_DAYS {
            kept.words.pop_first();
        }
    }
    let _ = keep(store, workspace_id, &kept);
}

/// Each project's recent counts, and the projects no reading has looked at
/// today, which the caller may read once.
pub fn writing_progress(
    store: &Store,
    workspace_ids: &[String],
) -> WorkbenchResult<(Vec<WritingProgress>, Vec<String>)> {
    if workspace_ids.len() > MAX_PROJECTS {
        return Err(WorkbenchError::invalid("Too many projects for one read"));
    }
    let day = today();
    let mut progress = Vec::with_capacity(workspace_ids.len());
    let mut unread = Vec::new();
    for id in workspace_ids {
        super::super::valid_id(id)?;
        let kept = kept(store, id);
        if kept.words_checked.as_deref() != Some(day.as_str()) {
            unread.push(id.clone());
        }
        let skip = kept.words.len().saturating_sub(SHOWN_DAYS);
        progress.push(WritingProgress {
            workspace_id: id.clone(),
            days: kept.words.into_iter().skip(skip).collect(),
        });
    }
    Ok((progress, unread))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::workbench::project::map::{Paper, ProjectMap};
    use crate::workbench::store::CreateWorkspaceRequest;

    fn view(words: Option<usize>) -> ProjectMapView {
        ProjectMapView {
            map: ProjectMap {
                paper: words.map(|words| Paper {
                    words,
                    ..Default::default()
                }),
                ..Default::default()
            },
            built: None,
            read_at: String::new(),
        }
    }

    #[test]
    fn readings_record_one_count_a_day_and_mark_projects_read() {
        let temp = tempfile::tempdir().unwrap();
        let store = Store::open_at(temp.path()).unwrap();
        let ws = store
            .create_legacy_workspace(CreateWorkspaceRequest {
                name: "Paper".into(),
                root: None,
                operation_id: "paper".into(),
            })
            .unwrap()
            .record
            .id;
        let ids = vec![ws.clone()];
        let (progress, unread) = writing_progress(&store, &ids).unwrap();
        assert!(progress[0].days.is_empty());
        assert_eq!(unread, ids);

        record_words(&store, &ws, &view(Some(1200)));
        record_words(&store, &ws, &view(Some(1350)));
        let (progress, unread) = writing_progress(&store, &ids).unwrap();
        assert_eq!(progress[0].days.get(&today()), Some(&1350));
        assert_eq!(progress[0].days.len(), 1);
        assert!(unread.is_empty());

        // A folder with no paper is still marked read for the day.
        let other = store
            .create_legacy_workspace(CreateWorkspaceRequest {
                name: "Data".into(),
                root: None,
                operation_id: "data".into(),
            })
            .unwrap()
            .record
            .id;
        record_words(&store, &other, &view(None));
        let (progress, unread) = writing_progress(&store, &[other]).unwrap();
        assert!(progress[0].days.is_empty() && unread.is_empty());
        assert!(writing_progress(&store, &vec![ws; MAX_PROJECTS + 1]).is_err());
    }
}
