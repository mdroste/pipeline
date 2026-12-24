//! What happened in a project, copied for automations.
//!
//! A finished build or run, the files a folder check found changed, and the
//! commits a fetch or pull the researcher chose brought in are each described
//! here as a small notice and handed to the automations coordinator, which
//! matches it against event schedules. That is the only way they cross: nothing
//! here waits for automations or reads their state. A build or run that was
//! stopped, or whose outcome is unknown, sends nothing.
use super::inventory::{scan_limited, too_large, UNAVAILABLE};
use super::repository::Arrived;
use super::{FileEntry, Inventory};
use crate::orchestration::project_events::publish;
use crate::orchestration::triggers::{EventKind, ProjectNotice};
use crate::workbench::research::ResearchExecution;
use std::collections::{BTreeMap, HashMap};

fn now() -> i64 {
    chrono::Utc::now().timestamp()
}

fn notice(kind: EventKind, workspace_id: &str, summary: String) -> ProjectNotice {
    ProjectNotice {
        kind,
        workspace_id: workspace_id.into(),
        summary,
        paths: Vec::new(),
        modified_ms: BTreeMap::new(),
        scan_from_ms: None,
        ids: Vec::new(),
        succeeded: None,
        profile_id: None,
        session_id: None,
        at: now(),
    }
}

/// A local job ended. `name` is its run profile's, or its build's.
pub(crate) fn execution_finished(execution: &ResearchExecution, name: &str, build: bool) {
    if let Some(notice) = execution_notice(execution, name, build) {
        publish(notice);
    }
}

fn execution_notice(
    execution: &ResearchExecution,
    name: &str,
    build: bool,
) -> Option<ProjectNotice> {
    let (succeeded, summary) = match (build, execution.outcome.as_str()) {
        (true, "completed") => (true, format!("The build “{name}” succeeded")),
        (true, "timed_out") => (false, format!("The build “{name}” reached its time limit")),
        (true, "failed") => (false, format!("The build “{name}” failed")),
        (false, "completed") => (true, format!("“{name}” ran and succeeded")),
        (false, "timed_out") => (false, format!("“{name}” reached its time limit")),
        (false, "failed") => (false, format!("“{name}” failed")),
        _ => return None,
    };
    let kind = if build {
        EventKind::Build
    } else {
        EventKind::Run
    };
    Some(ProjectNotice {
        ids: vec![execution.id.clone()],
        succeeded: Some(succeeded),
        profile_id: execution.profile_id.clone(),
        session_id: execution.session_id.clone(),
        ..notice(kind, &execution.workspace_id, summary)
    })
}

/// A folder check saved `next` over `previous`.
pub(crate) fn files_changed(workspace_id: &str, previous: &Inventory, next: &Inventory) {
    if let Some(notice) = files_notice(workspace_id, previous, next) {
        publish(notice);
    }
}

/// Files added, changed, or gone since the last check. Content that was read both
/// times decides. Otherwise the modified time does: for a file too large to read,
/// and for one that couldn't be read last time, whose list kept the time before.
fn files_notice(
    workspace_id: &str,
    previous: &Inventory,
    next: &Inventory,
) -> Option<ProjectNotice> {
    let since = chrono::DateTime::parse_from_rfc3339(&previous.captured_at)
        .map(|at| at.timestamp_millis().max(0) as u64)
        .unwrap_or(0);
    let before: HashMap<&str, &FileEntry> = previous
        .files
        .iter()
        .filter(|file| file.status != "missing")
        .map(|file| (file.path.as_str(), file))
        .collect();
    let seen = |file: &FileEntry| file.hash.is_some() || too_large(file);
    // A check that stopped at a limit didn't reach every file, so one it doesn't
    // list is new only when it was saved since.
    let partial = scan_limited(previous);
    let new = |path: &str| !partial || next.modified_ms.get(path).is_some_and(|at| *at >= since);
    let paths: Vec<String> = next
        .files
        .iter()
        .filter(|file| match before.get(file.path.as_str()) {
            None => file.status != "missing" && seen(file) && new(&file.path),
            Some(_) if file.status == "missing" => true,
            Some(_) if !seen(file) => false,
            Some(old) => match (&old.hash, &file.hash) {
                (Some(old), Some(new)) => old != new,
                _ => match previous.modified_ms.get(&file.path) {
                    Some(at) => next.modified_ms.get(&file.path) != Some(at),
                    None => old.status == UNAVAILABLE,
                },
            },
        })
        .map(|file| file.path.clone())
        .collect();
    if paths.is_empty() {
        return None;
    }
    let modified_ms = paths
        .iter()
        .filter_map(|path| Some((path.clone(), *next.modified_ms.get(path)?)))
        .collect();
    Some(ProjectNotice {
        paths,
        modified_ms,
        scan_from_ms: Some(since),
        ..notice(EventKind::Files, workspace_id, String::new())
    })
}

/// A fetch or pull the researcher chose brought commits to the remote branch.
pub(crate) fn commits_arrived(workspace_id: &str, arrived: &Arrived) {
    publish(commits_notice(workspace_id, arrived));
}

fn commits_notice(workspace_id: &str, arrived: &Arrived) -> ProjectNotice {
    let branch = &arrived.upstream;
    let latest = arrived
        .commits
        .first()
        .map(|commit| commit.subject.as_str());
    let summary = match (arrived.count, latest) {
        (1, Some(subject)) => format!("1 new commit on {branch}: “{subject}”"),
        (1, None) => format!("1 new commit on {branch}"),
        (count, Some(subject)) => {
            format!("{count} new commits on {branch}, the latest “{subject}”")
        }
        (count, None) => format!("{count} new commits on {branch}"),
    };
    ProjectNotice {
        ids: arrived.commits.iter().map(|c| c.sha.clone()).collect(),
        ..notice(EventKind::Commits, workspace_id, summary)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::workbench::project::repository::RepositoryCommit;

    fn execution(adapter: &str, outcome: &str) -> ResearchExecution {
        ResearchExecution {
            id: "execution_1".into(),
            workspace_id: "ws".into(),
            session_id: Some("conversation".into()),
            profile_id: Some("profile_1".into()),
            adapter: adapter.into(),
            command: Vec::new(),
            cwd: String::new(),
            input_manifest: serde_json::json!({}),
            dependency_hash: String::new(),
            outcome: outcome.into(),
            started_at: None,
            ended_at: None,
            exit_status: None,
            stdout: None,
            stderr: None,
            output_manifest: serde_json::json!({}),
            validation: serde_json::json!({}),
            snapshot_consistency: String::new(),
            created_at: String::new(),
        }
    }

    #[test]
    fn a_finished_build_or_run_says_how_it_ended() {
        let build = execution_notice(&execution("latex", "completed"), "Paper", true).unwrap();
        assert_eq!(build.kind, EventKind::Build);
        assert_eq!(build.succeeded, Some(true));
        assert_eq!(build.summary, "The build “Paper” succeeded");
        assert_eq!(build.session_id.as_deref(), Some("conversation"));
        let run = execution_notice(&execution("stata", "timed_out"), "Main tables", false).unwrap();
        assert_eq!(run.kind, EventKind::Run);
        assert_eq!(run.succeeded, Some(false));
        assert_eq!(run.summary, "“Main tables” reached its time limit");
        assert_eq!(run.profile_id.as_deref(), Some("profile_1"));
        assert_eq!(run.ids, ["execution_1"]);
        // A run someone stopped, or one whose end is unknown, starts nothing.
        for outcome in ["interrupted", "outcome_unknown", "running"] {
            assert!(execution_notice(&execution("python", outcome), "x", false).is_none());
        }
    }

    #[test]
    fn configured_builds_and_regular_runs_can_share_an_adapter() {
        for adapter in ["quarto", "typst"] {
            for outcome in ["completed", "failed", "timed_out"] {
                let e = execution(adapter, outcome);
                assert_eq!(
                    execution_notice(&e, "Main", true).unwrap().kind,
                    EventKind::Build
                );
                assert_eq!(
                    execution_notice(&e, "Main", false).unwrap().kind,
                    EventKind::Run
                );
            }
            assert!(execution_notice(&execution(adapter, "interrupted"), "Paper", true).is_none());
        }
    }

    fn inventory(files: &[(&str, Option<&str>, &str)]) -> Inventory {
        Inventory {
            root_identity: "root".into(),
            files: files
                .iter()
                .map(|(path, hash, status)| FileEntry {
                    path: (*path).into(),
                    hash: hash.map(Into::into),
                    size: 1,
                    status: (*status).into(),
                    executable: false,
                })
                .collect(),
            warnings: Vec::new(),
            captured_at: String::new(),
            complete: true,
            modified_ms: [("output/t1.tex".to_string(), 5_000)].into(),
            stopped: false,
        }
    }

    #[test]
    fn a_folder_check_names_the_files_added_changed_or_gone() {
        let before = inventory(&[
            ("same.do", Some("a"), "current"),
            ("output/t1.tex", Some("b"), "current"),
            ("gone.csv", Some("c"), "current"),
            ("big.dta", None, "current"),
            ("was-missing.csv", Some("d"), "missing"),
        ]);
        let after = inventory(&[
            ("same.do", Some("a"), "current"),
            ("output/t1.tex", Some("b2"), "changed"),
            ("gone.csv", Some("c"), "missing"),
            ("big.dta", None, "changed"),
            ("was-missing.csv", Some("d"), "added"),
            ("new.R", Some("e"), "added"),
        ]);
        let notice = files_notice("ws", &before, &after).unwrap();
        assert_eq!(notice.kind, EventKind::Files);
        assert_eq!(
            notice.paths,
            ["output/t1.tex", "gone.csv", "was-missing.csv", "new.R"]
        );
        assert_eq!(notice.modified_ms.get("output/t1.tex"), Some(&5_000));
        assert!(files_notice("ws", &after, &after).is_none());
    }

    #[test]
    fn a_file_the_last_check_did_not_reach_is_new_only_when_it_was_saved_since() {
        let mut before = inventory(&[("main.do", Some("a"), "current")]);
        before.captured_at = "1970-01-01T00:00:06Z".into();
        let mut after = inventory(&[
            ("main.do", Some("a"), "current"),
            ("output/t1.tex", Some("b"), "added"),
            ("output/t2.tex", Some("c"), "added"),
        ]);
        after.modified_ms.insert("output/t2.tex".into(), 7_000);
        let paths = |before: &Inventory| files_notice("ws", before, &after).unwrap().paths;
        assert_eq!(paths(&before), ["output/t1.tex", "output/t2.tex"]);
        before.warnings = vec![super::super::inventory::LIMIT_WARNING.into()];
        assert_eq!(paths(&before), ["output/t2.tex"]);
    }

    #[test]
    fn new_commits_are_counted_and_the_latest_named() {
        let commit = |subject: &str| RepositoryCommit {
            sha: format!("sha-{subject}"),
            author: String::new(),
            date: String::new(),
            subject: subject.into(),
        };
        let one = Arrived {
            upstream: "origin/main".into(),
            count: 1,
            commits: vec![commit("Fix the seed")],
        };
        let notice = commits_notice("ws", &one);
        assert_eq!(notice.kind, EventKind::Commits);
        assert_eq!(
            notice.summary,
            "1 new commit on origin/main: “Fix the seed”"
        );
        assert_eq!(notice.ids, ["sha-Fix the seed"]);
        let many = Arrived {
            count: 25,
            commits: vec![commit("Add table 3"), commit("Fix the seed")],
            ..one
        };
        assert_eq!(
            commits_notice("ws", &many).summary,
            "25 new commits on origin/main, the latest “Add table 3”"
        );
    }
}
