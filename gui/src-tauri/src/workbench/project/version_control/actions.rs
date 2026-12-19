//! Changes the researcher asks for: commits, branches, sync, and conflict
//! resolution. Each action refreshes and returns the page's state.
use super::*;

/// Pipeline's own folders, for Git's exclude file.
const SCRATCH_LINES: [&str; 3] = [
    ".pipeline-tasks/",
    ".pipeline-apply-*",
    ".pipeline-workbench/",
];

const STARTER_IGNORE: &str = "\
# Files Git should leave alone. Add your own below.
.DS_Store
Thumbs.db
.pipeline-tasks/
.pipeline-apply-*
.pipeline-workbench/

# LaTeX build files
*.aux
*.fdb_latexmk
*.fls
*.synctex.gz
*.toc

# R and Python
.Rhistory
.RData
__pycache__/
.ipynb_checkpoints/
";

#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ConflictChoice {
    /// Keep the version on this branch.
    Ours,
    /// Keep the incoming version.
    Theirs,
    /// The researcher fixed the file by hand.
    Edited,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum Action {
    Initialize,
    Clone {
        url: String,
    },
    SetRemote {
        url: String,
    },
    AddRemote {
        name: String,
        url: String,
    },
    SelectRemote {
        name: String,
        branch: String,
    },
    SetIdentity {
        name: String,
        email: String,
    },
    Commit {
        paths: Vec<String>,
        summary: String,
        description: Option<String>,
    },
    Discard {
        paths: Vec<String>,
    },
    Ignore {
        path: String,
    },
    UndoCommit,
    SwitchBranch {
        name: String,
    },
    CreateBranch {
        name: String,
    },
    Fetch,
    Pull,
    Push,
    Resolve {
        path: String,
        choice: ConflictChoice,
    },
    AbortOperation,
}

impl Action {
    /// Whether this changes the project's files or Git's record of them, so it
    /// waits like any other file change. A fetch, a push, and a setting leave the
    /// folder as it is.
    pub fn changes_files(&self) -> bool {
        !matches!(
            self,
            Self::SetRemote { .. }
                | Self::AddRemote { .. }
                | Self::SelectRemote { .. }
                | Self::SetIdentity { .. }
                | Self::Fetch
                | Self::Push
        )
    }

    /// The only files this can touch or record, when those can be named. None
    /// means any file in the project. A commit rewrites nothing in the folder, so
    /// it needs only its own files to be out of a local job's hands. A new branch
    /// starts from the same files.
    fn named_paths(&self) -> Option<Vec<&str>> {
        match self {
            Self::Commit { paths, .. } => Some(paths.iter().map(String::as_str).collect()),
            Self::Ignore { path } => Some(vec![path, ".gitignore"]),
            Self::Initialize => Some(vec![".gitignore"]),
            Self::CreateBranch { .. } => Some(Vec::new()),
            _ => None,
        }
    }
}

/// Takes the project lock for an action that changes files, and refuses one that
/// could reach a local job's files. A running job holds the lock only while it is
/// prepared, so the lock alone would let a branch switch rewrite what the job is
/// reading, or leave another branch's bytes to be recorded as the job's output.
pub fn claim_project(
    store: &Store,
    workspace_id: &str,
    root: &Path,
    action: &Action,
) -> WorkbenchResult<fs::File> {
    let lock = lock(store, workspace_id)?;
    match action.named_paths() {
        Some(paths) => research::jobs::ensure_paths_free(workspace_id, root, paths)?,
        None => research::jobs::ensure_project_free(workspace_id)?,
    }
    Ok(lock)
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ActionResult {
    pub state: VersionControl,
    /// One line on what happened, when the page itself would not show it.
    pub notice: Option<String>,
    /// The message of an undone commit, to put back in the commit box.
    pub undone_message: Option<String>,
    /// Commits a fetch or pull brought to the remote branch, for automations.
    #[serde(skip)]
    pub arrived: Option<repository::Arrived>,
}

#[derive(Default)]
pub(super) struct Outcome {
    pub(super) notice: Option<String>,
    pub(super) undone_message: Option<String>,
    pub(super) arrived: Option<repository::Arrived>,
}

impl Outcome {
    fn notice(text: impl Into<String>) -> Self {
        Self {
            notice: Some(text.into()),
            ..Self::default()
        }
    }
}

pub fn perform(root: &Path, action: Action) -> WorkbenchResult<ActionResult> {
    let git = Git::open(root).ok_or_else(|| WorkbenchError::invalid("Git is not installed"))?;
    let guard = ActionGuard::claim(root)?;
    let outcome = run(&git, action, &guard.cancel, &|path| {
        file_browser::system_trash(path)
    })?;
    drop(guard);
    Ok(ActionResult {
        state: view(&git)?,
        notice: outcome.notice,
        undone_message: outcome.undone_message,
        arrived: outcome.arrived,
    })
}

struct Context<'a> {
    git: &'a Git,
    status: Option<RepositoryStatus>,
    cancel: &'a AtomicBool,
}

impl Context<'_> {
    fn remote(&self) -> Option<&repository::RepositoryRemote> {
        self.status.as_ref()?.remote.as_ref()
    }

    fn explained(&self, error: WorkbenchError) -> WorkbenchError {
        WorkbenchError::invalid(errors::explain(&error.message, self.remote()))
    }

    fn local(&self, args: &[&str]) -> WorkbenchResult<Vec<u8>> {
        self.git
            .act(args, LOCAL_TIMEOUT, None)
            .map_err(|error| self.explained(error))
    }

    fn fetching(&self, options: &[&str], remote: &str) -> WorkbenchResult<Vec<u8>> {
        self.git
            .fetch(options, remote, NETWORK_TIMEOUT, Some(self.cancel))
            .map_err(|error| {
                let error = self.explained(error);
                let advice = self.git.guard().ok().and_then(|guard| guard.fetch_advice());
                match advice {
                    Some(advice) if !self.cancel.load(Ordering::Relaxed) => {
                        WorkbenchError::invalid(format!("{} {advice}", error.message))
                    }
                    _ => error,
                }
            })
    }

    fn remote_name(&self) -> WorkbenchResult<String> {
        self.status
            .as_ref()
            .and_then(|status| repository::remote_name(status, &|args| self.git.read(args)))
            .ok_or_else(|| WorkbenchError::invalid("Connect a remote first."))
    }

    fn branch(&self) -> WorkbenchResult<String> {
        self.status
            .as_ref()
            .and_then(|status| status.branch.clone())
            .ok_or_else(|| WorkbenchError::invalid("Switch to a branch first."))
    }
}

pub(super) fn run(
    git: &Git,
    action: Action,
    cancel: &AtomicBool,
    trash: &dyn Fn(&Path) -> WorkbenchResult<()>,
) -> WorkbenchResult<Outcome> {
    let status = repository::inspect_with(&git.root, &|args| git.read_for_status(args));
    let context = Context {
        git,
        status,
        cancel,
    };
    match action {
        Action::Initialize => initialize(&context),
        Action::Clone { url } => clone_into_empty(&context, &url),
        Action::SetRemote { url } => set_remote(&context, &url),
        Action::AddRemote { name, url } => add_remote(&context, &name, &url),
        Action::SelectRemote { name, branch } => select_remote(&context, &name, &branch),
        Action::SetIdentity { name, email } => set_identity(&context, &name, &email),
        Action::Commit {
            paths,
            summary,
            description,
        } => commit(&context, &paths, &summary, description.as_deref()),
        Action::Discard { paths } => discard(&context, &paths, trash),
        Action::Ignore { path } => ignore(&context, &path),
        Action::UndoCommit => undo_commit(&context),
        Action::SwitchBranch { name } => switch_branch(&context, &name),
        Action::CreateBranch { name } => create_branch(&context, &name),
        Action::Fetch => fetch(&context),
        Action::Pull => pull(&context),
        Action::Push => push(&context),
        Action::Resolve { path, choice } => resolve(&context, &path, choice, trash),
        Action::AbortOperation => abort(&context),
    }
}

/// A NUL-separated list of literal paths. A file instead of arguments keeps a
/// first commit of thousands of files under the command-line limit.
fn path_list(paths: &[&str]) -> WorkbenchResult<tempfile::NamedTempFile> {
    let mut list = tempfile::NamedTempFile::new().map_err(err)?;
    list.write_all(paths.join("\0").as_bytes()).map_err(err)?;
    list.flush().map_err(err)?;
    Ok(list)
}

fn with_paths(context: &Context<'_>, args: &[&str], paths: &[&str]) -> WorkbenchResult<Vec<u8>> {
    let list = path_list(paths)?;
    let flag = format!("--pathspec-from-file={}", list.path().display());
    let mut args = args.to_vec();
    args.extend([flag.as_str(), "--pathspec-file-nul"]);
    context.local(&args)
}

fn rows(context: &Context<'_>) -> WorkbenchResult<Vec<status::ChangedFile>> {
    let prefix = context
        .git
        .read_text(&["rev-parse", "--show-prefix"])?
        .trim_end_matches(['\n', '\r'])
        .to_string();
    Ok(status::changes(context.git, &prefix)?.files)
}

fn selected(context: &Context<'_>, paths: &[String]) -> WorkbenchResult<Vec<status::ChangedFile>> {
    let chosen: BTreeSet<&str> = paths
        .iter()
        .map(|path| checked_path(path))
        .collect::<WorkbenchResult<_>>()?;
    let rows: Vec<_> = rows(context)?
        .into_iter()
        .filter(|row| chosen.contains(row.path.as_str()))
        .collect();
    if rows.is_empty() {
        return Err(WorkbenchError::invalid("Choose at least one changed file."));
    }
    Ok(rows)
}

fn initialize(context: &Context<'_>) -> WorkbenchResult<Outcome> {
    context.local(&["init", "--quiet"])?;
    // Set here rather than with `--initial-branch`, which needs a newer Git.
    if context
        .git
        .read(&["config", "--get", "init.defaultBranch"])
        .is_err()
    {
        context.local(&["symbolic-ref", "HEAD", "refs/heads/main"])?;
    }
    let starter = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(context.git.root.join(".gitignore"));
    if let Ok(mut file) = starter {
        file.write_all(STARTER_IGNORE.as_bytes()).map_err(err)?;
    }
    Ok(Outcome::default())
}

fn clone_into_empty(context: &Context<'_>, url: &str) -> WorkbenchResult<Outcome> {
    let url = remote_address(url)?;
    if fs::read_dir(&context.git.root)
        .map_err(err)?
        .next()
        .is_some()
    {
        return Err(WorkbenchError::invalid("Cloning requires an empty attached folder. Existing files are preserved; attach an empty destination or open an existing clone."));
    }
    context.git.act(&["clone", "--", &url, "."], NETWORK_TIMEOUT, Some(context.cancel))
        .map_err(|error| WorkbenchError::invalid(format!("Cloning did not finish. Inspect the destination before retrying; any partial files remain available. {}", errors::explain(&error.message, repository::parse_remote("origin", &url).as_ref()))))?;
    context.git.record_fetch("origin")?;
    Ok(Outcome::notice(
        "Repository cloned. Inspect its files and select the project connection when ready.",
    ))
}

/// A remote address Git will contact without running anything locally. HTTPS
/// sign-in details are dropped: `.git/config` is plain text, and Bitbucket's
/// clone addresses carry a username the credential helper doesn't need.
fn remote_address(url: &str) -> WorkbenchResult<String> {
    let url = url.trim();
    let invalid = || {
        WorkbenchError::invalid(
            "Enter the repository's HTTPS or SSH address, such as https://github.com/owner/name.git",
        )
    };
    if url.starts_with('-')
        || url.contains("::")
        || url.chars().any(|c| c.is_whitespace() || c.is_control())
    {
        return Err(invalid());
    }
    let mut address = url.to_string();
    if let Some((scheme, rest)) = url.split_once("://") {
        let scheme = scheme.to_ascii_lowercase();
        if !matches!(scheme.as_str(), "https" | "ssh") {
            return Err(invalid());
        }
        let (authority, path) = rest.split_once('/').unwrap_or((rest, ""));
        if let Some((user, host)) = authority.rsplit_once('@') {
            if user.contains(':') {
                return Err(WorkbenchError::invalid(
                    "Remove the password from this address. Git would store it as plain text.",
                ));
            }
            if scheme == "https" {
                address = if host.eq_ignore_ascii_case("git.overleaf.com") && user == "git" {
                    format!("https://git@{host}/{path}")
                } else {
                    format!("https://{host}/{path}")
                };
            }
        }
    }
    repository::parse_remote("origin", &address).ok_or_else(invalid)?;
    if address.starts_with("https://git.overleaf.com/") {
        address = address.replacen("https://", "https://git@", 1);
    }
    Ok(address)
}

/// Changes the remote the page shows, which isn't always `origin`. A new remote
/// is added only when there is none. If the remotes can't be read, adding fails
/// on an existing `origin`, so no other remote is changed.
fn set_remote(context: &Context<'_>, url: &str) -> WorkbenchResult<Outcome> {
    let url = remote_address(url)?;
    match context.remote_name() {
        Ok(name) => context.local(&["remote", "set-url", "--", &name, &url])?,
        Err(_) => context.local(&["remote", "add", "origin", &url])?,
    };
    Ok(Outcome::default())
}

fn add_remote(context: &Context<'_>, name: &str, url: &str) -> WorkbenchResult<Outcome> {
    if name.is_empty()
        || name.len() > 80
        || !name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "_-".contains(c))
    {
        return Err(WorkbenchError::invalid(
            "Use letters, numbers, underscores, or hyphens for the remote name",
        ));
    }
    let url = remote_address(url)?;
    context.local(&["remote", "add", name, &url])?;
    Ok(Outcome::notice(
        "Remote added. Select its destination branch before pulling or publishing.",
    ))
}

fn select_remote(context: &Context<'_>, name: &str, branch: &str) -> WorkbenchResult<Outcome> {
    let remotes = repository::list_remotes(&|args| context.git.read(args));
    let remote = remotes
        .iter()
        .find(|remote| remote.name == name)
        .ok_or_else(|| WorkbenchError::invalid("Select an existing remote"))?;
    let branch = checked_branch(context, branch)?;
    if remote.provider.as_deref() == Some("overleaf") && !["main", "master"].contains(&branch) {
        return Err(WorkbenchError::invalid("Overleaf uses its existing main or master branch; it cannot publish local review branches as new branches"));
    }
    // The destination belongs to the branch it is chosen on; other branches
    // keep publishing under their own names.
    let local = context.branch()?;
    context.local(&["config", "--local", "pipeline.remote", name])?;
    context.local(&["config", "--local", "pipeline.remoteBranch", branch])?;
    context.local(&["config", "--local", "pipeline.localBranch", &local])?;
    Ok(Outcome::notice(
        "Destination selected. Check the remote and compare before publishing.",
    ))
}

fn set_identity(context: &Context<'_>, name: &str, email: &str) -> WorkbenchResult<Outcome> {
    let (name, email) = (name.trim(), email.trim());
    if name.is_empty() || email.is_empty() || !email.contains('@') {
        return Err(WorkbenchError::invalid(
            "Enter the name and email to record on your commits.",
        ));
    }
    // Stored for this repository only, so other projects keep their settings.
    context.local(&["config", "user.name", name])?;
    context.local(&["config", "user.email", email])?;
    Ok(Outcome::default())
}

/// Adds lines to a text file without rewriting what is already there, which
/// may not be valid UTF-8.
fn append_lines(path: &Path, lines: &str) -> WorkbenchResult<()> {
    let current = match fs::read(path) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Vec::new(),
        Err(error) => return Err(err(error)),
    };
    let mut file = fs::OpenOptions::new()
        .append(true)
        .create(true)
        .open(path)
        .map_err(err)?;
    let separator = if current.is_empty() || current.ends_with(b"\n") {
        ""
    } else {
        "\n"
    };
    file.write_all(format!("{separator}{lines}").as_bytes())
        .map_err(err)
}

/// Keeps Pipeline's scratch folders out of a commit even when a whole new parent
/// folder is selected. Git never shares this file with other people.
fn exclude_scratch(context: &Context<'_>) -> WorkbenchResult<()> {
    exclude_scratch_with(context.git)
}

/// Lists Pipeline's scratch folders in the repository's own exclude file, so
/// a commit made from a terminal or another program leaves them out too.
pub(super) fn exclude_scratch_with(git: &Git) -> WorkbenchResult<()> {
    let path = git.read_text(&["rev-parse", "--git-path", "info/exclude"])?;
    let path = git.root.join(path.trim());
    let current = fs::read(&path).unwrap_or_default();
    let current = String::from_utf8_lossy(&current);
    // Checked line by line: a repository may hold the list from an earlier build.
    let missing: String = SCRATCH_LINES
        .iter()
        .filter(|scratch| !current.lines().any(|line| line == **scratch))
        .map(|line| format!("{line}\n"))
        .collect();
    if missing.is_empty() {
        return Ok(());
    }
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(err)?;
    }
    append_lines(&path, &missing)
}

fn commit(
    context: &Context<'_>,
    paths: &[String],
    summary: &str,
    description: Option<&str>,
) -> WorkbenchResult<Outcome> {
    let summary = summary.trim();
    if summary.is_empty() {
        return Err(WorkbenchError::invalid("Write a short summary first."));
    }
    let (operation, _) = status::operation(context.git);
    if status::unmerged_count(context.git) > 0 {
        return Err(WorkbenchError::invalid(
            "Resolve the conflicted files before you commit.",
        ));
    }
    let mut message = vec!["commit", "--quiet", "-m", summary];
    if let Some(description) = description.map(str::trim).filter(|text| !text.is_empty()) {
        message.extend(["-m", description]);
    }
    exclude_scratch(context)?;
    match operation.as_deref() {
        None => {}
        // Git allows no partial commit here. Resolved files are already staged;
        // anything else in the folder stays out of the merge.
        Some("merge") | Some("cherry-pick") | Some("revert") => {
            context.local(&message)?;
            return Ok(Outcome::default());
        }
        Some(_) => {
            return Err(WorkbenchError::invalid(
                "Finish the rebase from a terminal before you commit.",
            ))
        }
    }
    let chosen = selected(context, paths)?;
    if let Some(row) = chosen
        .iter()
        .find(|row| row.is_directory && status::holds_repository(context.git, &row.path))
    {
        return Err(WorkbenchError::invalid(format!(
            "{} holds its own Git repository, so a commit here would save a link to it and none \
             of its files. Commit it in its own repository, or add it to .gitignore.",
            row.path
        )));
    }
    // Git refuses `add -A` for a tracked file in an ignored folder, as the generated
    // folder is once something untracked sits beside it. `add -u` skips that check.
    let (new, tracked): (Vec<_>, Vec<_>) = chosen
        .iter()
        .filter(|row| row.unstaged)
        .partition(|row| row.status == "untracked");
    let paths = |rows: &[&status::ChangedFile]| -> Vec<String> {
        rows.iter().map(|row| row.path.clone()).collect()
    };
    for (flag, rows) in [("-A", paths(&new)), ("-u", paths(&tracked))] {
        if !rows.is_empty() {
            let rows: Vec<&str> = rows.iter().map(String::as_str).collect();
            with_paths(context, &["add", flag], &rows)?;
        }
    }
    // A file staged as new and then deleted is gone once added, so `--only`
    // would not find it. A rename needs its old name too, or the file would be
    // committed twice. `--only` leaves staged work outside the selection alone.
    let mut commit_paths: Vec<&str> = chosen
        .iter()
        .filter(|row| {
            row.status != "added" || fs::symlink_metadata(context.git.root.join(&row.path)).is_ok()
        })
        .map(|row| row.path.as_str())
        .collect();
    commit_paths.extend(chosen.iter().filter_map(|row| row.old_path.as_deref()));
    if commit_paths.is_empty() {
        return Err(WorkbenchError::invalid(
            "Git found nothing to commit in those files.",
        ));
    }
    message.push("--only");
    with_paths(context, &message, &commit_paths)?;
    Ok(Outcome::default())
}

/// Working copies moved into hidden folders beside them while Git runs. If Git
/// fails they go back where they were; only once it succeeds do they go to the
/// Trash, under their own names.
#[derive(Default)]
struct SetAside(Vec<(PathBuf, PathBuf)>);

impl SetAside {
    /// Moves a working copy aside, and says whether there was one.
    fn keep(&mut self, context: &Context<'_>, path: &str) -> WorkbenchResult<bool> {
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
    fn put_back(self, mut error: WorkbenchError) -> WorkbenchError {
        for (original, folder) in self.0.into_iter().rev() {
            let back = fs::rename(Self::held(&original, &folder), &original);
            if back.is_ok() {
                let _ = fs::remove_dir(&folder);
            } else {
                error.message = format!(
                    "{} Your copy of {} could not be put back. It is in {}.",
                    error.message,
                    crate::file_viewer::display_path(&original),
                    crate::file_viewer::display_path(&folder)
                );
            }
        }
        error
    }

    /// Sends the copies to the Trash, and says whether there were any. A copy
    /// the Trash refuses stays where it is, and the error names each one.
    fn trash(self, trash: &dyn Fn(&Path) -> WorkbenchResult<()>) -> WorkbenchResult<bool> {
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
                        crate::file_viewer::display_path(&original),
                        crate::file_viewer::display_path(&folder)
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

/// Sends a working copy inside the project folder to the Trash, and says
/// whether there was one.
fn trash_copy(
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

/// Moves the working copies aside, returns the files to their last committed
/// state, then moves the copies to the Trash. New files are simply gone from
/// the folder. If Git fails, the copies go back where they were.
fn discard(
    context: &Context<'_>,
    paths: &[String],
    trash: &dyn Fn(&Path) -> WorkbenchResult<()>,
) -> WorkbenchResult<Outcome> {
    let chosen = selected(context, paths)?;
    for row in &chosen {
        let refusal = if row.status == "conflicted" {
            "A conflicted file can't be discarded. Choose a version to keep instead."
        } else if row.is_submodule {
            "A submodule's changes belong to its own repository. Discard them there."
        } else if row.staged && row.unstaged {
            // The Trash can hold the working copy, but not the staged version.
            "This file has staged and unstaged changes. Sort it out from a terminal, so neither version is lost."
        } else {
            continue;
        };
        return Err(WorkbenchError::invalid(refusal));
    }
    if context.status.as_ref().is_some_and(|s| s.head.is_none())
        && chosen
            .iter()
            .any(|row| row.status != "untracked" && row.status != "added")
    {
        return Err(WorkbenchError::invalid("There is no commit to go back to."));
    }
    // A copy set aside on a drive with no Trash could not reach it, so ask
    // before anything moves. A deleted file has no copy to keep.
    let held = |path: &str| fs::symlink_metadata(context.git.root.join(path)).is_ok();
    if chosen.iter().any(|row| {
        held(&row.path) || (row.status == "renamed" && row.old_path.as_deref().is_some_and(held))
    }) {
        file_browser::ensure_trash_available(&context.git.root).map_err(|_| {
            WorkbenchError::invalid("This drive has no Recycle Bin, so Pipeline can't keep a copy of your changes. Nothing was discarded.")
        })?;
    }
    let mut aside = SetAside::default();
    let restored = (|| {
        let mut unstage = Vec::new();
        let mut restore = Vec::new();
        for row in &chosen {
            aside.keep(context, &row.path)?;
            match row.status.as_str() {
                "untracked" => {}
                "added" | "copied" => unstage.push(row.path.as_str()),
                "renamed" => {
                    unstage.push(row.path.as_str());
                    if let Some(old) = &row.old_path {
                        // New work may already sit at the old name.
                        aside.keep(context, old)?;
                        restore.push(old.as_str());
                    }
                }
                _ => restore.push(row.path.as_str()),
            }
        }
        if !unstage.is_empty() {
            with_paths(context, &["reset", "--quiet"], &unstage)?;
        }
        if !restore.is_empty() {
            with_paths(
                context,
                &["restore", "--source=HEAD", "--staged", "--worktree"],
                &restore,
            )?;
        }
        Ok(())
    })();
    if let Err(error) = restored {
        return Err(aside.put_back(error));
    }
    // A deleted file has no working copy, so discarding it only brings it back.
    Ok(if aside.trash(trash)? {
        Outcome::notice("Moved to the Trash.")
    } else {
        Outcome::default()
    })
}

/// A `.gitignore` line matching exactly this path from the project folder.
fn ignore_pattern(path: &str) -> WorkbenchResult<String> {
    if path.contains(['\n', '\r']) {
        return Err(WorkbenchError::invalid(
            "This name has a line break, which a .gitignore line can't hold. Rename the file, then try again.",
        ));
    }
    let kept = path.trim_end_matches(' ');
    let mut pattern = String::from("/");
    for character in kept.chars() {
        if matches!(character, '\\' | '*' | '?' | '[' | '!' | '#') {
            pattern.push('\\');
        }
        pattern.push(character);
    }
    // Git drops unescaped spaces at the end of a line.
    for _ in kept.len()..path.len() {
        pattern.push_str("\\ ");
    }
    Ok(pattern)
}

fn ignore(context: &Context<'_>, path: &str) -> WorkbenchResult<Outcome> {
    let path = checked_path(path)?;
    let pattern = ignore_pattern(path)?;
    let committed = context.status.as_ref().is_some_and(|s| s.head.is_some())
        && !context
            .git
            .read(&["ls-tree", "--name-only", "HEAD", "--", path])?
            .is_empty();
    if committed {
        return Err(WorkbenchError::invalid(
            "This file is already in the repository, so .gitignore won't affect it.",
        ));
    }
    if !context.git.read(&["ls-files", "--", path])?.is_empty() {
        with_paths(context, &["reset", "--quiet"], &[path])?;
    }
    let file = context.git.root.join(".gitignore");
    if fs::symlink_metadata(&file).is_ok_and(|meta| !meta.is_file()) {
        return Err(WorkbenchError::invalid(".gitignore is not a regular file."));
    }
    append_lines(&file, &format!("{pattern}\n"))?;
    Ok(Outcome::notice(format!("Added {path} to .gitignore.")))
}

fn undo_commit(context: &Context<'_>) -> WorkbenchResult<Outcome> {
    let status = context
        .status
        .as_ref()
        .ok_or_else(|| WorkbenchError::invalid("The project folder is not a Git repository"))?;
    let (operation, _) = status::operation(context.git);
    if operation.is_some() || !status::latest_commit_is_local(context.git, status) {
        return Err(WorkbenchError::invalid(
            "Only a commit that hasn't been pushed can be undone.",
        ));
    }
    let message = context.git.read_text(&["log", "-1", "--format=%B"])?;
    context.local(&["reset", "--quiet", "--soft", "HEAD~1"])?;
    Ok(Outcome {
        notice: Some("Commit undone. Its changes are back in your list.".to_string()),
        undone_message: Some(message.trim().to_string()),
        arrived: None,
    })
}

fn checked_branch<'a>(context: &Context<'_>, name: &'a str) -> WorkbenchResult<&'a str> {
    let name = name.trim();
    context
        .git
        .read(&["check-ref-format", "--branch", name])
        .map_err(|_| {
            WorkbenchError::invalid(format!("\"{name}\" can't be used as a branch name."))
        })?;
    Ok(name)
}

fn switch_branch(context: &Context<'_>, name: &str) -> WorkbenchResult<Outcome> {
    let name = checked_branch(context, name)?;
    let local = format!("refs/heads/{name}");
    if context
        .git
        .read(&["rev-parse", "--verify", "--quiet", &local])
        .is_ok()
    {
        context.local(&["switch", "--quiet", name])?;
        return Ok(Outcome::default());
    }
    let branch = status::branches(context.git)
        .into_iter()
        .find(|branch| branch.name == name)
        .ok_or_else(|| WorkbenchError::invalid("That branch no longer exists."))?;
    match &branch.remote_ref {
        Some(remote) => context.local(&["switch", "--quiet", "--track", remote])?,
        None => context.local(&["switch", "--quiet", name])?,
    };
    Ok(Outcome::default())
}

fn create_branch(context: &Context<'_>, name: &str) -> WorkbenchResult<Outcome> {
    let name = checked_branch(context, name)?;
    context.local(&["switch", "--quiet", "-c", name])?;
    Ok(Outcome::default())
}

fn fetch(context: &Context<'_>) -> WorkbenchResult<Outcome> {
    let remote = context.remote_name()?;
    context.fetching(&["--quiet", "--prune"], &remote)?;
    context.git.record_fetch(&remote)?;
    let arrived = (context.status.as_ref())
        .and_then(|before| repository::arrived_since(before, &|args| context.git.read(args)));
    Ok(Outcome {
        arrived,
        ..Outcome::default()
    })
}

/// Fetches, then merges as a separate step. Stop can end only the network part,
/// so it never interrupts Git while it rewrites files in the folder. The fetch
/// runs under the guard and the merge doesn't: a merge needs the repository's
/// filters to write its files correctly.
fn pull(context: &Context<'_>) -> WorkbenchResult<Outcome> {
    let has_upstream = context
        .status
        .as_ref()
        .is_some_and(|status| status.upstream.is_some());
    if !has_upstream {
        return Err(WorkbenchError::invalid(
            "Select and check an existing destination branch first.",
        ));
    }
    let remote = context.remote_name()?;
    let target = destination_branch(context, &remote, false)?;
    let arrived = fetch(context)?.arrived;
    if context.cancel.load(Ordering::Relaxed) {
        return Ok(Outcome {
            arrived,
            ..Outcome::notice("Stopped. Nothing was merged.")
        });
    }
    let merged = context
        .git
        .act(
            &[
                "merge",
                "--quiet",
                "--no-edit",
                &format!("refs/remotes/{remote}/{target}"),
            ],
            NETWORK_TIMEOUT,
            None,
        )
        .map_err(|error| context.explained(error));
    let outcome = match merged {
        Ok(_) => Outcome::default(),
        // Git stops here on purpose. The page takes over with the conflict list.
        Err(_) if status::operation(context.git).0.as_deref() == Some("merge") => {
            Outcome::notice("Some files changed on both sides. Choose what to keep below.")
        }
        Err(error) => return Err(error),
    };
    Ok(Outcome { arrived, ..outcome })
}

fn push(context: &Context<'_>) -> WorkbenchResult<Outcome> {
    let remote = context.remote_name()?;
    let branch = destination_branch(context, &remote, true)?;
    let destination = format!("HEAD:refs/heads/{branch}");
    // A branch that already tracks this destination can pull what it is
    // missing; only a first publish needs the advice for a remote with its own
    // history.
    let tracked = context
        .status
        .as_ref()
        .and_then(|status| status.upstream.as_deref())
        == Some(format!("{remote}/{branch}").as_str());
    context
        .git
        .act(
            &[
                "push",
                "--quiet",
                "--set-upstream",
                "--",
                &remote,
                &destination,
            ],
            NETWORK_TIMEOUT,
            Some(context.cancel),
        )
        .map_err(|error| {
            if tracked {
                context.explained(error)
            } else {
                WorkbenchError::invalid(errors::explain_publish(
                    &error.message,
                    context.remote(),
                    &branch,
                ))
            }
        })?;
    Ok(Outcome::default())
}

/// The remote branch that Push publishes to or Pull merges. A destination chosen
/// for this branch wins. Otherwise Pull follows the branch's upstream, and Push
/// publishes under the branch's own name: like Git's `push.default=simple`, it
/// refuses an upstream of another name instead of publishing onto it.
fn destination_branch(
    context: &Context<'_>,
    remote: &str,
    publishing: bool,
) -> WorkbenchResult<String> {
    let current = context.branch()?;
    let selected = repository::selected_branch(&|args| context.git.read(args), Some(&current));
    let branch = match selected {
        Some(selected) => selected,
        None => {
            let tracked = context
                .status
                .as_ref()
                .and_then(|status| status.upstream.as_ref())
                .and_then(|target| target.strip_prefix(&format!("{remote}/")))
                .map(str::to_owned);
            match tracked {
                Some(tracked) if publishing && tracked != current => {
                    return Err(WorkbenchError::invalid(format!(
                        "This branch tracks {remote}/{tracked}, which has a different name. \
                         To publish there, select {remote}/{tracked} as this branch's destination \
                         first; otherwise switch to {tracked}."
                    )));
                }
                Some(tracked) => tracked,
                None => current,
            }
        }
    };
    checked_branch(context, &branch)?;
    if context
        .remote()
        .is_some_and(|remote| remote.provider.as_deref() == Some("overleaf"))
        && (!["main", "master"].contains(&branch.as_str())
            || context
                .git
                .read(&[
                    "rev-parse",
                    "--verify",
                    &format!("refs/remotes/{remote}/{branch}"),
                ])
                .is_err())
    {
        return Err(WorkbenchError::invalid("Check Overleaf and select its existing main or master branch before pulling or publishing"));
    }
    Ok(branch)
}

fn has_conflict_markers(bytes: &[u8]) -> bool {
    bytes
        .split(|byte| *byte == b'\n')
        .any(|line| line.starts_with(b"<<<<<<< "))
}

fn resolve(
    context: &Context<'_>,
    path: &str,
    choice: ConflictChoice,
    trash: &dyn Fn(&Path) -> WorkbenchResult<()>,
) -> WorkbenchResult<Outcome> {
    let path = checked_path(path)?;
    let (operation, _) = status::operation(context.git);
    let side = match choice {
        ConflictChoice::Ours => Some(("--ours", '2')),
        ConflictChoice::Theirs => Some(("--theirs", '3')),
        ConflictChoice::Edited => None,
    };
    if side.is_some() && operation.as_deref() == Some("rebase") {
        return Err(WorkbenchError::invalid(
            "Finish the rebase from a terminal.",
        ));
    }
    match side {
        Some((flag, stage)) => {
            // Each line starts `<mode> <hash> <stage>\t<path>`.
            let stages = context
                .git
                .read_text(&["ls-files", "--unmerged", "--", path])?;
            if stages.is_empty() {
                return Err(WorkbenchError::invalid(
                    "This file is no longer in conflict.",
                ));
            }
            let exists = stages.lines().any(|line| {
                line.split('\t')
                    .next()
                    .is_some_and(|fields| fields.ends_with(stage))
            });
            // The file may hold a hand merge, whatever markers are left in it. A
            // folder here is a submodule, which checkout leaves as it is.
            let folder =
                fs::symlink_metadata(context.git.root.join(path)).is_ok_and(|meta| meta.is_dir());
            // The Trash goes first: if it refuses the copy, the file and the
            // conflict stay exactly as they were.
            let kept = !(exists && folder) && trash_copy(context, path, trash)?;
            let chosen = if exists {
                context
                    .local(&["checkout", flag, "--", path])
                    .and_then(|_| context.local(&["add", "-u", "--", path]))
            } else {
                context.local(&["rm", "--quiet", "--force", "--", path])
            };
            if let Err(mut error) = chosen {
                if kept {
                    error.message =
                        format!("{} Your previous copy is in the Trash.", error.message);
                }
                return Err(error);
            }
            if kept {
                return Ok(Outcome::notice("Your previous copy is in the Trash."));
            }
        }
        None => {
            let target = context.git.root.join(path);
            if fs::symlink_metadata(&target).is_ok_and(|meta| meta.is_file())
                && fs::metadata(&target).map_err(err)?.len() <= MAX_FILE
                && has_conflict_markers(&fs::read(&target).map_err(err)?)
            {
                return Err(WorkbenchError::invalid(
                    "This file still has conflict markers. Edit it, then try again.",
                ));
            }
            context.local(&["add", "-u", "--", path])?;
        }
    }
    Ok(Outcome::default())
}

fn abort(context: &Context<'_>) -> WorkbenchResult<Outcome> {
    let (operation, _) = status::operation(context.git);
    let operation = operation.ok_or_else(|| WorkbenchError::invalid("Nothing is in progress."))?;
    context.local(&[operation.as_str(), "--abort"])?;
    Ok(Outcome::default())
}

#[cfg(test)]
mod parse_tests {
    use super::*;

    #[test]
    fn remote_addresses_refuse_helpers_passwords_and_local_paths() {
        for good in [
            "https://github.com/owner/name.git",
            "https://ada@bitbucket.org/team/name.git",
            "git@bitbucket.org:team/name.git",
            "ssh://git@github.com/owner/name.git",
            "  https://git.overleaf.com/64f0c0ffee  ",
        ] {
            assert!(remote_address(good).is_ok(), "{good}");
        }
        // Whatever sits before the host in an HTTPS address may be a token.
        assert_eq!(
            remote_address("https://ghp_token@github.com/owner/name.git").unwrap(),
            "https://github.com/owner/name.git"
        );
        assert!(remote_address("https://git@ overleaf.com/p").is_err());
        assert_eq!(
            remote_address("https://git.overleaf.com/project123").unwrap(),
            "https://git@git.overleaf.com/project123"
        );
        assert_eq!(
            remote_address("https://git@git.overleaf.com/project123").unwrap(),
            "https://git@git.overleaf.com/project123"
        );
        for bad in [
            "ext::sh -c touch%20x",
            "--upload-pack=touch",
            "file:///tmp/repo.git",
            "http://github.com/owner/name.git",
            "/srv/git/local.git",
            "https://user:secret@github.com/owner/name.git",
            "https://github.com/owner/na me.git",
        ] {
            assert!(remote_address(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn ignore_lines_match_only_the_literal_path() {
        assert_eq!(ignore_pattern("data/raw.csv").unwrap(), "/data/raw.csv");
        assert_eq!(ignore_pattern("a[1]*.dta").unwrap(), "/a\\[1]\\*.dta");
        assert_eq!(ignore_pattern("draft  ").unwrap(), "/draft\\ \\ ");
        assert_eq!(ignore_pattern("a b.txt").unwrap(), "/a b.txt");
        assert!(ignore_pattern("a\nb").is_err());
        assert!(ignore_pattern("a\rb").is_err());
    }

    #[test]
    fn conflict_markers_are_found_only_at_line_starts() {
        assert!(has_conflict_markers(b"a\n<<<<<<< HEAD\nb"));
        assert!(!has_conflict_markers(b"a <<<<<<< HEAD\n"));
    }
}
