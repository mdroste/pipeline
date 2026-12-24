//! What changed in a project's folder, read from Git: the commits that arrived
//! since a moment, the lines each file gained and lost since then, and the
//! commits on the remote branch that are not merged here. Read-only; nothing
//! here reaches a remote, and a folder outside Git reads as having no history.
//!
//! A commit arrives when HEAD moves to it on this computer, which this
//! computer's reflog records. A coauthor's commit made before a visit and pulled
//! after it arrived after the visit, though its own date is earlier.

use super::repository;
use super::version_control::Git;
use super::{root, valid_id};
use crate::workbench::store::{Store, WorkbenchError, WorkbenchResult};
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

pub mod earlier;

/// The most commits listed since a moment, and on the remote branch.
const MAX_COMMITS: usize = 200;
const MAX_INCOMING: usize = 50;
/// Commits on one page of the journal.
const PAGE: usize = 60;
/// Changed lines are located only in this many TeX files, with this many
/// hunks each, and only while the diff stays this short.
const MAX_HUNK_FILES: usize = 60;
const MAX_HUNKS: usize = 400;
const MAX_DIFF_LINES: u64 = 40_000;
const MAX_UNTRACKED: usize = 500;
const EMPTY_TREE_SHA1: &str = "4b825dc642cb6eb9a060e54bf8d69288fbee4904";
const EMPTY_TREE_SHA256: &str = "6ef19b41225c5369f1c104d45d8d85efa9b057b53b14b4b9b939dd74decc5321";
/// Read through the repository's `.mailmap`, so one person's names and emails
/// read as one author.
const LOG_FORMAT: &str = "--format=%x01%H%x1f%aN%x1f%aE%x1f%cI%x1f%s";
/// Reflog entries read to find where HEAD stood at a moment.
const MAX_REFLOG: usize = 2_000;

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Commit {
    pub sha: String,
    pub author: String,
    /// Made under the name or email this repository's Git is set up with.
    pub mine: bool,
    pub date: String,
    pub subject: String,
    pub files: Vec<FileStat>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FileStat {
    pub path: String,
    /// Lines added and removed; `None` for a binary file.
    pub added: Option<u32>,
    pub removed: Option<u32>,
}

/// One file as it differs now from how it was at the start of the period.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Change {
    pub path: String,
    pub added: Option<u32>,
    pub removed: Option<u32>,
    /// Changed in the folder and not committed.
    pub uncommitted: bool,
    /// New since the start, and not yet in Git.
    pub untracked: bool,
    /// Who committed changes to it in the period, newest first.
    pub authors: Vec<String>,
    /// Where in a file a paper can be written in the lines changed, by their
    /// line now.
    pub hunks: Vec<Hunk>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Hunk {
    /// The first line of the change in the file as it is now. A pure
    /// deletion is placed at the line after it.
    pub line: u32,
    pub added: u32,
    pub removed: u32,
}

#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HistorySince {
    /// False when the folder is not in a Git repository.
    pub repository: bool,
    pub since: String,
    /// The commit the period starts from; `None` when the history begins
    /// inside the period.
    pub base: Option<String>,
    /// The name this repository's commits are made under.
    pub you: Option<String>,
    /// Commits that arrived in the period, newest first.
    pub commits: Vec<Commit>,
    pub changes: Vec<Change>,
    /// The remote branch this one tracks, as of the last fetch.
    pub upstream: Option<String>,
    /// Commits on `upstream` not merged here, newest first.
    pub incoming: Vec<Commit>,
    /// What merging `upstream` would change.
    pub incoming_changes: Vec<Change>,
    /// More commits or files than are listed.
    pub truncated: bool,
}

#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HistoryPage {
    pub repository: bool,
    pub commits: Vec<Commit>,
    pub more: bool,
}

/// Who commits here, for telling the researcher's commits from others'.
#[derive(Default)]
struct Identity {
    name: Option<String>,
    email: Option<String>,
}

impl Identity {
    fn owns(&self, name: &str, email: &str) -> bool {
        self.name.as_deref() == Some(name)
            || self
                .email
                .as_deref()
                .is_some_and(|own| own.eq_ignore_ascii_case(email))
    }
}

fn counts(added: &str, removed: &str) -> (Option<u32>, Option<u32>) {
    (added.parse().ok(), removed.parse().ok())
}

/// One `added\tremoved\tpath` entry of a `--numstat -z` listing.
fn stat(entry: &[u8]) -> Option<FileStat> {
    let entry = String::from_utf8_lossy(entry);
    let entry = entry.trim_start_matches('\n');
    let mut fields = entry.splitn(3, '\t');
    let (added, removed, path) = (fields.next()?, fields.next()?, fields.next()?);
    if path.is_empty() {
        return None;
    }
    let (added, removed) = counts(added, removed);
    Some(FileStat {
        path: path.to_owned(),
        added,
        removed,
    })
}

/// `git diff --numstat -z`.
fn parse_numstat(output: &[u8]) -> Vec<FileStat> {
    output.split(|byte| *byte == 0).filter_map(stat).collect()
}

/// `git log --numstat -z` with `LOG_FORMAT`: each commit is `\x01` and its
/// fields, a NUL, then its files.
fn parse_log(output: &[u8], identity: &Identity) -> Vec<Commit> {
    output
        .split(|byte| *byte == 1)
        .filter(|record| !record.is_empty())
        .filter_map(|record| {
            let mut parts = record.split(|byte| *byte == 0);
            let header = String::from_utf8_lossy(parts.next()?).into_owned();
            let fields: Vec<&str> = header.split('\x1f').collect();
            let [sha, author, email, date, subject] = fields[..] else {
                return None;
            };
            Some(Commit {
                sha: sha.to_owned(),
                author: author.to_owned(),
                mine: identity.owns(author, email),
                date: date.to_owned(),
                subject: subject.trim_end().to_owned(),
                files: parts.filter_map(stat).collect(),
            })
        })
        .collect()
}

/// A path as `git diff` prints it: quoted, with C escapes, when it holds
/// anything unusual.
fn unquote(path: &str) -> String {
    let Some(inner) = path
        .strip_prefix('"')
        .and_then(|rest| rest.strip_suffix('"'))
    else {
        return path.to_owned();
    };
    let mut bytes = Vec::new();
    let mut chars = inner.bytes().peekable();
    while let Some(byte) = chars.next() {
        if byte != b'\\' {
            bytes.push(byte);
            continue;
        }
        match chars.next() {
            Some(b'n') => bytes.push(b'\n'),
            Some(b't') => bytes.push(b'\t'),
            Some(digit @ b'0'..=b'7') => {
                let mut value = u32::from(digit - b'0');
                for _ in 0..2 {
                    match chars.peek() {
                        Some(next @ b'0'..=b'7') => {
                            value = value * 8 + u32::from(next - b'0');
                            chars.next();
                        }
                        _ => break,
                    }
                }
                bytes.push(value as u8);
            }
            Some(other) => bytes.push(other),
            None => {}
        }
    }
    String::from_utf8_lossy(&bytes).into_owned()
}

/// `-a,b +c,d` from a hunk header; a missing count is 1.
fn range(text: &str) -> Option<(u32, u32)> {
    let mut parts = text.splitn(2, ',');
    let start = parts.next()?.parse().ok()?;
    let count = parts.next().map_or(Some(1), |count| count.parse().ok())?;
    Some((start, count))
}

/// The hunks of a `git diff -U0 --no-prefix`, by the file's path now.
fn parse_hunks(diff: &str) -> BTreeMap<String, Vec<Hunk>> {
    let mut found: BTreeMap<String, Vec<Hunk>> = BTreeMap::new();
    let mut current: Option<String> = None;
    for line in diff.lines() {
        if let Some(path) = line.strip_prefix("+++ ") {
            current = (path != "/dev/null").then(|| unquote(path));
        } else if let (Some(path), Some(header)) = (&current, line.strip_prefix("@@ -")) {
            let Some((old, new)) = header.split_once(" +") else {
                continue;
            };
            let new = new.split(' ').next().unwrap_or_default();
            let (Some((_, removed)), Some((start, added))) = (range(old), range(new)) else {
                continue;
            };
            let hunks = found.entry(path.clone()).or_default();
            if hunks.len() < MAX_HUNKS {
                hunks.push(Hunk {
                    // With nothing added, Git names the line before the gap.
                    line: if added == 0 { start + 1 } else { start.max(1) },
                    added,
                    removed,
                });
            }
        }
    }
    found
}

/// Whether a paper can be written in this file, so that its changes are named
/// by section.
fn holds_sections(path: &str) -> bool {
    path.rsplit_once('.').is_some_and(|(_, extension)| {
        ["tex", "ltx", "qmd", "rmd", "md"]
            .iter()
            .any(|known| extension.eq_ignore_ascii_case(known))
    })
}

/// The configured author. The read guard's config listing answers in place of
/// `git config --get` when it has every scope, which saves two Git processes
/// per history page.
fn identity(git: &Git) -> Identity {
    let guard = git.guard().ok();
    let value = |key: &str| {
        let value = match guard.as_ref().and_then(|guard| guard.configured(key)) {
            Some(value) => value.unwrap_or_default().to_owned(),
            None => git.read_text(&["config", "--get", key]).ok()?,
        };
        let value = value.trim().to_owned();
        (!value.is_empty()).then_some(value)
    };
    let configured = Identity {
        name: value("user.name"),
        email: value("user.email"),
    };
    mapped(git, &configured).unwrap_or(configured)
}

/// The configured identity as the repository's `.mailmap` names it, since
/// commits are read through it too. `None` without an email to look up, or
/// when Git can't map it.
fn mapped(git: &Git, configured: &Identity) -> Option<Identity> {
    let email = configured.email.as_deref()?;
    let contact = match configured.name.as_deref() {
        Some(name) => format!("{name} <{email}>"),
        None => format!("<{email}>"),
    };
    let output = git.read_text(&["check-mailmap", "--", &contact]).ok()?;
    let (name, rest) = output.trim().rsplit_once('<')?;
    let email = rest.strip_suffix('>')?.trim();
    let name = name.trim();
    (!email.is_empty()).then(|| Identity {
        name: (!name.is_empty())
            .then(|| name.to_owned())
            .or_else(|| configured.name.clone()),
        email: Some(email.to_owned()),
    })
}

/// Where HEAD stood at `at`, in Unix seconds, by this computer's reflog.
/// `None` when the reflog can't be read or starts after `at`.
fn head_at(git: &Git, at: i64) -> Option<String> {
    let limit = format!("-n{MAX_REFLOG}");
    let output = git
        .read_listing(&[
            "log",
            "-g",
            &limit,
            "--no-color",
            "--date=unix",
            "--format=%H%x1f%gd%x00",
            "HEAD",
            "--",
        ])
        .ok()?;
    output
        .split(|byte| *byte == 0)
        .filter_map(|record| {
            let record = String::from_utf8_lossy(record);
            let (sha, selector) = record.trim_start_matches('\n').split_once('\x1f')?;
            let moved: i64 = selector
                .rsplit_once('{')?
                .1
                .strip_suffix('}')?
                .parse()
                .ok()?;
            Some((sha.to_owned(), moved))
        })
        .find(|(_, moved)| *moved <= at)
        .map(|(sha, _)| sha)
}

fn text(bytes: Vec<u8>) -> String {
    String::from_utf8_lossy(&bytes).trim().to_owned()
}

/// Whether `root` is in a work tree, and its HEAD when it has one.
fn head(git: &Git) -> Option<Option<String>> {
    let inside = git.read(&["rev-parse", "--is-inside-work-tree"]).ok()?;
    if text(inside) != "true" {
        return None;
    }
    Some(
        git.read(&["rev-parse", "--quiet", "--verify", "HEAD"])
            .ok()
            .map(text)
            .filter(|head| !head.is_empty()),
    )
}

fn log(git: &Git, extra: &[&str], limit: usize, identity: &Identity) -> Vec<Commit> {
    let limit = format!("-n{limit}");
    let mut args = vec![
        "log",
        &limit,
        "--no-color",
        "--no-renames",
        "--relative",
        "-z",
        "--numstat",
        LOG_FORMAT,
    ];
    args.extend_from_slice(extra);
    args.extend(["--", "."]);
    git.read_listing(&args)
        .map(|output| parse_log(&output, identity))
        .unwrap_or_default()
}

/// What `diff_args` changes, file by file, with the hunks of the files a
/// paper can be written in located.
fn changes(git: &Git, diff_args: &[&str]) -> Vec<Change> {
    let mut args = vec!["diff", "--numstat", "-z", "--no-renames", "--relative"];
    args.extend_from_slice(diff_args);
    args.extend(["--", "."]);
    let stats = git
        .read_listing(&args)
        .map(|output| parse_numstat(&output))
        .unwrap_or_default();
    let written: Vec<&FileStat> = stats
        .iter()
        .filter(|stat| holds_sections(&stat.path) && stat.added.is_some())
        .take(MAX_HUNK_FILES)
        .collect();
    let lines: u64 = written
        .iter()
        .map(|stat| u64::from(stat.added.unwrap_or(0)) + u64::from(stat.removed.unwrap_or(0)))
        .sum();
    let mut hunks = BTreeMap::new();
    if !written.is_empty() && lines <= MAX_DIFF_LINES {
        let mut args = vec![
            "diff",
            "-U0",
            "--no-prefix",
            "--no-color",
            "--no-ext-diff",
            "--no-textconv",
            "--no-renames",
            "--relative",
        ];
        args.extend_from_slice(diff_args);
        args.push("--");
        args.extend(written.iter().map(|stat| stat.path.as_str()));
        // A diff over Git's capture limit only loses its line positions.
        if let Ok(diff) = git.read(&args) {
            hunks = parse_hunks(&String::from_utf8_lossy(&diff));
        }
    }
    stats
        .into_iter()
        .map(|stat| Change {
            hunks: hunks.remove(&stat.path).unwrap_or_default(),
            path: stat.path,
            added: stat.added,
            removed: stat.removed,
            ..Change::default()
        })
        .collect()
}

/// Who committed to each path, newest first. The researcher's own commits
/// carry the name in `you`, whatever name each was made under.
fn authors<'a>(commits: &'a [Commit], you: Option<&str>) -> BTreeMap<&'a str, Vec<String>> {
    let mut found: BTreeMap<&str, Vec<String>> = BTreeMap::new();
    for commit in commits {
        let author = match you {
            Some(you) if commit.mine => you,
            _ => commit.author.as_str(),
        };
        for file in &commit.files {
            let names = found.entry(file.path.as_str()).or_default();
            if !names.iter().any(|name| name == author) {
                names.push(author.to_owned());
            }
        }
    }
    found
}

fn seconds(moment: &str) -> WorkbenchResult<i64> {
    chrono::DateTime::parse_from_rfc3339(moment)
        .map(|at| at.timestamp())
        .map_err(|_| WorkbenchError::invalid("Unknown moment"))
}

/// Whether the file at `path` changed at or after `since`. A file that is gone
/// is dated by the folder it was in, which changed when the file was removed.
fn changed_after(root: &Path, path: &str, since: std::time::SystemTime) -> bool {
    root.join(path)
        .ancestors()
        .take_while(|place| place.starts_with(root))
        .find_map(|place| std::fs::symlink_metadata(place).ok())
        .and_then(|found| found.modified().ok())
        // A file system without times leaves nothing to rule it out.
        .is_none_or(|modified| modified >= since)
}

/// What changed in `root` since `since`, an RFC 3339 time.
pub fn since_at(root: &Path, since: &str) -> WorkbenchResult<HistorySince> {
    let moment = seconds(since)?;
    let visit = std::time::UNIX_EPOCH
        + std::time::Duration::from_secs(u64::try_from(moment).unwrap_or_default());
    let at = format!("@{moment}");
    let mut view = HistorySince {
        since: since.to_owned(),
        ..HistorySince::default()
    };
    let Some(git) = Git::open(root) else {
        return Ok(view);
    };
    let Some(head) = head(&git) else {
        return Ok(view);
    };
    view.repository = true;
    let identity = identity(&git);
    view.you = identity.name.clone();

    if head.is_some() {
        if let Some(base) = head_at(&git, moment) {
            let range = format!("{base}..HEAD");
            view.commits = log(&git, &[&range], MAX_COMMITS + 1, &identity);
            view.base = Some(base);
        } else {
            // A reflog that starts after the visit, as in a later clone, leaves
            // only the commits' own dates.
            let since_arg = format!("--since={at}");
            view.commits = log(&git, &[&since_arg], MAX_COMMITS + 1, &identity);
            let before = format!("--before={at}");
            view.base = git
                .read(&["rev-list", "-1", &before, "HEAD", "--"])
                .ok()
                .map(text)
                .filter(|sha| !sha.is_empty());
        }
        view.truncated = view.commits.len() > MAX_COMMITS;
        view.commits.truncate(MAX_COMMITS);
    }
    let empty = match &head {
        Some(head) if head.len() == 64 => EMPTY_TREE_SHA256,
        _ => EMPTY_TREE_SHA1,
    };
    let base = view.base.clone().unwrap_or_else(|| empty.to_owned());
    view.changes = changes(&git, &[&base]);

    let uncommitted: BTreeSet<String> = match &head {
        Some(_) => git
            .read_listing(&[
                "diff",
                "--name-only",
                "-z",
                "--no-renames",
                "--relative",
                "HEAD",
                "--",
                ".",
            ])
            .map(|output| {
                output
                    .split(|byte| *byte == 0)
                    .filter(|path| !path.is_empty())
                    .map(|path| String::from_utf8_lossy(path).into_owned())
                    .collect()
            })
            .unwrap_or_default(),
        None => view
            .changes
            .iter()
            .map(|change| change.path.clone())
            .collect(),
    };
    let committed_by = authors(&view.commits, view.you.as_deref());
    for change in &mut view.changes {
        change.uncommitted = uncommitted.contains(&change.path);
        change.authors = committed_by
            .get(change.path.as_str())
            .cloned()
            .unwrap_or_default();
    }
    // The comparison is with the working tree, so it holds every edit not yet
    // committed, however old. Those made before the visit are not new.
    view.changes.retain(|change| {
        !change.uncommitted
            || committed_by.contains_key(change.path.as_str())
            || changed_after(root, &change.path, visit)
    });
    // New files Git does not track yet are changes too, with no line counts.
    if let Ok(output) = git.read_listing(&[
        "ls-files",
        "--others",
        "--exclude-standard",
        "-z",
        "--",
        ".",
    ]) {
        let untracked: Vec<String> = output
            .split(|byte| *byte == 0)
            .filter(|path| !path.is_empty())
            .map(|path| String::from_utf8_lossy(path).into_owned())
            .filter(|path| changed_after(root, path, visit))
            .collect();
        view.truncated |= untracked.len() > MAX_UNTRACKED;
        view.changes.extend(
            untracked
                .into_iter()
                .take(MAX_UNTRACKED)
                .map(|path| Change {
                    path,
                    uncommitted: true,
                    untracked: true,
                    ..Change::default()
                }),
        );
    }

    if let Some(status) = repository::inspect(root).filter(|status| status.behind > 0) {
        if let Some(upstream) = status.upstream {
            let range = format!("HEAD..refs/remotes/{upstream}");
            view.incoming = log(&git, &[&range], MAX_INCOMING, &identity);
            let merged = format!("HEAD...refs/remotes/{upstream}");
            view.incoming_changes = changes(&git, &[&merged]);
            let incoming_by = authors(&view.incoming, view.you.as_deref());
            for change in &mut view.incoming_changes {
                change.authors = incoming_by
                    .get(change.path.as_str())
                    .cloned()
                    .unwrap_or_default();
            }
            view.upstream = Some(upstream);
        }
    }
    Ok(view)
}

/// One page of the project's commits, newest first, after skipping `skip`.
pub fn page_at(root: &Path, skip: usize) -> HistoryPage {
    let Some(git) = Git::open(root) else {
        return HistoryPage::default();
    };
    let Some(head) = head(&git) else {
        return HistoryPage::default();
    };
    if head.is_none() {
        return HistoryPage {
            repository: true,
            ..HistoryPage::default()
        };
    }
    let identity = identity(&git);
    let skip = format!("--skip={skip}");
    let mut commits = log(&git, &[&skip], PAGE + 1, &identity);
    let more = commits.len() > PAGE;
    commits.truncate(PAGE);
    HistoryPage {
        repository: true,
        commits,
        more,
    }
}

/// What changed in a project's folder since `since`.
pub fn since(store: &Store, workspace_id: &str, since: &str) -> WorkbenchResult<HistorySince> {
    valid_id(workspace_id)?;
    since_at(&root(store, workspace_id)?, since)
}

/// One page of a project's commits.
pub fn page(store: &Store, workspace_id: &str, skip: usize) -> WorkbenchResult<HistoryPage> {
    valid_id(workspace_id)?;
    Ok(page_at(&root(store, workspace_id)?, skip))
}

#[cfg(test)]
mod tests;
