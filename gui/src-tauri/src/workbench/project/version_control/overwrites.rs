//! Keeps what Git would destroy without a copy.
//!
//! A working copy an action replaces on purpose goes to the Trash (`SetAside`,
//! `trash_copy`). A file Git isn't tracking has nothing to go back to: a merge, a
//! switch, an abort, and a restore all write over one that Git ignores without a
//! word. So each of those first compares what it would write with the index and
//! the disk, and stops with the names of any such files (`refuse`). The whole
//! repository counts, not only the project folder, because Git changes all of it. A
//! file that already holds what Git would write is no loss (`spare`).
use super::super::{err, id, WorkbenchError, WorkbenchResult};
use super::actions::Context;
use super::{errors, status};
use std::collections::HashSet;
use std::collections::{BTreeSet, HashMap};
use std::fs;
use std::path::{Path, PathBuf};
use unicode_normalization::UnicodeNormalization as _;

/// Bytes of paths one listing may hold: a few million files. Past it the action
/// is refused, because a shortened list would leave files unchecked.
const MAX_PATHS: u64 = 256 * 1024 * 1024;
/// How many files a refusal names before it only counts them.
const NAMED: usize = 5;
/// The page gives this refusal no bug report link (`GitProblem.tsx`).
const CODE: &str = "git_files_in_the_way";
/// Written by the computer itself, which writes them again when they go.
const REGENERATED: [&[u8]; 2] = [b".DS_Store", b"Thumbs.db"];
/// Bytes of paths per Git call, well under Windows' 32,767.
const MAX_ARGUMENTS: usize = 16 * 1024;

/// What is about to write files.
pub(super) enum Step<'a> {
    /// Merges this remote branch.
    Pull(&'a str),
    Switch {
        name: &'a str,
        to: &'a str,
    },
    /// Abandons this unfinished operation.
    Abort(&'a str),
    /// Restores these files, as paths from the project folder.
    Discard(&'a [&'a str]),
    /// Writes one side of this conflicted file.
    Resolve(&'a str),
}

impl Step<'_> {
    /// The start of the refusal, and what it left as it was.
    fn words(&self) -> (String, &'static str) {
        let (what, unchanged) = match self {
            Self::Pull(_) => ("This pull would".into(), "Nothing was merged."),
            Self::Switch { name, .. } => (
                format!("Switching to {name} would"),
                "Your files and branch are as they were.",
            ),
            Self::Abort(operation) => (
                format!("Aborting this {operation} would delete or"),
                "Your files are as they were.",
            ),
            Self::Discard(_) => (
                "Discarding these changes would".into(),
                "Nothing was discarded.",
            ),
            Self::Resolve(_) => (
                "Keeping this version would".into(),
                "The conflict is as it was.",
            ),
        };
        (format!("{what} write over"), unchanged)
    }
}

/// A path from the top of the repository, as Git spells it.
type RepoPath = Vec<u8>;

struct Written {
    path: RepoPath,
    /// Git leaves a folder that is already where a submodule goes alone.
    submodule: bool,
}

fn os_path(bytes: &[u8]) -> PathBuf {
    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStrExt as _;
        PathBuf::from(std::ffi::OsStr::from_bytes(bytes))
    }
    #[cfg(not(unix))]
    {
        PathBuf::from(String::from_utf8_lossy(bytes).into_owned())
    }
}

fn name_bytes(name: &std::ffi::OsStr) -> Vec<u8> {
    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStrExt as _;
        name.as_bytes().to_vec()
    }
    #[cfg(not(unix))]
    {
        name.to_string_lossy().into_owned().into_bytes()
    }
}

/// A path as a disk that ignores case, or how an accent is stored, compares it.
fn folded(path: &[u8]) -> String {
    String::from_utf8_lossy(path)
        .nfc()
        .collect::<String>()
        .to_lowercase()
}

/// Whether two spellings lead to one file, as `Table.tex` and `table.tex` do on
/// most Macs and PCs.
fn same_file(a: &Path, b: &Path) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt as _;
        let id = |path: &Path| fs::symlink_metadata(path).map(|meta| (meta.dev(), meta.ino()));
        matches!((id(a), id(b)), (Ok(a), Ok(b)) if a == b)
    }
    #[cfg(not(unix))]
    {
        let id = crate::workbench::store::root_identity;
        matches!((id(a), id(b)), (Ok(a), Ok(b)) if a == b)
    }
}

/// A `-z` listing, whole or not at all.
fn listing(context: &Context<'_>, args: &[&str]) -> WorkbenchResult<Vec<u8>> {
    let listed = context.git.read_exit(args, MAX_PATHS)?;
    if listed.code != Some(0) {
        return Err(WorkbenchError::invalid(errors::explain(
            &listed.stderr,
            None,
        )));
    }
    Ok(listed.stdout)
}

fn line(context: &Context<'_>, args: &[&str]) -> WorkbenchResult<Vec<u8>> {
    let mut output = context.git.read(args)?;
    while output.last().is_some_and(|byte| b"\r\n".contains(byte)) {
        output.pop();
    }
    Ok(output)
}

/// Parses `--raw -z` output: `:<old mode> <new mode> <hash> <hash> <status>`, then
/// the path. The new mode is zero for a file only the old side has, which is the
/// side an abort writes.
fn written(output: &[u8]) -> Vec<Written> {
    let mut fields = output.split(|byte| *byte == 0);
    let mut files = Vec::new();
    while let (Some(entry), Some(path)) = (fields.next(), fields.next()) {
        let entry = String::from_utf8_lossy(entry);
        let mut modes = entry.trim_start_matches(':').split(' ');
        let (old, new) = (modes.next(), modes.next());
        let mode = new.filter(|mode| *mode != "000000").or(old);
        files.push(Written {
            path: path.to_vec(),
            submodule: mode == Some("160000"),
        });
    }
    files
}

/// What going from one commit to another writes.
fn between(
    context: &Context<'_>,
    from: &str,
    to: &str,
    options: [&str; 2],
) -> WorkbenchResult<Vec<Written>> {
    let mut args = vec!["diff-tree", "-r", "-z", "--raw"];
    args.extend(options);
    args.extend([from, to, "--"]);
    listing(context, &args).map(|output| written(&output))
}

/// Added, or changed since: a changed file can be one this branch stopped tracking.
/// A rename counts as a new file, because it writes one.
const WRITES: [&str; 2] = ["--no-renames", "--diff-filter=AMT"];

/// The commits a merge compares both sides with. A history merged both ways has
/// several, and the merge can write what differs from any of them. None when there
/// is no commit in common; Git then refuses the merge and says so.
fn merge_bases(context: &Context<'_>, target: &str) -> WorkbenchResult<Vec<String>> {
    let bases = context
        .git
        .read_exit(&["merge-base", "--all", "HEAD", target], 1024 * 1024)?;
    match bases.code {
        Some(0 | 1) => Ok(String::from_utf8_lossy(&bases.stdout)
            .lines()
            .map(str::to_string)
            .collect()),
        _ => Err(WorkbenchError::invalid(errors::explain(
            &bases.stderr,
            None,
        ))),
    }
}

/// The files `step` would write.
fn files_of(
    context: &Context<'_>,
    step: &Step<'_>,
    prefix: &[u8],
) -> WorkbenchResult<Vec<Written>> {
    let head = context.status.as_ref().and_then(|s| s.head.as_ref());
    match step {
        Step::Pull(target) => {
            let mut files = Vec::new();
            for base in merge_bases(context, target)? {
                files.extend(between(context, &base, target, WRITES)?);
            }
            Ok(files)
        }
        Step::Switch { to, .. } if head.is_some() => between(context, "HEAD", to, WRITES),
        Step::Switch { to, .. } => {
            // Before the first commit, everything on the other branch is new. The
            // name of the empty tree depends on how the repository hashes.
            let empty = context
                .git
                .read_text(&["hash-object", "-t", "tree", "--stdin"])?;
            between(context, empty.trim(), to, WRITES)
        }
        Step::Abort(operation) => {
            let to = started_at(context, operation);
            // The files the operation took out of the index come back.
            let mut files = listing(
                context,
                &[
                    "diff-index",
                    "--cached",
                    "-z",
                    "--raw",
                    "--no-renames",
                    "--diff-filter=D",
                    &to,
                    "--",
                ],
            )
            .map(|output| written(&output))?;
            // Git also clears the old name of a file both sides renamed, where it
            // wrote nothing itself.
            files.extend(
                index(context, &["--unmerged"])?
                    .1
                    .into_iter()
                    .map(|path| Written {
                        path,
                        submodule: false,
                    }),
            );
            Ok(files)
        }
        Step::Discard(paths) => Ok(paths
            .iter()
            .map(|path| Written {
                path: [prefix, path.as_bytes()].concat(),
                submodule: false,
            })
            .collect()),
        Step::Resolve(path) => {
            let stages = context
                .git
                .read_text(&["ls-files", "--unmerged", "--", path])?;
            Ok(vec![Written {
                path: [prefix, path.as_bytes()].concat(),
                submodule: stages.lines().any(|stage| stage.starts_with("160000 ")),
            }])
        }
    }
}

/// The paths in the index, then those it holds only as the start of a conflict: the
/// name a file had before both sides gave it new ones. A file there isn't Git's.
fn index(
    context: &Context<'_>,
    options: &[&str],
) -> WorkbenchResult<(HashSet<RepoPath>, HashSet<RepoPath>)> {
    // Without a path this lists only the project folder.
    let up = line(context, &["rev-parse", "--show-cdup"])?;
    let up = String::from_utf8_lossy(&up);
    let top = if up.is_empty() { "." } else { &*up };
    let args = [
        &["ls-files", "--stage", "-z", "--full-name"],
        options,
        &["--", top],
    ]
    .concat();
    let (mut tracked, mut started) = (HashSet::new(), HashSet::new());
    // Each entry is `<mode> <hash> <stage>`, a tab, and the path.
    for entry in listing(context, &args)?.split(|byte| *byte == 0) {
        let Some(tab) = entry.iter().position(|byte| *byte == b'\t') else {
            continue;
        };
        let path = entry[tab + 1..].to_vec();
        if entry[..tab].ends_with(b" 1") {
            started.insert(path);
        } else {
            tracked.insert(path);
        }
    }
    started.retain(|path| !tracked.contains(path));
    Ok((tracked, started))
}

/// The commit an abort goes back to. A merge never moved off `HEAD`.
fn started_at(context: &Context<'_>, operation: &str) -> String {
    let records: &[&str] = match operation {
        "rebase" => &["rebase-merge/orig-head", "rebase-apply/orig-head"],
        "cherry-pick" | "revert" => &["sequencer/head"],
        _ => &[],
    };
    let folder = line(context, &["rev-parse", "--absolute-git-dir"]).unwrap_or_default();
    records
        .iter()
        .filter_map(|record| fs::read_to_string(os_path(&folder).join(record)).ok())
        .map(|commit| commit.trim().to_string())
        .find(|commit| !commit.is_empty() && commit.bytes().all(|b| b.is_ascii_hexdigit()))
        .unwrap_or_else(|| "HEAD".to_string())
}

/// What is on the disk now, compared with what Git tracks. The index is read
/// only once something is found where a file would go.
struct Disk<'a> {
    context: &'a Context<'a>,
    top: PathBuf,
    tracked: Option<HashSet<RepoPath>>,
    spellings: Option<HashMap<String, Vec<RepoPath>>>,
    /// Folders already seen: whether each is there.
    folders: HashMap<RepoPath, bool>,
    found: BTreeSet<RepoPath>,
}

impl Disk<'_> {
    fn at(&self, path: &[u8]) -> PathBuf {
        self.top.join(os_path(path))
    }

    fn is_tracked(&mut self, path: &[u8]) -> WorkbenchResult<bool> {
        if self.tracked.is_none() {
            self.tracked = Some(index(self.context, &[])?.0);
        }
        let tracked = self.tracked.as_ref().expect("listed above");
        if tracked.contains(path) {
            return Ok(true);
        }
        let spellings = self.spellings.get_or_insert_with(|| {
            let mut spellings: HashMap<String, Vec<RepoPath>> = HashMap::new();
            for path in tracked {
                spellings
                    .entry(folded(path))
                    .or_default()
                    .push(path.clone());
            }
            spellings
        });
        let others = spellings.get(&folded(path)).cloned().unwrap_or_default();
        let here = self.at(path);
        Ok(others.iter().any(|other| same_file(&here, &self.at(other))))
    }

    /// Notes something on the disk that Git has no copy of.
    fn note(&mut self, path: &[u8]) -> WorkbenchResult<()> {
        let name = path.rsplit(|byte| *byte == b'/').next().unwrap_or(path);
        if !REGENERATED.contains(&name) && !self.is_tracked(path)? {
            self.found.insert(path.to_vec());
        }
        Ok(())
    }

    /// Notes what writing `file` would destroy: the file there, whatever holds
    /// the place of one of its folders, or what a folder in its place holds.
    fn check(&mut self, file: &Written) -> WorkbenchResult<()> {
        let path = file.path.as_slice();
        for at in (0..path.len()).filter(|at| path[*at] == b'/') {
            let folder = &path[..at];
            let there = match self.folders.get(folder).copied() {
                Some(there) => there,
                None => {
                    let found = fs::symlink_metadata(self.at(folder));
                    let there = found.as_ref().is_ok_and(|meta| meta.is_dir());
                    // A file, or a link: Git would put a real folder here.
                    if found.is_ok() && !there {
                        self.note(folder)?;
                    }
                    self.folders.insert(folder.to_vec(), there);
                    there
                }
            };
            if !there {
                return Ok(());
            }
        }
        match fs::symlink_metadata(self.at(path)) {
            Err(_) => Ok(()),
            Ok(meta) if !meta.is_dir() => self.note(path),
            Ok(_) if file.submodule => Ok(()),
            Ok(_) => self.check_inside(path),
        }
    }

    fn check_inside(&mut self, folder: &[u8]) -> WorkbenchResult<()> {
        let mut folders = vec![folder.to_vec()];
        while let Some(folder) = folders.pop() {
            let Ok(entries) = fs::read_dir(self.at(&folder)) else {
                // What can't be read can't be ruled out.
                self.found.insert(folder);
                continue;
            };
            for entry in entries {
                let entry = entry.map_err(err)?;
                let path = [&folder, b"/".as_slice(), &name_bytes(&entry.file_name())].concat();
                if entry.file_type().map_err(err)?.is_dir() {
                    folders.push(path);
                } else {
                    self.note(&path)?;
                }
            }
        }
        Ok(())
    }
}

/// The commit whose files `step` writes, when it is one commit.
fn source(context: &Context<'_>, step: &Step<'_>) -> Option<String> {
    match step {
        Step::Pull(to) | Step::Switch { to, .. } => Some(to.to_string()),
        Step::Abort(operation) => Some(started_at(context, operation)),
        Step::Discard(_) | Step::Resolve(_) => None,
    }
}

/// `args` with some of `paths` after them, as often as it takes. `up` leads from the
/// project folder to where the paths start. A name that isn't text goes unasked, so
/// whatever the answer would spare it from, it stays refused.
fn about(
    context: &Context<'_>,
    args: &[&str],
    up: &str,
    paths: &[&RepoPath],
) -> WorkbenchResult<Vec<u8>> {
    let paths = paths
        .iter()
        .filter_map(|path| std::str::from_utf8(path).ok());
    let paths: Vec<String> = paths.map(|path| format!("{up}{path}")).collect();
    let mut output = Vec::new();
    let mut rest = paths.as_slice();
    while !rest.is_empty() {
        let mut length = 0;
        let some = rest.iter().take_while(|path| {
            length += path.len() + 3;
            length < MAX_ARGUMENTS
        });
        let (now, later) = rest.split_at(some.count().max(1));
        let mut args = args.to_vec();
        args.extend(now.iter().map(String::as_str));
        output.extend(listing(context, &args)?);
        rest = later;
    }
    Ok(output)
}

fn paths_in(output: &[u8]) -> HashSet<RepoPath> {
    let paths = output.split(|byte| *byte == 0);
    let paths = paths.filter(|path| !path.is_empty());
    paths.map(<[u8]>::to_vec).collect()
}

/// Takes out of `found` the files that lose nothing after all: those outside a
/// sparse checkout, which Git leaves alone, and those Git has a copy of.
fn spare(
    context: &Context<'_>,
    step: &Step<'_>,
    files: &[Written],
    found: &mut BTreeSet<RepoPath>,
) -> WorkbenchResult<()> {
    let Some(source) = source(context, step) else {
        return Ok(());
    };
    // Only a file at the very path that would be written. One in the place of a
    // folder, or inside a folder in the place of a file, goes whatever it holds.
    let mut written: HashSet<&RepoPath> = files.iter().map(|file| &file.path).collect();
    let up = line(context, &["rev-parse", "--show-cdup"])?;
    let up = String::from_utf8_lossy(&up).into_owned();
    let spared = |found: &mut BTreeSet<RepoPath>, gone: HashSet<RepoPath>| {
        found.retain(|path| !gone.contains(path));
    };

    let here: Vec<&RepoPath> = found.iter().filter(|p| written.contains(p)).collect();
    let same = same_as(context, &source, &up, &here)?;
    // Git itself refuses a file it doesn't ignore, even an identical one, without
    // naming it as clearly.
    let others = [
        "ls-files",
        "--others",
        "--exclude-standard",
        "-z",
        "--full-name",
        "--",
    ];
    let seen = paths_in(&about(context, &others, &up, &Vec::from_iter(&same))?);
    spared(
        found,
        same.into_iter().filter(|p| !seen.contains(p)).collect(),
    );

    let sparse = ["config", "--type=bool", "--get", "core.sparseCheckout"];
    if found.is_empty()
        || !context
            .git
            .read_text(&sparse)
            .is_ok_and(|on| on.trim() == "true")
    {
        return Ok(());
    }
    if let Step::Pull(target) = step {
        // A merge does write a conflicted file there, and only a file that is new
        // and no rename can't be in conflict.
        for base in merge_bases(context, target)? {
            let new = between(
                context,
                &base,
                target,
                ["--find-renames=30%", "--diff-filter=A"],
            )?;
            let new: HashSet<RepoPath> = new.into_iter().map(|file| file.path).collect();
            written.retain(|path| new.contains(*path));
        }
    }
    let rules = line(
        context,
        &["rev-parse", "--git-path", "info/sparse-checkout"],
    )?;
    let rules = context.git.root.join(os_path(&rules));
    let rules = format!("--exclude-from={}", super::git_path(&rules).display());
    let here: Vec<&RepoPath> = found.iter().filter(|p| written.contains(p)).collect();
    let listed = |options: &[&str]| {
        let args = [
            &["ls-files", "--others", "-z", "--full-name"],
            options,
            &["--"],
        ]
        .concat();
        about(context, &args, &up, &here).map(|output| paths_in(&output))
    };
    // The rules use the patterns of an ignore file. A file counts as outside only
    // when Git lists it under this very name and the rules don't take it in: a disk
    // that ignores case can hold it under another.
    let mut outside = listed(&[])?;
    for inside in listed(&["--ignored", &rules])? {
        outside.remove(&inside);
    }
    outside.retain(|path| here.contains(&path));
    spared(found, outside);
    Ok(())
}

/// The files among `paths` that hold exactly what `source` has at their path. Only a
/// file of the right size is read.
fn same_as(
    context: &Context<'_>,
    source: &str,
    up: &str,
    paths: &[&RepoPath],
) -> WorkbenchResult<HashSet<RepoPath>> {
    // Each entry is `<mode> blob <hash> <size>`, a tab, and the path.
    let args = ["ls-tree", "-l", "-z", "--full-tree", source, "--"];
    let listed = about(context, &args, "", paths)?;
    let mut sized: Vec<(RepoPath, String)> = Vec::new();
    for entry in listed.split(|byte| *byte == 0) {
        let Some(tab) = entry.iter().position(|byte| *byte == b'\t') else {
            continue;
        };
        let about = String::from_utf8_lossy(&entry[..tab]).into_owned();
        let mut fields = about.split_whitespace();
        let (mode, _, hash, size) = (fields.next(), fields.next(), fields.next(), fields.next());
        let path = &entry[tab + 1..];
        let file = [up.as_bytes(), path].concat();
        let on_disk = fs::symlink_metadata(context.git.root.join(os_path(&file)));
        let same_size = on_disk.is_ok_and(|meta| {
            meta.is_file() && size.and_then(|size| size.parse().ok()) == Some(meta.len())
        });
        // A link's blob is where it leads, not the bytes of a file.
        if let (true, Some("100644" | "100755"), Some(hash)) = (same_size, mode, hash) {
            sized.push((path.to_vec(), hash.to_string()));
        }
    }
    let read: Vec<&RepoPath> = sized.iter().map(|(path, _)| path).collect();
    // A file that can't be read, or takes too long, stays refused.
    let hashes = about(context, &["hash-object", "--no-filters", "--"], up, &read);
    let hashes = String::from_utf8_lossy(&hashes.unwrap_or_default()).into_owned();
    let hashes: Vec<&str> = hashes.lines().collect();
    if hashes.len() != sized.len() {
        return Ok(HashSet::new());
    }
    let pairs = sized.into_iter().zip(hashes);
    Ok(pairs
        .filter(|((_, wanted), hash)| wanted == hash)
        .map(|((path, _), _)| path)
        .collect())
}

/// New files the researcher staged since the operation stopped, as `git add .` does.
/// An abort deletes them. They are in the index, but neither where it goes back to nor
/// in what was coming in.
fn staged_since(context: &Context<'_>, operation: &str) -> WorkbenchResult<HashSet<RepoPath>> {
    let new_since = |commit: &str| {
        let args = [
            "diff-index",
            "--cached",
            "--name-only",
            "--no-renames",
            "--diff-filter=A",
            "-z",
            commit,
            "--",
        ];
        listing(context, &args).map(|output| paths_in(&output))
    };
    let mut new = new_since(&started_at(context, operation))?;
    for commit in [
        "HEAD",
        "MERGE_HEAD",
        "CHERRY_PICK_HEAD",
        "REBASE_HEAD",
        "REVERT_HEAD^",
    ] {
        let known = ["rev-parse", "--verify", "--quiet", commit];
        if !new.is_empty() && context.git.read(&known).is_ok() {
            let here = new_since(commit)?;
            new.retain(|path| here.contains(path));
        }
    }
    Ok(new)
}

/// Tracked files whose changes aren't staged, or not all of them. Not conflicted ones:
/// an abort undoes those, as its question says.
fn edited(context: &Context<'_>, partly_staged: bool) -> WorkbenchResult<BTreeSet<RepoPath>> {
    let top = os_path(&line(context, &["rev-parse", "--show-toplevel"])?);
    let args = ["status", "--porcelain=v2", "-z", "--untracked-files=no"];
    let output = listing(context, &args)?;
    let rows = status::parse_changes(&String::from_utf8_lossy(&output), "").files;
    Ok(rows
        .into_iter()
        .filter(|row| row.unstaged && !row.is_submodule && (row.staged || !partly_staged))
        .filter(|row| fs::symlink_metadata(top.join(&row.path)).is_ok())
        .map(|row| row.path.into_bytes())
        .collect())
}

/// Refuses an abort that would replace edits made since the operation stopped.
pub(super) fn refuse_edited(context: &Context<'_>, operation: &str) -> WorkbenchResult<()> {
    let found = edited(context, false)?;
    if found.is_empty() {
        return Ok(());
    }
    Err(replaced(context, operation, &found)?)
}

/// Explains Git's refusal to abort over a tracked file that changed after the
/// operation wrote it, as a figure does when a build runs before the merge ends.
pub(super) fn explain_abort(
    context: &Context<'_>,
    operation: &str,
    error: WorkbenchError,
) -> WorkbenchError {
    if !error.message.contains("not uptodate") {
        return error;
    }
    let mut found = edited(context, true).unwrap_or_default();
    if found.is_empty() {
        // `Entry '<path>' not uptodate`, for the first one Git met.
        let name = error.message.split('\'').nth(1).unwrap_or_default();
        found.insert(name.as_bytes().to_vec());
    }
    replaced(context, operation, &found).unwrap_or(error)
}

fn replaced(
    context: &Context<'_>,
    operation: &str,
    found: &BTreeSet<RepoPath>,
) -> WorkbenchResult<WorkbenchError> {
    let prefix = line(context, &["rev-parse", "--show-prefix"])?;
    let top = line(context, &["rev-parse", "--show-toplevel"])?;
    let (have, them) = if found.len() == 1 {
        ("has", "it")
    } else {
        ("have", "them")
    };
    Ok(refusal(format!(
        "{} {have} changed since this {operation} started, and aborting would replace {them}. \
         Your files are as they were. Move or rename {them}, then try again.",
        named(found, &prefix, &os_path(&top))
    )))
}

fn refusal(message: String) -> WorkbenchError {
    let mut error = WorkbenchError::invalid(message);
    error.code = CODE.to_string();
    error
}

/// A few of the files by name: from the project folder, as the page shows paths, or
/// in full outside it.
fn named(found: &BTreeSet<RepoPath>, prefix: &[u8], top: &Path) -> String {
    let names = found.iter().take(NAMED);
    let mut names: Vec<String> = names
        .map(|path| match path.strip_prefix(prefix) {
            Some(inside) => String::from_utf8_lossy(inside).into_owned(),
            None => crate::external_path::display_path(&top.join(os_path(path))),
        })
        .collect();
    if found.len() > NAMED {
        names.push(format!("and {} more", counted(found.len() - NAMED)));
    }
    names.join(", ")
}

fn counted(count: usize) -> String {
    let digits = count.to_string();
    let mut text = String::new();
    for (index, digit) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index).is_multiple_of(3) {
            text.push(',');
        }
        text.push(digit);
    }
    text
}

/// Refuses `step` when it would write over files Git isn't tracking, and names
/// them. Nothing in the folder has changed when this fails.
pub(super) fn refuse(context: &Context<'_>, step: Step<'_>) -> WorkbenchResult<()> {
    let prefix = line(context, &["rev-parse", "--show-prefix"])?;
    let files = files_of(context, &step, &prefix)?;
    let mut disk = Disk {
        context,
        top: os_path(&line(context, &["rev-parse", "--show-toplevel"])?),
        tracked: None,
        spellings: None,
        folders: HashMap::new(),
        found: BTreeSet::new(),
    };
    for file in &files {
        disk.check(file)?;
    }
    let mut found = std::mem::take(&mut disk.found);
    if !found.is_empty() {
        spare(context, &step, &files, &mut found)?;
    }
    if let Step::Abort(operation) = &step {
        let staged = staged_since(context, operation)?;
        let there =
            |path: &RepoPath| fs::symlink_metadata(disk.at(path)).is_ok_and(|m| !m.is_dir());
        found.extend(staged.into_iter().filter(there));
    }
    if found.is_empty() {
        return Ok(());
    }
    let (opening, unchanged) = step.words();
    let (files, them) = if found.len() == 1 {
        ("a file that isn't".to_string(), "it")
    } else {
        (
            format!("{} files that aren't", counted(found.len())),
            "them",
        )
    };
    Err(refusal(format!(
        "{opening} {files} in Git, so there would be no copy to go back to: {}. \
         {unchanged} Move or rename {them}, then try again.",
        named(&found, &prefix, &disk.top)
    )))
}

/// Working copies moved into hidden folders beside them while Git runs. If Git
/// fails they go back where they were; only once it succeeds do they go to the
/// Trash, under their own names.
#[derive(Default)]
pub(super) struct SetAside(Vec<(PathBuf, PathBuf)>);

impl SetAside {
    /// Moves a working copy aside, and says whether there was one.
    pub(super) fn keep(&mut self, context: &Context<'_>, path: &str) -> WorkbenchResult<bool> {
        let target = context.git.root.join(path);
        if fs::symlink_metadata(&target).is_err() {
            return Ok(false);
        }
        let root = context.git.root.canonicalize().map_err(err)?;
        let parent = target.parent().unwrap_or(&target);
        if !parent.canonicalize().map_err(err)?.starts_with(&root) {
            return Err(WorkbenchError::invalid("This file left the project folder"));
        }
        let name = target
            .file_name()
            .ok_or_else(|| WorkbenchError::invalid("This file left the project folder"))?;
        // Git's exclude file and the file list both skip this name.
        let folder = parent.join(format!(".pipeline-apply-{}", id("discard")?));
        fs::create_dir(&folder).map_err(err)?;
        if let Err(error) = fs::rename(&target, folder.join(name)) {
            let _ = fs::remove_dir(&folder);
            return Err(err(error));
        }
        self.0.push((target, folder));
        Ok(true)
    }

    fn held(original: &Path, folder: &Path) -> PathBuf {
        folder.join(original.file_name().unwrap_or_default())
    }

    /// Puts every copy back after a Git step failed, and adds to the error
    /// any copy that could not go back.
    pub(super) fn put_back(self, mut error: WorkbenchError) -> WorkbenchError {
        if let Err(left) = self.restore() {
            error.message = format!("{} {}", error.message, left.message);
        }
        error
    }

    /// Puts every copy back, and names any that could not go.
    pub(super) fn restore(self) -> WorkbenchResult<()> {
        let mut left = Vec::new();
        for (original, folder) in self.0.into_iter().rev() {
            let back = fs::rename(Self::held(&original, &folder), &original);
            if back.is_ok() {
                let _ = fs::remove_dir(&folder);
            } else {
                left.push(format!(
                    "Your copy of {} could not be put back. It is in {}.",
                    crate::external_path::display_path(&original),
                    crate::external_path::display_path(&folder)
                ));
            }
        }
        if left.is_empty() {
            Ok(())
        } else {
            Err(WorkbenchError::invalid(left.join(" ")))
        }
    }

    /// Removes the copies, once the files themselves are safe.
    pub(super) fn forget(self) {
        for (_, folder) in self.0 {
            let _ = fs::remove_dir_all(&folder);
        }
    }

    /// Sends the copies to the Trash, and says whether there were any. A copy
    /// the Trash refuses stays where it is, and the error names each one.
    pub(super) fn trash(
        self,
        trash: &dyn Fn(&Path) -> WorkbenchResult<()>,
    ) -> WorkbenchResult<bool> {
        let moved = !self.0.is_empty();
        let (mut failure, mut left) = (None, Vec::new());
        for (original, folder) in self.0 {
            match trash(&Self::held(&original, &folder)) {
                Ok(()) => {
                    let _ = fs::remove_dir(&folder);
                }
                Err(error) => {
                    failure.get_or_insert(error);
                    left.push(format!(
                        "your copy of {} is still in {}",
                        crate::external_path::display_path(&original),
                        crate::external_path::display_path(&folder)
                    ));
                }
            }
        }
        let Some(mut error) = failure else {
            return Ok(moved);
        };
        error.message = format!(
            "{} Git restored the files, but {}.",
            error.message,
            left.join("; ")
        );
        Err(error)
    }
}

/// Copies the files Git was told to take as unchanged (`--assume-unchanged`), such as
/// a script with this computer's paths. Git shows no change in them, yet puts the
/// committed version back when a merge fails or a rebase is aborted.
pub(super) fn copy_marked(context: &Context<'_>) -> WorkbenchResult<SetAside> {
    let top = os_path(&line(context, &["rev-parse", "--show-toplevel"])?);
    let up = line(context, &["rev-parse", "--show-cdup"])?;
    let up = String::from_utf8_lossy(&up);
    let all = if up.is_empty() { "." } else { &*up };
    let listed = listing(context, &["ls-files", "-v", "-z", "--full-name", "--", all])?;
    let mut copies = SetAside::default();
    // Each entry is a letter, small for a file marked this way, a space, and the path.
    for entry in listed.split(|byte| *byte == 0) {
        let file = top.join(os_path(entry.get(2..).unwrap_or_default()));
        if !entry.first().is_some_and(u8::is_ascii_lowercase)
            || !fs::symlink_metadata(&file).is_ok_and(|meta| meta.is_file())
        {
            continue;
        }
        let folder = file.with_file_name(format!(".pipeline-apply-{}", id("marked")?));
        let copied =
            fs::create_dir(&folder).and_then(|_| fs::copy(&file, SetAside::held(&file, &folder)));
        if let Err(error) = copied {
            let _ = fs::remove_dir_all(&folder);
            copies.forget();
            return Err(err(error));
        }
        copies.0.push((file, folder));
    }
    Ok(copies)
}

/// Sends a working copy inside the project folder to the Trash, and says
/// whether there was one.
pub(super) fn trash_copy(
    context: &Context<'_>,
    path: &str,
    trash: &dyn Fn(&Path) -> WorkbenchResult<()>,
) -> WorkbenchResult<bool> {
    let target = context.git.root.join(path);
    if fs::symlink_metadata(&target).is_err() {
        return Ok(false);
    }
    let root = context.git.root.canonicalize().map_err(err)?;
    let parent = target.parent().unwrap_or(&target);
    if !parent.canonicalize().map_err(err)?.starts_with(&root) {
        return Err(WorkbenchError::invalid("This file left the project folder"));
    }
    trash(&target)?;
    Ok(true)
}
