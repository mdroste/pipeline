//! What an event schedule waits for in its project, and how a notice is matched.
//!
//! The conversation side says what happened in a project: a build or run
//! finished, a folder check found changed files, or a fetch or pull found new
//! commits. A copy of that arrives here as a `ProjectNotice`. Nothing in this
//! module reads the project; matching looks only at the notice. The events a
//! schedule has matched but not yet started on are its `PendingEvent`, which
//! its next run receives as the input named `event`.
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::BTreeMap;

/// How long a schedule waits after its first event, so a burst starts one run.
pub const DEFAULT_SETTLE_SECONDS: u64 = 60;
pub const MIN_SETTLE_SECONDS: u64 = 10;
pub const MAX_SETTLE_SECONDS: u64 = 3600;
const MAX_PATTERN: usize = 200;
const MAX_NAME: usize = 200;
/// Paths or IDs a waiting event lists. Any more are counted in `omitted`.
pub const MAX_LISTED: usize = 50;
/// Unlisted paths or IDs a waiting event remembers, so that one changing again
/// is not counted again. Past this, every report of an unlisted one counts.
const MAX_UNLISTED: usize = 200;

pub(super) fn default_settle() -> u64 {
    DEFAULT_SETTLE_SECONDS
}

#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum Outcome {
    #[default]
    Any,
    Succeeded,
    Failed,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum EventKind {
    Build,
    Run,
    Files,
    Commits,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(
    tag = "event",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum EventMatch {
    /// A manuscript build in the project finished.
    Build {
        #[serde(default)]
        outcome: Outcome,
    },
    /// A run of a saved run profile finished: any profile, or the one named.
    Run {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        profile_id: Option<String>,
        /// The profile's name when the schedule was saved, for display only.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        profile_name: Option<String>,
        #[serde(default)]
        outcome: Outcome,
    },
    /// A folder check found changed files that match the pattern.
    Files { pattern: String },
    /// A fetch or pull the researcher asked for found new commits. Braced, so
    /// that unknown fields are refused here too.
    Commits {},
}

/// A copy of what the conversation side said happened in one project.
#[derive(Debug, Clone, PartialEq)]
pub struct ProjectNotice {
    pub kind: EventKind,
    pub workspace_id: String,
    pub summary: String,
    /// Changed files, relative to the project folder.
    pub paths: Vec<String>,
    /// When each changed file that is still there was last modified, in
    /// milliseconds since 1970.
    pub modified_ms: BTreeMap<String, u64>,
    /// Start of the observation interval for a folder diff. A deletion
    /// has no mtime and may have happened anywhere in this interval.
    pub scan_from_ms: Option<u64>,
    /// The run, or the commits, concerned.
    pub ids: Vec<String>,
    /// Whether a build or run succeeded. None for other events.
    pub succeeded: Option<bool>,
    pub profile_id: Option<String>,
    /// The conversation that started a build or run, when one did.
    pub session_id: Option<String>,
    pub at: i64,
}

/// The events a schedule has matched and not yet started on. Its next run
/// receives this as the input named `event`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct PendingEvent {
    pub kind: EventKind,
    pub summary: String,
    /// When the first of these events happened.
    pub at: i64,
    /// How many events this one run answers.
    pub count: u32,
    #[serde(default)]
    pub paths: Vec<String>,
    #[serde(default)]
    pub ids: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub outcome: Option<Outcome>,
    /// Paths or IDs past `MAX_LISTED`, counted but not listed.
    #[serde(default)]
    pub omitted: u32,
    /// The paths or IDs counted in `omitted`, up to `MAX_UNLISTED`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub unlisted: Vec<String>,
}

impl EventMatch {
    pub fn kind(&self) -> EventKind {
        match self {
            Self::Build { .. } => EventKind::Build,
            Self::Run { .. } => EventKind::Run,
            Self::Files { .. } => EventKind::Files,
            Self::Commits {} => EventKind::Commits,
        }
    }

    pub fn validate(&self) -> Result<(), String> {
        match self {
            Self::Run {
                profile_id,
                profile_name,
                ..
            } => {
                if profile_id
                    .as_deref()
                    .is_some_and(|id| id.is_empty() || id.len() > 128)
                    || profile_name
                        .as_deref()
                        .is_some_and(|name| name.chars().count() > MAX_NAME)
                {
                    return Err("Choose a saved run profile".into());
                }
                Ok(())
            }
            Self::Files { pattern } => glob(pattern).map(|_| ()),
            _ => Ok(()),
        }
    }

    /// The part of `notice` this is waiting for, or None when there is none.
    /// A files notice keeps only the paths that match the pattern.
    pub fn matched(&self, notice: &ProjectNotice) -> Option<ProjectNotice> {
        if notice.kind != self.kind() {
            return None;
        }
        let wanted = |outcome: &Outcome| match outcome {
            Outcome::Any => true,
            Outcome::Succeeded => notice.succeeded == Some(true),
            Outcome::Failed => notice.succeeded == Some(false),
        };
        match self {
            Self::Build { outcome } => wanted(outcome).then(|| notice.clone()),
            Self::Run {
                profile_id,
                outcome,
                ..
            } => (wanted(outcome)
                && profile_id
                    .as_ref()
                    .is_none_or(|id| notice.profile_id.as_ref() == Some(id)))
            .then(|| notice.clone()),
            Self::Files { pattern } => {
                let pattern = glob(pattern).ok()?;
                let paths: Vec<String> = notice
                    .paths
                    .iter()
                    .filter(|path| pattern.is_match(path))
                    .cloned()
                    .collect();
                (!paths.is_empty()).then(|| ProjectNotice {
                    summary: files_summary(&paths, 0),
                    paths,
                    ..notice.clone()
                })
            }
            Self::Commits {} => Some(notice.clone()),
        }
    }
}

impl ProjectNotice {
    /// The earliest any of these changes can have happened. A file's time can be
    /// before the interval when an earlier check didn't reach it or couldn't
    /// read it.
    pub fn earliest_ms(&self) -> u64 {
        let times = self.paths.iter().filter_map(|p| self.modified_ms.get(p));
        times.copied().chain(self.scan_from_ms).min().unwrap_or(0)
    }

    /// This notice without the files last modified from `from_ms` to `to_ms`,
    /// the time one of a schedule's own runs was in progress. A file that is
    /// gone may have been removed any time since the preceding scan.
    pub fn outside(&self, from_ms: u64, to_ms: u64) -> Self {
        let during = |path: &String| {
            self.modified_ms.get(path).map_or_else(
                || {
                    let end = (self.at.max(0) as u64)
                        .saturating_mul(1000)
                        .saturating_add(999);
                    let start = self.scan_from_ms.unwrap_or(end);
                    start <= to_ms && end >= from_ms
                },
                |at| (from_ms..=to_ms).contains(at),
            )
        };
        Self {
            paths: self.paths.iter().filter(|p| !during(p)).cloned().collect(),
            ..self.clone()
        }
    }
}

impl PendingEvent {
    /// What the run's steps get as the input named `event`.
    pub fn input(&self) -> Value {
        let time = chrono::DateTime::from_timestamp(self.at, 0)
            .map(|at| at.to_rfc3339_opts(chrono::SecondsFormat::Secs, true));
        let mut value = json!({
            "kind": self.kind,
            "summary": self.summary,
            "at": time,
            "count": self.count,
        });
        if let Some(outcome) = self.outcome {
            value["outcome"] = json!(outcome);
        }
        if !self.paths.is_empty() {
            value["paths"] = json!(self.paths);
        }
        if !self.ids.is_empty() {
            value["ids"] = json!(self.ids);
        }
        if self.omitted > 0 {
            value["notListed"] = json!(self.omitted);
        }
        value
    }

    pub fn new(notice: &ProjectNotice) -> Self {
        let mut event = Self::empty(notice.kind, notice.at, String::new());
        event.absorb(notice);
        event
    }

    /// What an event schedule's run answers when the researcher starts it
    /// before anything has happened, so steps that read `event` still work.
    pub fn started_by_hand(kind: EventKind, at: i64) -> Self {
        Self::empty(kind, at, "Started by you; nothing new happened".into())
    }

    fn empty(kind: EventKind, at: i64, summary: String) -> Self {
        Self {
            kind,
            summary,
            at,
            count: 0,
            paths: Vec::new(),
            ids: Vec::new(),
            outcome: None,
            omitted: 0,
            unlisted: Vec::new(),
        }
    }

    /// Adds one more event to the same run. The summary and outcome are the
    /// latest event's; paths and IDs add up.
    pub fn absorb(&mut self, notice: &ProjectNotice) {
        self.count = self.count.saturating_add(1);
        self.omitted = self
            .omitted
            .saturating_add(list(&mut self.paths, &mut self.unlisted, &notice.paths))
            .saturating_add(list(&mut self.ids, &mut self.unlisted, &notice.ids));
        if let Some(succeeded) = notice.succeeded {
            self.outcome = Some(if succeeded {
                Outcome::Succeeded
            } else {
                Outcome::Failed
            });
        }
        self.summary = if self.kind == EventKind::Files {
            files_summary(&self.paths, self.omitted)
        } else {
            notice.summary.clone()
        };
    }
}

/// Adds what is new to `listed`, up to its limit, and remembers what was left
/// out in `unlisted`. Returns how many new ones were left out.
fn list(listed: &mut Vec<String>, unlisted: &mut Vec<String>, more: &[String]) -> u32 {
    let mut omitted = 0u32;
    for value in more {
        if listed.contains(value) || unlisted.contains(value) {
            continue;
        }
        if listed.len() < MAX_LISTED {
            listed.push(value.clone());
        } else {
            omitted = omitted.saturating_add(1);
            if unlisted.len() < MAX_UNLISTED {
                unlisted.push(value.clone());
            }
        }
    }
    omitted
}

fn files_summary(paths: &[String], omitted: u32) -> String {
    let total = paths.len() as u64 + u64::from(omitted);
    match paths {
        [only] if omitted == 0 => format!("{only} changed"),
        _ => {
            let named = paths
                .iter()
                .take(3)
                .map(String::as_str)
                .collect::<Vec<_>>()
                .join(", ");
            if total > 3 {
                format!("{total} files changed, including {named}")
            } else {
                format!("{total} files changed: {named}")
            }
        }
    }
}

/// A file pattern as an expression over paths relative to the project folder.
/// `*` stays within one folder, `**` crosses folders, and `?` is one character.
/// A pattern that names a folder covers everything in it. Letter case is
/// ignored, as most project folders are on file systems that ignore it.
fn glob(pattern: &str) -> Result<regex::Regex, String> {
    let pattern = pattern.trim();
    let pattern = pattern.strip_prefix("./").unwrap_or(pattern);
    let pattern = pattern.trim_end_matches('/');
    if pattern.is_empty() {
        return Err("Enter a file pattern, such as output/**".into());
    }
    if pattern.chars().count() > MAX_PATTERN {
        return Err("The file pattern is too long".into());
    }
    if pattern.contains('\\') {
        return Err("Use / between folders in the file pattern".into());
    }
    if pattern.starts_with('/')
        || pattern.contains(':')
        || pattern.chars().any(char::is_control)
        || pattern
            .split('/')
            .any(|part| part == ".." || part.is_empty())
    {
        return Err("The file pattern must be a path inside the project folder".into());
    }
    let mut expression = String::from("(?i)^(?:");
    let mut rest = pattern;
    while let Some(next) = rest.chars().next() {
        if let Some(tail) = rest.strip_prefix("**/") {
            expression.push_str("(?:.*/)?");
            rest = tail;
        } else if let Some(tail) = rest.strip_prefix("**") {
            expression.push_str(".*");
            rest = tail;
        } else if let Some(tail) = rest.strip_prefix('*') {
            expression.push_str("[^/]*");
            rest = tail;
        } else if let Some(tail) = rest.strip_prefix('?') {
            expression.push_str("[^/]");
            rest = tail;
        } else {
            expression.push_str(&regex::escape(next.encode_utf8(&mut [0; 4])));
            rest = &rest[next.len_utf8()..];
        }
    }
    expression.push_str(")(?:/.*)?$");
    regex::Regex::new(&expression).map_err(|_| "The file pattern could not be read".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn matches(pattern: &str, path: &str) -> bool {
        glob(pattern).unwrap().is_match(path)
    }

    #[test]
    fn a_file_pattern_matches_within_and_across_folders() {
        assert!(matches("output/**", "output/tables/main.tex"));
        assert!(matches("output/**", "output/main.tex"));
        assert!(!matches("output/**", "outputs/main.tex"));
        assert!(!matches("output/**", "paper/output/main.tex"));
        assert!(matches("output/*.csv", "output/a.csv"));
        assert!(!matches("output/*.csv", "output/raw/a.csv"));
        assert!(matches("**/*.tex", "main.tex"));
        assert!(matches("**/*.tex", "paper/sections/intro.tex"));
        assert!(!matches("**/*.tex", "paper/intro.texx"));
        assert!(matches("paper/fig?.pdf", "paper/fig1.pdf"));
        assert!(!matches("paper/fig?.pdf", "paper/fig10.pdf"));
        assert!(matches("a/**/b.txt", "a/b.txt"));
        assert!(matches("a/**/b.txt", "a/x/y/b.txt"));
        // A folder covers what is in it, with or without a closing slash.
        assert!(matches("output", "output/tables/main.tex"));
        assert!(matches("output/", "output/main.tex"));
        assert!(matches("./output/**", "output/main.tex"));
        // Other punctuation is literal, and letter case is ignored.
        assert!(matches("notes (old)/a+b.md", "notes (old)/a+b.md"));
        assert!(!matches("a.b", "axb"));
        assert!(matches("Output/**", "output/MAIN.tex"));
    }

    #[test]
    fn a_file_pattern_stays_inside_the_project_folder() {
        for refused in [
            "",
            "  ",
            "/",
            "/etc/**",
            "../other/**",
            "output/../../x",
            "C:/data/**",
            "output\\**",
            "a//b",
            "a\nb",
        ] {
            assert!(glob(refused).is_err(), "{refused:?}");
        }
        assert!(glob(&"a".repeat(MAX_PATTERN)).is_ok());
        assert!(glob(&"a".repeat(MAX_PATTERN + 1)).is_err());
    }

    fn notice(kind: EventKind) -> ProjectNotice {
        ProjectNotice {
            kind,
            workspace_id: "ws".into(),
            summary: "Something happened".into(),
            paths: Vec::new(),
            modified_ms: BTreeMap::new(),
            scan_from_ms: None,
            ids: vec!["one".into()],
            succeeded: None,
            profile_id: None,
            session_id: None,
            at: 10,
        }
    }

    #[test]
    fn builds_and_runs_match_their_outcome_and_profile() {
        let failed = ProjectNotice {
            succeeded: Some(false),
            profile_id: Some("profile_a".into()),
            ..notice(EventKind::Run)
        };
        let run = |profile_id: Option<&str>, outcome| EventMatch::Run {
            profile_id: profile_id.map(Into::into),
            profile_name: None,
            outcome,
        };
        assert!(run(None, Outcome::Any).matched(&failed).is_some());
        assert!(run(Some("profile_a"), Outcome::Failed)
            .matched(&failed)
            .is_some());
        assert!(run(Some("profile_b"), Outcome::Any)
            .matched(&failed)
            .is_none());
        assert!(run(None, Outcome::Succeeded).matched(&failed).is_none());
        // A build is not a run, and the other way around.
        let build = ProjectNotice {
            succeeded: Some(true),
            ..notice(EventKind::Build)
        };
        assert!(run(None, Outcome::Any).matched(&build).is_none());
        let any_build = EventMatch::Build {
            outcome: Outcome::Any,
        };
        assert!(any_build.matched(&build).is_some());
        assert!(any_build.matched(&failed).is_none());
        assert!(EventMatch::Build {
            outcome: Outcome::Failed
        }
        .matched(&build)
        .is_none());
        assert!(EventMatch::Commits {}
            .matched(&notice(EventKind::Commits))
            .is_some());
    }

    #[test]
    fn a_files_event_keeps_only_the_paths_its_pattern_names() {
        let changed = ProjectNotice {
            paths: vec!["output/t1.tex".into(), "code/clean.do".into()],
            ..notice(EventKind::Files)
        };
        let outputs = EventMatch::Files {
            pattern: "output/**".into(),
        };
        let matched = outputs.matched(&changed).unwrap();
        assert_eq!(matched.paths, ["output/t1.tex"]);
        assert_eq!(matched.summary, "output/t1.tex changed");
        let data = EventMatch::Files {
            pattern: "data/**".into(),
        };
        assert!(data.matched(&changed).is_none());
    }

    #[test]
    fn files_written_while_a_run_was_in_progress_are_left_out() {
        let changed = ProjectNotice {
            paths: vec!["early.csv".into(), "during.csv".into(), "gone.csv".into()],
            modified_ms: BTreeMap::from([
                ("early.csv".into(), 1_000),
                ("during.csv".into(), 5_000),
            ]),
            ..notice(EventKind::Files)
        };
        assert_eq!(
            changed.outside(4_000, 6_000).paths,
            ["early.csv", "gone.csv"]
        );
        assert_eq!(changed.outside(6_000, 9_000).paths.len(), 3);
    }

    #[test]
    fn the_event_input_names_what_happened() {
        let mut event = PendingEvent::new(&ProjectNotice {
            summary: "The build “Paper” failed".into(),
            succeeded: Some(false),
            at: 1_765_276_800,
            ..notice(EventKind::Build)
        });
        event.absorb(&ProjectNotice {
            summary: "The build “Paper” failed".into(),
            succeeded: Some(false),
            ids: vec!["two".into()],
            ..notice(EventKind::Build)
        });
        assert_eq!(
            event.input(),
            json!({
                "kind": "build",
                "summary": "The build “Paper” failed",
                "at": "2025-12-09T10:40:00Z",
                "count": 2,
                "outcome": "failed",
                "ids": ["one", "two"],
            })
        );
    }

    #[test]
    fn a_waiting_event_lists_what_fits_and_counts_the_rest() {
        let notice = |paths: Vec<String>| ProjectNotice {
            paths,
            ids: Vec::new(),
            ..notice(EventKind::Files)
        };
        let mut event = PendingEvent::new(&notice(vec!["output/a.csv".into()]));
        assert_eq!(event.summary, "output/a.csv changed");
        event.absorb(&notice(vec!["output/a.csv".into(), "output/b.csv".into()]));
        assert_eq!((event.count, event.paths.len(), event.omitted), (2, 2, 0));
        assert_eq!(event.summary, "2 files changed: output/a.csv, output/b.csv");
        event.absorb(&notice(
            (0..60).map(|n| format!("output/{n}.csv")).collect(),
        ));
        assert_eq!(event.paths.len(), MAX_LISTED);
        assert_eq!(event.omitted, 12);
        assert_eq!(
            event.summary,
            "62 files changed, including output/a.csv, output/b.csv, output/0.csv"
        );
        assert_eq!(event.at, 10);
    }

    #[test]
    fn an_unlisted_path_that_changes_again_counts_once() {
        let sixty = ProjectNotice {
            paths: (0..60).map(|n| format!("output/{n}.csv")).collect(),
            ids: Vec::new(),
            ..notice(EventKind::Files)
        };
        let mut event = PendingEvent::new(&sixty);
        event.absorb(&sixty);
        assert_eq!((event.count, event.paths.len(), event.omitted), (2, 50, 10));
        assert_eq!(event.input()["notListed"], 10);
        assert_eq!(
            event.summary,
            "60 files changed, including output/0.csv, output/1.csv, output/2.csv"
        );
        // What it remembers stays with the schedule between checks, and the
        // run's input does not carry it.
        let saved: PendingEvent =
            serde_json::from_value(serde_json::to_value(&event).unwrap()).unwrap();
        assert_eq!(saved, event);
        assert!(event.input().get("unlisted").is_none());
        // Past what it can remember, each report of an unlisted path counts.
        let mut event = PendingEvent::new(&ProjectNotice {
            paths: (0..MAX_LISTED + MAX_UNLISTED + 1)
                .map(|n| format!("data/{n}.csv"))
                .collect(),
            ..sixty.clone()
        });
        assert_eq!(event.omitted as usize, MAX_UNLISTED + 1);
        let last = format!("data/{}.csv", MAX_LISTED + MAX_UNLISTED);
        event.absorb(&ProjectNotice {
            paths: vec![last],
            ..sixty
        });
        assert_eq!(event.omitted as usize, MAX_UNLISTED + 2);
    }
}
