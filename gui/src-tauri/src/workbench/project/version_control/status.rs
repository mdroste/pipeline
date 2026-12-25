//! Reads what the Version control page lists: changed files, branches, and any
//! unfinished merge.
use super::super::{files, WorkbenchResult, MAX_FILES};
use super::{repository, Git, GitIdentity, RepositoryStatus, MAX_LISTING};
use serde::Serialize;
use std::collections::{BTreeSet, HashMap};
use std::fs;
use std::path::Path;

/// GitHub refuses files over 100 MiB; other hosts are at least as strict in
/// practice for a repository of research data.
const LARGE_FILE: u64 = 100 * 1024 * 1024;
const MAX_LARGE_FILES: usize = 50;
/// Bounds the size checks of one refresh, over all new folders together.
const MAX_SIZED_FILES: usize = 5000;
const MAX_REMOTE_BRANCHES: usize = 300;
/// Bytes of folder names per `ls-files` call, well under Windows' 32,767.
const MAX_FOLDER_ARGUMENTS: usize = 16 * 1024;

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ChangedFile {
    pub path: String,
    /// Where a renamed file came from, when that is inside the project folder.
    pub old_path: Option<String>,
    /// `modified`, `added`, `deleted`, `renamed`, `copied`, `untracked`, or
    /// `conflicted`.
    pub status: String,
    pub staged: bool,
    pub unstaged: bool,
    /// A new folder Git reports as one entry.
    pub is_directory: bool,
    /// A submodule, whose contents belong to its own repository.
    pub is_submodule: bool,
    /// A new folder that is, or contains, a repository of its own. Committing it
    /// would record a pointer and none of its files.
    pub nested_repository: bool,
    /// How the two sides of a conflict differ, such as `both modified`.
    pub conflict: Option<String>,
    /// Bytes on the disk, for a file that is there. The page knows a file renamed
    /// elsewhere by it.
    pub size: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LargeFile {
    pub path: String,
    pub size: u64,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BranchInfo {
    pub name: String,
    pub current: bool,
    pub upstream: Option<String>,
    /// The remote branch to start from when this name has no local branch yet.
    pub remote_ref: Option<String>,
}

pub(super) struct Changes {
    pub(super) files: Vec<ChangedFile>,
    pub(super) truncated: bool,
}

pub(super) fn changes(git: &Git, prefix: &str) -> WorkbenchResult<Changes> {
    let output = git.read_listing(&[
        "status",
        "--porcelain=v2",
        "-z",
        "--untracked-files=normal",
        "--",
        ".",
    ])?;
    Ok(parse_changes(&String::from_utf8_lossy(&output), prefix))
}

fn conflict_label(xy: &str) -> &'static str {
    match xy {
        "DD" => "deleted on both sides",
        "AU" => "added here",
        "UD" => "deleted on the other side",
        "UA" => "added on the other side",
        "DU" => "deleted here",
        "AA" => "added on both sides",
        _ => "changed on both sides",
    }
}

/// Reduces a repository-relative path to one inside the project folder, and
/// drops Pipeline's own scratch folders, which are never project content. The
/// generated folder drops only while untracked: earlier builds could commit it,
/// and a tracked change or conflict there can stop a pull with no other sign.
fn project_path(path: &str, prefix: &str, tracked: bool) -> Option<String> {
    let trimmed = path.trim_end_matches('/');
    let inside = if prefix.is_empty() {
        trimmed
    } else if trimmed == prefix.trim_end_matches('/') {
        "."
    } else {
        trimmed.strip_prefix(prefix)?
    };
    let first = inside.split('/').next().unwrap_or(inside);
    let shown = !files::reserved_component(first) || (tracked && files::generated_component(first));
    shown.then(|| inside.to_string())
}

/// Parses `git status --porcelain=v2 -z`.
pub(super) fn parse_changes(output: &str, prefix: &str) -> Changes {
    let mut files = Vec::new();
    let mut total = 0;
    let mut entries = output.split('\0');
    while let Some(entry) = entries.next() {
        let tracked = |fields: usize| entry.splitn(fields, ' ').last().unwrap_or(entry);
        let xy = entry.get(2..4).unwrap_or("..");
        let (path, old_path, status) = match entry.as_bytes().first() {
            Some(b'1') => (tracked(9), None, tracked_status(xy)),
            Some(b'2') => {
                let status = if xy.contains('C') {
                    "copied"
                } else {
                    "renamed"
                };
                (tracked(10), entries.next(), status)
            }
            Some(b'u') => (tracked(11), None, "conflicted"),
            Some(b'?') => (tracked(2), None, "untracked"),
            _ => continue,
        };
        let tracked = status != "untracked";
        let Some(project) = project_path(path, prefix, tracked) else {
            continue;
        };
        total += 1;
        // A conflict always stays listed: it must be seen before any commit.
        if files.len() >= MAX_FILES && status != "conflicted" {
            continue;
        }
        let bytes = xy.as_bytes();
        let conflicted = status == "conflicted";
        files.push(ChangedFile {
            is_directory: status == "untracked" && path.ends_with('/'),
            // Only a tracked row has this field. An untracked row is `? <path>`,
            // so its later words belong to the file's name.
            is_submodule: tracked
                && entry
                    .split(' ')
                    .nth(2)
                    .is_some_and(|sub| sub.starts_with('S')),
            nested_repository: false,
            old_path: old_path.and_then(|old| project_path(old, prefix, tracked)),
            path: project,
            status: status.to_string(),
            staged: !conflicted && status != "untracked" && bytes[0] != b'.',
            unstaged: !conflicted && (status == "untracked" || bytes[1] != b'.'),
            conflict: conflicted.then(|| conflict_label(xy).to_string()),
            size: None,
        });
    }
    // Stable: Git's order is kept within conflicts and within the rest.
    files.sort_by_key(|file| file.status != "conflicted");
    Changes {
        truncated: total > files.len(),
        files,
    }
}

fn tracked_status(xy: &str) -> &'static str {
    if xy.starts_with('A') {
        "added"
    } else if xy.contains('D') {
        "deleted"
    } else {
        "modified"
    }
}

/// What `git add` would take from a new folder. Git names a repository inside
/// it with a trailing slash in place of that repository's files.
fn new_files_in(git: &Git, folder: &str) -> Option<Vec<u8>> {
    git.read_listing(&[
        "ls-files",
        "--others",
        "--exclude-standard",
        "-z",
        "--",
        folder,
    ])
    .ok()
}

fn lists_repository(listed: &str) -> bool {
    listed.split('\0').any(|path| path.ends_with('/'))
}

/// Whether committing this new folder would record a pointer to a repository.
/// A failed listing counts as yes: a refused commit can be tried again.
pub(super) fn holds_repository(git: &Git, folder: &str) -> bool {
    new_files_in(git, folder)
        .is_none_or(|listed| lists_repository(&String::from_utf8_lossy(&listed)))
}

/// What one refresh learned about the size of new files.
#[derive(Default)]
pub(super) struct LargeFiles {
    pub(super) found: Vec<LargeFile>,
    /// Some files went unchecked or unlisted, so `found` may be incomplete.
    pub(super) cut_short: bool,
    checked: usize,
}

impl LargeFiles {
    fn check(&mut self, git: &Git, path: &str) {
        if self.checked == MAX_SIZED_FILES {
            self.cut_short = true;
            return;
        }
        self.checked += 1;
        let Ok(meta) = fs::symlink_metadata(git.root.join(path)) else {
            return;
        };
        if !meta.is_file() || meta.len() <= LARGE_FILE {
            return;
        }
        if self.found.len() == MAX_LARGE_FILES {
            self.cut_short = true;
            return;
        }
        self.found.push(LargeFile {
            path: path.to_string(),
            size: meta.len(),
        });
    }
}

/// Marks new folders that hold a repository, and finds the new files too large
/// for a host, including those inside new folders. Every folder is marked, however
/// many files came before it. Files on their own rows go first, so one big folder
/// can't use up the checks.
pub(super) fn review_new_files(git: &Git, files: &mut [ChangedFile]) -> LargeFiles {
    let mut large = LargeFiles::default();
    let reviewed = |file: &ChangedFile| !matches!(file.status.as_str(), "deleted" | "conflicted");
    for file in files.iter().filter(|file| reviewed(file)) {
        if !file.is_directory {
            large.check(git, &file.path);
        }
    }
    let folders: Vec<usize> = (0..files.len())
        .filter(|&index| reviewed(&files[index]) && files[index].is_directory)
        .collect();
    // One listing for every new folder: a refresh runs every 15 seconds, and a
    // process per folder is slow on Windows. Arguments go in batches to stay
    // under the command-line limit.
    let mut batch: Vec<&str> = Vec::new();
    let mut listed = Vec::new();
    let mut length = 0;
    for (position, &index) in folders.iter().enumerate() {
        batch.push(&files[index].path);
        length += files[index].path.len() + 3;
        if length < MAX_FOLDER_ARGUMENTS && position + 1 < folders.len() {
            continue;
        }
        let mut args = vec!["ls-files", "--others", "--exclude-standard", "-z", "--"];
        args.append(&mut batch);
        length = 0;
        match git.read_listing(&args) {
            // Past the listing limit the rest is dropped without a word.
            Ok(output) if output.len() as u64 + 8192 > MAX_LISTING => {
                large.cut_short = true;
                listed.extend(output);
            }
            Ok(output) => listed.extend(output),
            Err(_) => large.cut_short = true,
        }
    }
    let listed = String::from_utf8_lossy(&listed);
    let paths: Vec<&str> = folders.iter().map(|&i| files[i].path.as_str()).collect();
    let (nested, inside) = group_new_files(&listed, &paths);
    for (&index, nested) in folders.iter().zip(nested) {
        files[index].nested_repository = nested;
    }
    for path in inside {
        large.check(git, path);
    }
    large
}

/// Which folders a combined `ls-files --others` listing shows holding a
/// repository, and the listed files, folder by folder. New folders never
/// hold one another, so each listed path belongs to at most one.
fn group_new_files<'a>(listed: &'a str, folders: &[&str]) -> (Vec<bool>, Vec<&'a str>) {
    let position: HashMap<&str, usize> = folders
        .iter()
        .enumerate()
        .map(|(index, folder)| (folder.trim_end_matches('/'), index))
        .collect();
    let mut nested = vec![false; folders.len()];
    let mut inside = vec![Vec::new(); folders.len()];
    for path in listed.split('\0').filter(|path| !path.is_empty()) {
        let owner = path
            .match_indices('/')
            .map(|(at, _)| &path[..at])
            .find_map(|prefix| position.get(prefix));
        let Some(&owner) = owner else {
            continue;
        };
        if path.ends_with('/') {
            nested[owner] = true;
        }
        inside[owner].push(path);
    }
    (nested, inside.into_iter().flatten().collect())
}

/// Local branches, plus remote branches with no local branch of the same name.
/// Every local branch is listed, the current one included; only the remote
/// branches are capped, since a large project's remote can have thousands.
pub(super) fn branches(git: &Git) -> Vec<BranchInfo> {
    let list = |refs: &[&str]| {
        let mut args = vec![
            "for-each-ref",
            "--sort=-committerdate",
            "--format=%(refname)%1f%(symref)%1f%(upstream:short)%1f%(HEAD)",
        ];
        args.extend(refs);
        git.read_text(&args)
    };
    let Ok(mut output) = list(&["refs/heads"]) else {
        return Vec::new();
    };
    let some = format!("--count={MAX_REMOTE_BRANCHES}");
    if let Ok(remote) = list(&[&some, "refs/remotes"]) {
        if !output.is_empty() && !output.ends_with('\n') {
            output.push('\n');
        }
        output.push_str(&remote);
    }
    parse_branches(&output)
}

fn parse_branches(output: &str) -> Vec<BranchInfo> {
    let mut local = Vec::new();
    let mut remote = Vec::new();
    for line in output.lines() {
        let fields: Vec<&str> = line.split('\u{1f}').collect();
        let [refname, symref, upstream, head] = fields[..] else {
            continue;
        };
        if let Some(name) = refname.strip_prefix("refs/heads/") {
            local.push(BranchInfo {
                name: name.to_string(),
                current: head == "*",
                upstream: (!upstream.is_empty()).then(|| upstream.to_string()),
                remote_ref: None,
            });
        } else if let Some(short) = refname.strip_prefix("refs/remotes/") {
            if symref.is_empty() {
                remote.push(short.to_string());
            }
        }
    }
    let seen: BTreeSet<String> = local.iter().map(|branch| branch.name.clone()).collect();
    let mut holders: HashMap<&str, usize> = HashMap::new();
    for (_, name) in remote.iter().filter_map(|short| short.split_once('/')) {
        *holders.entry(name).or_default() += 1;
    }
    // A name on several remotes is one branch on each, so each is listed with its
    // remote. So is every one when the list was cut short and may hide another.
    let cut_short = remote.len() >= MAX_REMOTE_BRANCHES;
    for short in &remote {
        let Some((_, name)) = short.split_once('/') else {
            continue;
        };
        if seen.contains(name) {
            continue;
        }
        let alone = !cut_short && holders[name] == 1;
        let shown = if alone { name } else { short.as_str() };
        if !local.iter().any(|branch| branch.name == shown) {
            local.push(BranchInfo {
                name: shown.to_string(),
                current: false,
                upstream: None,
                remote_ref: Some(short.clone()),
            });
        }
    }
    local
}

/// The unfinished operation, with the commit message Git prepared for it.
pub(super) fn operation(git: &Git) -> (Option<String>, Option<String>) {
    let Ok(dir) = git.read_text(&["rev-parse", "--absolute-git-dir"]) else {
        return (None, None);
    };
    operation_in(Path::new(dir.trim()))
}

/// `operation`, for a caller that already knows the Git directory.
pub(super) fn operation_in(dir: &Path) -> (Option<String>, Option<String>) {
    let operation = if dir.join("rebase-merge").exists() || dir.join("rebase-apply").exists() {
        "rebase"
    } else if dir.join("MERGE_HEAD").exists() {
        "merge"
    } else if dir.join("CHERRY_PICK_HEAD").exists() {
        "cherry-pick"
    } else if dir.join("REVERT_HEAD").exists() {
        "revert"
    } else {
        return (None, None);
    };
    let message = fs::read_to_string(dir.join("MERGE_MSG"))
        .ok()
        .and_then(|text| {
            let line = text.lines().next()?.trim().to_string();
            (!line.is_empty()).then_some(line)
        });
    (Some(operation.to_string()), message)
}

/// The author Git would record, when the researcher has set one up. Every read
/// lists the config first, and that listing answers in place of
/// `git config --get` when it has every scope. The read's own overrides never
/// touch `user.*`.
pub(super) fn identity(git: &Git) -> Option<GitIdentity> {
    let guard = git.guard().ok()?;
    let value = |key: &str| {
        let value = match guard.configured(key) {
            Some(value) => value.unwrap_or_default().to_string(),
            None => git.read_text(&["config", "--get", key]).ok()?,
        };
        let value = value.trim().to_string();
        (!value.is_empty()).then_some(value)
    };
    Some(GitIdentity {
        name: value("user.name")?,
        email: value("user.email")?,
    })
}

/// Commits on HEAD that no remote-tracking branch has, newest first.
pub(super) fn unpushed(git: &Git) -> BTreeSet<String> {
    git.read_text(&["rev-list", "--max-count=200", "HEAD", "--not", "--remotes"])
        .map(|output| output.lines().map(str::to_string).collect())
        .unwrap_or_default()
}

/// Unmerged files anywhere in the repository, not only the project folder.
pub(super) fn unmerged_count(git: &Git) -> usize {
    git.read_listing(&["diff", "--name-only", "--diff-filter=U", "-z"])
        .map(|output| {
            output
                .split(|byte| *byte == 0)
                .filter(|p| !p.is_empty())
                .count()
        })
        .unwrap_or(0)
}

/// Undoing a commit is offered only when nobody else can already have it. A
/// merge is left out because recommitting would lose its second parent.
pub(super) fn latest_commit_is_local(git: &Git, status: &RepositoryStatus) -> bool {
    let Some(head) = &status.head else {
        return false;
    };
    // One walk answers all three questions `asked_latest_commit_is_local` asks.
    // HEAD is the walk's only starting point, so when no remote has it, it comes
    // first, followed by the parents `HEAD^` and `HEAD^2` would name (shallow
    // grafts and replacements included). The count doesn't change the order.
    // When a remote has it, nothing comes at all.
    let walk = [
        "rev-list",
        "--parents",
        "--max-count=1",
        "HEAD",
        "--not",
        "--remotes",
    ];
    if let Ok(walk) = git.read_text(&walk) {
        let Some(line) = walk.lines().next() else {
            return false;
        };
        let mut ids = line.split(' ');
        if ids.next() == Some(head.as_str()) {
            return ids.count() == 1;
        }
        // HEAD moved after the status read, or its name is longer than the
        // 40 characters `head` keeps (SHA-256).
    }
    asked_latest_commit_is_local(git, head)
}

/// `latest_commit_is_local`, one question per Git call.
pub(super) fn asked_latest_commit_is_local(git: &Git, head: &str) -> bool {
    let has = |name: &str| {
        git.read(&["rev-parse", "--quiet", "--verify", name])
            .is_ok()
    };
    has("HEAD^") && !has("HEAD^2") && unpushed(git).contains(head)
}

/// Each remote's first address from one `git remote -v`, or None when it might
/// not match what `git remote get-url` gives (see `repository::remote_urls`).
pub(super) fn remote_urls(git: &Git) -> Option<Vec<(String, String)>> {
    let guard = git.guard().ok()?;
    if !guard.remotes_listable() {
        return None;
    }
    let listing = git.read(&["remote", "-v"]).ok()?;
    let config = repository::RemoteConfig {
        in_repository: &|name| guard.remote_in_repository(name),
        filter: &|name| guard.partial_clone_filter(name).map(str::to_string),
    };
    repository::remote_urls(&listing, &config)
}

#[cfg(test)]
mod parse_tests {
    use super::*;

    #[test]
    fn status_rows_keep_odd_names_and_list_conflicts_first() {
        let changes = parse_changes(
            "# branch.oid abc\0# branch.head main\0\
             1 .M N... 100644 100644 100644 aaa bbb paper/my main.tex\0\
             1 M. N... 100644 100644 100644 aaa bbb staged.do\0\
             1 AM N... 000000 100644 100644 000 bbb new.do\0\
             1 D. N... 100644 000000 000000 aaa 000 gone.do\0\
             2 R. N... 100644 100644 100644 aaa bbb R100 new name.do\0old name.do\0\
             u UD N... 100644 100644 000000 100644 aaa bbb ccc table.tex\0\
             ? data/\0\
             ? .pipeline-tasks/\0\
             ? notes.txt\0",
            "",
        );
        let rows: Vec<(&str, &str, bool, bool)> = changes
            .files
            .iter()
            .map(|f| (f.path.as_str(), f.status.as_str(), f.staged, f.unstaged))
            .collect();
        assert_eq!(
            rows,
            [
                ("table.tex", "conflicted", false, false),
                ("paper/my main.tex", "modified", false, true),
                ("staged.do", "modified", true, false),
                ("new.do", "added", true, true),
                ("gone.do", "deleted", true, false),
                ("new name.do", "renamed", true, false),
                ("data", "untracked", false, true),
                ("notes.txt", "untracked", false, true),
            ]
        );
        assert_eq!(
            changes.files[0].conflict.as_deref(),
            Some("deleted on the other side")
        );
        assert_eq!(changes.files[5].old_path.as_deref(), Some("old name.do"));
        assert!(changes.files[6].is_directory);
        assert!(!changes.truncated);
    }

    #[test]
    fn paths_become_relative_to_a_project_inside_a_repository() {
        let changes = parse_changes(
            "1 .M N... 100644 100644 100644 aaa bbb papers/one/main.tex\0\
             ? papers/one/\0",
            "papers/one/",
        );
        assert_eq!(changes.files[0].path, "main.tex");
        assert_eq!(changes.files[1].path, ".");
    }

    #[test]
    fn branches_merge_remote_names_and_skip_the_remote_head() {
        let sep = '\u{1f}';
        let branches = parse_branches(&format!(
            "refs/heads/main{sep}{sep}origin/main{sep}*\n\
             refs/heads/draft{sep}{sep}{sep} \n\
             refs/remotes/origin/HEAD{sep}refs/remotes/origin/main{sep}{sep} \n\
             refs/remotes/origin/main{sep}{sep}{sep} \n\
             refs/remotes/origin/referee/round-2{sep}{sep}{sep} \n"
        ));
        let names: Vec<&str> = branches.iter().map(|b| b.name.as_str()).collect();
        assert_eq!(names, ["main", "draft", "referee/round-2"]);
        assert!(branches[0].current);
        assert_eq!(branches[0].upstream.as_deref(), Some("origin/main"));
        assert_eq!(
            branches[2].remote_ref.as_deref(),
            Some("origin/referee/round-2")
        );
    }

    #[test]
    fn one_listing_of_every_new_folder_is_split_back_by_folder() {
        let listed = "data/a.csv\0data/b.csv\0sub/\0work/notes.txt\0work/nested/\0\
                      workshop/x.txt\0";
        let (nested, inside) = group_new_files(listed, &["work", "data", "sub", "empty"]);
        assert_eq!(nested, [true, false, true, false]);
        assert_eq!(
            inside,
            [
                "work/notes.txt",
                "work/nested/",
                "data/a.csv",
                "data/b.csv",
                "sub/"
            ]
        );
    }

    #[test]
    fn a_conflict_past_the_row_limit_still_comes_first() {
        let mut output = String::new();
        for index in 0..MAX_FILES + 10 {
            output.push_str(&format!("? file{index}.txt\0"));
        }
        output.push_str("u UU N... 100644 100644 100644 100644 a b c zz.tex\0");
        let changes = parse_changes(&output, "");
        assert_eq!(changes.files[0].path, "zz.tex");
        assert!(changes.truncated);
    }

    #[test]
    fn submodules_and_a_deleted_new_file_are_labelled() {
        let changes = parse_changes(
            "1 .M SCM. 160000 160000 160000 aaa bbb vendor/tool\0\
             1 AD N... 000000 100644 000000 000 bbb gone.do\0",
            "",
        );
        assert!(changes.files[0].is_submodule);
        assert_eq!(changes.files[1].status, "added");
    }

    #[test]
    fn an_untracked_file_whose_name_has_a_word_starting_with_s_is_not_a_submodule() {
        let changes = parse_changes(
            "? Final Summary.docx\0? Table S1.tex\0? papers/one/Main Sample.dta\0",
            "",
        );
        assert_eq!(changes.files.len(), 3);
        assert!(changes.files.iter().all(|file| !file.is_submodule));
    }
}
