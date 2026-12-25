//! When Git says each file last changed. Git is only ever asked to read.
use super::Git;
use std::collections::{HashMap, HashSet};
use std::path::Path;

/// Commits read for change times. Older files fall back to file times.
const MAX_COMMITS: &str = "3000";

/// What a `git log --name-only -z` written with `--format=%x01%ct %H %P` says.
#[derive(Default)]
pub(super) struct Commits {
    /// The newest commit of each path: its time, and its place in the log.
    pub(super) paths: HashMap<String, (u64, usize)>,
    /// The parents of each commit, by their places in the log.
    pub(super) parents: Vec<Vec<usize>>,
}

/// Read such a log, which is newest first.
pub(super) fn commits(log: &[u8]) -> Commits {
    let mut found = Commits::default();
    let mut names: HashMap<String, usize> = HashMap::new();
    let mut parents: Vec<Vec<String>> = Vec::new();
    let mut current = None;
    for field in log.split(|byte| *byte == 0) {
        let field = String::from_utf8_lossy(field);
        let mut field = field.trim_matches('\n');
        if let Some(header) = field.strip_prefix('\u{1}') {
            let (header, rest) = header.split_once('\n').unwrap_or((header, ""));
            let mut words = header.split(' ').map(str::to_owned);
            let seconds = words.next().and_then(|time| time.parse::<u64>().ok());
            current = seconds.map(|seconds| (seconds * 1_000, parents.len()));
            names.insert(words.next().unwrap_or_default(), parents.len());
            parents.push(words.collect());
            field = rest.trim_matches('\n');
        }
        if let (false, Some(commit)) = (field.is_empty(), current) {
            found.paths.entry(field.to_owned()).or_insert(commit);
        }
    }
    // A parent past the end of the log is left out.
    found.parents = parents
        .iter()
        .map(|parents| {
            parents
                .iter()
                .filter_map(|parent| names.get(parent).copied())
                .collect()
        })
        .collect();
    found
}

/// What Git says of when the folder's files last changed.
pub(super) struct History {
    /// The last commit of each committed and unchanged file.
    pub(super) commits: Commits,
    /// The clone holds only its newest commits, so older times are not there.
    pub(super) shallow: bool,
    /// In a shallow clone, the oldest commits it holds. Git gives one of them
    /// for every file that has not changed since.
    pub(super) undated: HashSet<usize>,
    /// Where these commits start in the reading's `Lineage`.
    pub(super) start: usize,
}

/// `None` when the folder is not in a repository, has no commit, or Git
/// cannot be read. Git is only ever asked to read.
pub(super) fn history(root: &Path) -> Option<History> {
    let git = Git::open(root)?;
    // Paths come back as the folder names them, whatever part of the
    // repository the folder is. The reads are independent, so each Git
    // process runs while the others do.
    let (changed, shallow, log) = std::thread::scope(|scope| {
        let changed = scope.spawn(|| {
            git.read_listing(&[
                "diff",
                "--name-only",
                "--no-renames",
                "--relative",
                "-z",
                "HEAD",
            ])
        });
        let shallow = scope.spawn(|| {
            git.read_text(&["rev-parse", "--is-shallow-repository"])
                .is_ok_and(|answer| answer.trim() == "true")
        });
        let log = git.read_listing(&[
            "log",
            "--name-only",
            "--no-renames",
            "--relative",
            "-z",
            "--format=%x01%ct %H %P",
            "-n",
            MAX_COMMITS,
        ]);
        (
            changed.join().ok().and_then(Result::ok),
            shallow.join().unwrap_or(false),
            log.ok(),
        )
    });
    let (changed, log) = (changed?, log?);
    let mut commits = commits(&log);
    for path in changed.split(|byte| *byte == 0) {
        commits.paths.remove(String::from_utf8_lossy(path).as_ref());
    }
    let undated = (0..commits.parents.len())
        .filter(|at| shallow && commits.parents[*at].is_empty())
        .collect();
    Some(History {
        commits,
        shallow,
        undated,
        start: 0,
    })
}

/// What Git said, when a state needed its commit times.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum GitTimes {
    /// No state needed them.
    NotAsked,
    /// The folder is not in a repository, or Git could not be read, so file
    /// times were compared.
    Unread,
    Read {
        shallow: bool,
    },
}
