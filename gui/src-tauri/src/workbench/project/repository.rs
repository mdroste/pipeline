//! Read-only view of the Git repository a project folder lives in.
//!
//! Status is computed from the local clone only. The single network operation
//! is `fetch`, which runs only when the researcher asks for it and uses their
//! own Git credentials. Nothing here commits, pushes, or changes the working
//! tree, and remote URLs are reduced to host/owner/name so embedded
//! credentials never leave this module. A folder's own Git config has no effect
//! here, the fetch included: it may be a folder the researcher only unpacked, and
//! this page offers the fetch as a look at the remote. So the fetch can fail where
//! a terminal succeeds, when a repository needs its own connection settings, and
//! its error says so. Changes the researcher asks for live in `version_control`.
use super::tasks::git_fetch;
use super::version_control::{explain_failure, Git};
use super::{root, scope, Store, WorkbenchError, WorkbenchResult};
use serde::Serialize;
use std::fs;
use std::path::{Path, PathBuf};

const RECENT_COMMITS: usize = 30;
const INCOMING_COMMITS: usize = 20;
const CHANGED_PATHS: usize = 5;

/// Runs Git with the given arguments in the repository being inspected.
pub(super) type GitRunner<'a> = dyn Fn(&[&str]) -> WorkbenchResult<Vec<u8>> + 'a;

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RepositoryRemote {
    pub name: String,
    /// Empty, like `owner` and `repo`, for an address that can't be reduced to
    /// them, such as a shared-drive path. Such a remote still works.
    pub host: String,
    pub owner: String,
    pub repo: String,
    /// `github` or `bitbucket`; None for any other host.
    pub provider: Option<String>,
    /// Browsable address, present only for hosts whose URL layout is known.
    pub web_url: Option<String>,
}
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RepositoryCommit {
    pub sha: String,
    pub author: String,
    pub date: String,
    pub subject: String,
}
#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RepositoryStatus {
    pub remote_head: Option<String>,
    /// None while HEAD is detached.
    pub branch: Option<String>,
    /// None before the first commit.
    pub head: Option<String>,
    /// None when the branch tracks nothing, or tracks a remote branch that no
    /// longer exists, so the page offers to publish it.
    pub upstream: Option<String>,
    /// The tracked name when its remote branch is gone. It still says which
    /// remote the branch belongs to.
    pub missing_upstream: Option<String>,
    /// Relative to `upstream` as of the last fetch.
    pub ahead: u32,
    pub behind: u32,
    pub fetched_at: Option<String>,
    pub changed: u32,
    pub untracked: u32,
    pub conflicts: u32,
    pub changed_paths: Vec<String>,
    /// The remote this branch publishes to. None when there is no remote, or when
    /// `destination_needed`.
    pub remote: Option<RepositoryRemote>,
    /// There are several remotes, and nothing says which one this branch uses.
    /// Nothing is published until the researcher chooses.
    pub destination_needed: bool,
    /// Where Push sends this branch, when `remote` has a separate push address.
    pub push_remote: Option<RepositoryRemote>,
    /// Recent commits on HEAD that touch the project folder, newest first.
    pub commits: Vec<RepositoryCommit>,
    /// Commits on `upstream` that HEAD does not have, as of the last fetch.
    pub incoming: Vec<RepositoryCommit>,
}

fn text(bytes: Vec<u8>) -> String {
    String::from_utf8_lossy(&bytes).trim().to_string()
}

/// Where Bitbucket takes SSH. Its site and HTTPS addresses stay at bitbucket.org.
const BITBUCKET_SSH: &str = "ssh.bitbucket.org";

/// Reduces a remote URL to its host, owner, and repository name.
pub(super) fn parse_remote(name: &str, url: &str) -> Option<RepositoryRemote> {
    let url = url.trim();
    let (host, path) = if let Some((_, rest)) = url.split_once("://") {
        let (authority, path) = rest.split_once('/')?;
        // Drop any user[:password]@ prefix and a port.
        let host = authority.rsplit('@').next()?;
        (host.split(':').next()?, path)
    } else {
        // scp-like syntax: [user@]host:path
        let (authority, path) = url.split_once(':')?;
        (authority.rsplit('@').next()?, path)
    };
    let path = path.trim_matches('/');
    let path = path.strip_suffix(".git").unwrap_or(path);
    let (owner, repo) = match path.rsplit_once('/') {
        Some((owner, repo)) => (owner, repo),
        None => ("", path),
    };
    let plain = |value: &str, extra: &str| {
        !value.is_empty()
            && value
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || extra.contains(c))
    };
    if !plain(host, ".-") || !plain(repo, "._-") {
        return None;
    }
    let host = host.to_ascii_lowercase();
    let provider = match host.as_str() {
        "github.com" if plain(owner, "-") => Some("github"),
        "bitbucket.org" | BITBUCKET_SSH if plain(owner, "._-") => Some("bitbucket"),
        "git.overleaf.com" if owner.is_empty() => Some("overleaf"),
        _ => None,
    };
    Some(RepositoryRemote {
        name: name.to_string(),
        web_url: provider.map(|provider| {
            if provider == "overleaf" {
                format!("https://www.overleaf.com/project/{repo}")
            } else {
                let site = if host == BITBUCKET_SSH {
                    "bitbucket.org"
                } else {
                    &host
                };
                format!("https://{site}/{owner}/{repo}")
            }
        }),
        provider: provider.map(str::to_string),
        host,
        owner: owner.to_string(),
        repo: repo.to_string(),
    })
}

/// The one status read of a refresh. Its NUL-separated entries feed both the
/// branch summary here and the file list in `version_control::status`.
pub(super) const STATUS_ARGS: [&str; 7] = [
    "status",
    "--porcelain=v2",
    "--branch",
    "-z",
    "--untracked-files=normal",
    "--",
    ".",
];

/// Parses `git status --porcelain=v2 --branch -z` output.
pub(super) fn parse_status(output: &str) -> RepositoryStatus {
    let mut status = RepositoryStatus::default();
    let mut path = |line: &str, fields: usize| {
        if status.changed_paths.len() < CHANGED_PATHS {
            if let Some(path) = line.splitn(fields, ' ').last() {
                status.changed_paths.push(path.to_string());
            }
        }
    };
    let mut changed = 0;
    let mut untracked = 0;
    let mut conflicts = 0;
    let mut header = Vec::new();
    let mut entries = output.split('\0');
    while let Some(line) = entries.next() {
        if let Some(rest) = line.strip_prefix("# ") {
            header.push(rest.to_string());
        } else if line.starts_with("1 ") {
            changed += 1;
            path(line, 9);
        } else if line.starts_with("2 ") {
            changed += 1;
            path(line, 10);
            // A rename's original path is its own entry, and may look like one.
            entries.next();
        } else if line.starts_with("u ") {
            conflicts += 1;
            path(line, 11);
        } else if line.starts_with("? ") {
            untracked += 1;
            path(line, 2);
        }
    }
    status.changed = changed;
    status.untracked = untracked;
    status.conflicts = conflicts;
    let mut compared = false;
    for line in header {
        if let Some(oid) = line.strip_prefix("branch.oid ") {
            status.head = (oid != "(initial)").then(|| oid.chars().take(40).collect());
        } else if let Some(head) = line.strip_prefix("branch.head ") {
            status.branch = (head != "(detached)").then(|| head.to_string());
        } else if let Some(upstream) = line.strip_prefix("branch.upstream ") {
            status.upstream = Some(upstream.to_string());
        } else if let Some(counts) = line.strip_prefix("branch.ab ") {
            let mut parts = counts.split(' ');
            let number = |part: Option<&str>| {
                part.and_then(|p| p.get(1..))
                    .and_then(|p| p.parse::<u32>().ok())
                    .unwrap_or(0)
            };
            status.ahead = number(parts.next());
            status.behind = number(parts.next());
            compared = true;
        }
    }
    // Git prints no counts when the tracked ref doesn't exist, which happens
    // after cloning an empty repository or when the remote branch was deleted.
    if !compared {
        status.missing_upstream = status.upstream.take();
    }
    status
}

const LOG_FORMAT: &str = "--pretty=format:%H%x1f%an%x1f%aI%x1f%s%x1e";
pub(super) fn parse_log(output: &str) -> Vec<RepositoryCommit> {
    output
        .split('\u{1e}')
        .filter_map(|record| {
            let mut fields = record.trim_start_matches(['\n', '\r']).split('\u{1f}');
            Some(RepositoryCommit {
                sha: fields.next().filter(|sha| !sha.is_empty())?.to_string(),
                author: fields.next()?.to_string(),
                date: fields.next()?.to_string(),
                subject: fields.next()?.chars().take(200).collect(),
            })
        })
        .collect()
}

/// The repository state of `root`, or None when it is not inside a Git work tree
/// (or Git is not installed).
pub fn inspect(root: &Path) -> Option<RepositoryStatus> {
    // This makes about seven calls for each Overview load.
    let direct = Git::open(root)?;
    inspect_with(root, &|args| direct.read_for_status(args))
}

/// `inspect` over a caller's way of running Git in `root`.
pub(super) fn inspect_with(root: &Path, run: &GitRunner<'_>) -> Option<RepositoryStatus> {
    let inside = run(&["rev-parse", "--is-inside-work-tree"]).ok()?;
    if text(inside) != "true" {
        return None;
    }
    let output = run(&STATUS_ARGS).ok()?;
    let git_dir = run(&["rev-parse", "--absolute-git-dir"]).ok().map(text);
    Some(status_from(
        root,
        &String::from_utf8_lossy(&output),
        git_dir.as_deref(),
        run,
        None,
    ))
}

/// The summary for one status read, with its recent commits and remote.
/// `urls`, from `remote_urls`, saves asking Git for the remote's address.
pub(super) fn status_from(
    root: &Path,
    output: &str,
    git_dir: Option<&str>,
    run: &GitRunner<'_>,
    urls: Option<&[(String, String)]>,
) -> RepositoryStatus {
    let mut status = parse_status(output);
    let selected = selected_destination(run, status.branch.as_deref());
    if let Some(Destination { remote, branch }) = &selected {
        let target = format!("{remote}/{branch}");
        status.upstream = None;
        status.ahead = 0;
        status.behind = 0;
        let reference = format!("HEAD...refs/remotes/{target}");
        if let Ok(counts) = run(&["rev-list", "--left-right", "--count", &reference, "--"]) {
            let counts = text(counts);
            let mut counts = counts.split_whitespace();
            status.ahead = counts.next().and_then(|s| s.parse().ok()).unwrap_or(0);
            status.behind = counts.next().and_then(|s| s.parse().ok()).unwrap_or(0);
            status.upstream = Some(target);
        } else {
            status.missing_upstream = Some(target);
        }
    }
    let remotes = remote_names(run);
    let remote = match selected {
        Some(selected) => Some(selected.remote),
        None => followed_remote(&status, &remotes, run),
    };
    status.destination_needed = remote.is_none() && !remotes.is_empty();
    // A branch can track a local one, which no pull or push reaches. To a remote it
    // is a branch that was never published.
    if let (Some(name), Some(target)) = (&remote, &status.upstream) {
        if !target.starts_with(&format!("{name}/")) {
            status.upstream = None;
            status.ahead = 0;
            status.behind = 0;
        }
    }
    let limit = format!("-n{RECENT_COMMITS}");
    if status.head.is_some() {
        if let Ok(log) = run(&["log", &limit, "--no-color", LOG_FORMAT, "--", "."]) {
            status.commits = parse_log(&String::from_utf8_lossy(&log));
        }
    }
    if let Some(target) = status.upstream.as_ref().filter(|_| status.behind > 0) {
        let limit = format!("-n{INCOMING_COMMITS}");
        let range = format!("HEAD..refs/remotes/{target}");
        if let Ok(log) = run(&["log", &limit, "--no-color", LOG_FORMAT, &range, "--"]) {
            status.incoming = parse_log(&String::from_utf8_lossy(&log));
        }
    }
    status.remote_head = status
        .upstream
        .as_ref()
        .and_then(|target| run(&["rev-parse", "--verify", &format!("refs/remotes/{target}")]).ok())
        .map(text)
        .map(|s| s.trim().to_string());
    if let Some(name) = &remote {
        let listed = urls.and_then(|urls| urls.iter().find(|(listed, _)| listed == name));
        let url = match listed {
            Some((_, url)) => Some(url.clone()),
            None => run(&["remote", "get-url", name]).ok().map(text),
        };
        let reduced = |url: &str| parse_remote(name, url).unwrap_or_else(|| unreduced_remote(name));
        // Compared as places: SSH for pushing and HTTPS for the rest is one place.
        let place = |url: &str| match reduced(url) {
            remote if remote.host.is_empty() => url.to_string(),
            remote => {
                let host = remote.host.replace(BITBUCKET_SSH, "bitbucket.org");
                format!("{host}/{}/{}", remote.owner, remote.repo)
            }
        };
        let url = url.unwrap_or_default();
        let pushes = text(run(&["remote", "get-url", "--push", "--all", name]).unwrap_or_default());
        let elsewhere = pushes.lines().find(|push| place(push) != place(&url));
        status.push_remote = elsewhere.map(reduced);
        status.remote = Some(reduced(&url));
    }
    let fetched_remote =
        text(run(&["config", "--get", "pipeline.lastFetchedRemote"]).unwrap_or_default());
    if let Some(dir) = git_dir.filter(|_| remote.as_deref() == Some(fetched_remote.trim())) {
        status.fetched_at = fs::metadata(root.join(dir).join("FETCH_HEAD"))
            .and_then(|meta| meta.modified())
            .ok()
            .map(|at| chrono::DateTime::<chrono::Utc>::from(at).to_rfc3339());
    }
    status
}

fn remote_names(run: &GitRunner<'_>) -> Vec<String> {
    let names = text(run(&["remote"]).unwrap_or_default());
    names.lines().map(str::to_string).collect()
}

/// The remote the current branch publishes to, or what to do when there is none.
/// Never a guess: see `followed_remote`.
pub(super) fn remote_name(status: &RepositoryStatus, unconnected: &str) -> WorkbenchResult<String> {
    if let Some(remote) = &status.remote {
        return Ok(remote.name.clone());
    }
    Err(match &status.branch {
        _ if !status.destination_needed => WorkbenchError::invalid(unconnected),
        None => WorkbenchError::invalid("Switch to a branch first."),
        Some(branch) => {
            let mut error = WorkbenchError::invalid(format!(
                "This repository has more than one remote, and none is chosen for {branch}. \
                 Open Remote destinations in Version control, select where {branch} goes, then \
                 try again."
            ));
            error.code = "git_no_destination".into();
            error
        }
    })
}

/// The remote of a branch with no chosen destination: the one it tracks, else the
/// only one there is. With several remotes, one of them can be public, so a branch
/// that follows none of them has no remote until the researcher chooses. Neither a
/// remote's name nor another branch's choice says where an unpublished draft goes.
fn followed_remote(
    status: &RepositoryStatus,
    remotes: &[String],
    run: &GitRunner<'_>,
) -> Option<String> {
    if let [only] = remotes {
        return Some(only.clone());
    }
    let branch = status.branch.as_deref()?;
    status
        .upstream
        .as_ref()
        .or(status.missing_upstream.as_ref())?;
    // The researcher chose a remote for it that has since been renamed or removed.
    if chosen_destination(run, branch).is_some() {
        return None;
    }
    let value = |key: &str| Some(text(run(&["config", "--get", key]).ok()?));
    // Git's own record, not the start of the upstream's name: a branch can track
    // a local branch called `journal/draft`.
    let tracked = value(&format!("branch.{branch}.remote"))?;
    // Git can be told to push elsewhere than it pulls from. Then neither answers.
    let push = value(&format!("branch.{branch}.pushRemote"));
    let push = push.or_else(|| value("remote.pushDefault"));
    if push.is_some_and(|push| push != tracked) {
        return None;
    }
    remotes.contains(&tracked).then_some(tracked)
}

/// Where the researcher chose to publish a branch.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Destination {
    pub(super) remote: String,
    pub(super) branch: String,
}

/// The setting that holds `branch`'s destination, as `<remote> <branch> <local
/// branch>`. One value, so a remote is never read with another choice's branch, and
/// in the branch's own section, which Git deletes with the branch. Git copies that
/// section with `git branch -c`, so the value says which branch it was chosen for.
pub(super) fn destination_key(branch: &str) -> String {
    format!("branch.{branch}.pipelineDestination")
}

/// The destination chosen for `current`, when its remote still exists. A choice
/// belongs to the branch it was made on, remote and branch together: publishing a
/// draft must never reach the remote or the branch chosen for `main`.
///
/// Earlier versions kept one choice for the whole repository (`EARLIER_KEYS`), with
/// the branch it was made on. It still holds for that branch until the researcher
/// chooses again there, which removes it, so an earlier version opened later finds
/// no choice of its own to apply to every branch. In the reverse case, an earlier
/// version that chooses again writes only those keys: this branch's own choice
/// still wins here, and choosing here again removes them. A choice recorded without
/// its branch applies only to a branch of the same name.
pub(super) fn selected_destination(
    run: &GitRunner<'_>,
    current: Option<&str>,
) -> Option<Destination> {
    chosen_destination(run, current?).filter(|chosen| remote_names(run).contains(&chosen.remote))
}

/// `selected_destination`, whether or not its remote is still there.
fn chosen_destination(run: &GitRunner<'_>, current: &str) -> Option<Destination> {
    let value = |key: &str| {
        let value = text(run(&["config", "--get", key]).ok()?);
        (!value.is_empty()).then_some(value)
    };
    let own = value(&destination_key(current));
    let own: Vec<&str> = own.iter().flat_map(|own| own.split(' ')).collect();
    let (remote, branch) = match own[..] {
        [remote, branch] => (remote.to_string(), branch.to_string()),
        [remote, branch, local] if local == current => (remote.to_string(), branch.to_string()),
        _ if earlier_choice_owner(run)? == current => {
            (value("pipeline.remote")?, value("pipeline.remoteBranch")?)
        }
        _ => return None,
    };
    Some(Destination { remote, branch })
}

/// Where earlier versions kept a repository's one destination.
pub(super) const EARLIER_KEYS: [&str; 3] = [
    "pipeline.remote",
    "pipeline.remoteBranch",
    "pipeline.localBranch",
];

/// The branch that an earlier version's choice belongs to.
pub(super) fn earlier_choice_owner(run: &GitRunner<'_>) -> Option<String> {
    ["pipeline.localBranch", "pipeline.remoteBranch"]
        .iter()
        .find_map(|key| Some(text(run(&["config", "--get", key]).ok()?)))
        .filter(|owner| !owner.is_empty())
}

/// A remote whose address can't be reduced to host, owner, and name.
fn unreduced_remote(name: &str) -> RepositoryRemote {
    RepositoryRemote {
        name: name.into(),
        host: String::new(),
        owner: String::new(),
        repo: String::new(),
        provider: None,
        web_url: None,
    }
}

pub(super) fn list_remotes(run: &GitRunner<'_>) -> Vec<RepositoryRemote> {
    let names = text(run(&["remote"]).unwrap_or_default());
    names
        .lines()
        .map(|name| {
            let url = text(run(&["remote", "get-url", name]).unwrap_or_default());
            parse_remote(name, &url).unwrap_or_else(|| unreduced_remote(name))
        })
        .collect()
}

/// `list_remotes`, from the addresses `remote_urls` read.
pub(super) fn remotes_from(urls: &[(String, String)]) -> Vec<RepositoryRemote> {
    urls.iter()
        .map(|(name, url)| parse_remote(name, url).unwrap_or_else(|| unreduced_remote(name)))
        .collect()
}

/// What the config says about the remotes `git remote -v` lists.
pub(super) struct RemoteConfig<'a> {
    /// Whether the repository's own config names the remote. `git remote get-url`
    /// refuses any other.
    pub(super) in_repository: &'a dyn Fn(&str) -> bool,
    /// The partial-clone filter `git remote -v` prints after the address.
    pub(super) filter: &'a dyn Fn(&str) -> Option<String>,
}

/// Each remote's name and first address, in `git remote` order, from one
/// `git remote -v`, as `git remote` and one `git remote get-url` per name give
/// them (trimmed, as `list_remotes` reads them). Its lines are `name<TAB>address
/// (fetch)`, with ` [filter]` after a partial clone's, then one `name<TAB>address
/// (push)` per push address, sorted by name. Addresses may hold spaces, so only
/// the suffix is cut. The caller has checked that no address or filter spans
/// lines. None, so the caller asks Git per remote, whenever the listing might
/// not say exactly what those calls would:
/// - a line that isn't one name, one tab, and a payload with Git's suffix;
/// - a name `list_remotes` would read differently: empty, padded (it trims the
///   list), not UTF-8 or holding U+FFFD, or starting with `-`, which `get-url`
///   takes for an option;
/// - a remote with no address, which `get-url` answers with its own name, or
///   with lines apart or more than one fetch line;
/// - a remote only the researcher's own config names, which `get-url` refuses.
pub(super) fn remote_urls(
    listing: &[u8],
    config: &RemoteConfig<'_>,
) -> Option<Vec<(String, String)>> {
    const PUSH: &[u8] = b" (push)";
    let mut remotes: Vec<(String, Option<String>)> = Vec::new();
    if listing.is_empty() {
        return Some(Vec::new());
    }
    for line in listing.strip_suffix(b"\n")?.split(|byte| *byte == b'\n') {
        let tab = line.iter().position(|byte| *byte == b'\t')?;
        let (name, payload) = (&line[..tab], &line[tab + 1..]);
        if payload.contains(&b'\t') {
            return None;
        }
        let name = std::str::from_utf8(name).ok()?;
        if name.is_empty()
            || name.trim() != name
            || name.starts_with('-')
            || name.contains('\u{fffd}')
        {
            return None;
        }
        if remotes.last().is_none_or(|(last, _)| last != name) {
            if remotes.iter().any(|(seen, _)| seen == name) {
                return None;
            }
            remotes.push((name.to_string(), None));
        }
        if payload.ends_with(PUSH) {
            continue;
        }
        let mut suffix = " (fetch)".to_string();
        if let Some(filter) = (config.filter)(name) {
            if filter.contains('\u{fffd}') {
                return None;
            }
            suffix.push_str(&format!(" [{filter}]"));
        }
        let url = payload.strip_suffix(suffix.as_bytes())?;
        let (_, first) = remotes.last_mut()?;
        if first.is_some() {
            return None;
        }
        *first = Some(String::from_utf8_lossy(url).trim().to_string());
    }
    remotes
        .into_iter()
        .map(|(name, url)| Some((name.clone(), url.filter(|_| (config.in_repository)(&name))?)))
        .collect()
}

/// Commits a fetch brought to the remote branch the project's branch follows.
#[derive(Debug, Clone, PartialEq)]
pub struct Arrived {
    /// The remote branch, such as `origin/main`.
    pub upstream: String,
    pub count: u32,
    /// The newest of them, newest first.
    pub commits: Vec<RepositoryCommit>,
}

/// What the remote branch `before` followed gained since then. Nothing when it
/// followed none, or the branch is where it was.
pub(super) fn arrived_since(before: &RepositoryStatus, run: &GitRunner<'_>) -> Option<Arrived> {
    let (upstream, old) = (before.upstream.as_ref()?, before.remote_head.as_ref()?);
    let new = text(run(&["rev-parse", "--verify", &format!("refs/remotes/{upstream}")]).ok()?);
    if new == *old {
        return None;
    }
    let range = format!("{old}..{new}");
    let count: u32 = text(run(&["rev-list", "--count", &range, "--"]).ok()?)
        .parse()
        .ok()?;
    if count == 0 {
        return None;
    }
    let limit = format!("-n{INCOMING_COMMITS}");
    let commits = run(&["log", &limit, "--no-color", LOG_FORMAT, &range, "--"])
        .map(|log| parse_log(&String::from_utf8_lossy(&log)))
        .unwrap_or_default();
    Some(Arrived {
        upstream: upstream.clone(),
        count,
        commits,
    })
}

/// `fetch_reporting`, for a caller that only wants the status after it.
#[cfg(all(test, unix))]
pub fn fetch(root: &Path) -> WorkbenchResult<RepositoryStatus> {
    fetch_reporting(root, &mut None)
}

/// Updates remote-tracking refs from the project's remote. The working tree, index,
/// and local branches are left alone. `arrived` receives the commits it brought to the
/// remote branch, even when it then fails.
pub fn fetch_reporting(
    root: &Path,
    arrived: &mut Option<Arrived>,
) -> WorkbenchResult<RepositoryStatus> {
    let status = inspect(root)
        .ok_or_else(|| WorkbenchError::invalid("The project folder is not a Git repository"))?;
    let direct = Git::open(root).ok_or_else(|| WorkbenchError::invalid("Git is not installed"))?;
    let remote = remote_name(&status, "This repository has no remote to check")?;
    let advice = direct
        .guard()?
        .fetch_advice()
        .map_or_else(String::new, |advice| format!("{advice} "));
    let fetched = git_fetch(root, &["--quiet", "--no-tags"], &remote)
        .map_err(|error| {
            WorkbenchError::invalid(format!(
                "The remote could not be checked. {advice}{}",
                explain_failure(&error.message, status.remote.as_ref())
            ))
        })
        .and_then(|_| direct.record_fetch(&remote));
    *arrived = arrived_since(&status, &|args| direct.read(args));
    fetched?;
    inspect(root)
        .ok_or_else(|| WorkbenchError::invalid("The project folder is not a Git repository"))
}

/// The project's folder, or None when no folder is attached.
pub fn repository_root(store: &Store, workspace_id: &str) -> WorkbenchResult<Option<PathBuf>> {
    scope(store, workspace_id)?;
    if store.workspace(workspace_id)?.root.is_none() {
        return Ok(None);
    }
    root(store, workspace_id).map(Some)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn incoming_commits_follow_the_selected_destination_with_or_without_a_git_upstream() {
        let temp = tempfile::tempdir().unwrap();
        let git = |args: &[&str]| {
            let output = std::process::Command::new("git")
                .current_dir(temp.path())
                .args([
                    "-c",
                    "user.name=Fixture",
                    "-c",
                    "user.email=fixture@example.invalid",
                    "-c",
                    "commit.gpgsign=false",
                ])
                .args(args)
                .output()
                .unwrap();
            assert!(
                output.status.success(),
                "{}",
                String::from_utf8_lossy(&output.stderr)
            );
            String::from_utf8(output.stdout).unwrap().trim().to_owned()
        };
        git(&["init", "--initial-branch=main"]);
        git(&["commit", "--allow-empty", "-m", "base"]);
        let base = git(&["rev-parse", "HEAD"]);
        let tree = git(&["rev-parse", "HEAD^{tree}"]);
        let incoming = git(&[
            "commit-tree",
            &tree,
            "-p",
            &base,
            "-m",
            "selected remote change",
        ]);
        git(&[
            "remote",
            "add",
            "origin",
            "https://example.invalid/origin.git",
        ]);
        git(&[
            "remote",
            "add",
            "other",
            "https://example.invalid/other.git",
        ]);
        git(&["update-ref", "refs/remotes/origin/main", &base]);
        git(&["update-ref", "refs/remotes/other/review", &incoming]);
        git(&["branch", "--set-upstream-to=origin/main", "main"]);
        git(&["config", "pipeline.remote", "other"]);
        git(&["config", "pipeline.remoteBranch", "review"]);
        git(&["config", "pipeline.localBranch", "main"]);
        for upstream in [true, false] {
            if !upstream {
                git(&["branch", "--unset-upstream"]);
            }
            let status = inspect(temp.path()).unwrap();
            assert_eq!(status.upstream.as_deref(), Some("other/review"));
            assert_eq!(status.behind, 1);
            assert_eq!(
                status
                    .incoming
                    .iter()
                    .map(|c| c.sha.as_str())
                    .collect::<Vec<_>>(),
                vec![incoming.as_str()]
            );
        }
        // Two more commits reach the remote branch, as a fetch would bring them.
        let before = inspect(temp.path()).unwrap();
        let direct = Git::open(temp.path()).unwrap();
        let read: &GitRunner<'_> = &|args| direct.read(args);
        assert_eq!(arrived_since(&before, read), None);
        let second = git(&["commit-tree", &tree, "-p", &incoming, "-m", "Add table 3"]);
        let third = git(&["commit-tree", &tree, "-p", &second, "-m", "Fix the seed"]);
        git(&["update-ref", "refs/remotes/other/review", &third]);
        let arrived = arrived_since(&before, read).unwrap();
        assert_eq!(arrived.upstream, "other/review");
        assert_eq!(arrived.count, 2);
        assert_eq!(
            arrived
                .commits
                .iter()
                .map(|c| c.subject.as_str())
                .collect::<Vec<_>>(),
            ["Fix the seed", "Add table 3"]
        );
        // Merging what arrived does not make it arrive again.
        git(&["merge", "--ff-only", "other/review"]);
        assert_eq!(arrived_since(&inspect(temp.path()).unwrap(), read), None);
    }
    #[cfg(unix)]
    use std::process::Command;

    #[cfg(unix)]
    fn run(dir: &Path, args: &[&str]) {
        let status = Command::new("git")
            .args([
                "-c",
                "user.name=Ada Author",
                "-c",
                "user.email=ada@example.org",
            ])
            .args([
                "-c",
                "init.defaultBranch=main",
                "-c",
                "commit.gpgsign=false",
            ])
            .args(args)
            .current_dir(dir)
            .output()
            .unwrap();
        assert!(
            status.status.success(),
            "git {args:?}: {}",
            String::from_utf8_lossy(&status.stderr)
        );
    }

    #[test]
    fn remote_urls_reduce_to_host_owner_and_name_without_credentials() {
        for url in [
            "git@github.com:mdroste/minwage.git",
            "https://github.com/mdroste/minwage",
            "https://someone:ghp_secret@github.com/mdroste/minwage.git",
            "ssh://git@github.com:22/mdroste/minwage.git",
        ] {
            let remote = parse_remote("origin", url).unwrap();
            assert_eq!(
                (
                    remote.host.as_str(),
                    remote.owner.as_str(),
                    remote.repo.as_str()
                ),
                ("github.com", "mdroste", "minwage"),
                "{url}"
            );
            assert_eq!(
                remote.web_url.as_deref(),
                Some("https://github.com/mdroste/minwage")
            );
            assert!(!serde_json::to_string(&remote).unwrap().contains("secret"));
        }
        let bitbucket = parse_remote("origin", "git@bitbucket.org:lab-team/minwage.git").unwrap();
        assert_eq!(bitbucket.provider.as_deref(), Some("bitbucket"));
        assert_eq!(
            bitbucket.web_url.as_deref(),
            Some("https://bitbucket.org/lab-team/minwage")
        );
        // Bitbucket takes SSH at its own host; its pages stay at bitbucket.org.
        let moved = parse_remote("origin", "git@ssh.bitbucket.org:lab-team/minwage.git").unwrap();
        assert_eq!(moved.host, "ssh.bitbucket.org");
        assert_eq!(moved.provider, bitbucket.provider);
        assert_eq!(moved.web_url, bitbucket.web_url);
        // Overleaf projects have a known browser URL, independent of Git auth.
        let overleaf = parse_remote("origin", "https://git.overleaf.com/64f0c0ffee").unwrap();
        assert_eq!(overleaf.host, "git.overleaf.com");
        assert_eq!(
            overleaf.web_url.as_deref(),
            Some("https://www.overleaf.com/project/64f0c0ffee")
        );
        assert!(parse_remote("origin", "/srv/git/local.git").is_none());
        assert!(parse_remote("origin", "https://github.com/a/b?x=<script>").is_none());
    }

    #[test]
    fn porcelain_status_counts_changes_and_reads_branch_tracking() {
        let status = parse_status(
            "# branch.oid 1111111111111111111111111111111111111111\0\
             # branch.head main\0\
             # branch.upstream origin/main\0\
             # branch.ab +2 -3\0\
             1 .M N... 100644 100644 100644 aaa bbb paper/main.tex\0\
             2 R. N... 100644 100644 100644 aaa bbb R100 analysis/new name.do\0\
             1 this old name looks like an entry.do\0\
             u UU N... 100644 100644 100644 100644 aaa bbb ccc output/table4.tex\0\
             ? data/scratch.csv\0\
             ! ignored.log\0",
        );
        assert_eq!(status.branch.as_deref(), Some("main"));
        assert_eq!(status.upstream.as_deref(), Some("origin/main"));
        assert_eq!((status.ahead, status.behind), (2, 3));
        assert_eq!(
            (status.changed, status.conflicts, status.untracked),
            (2, 1, 1)
        );
        assert_eq!(
            status.changed_paths,
            [
                "paper/main.tex",
                "analysis/new name.do",
                "output/table4.tex",
                "data/scratch.csv"
            ]
        );
        let detached = parse_status("# branch.oid (initial)\0# branch.head (detached)\0");
        assert_eq!((detached.head, detached.branch), (None, None));
    }

    #[cfg(unix)]
    #[test]
    fn a_folder_outside_any_repository_has_no_status() {
        let temp = tempfile::tempdir().unwrap();
        assert!(inspect(temp.path()).is_none());
        assert!(fetch(temp.path()).is_err());
    }

    #[cfg(unix)]
    #[test]
    fn inspects_a_clone_and_sees_coauthor_commits_only_after_an_explicit_fetch() {
        let temp = tempfile::tempdir().unwrap();
        let remote = temp.path().join("remote.git");
        let mine = temp.path().join("mine");
        let theirs = temp.path().join("theirs");
        fs::create_dir(&remote).unwrap();
        run(&remote, &["init", "--bare", "--initial-branch=main"]);
        run(temp.path(), &["clone", remote.to_str().unwrap(), "mine"]);
        fs::write(mine.join("paper.tex"), "Draft one").unwrap();
        run(&mine, &["add", "."]);
        run(&mine, &["commit", "-m", "First draft"]);
        run(&mine, &["push", "-u", "origin", "HEAD:main"]);

        // A coauthor pushes; the local clone has not looked yet.
        run(temp.path(), &["clone", remote.to_str().unwrap(), "theirs"]);
        fs::write(theirs.join("paper.tex"), "Draft two").unwrap();
        run(&theirs, &["commit", "-am", "Tighten the introduction"]);
        run(&theirs, &["push", "origin", "HEAD:main"]);

        fs::write(mine.join("notes.txt"), "scratch").unwrap();
        fs::write(mine.join("paper.tex"), "Draft one, edited").unwrap();
        let before = inspect(&mine).unwrap();
        assert_eq!(before.branch.as_deref(), Some("main"));
        assert_eq!(before.upstream.as_deref(), Some("origin/main"));
        assert_eq!((before.changed, before.untracked), (1, 1));
        assert_eq!((before.ahead, before.behind), (0, 0));
        assert_eq!(before.commits.len(), 1);
        assert_eq!(before.commits[0].subject, "First draft");
        assert_eq!(before.commits[0].author, "Ada Author");

        let mut arrived = None;
        let after = fetch_reporting(&mine, &mut arrived).unwrap();
        let arrived = arrived.unwrap();
        assert_eq!(
            (arrived.upstream.as_str(), arrived.count),
            ("origin/main", 1)
        );
        assert_eq!(arrived.commits[0].subject, "Tighten the introduction");
        assert_eq!(after.behind, 1);
        assert_eq!(after.incoming.len(), 1);
        assert_eq!(after.incoming[0].subject, "Tighten the introduction");
        assert!(after.fetched_at.is_some());
        // Fetching never touches the working tree or the local branch.
        assert_eq!(
            fs::read_to_string(mine.join("paper.tex")).unwrap(),
            "Draft one, edited"
        );
        assert_eq!(after.head, before.head);
    }
}
