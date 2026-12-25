//! Starting or cloning a repository, its remote, and the name commits carry.
use super::changes::checked_branch;
use super::{
    err, errors, repository, Context, Git, Outcome, WorkbenchError, WorkbenchResult,
    NETWORK_TIMEOUT,
};
use std::fs;
use std::io::Write;
use std::path::Path;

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

pub(super) fn initialize(context: &Context<'_>) -> WorkbenchResult<Outcome> {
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

pub(super) fn clone_into_empty(context: &Context<'_>, url: &str) -> WorkbenchResult<Outcome> {
    let url = remote_address(url)?;
    if fs::read_dir(&context.git.root)
        .map_err(err)?
        .next()
        .is_some()
    {
        return Err(WorkbenchError::invalid("Cloning requires an empty attached folder. Existing files are preserved; attach an empty destination or open an existing clone."));
    }
    context
        .git
        .act(
            &["clone", "--", &url, "."],
            NETWORK_TIMEOUT,
            Some(context.cancel),
        )
        .map_err(|error| {
            errors::clone_problem(
                &error.message,
                repository::parse_remote("origin", &url).as_ref(),
            )
        })?;
    context.git.record_fetch("origin")?;
    Ok(Outcome::notice(
        "Repository cloned. Inspect its files and select the project connection when ready.",
    ))
}

/// A remote address Git will contact without running anything locally. HTTPS
/// sign-in details are dropped: `.git/config` is plain text, and Bitbucket's
/// clone addresses carry a username the credential helper doesn't need.
pub(super) fn remote_address(url: &str) -> WorkbenchResult<String> {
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
/// is added only when there is none, and nothing changes while the branch has yet
/// to choose among several. If the remotes can't be read, adding fails on an
/// existing `origin`, so no other remote is changed.
pub(super) fn set_remote(context: &Context<'_>, url: &str) -> WorkbenchResult<Outcome> {
    let url = remote_address(url)?;
    match context.remote_name() {
        Ok(name) => {
            context.local(&["remote", "set-url", "--", &name, &url])?;
            // A separate push address would still send Push to the old place.
            let push = format!("remote.{name}.pushurl");
            let own = ["config", "--local", "--get", &push];
            if context.git.read(&own).is_ok() {
                context.local(&["config", "--local", "--unset-all", &push])?;
            }
        }
        Err(error)
            if context
                .status
                .as_ref()
                .is_some_and(|s| s.destination_needed) =>
        {
            return Err(error)
        }
        Err(_) => {
            context.local(&["remote", "add", "origin", &url])?;
        }
    };
    Ok(Outcome::default())
}

pub(super) fn add_remote(context: &Context<'_>, name: &str, url: &str) -> WorkbenchResult<Outcome> {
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

pub(super) fn select_remote(
    context: &Context<'_>,
    name: &str,
    branch: &str,
) -> WorkbenchResult<Outcome> {
    let remotes = repository::list_remotes(&|args| context.git.read(args));
    let remote = remotes
        .iter()
        .find(|remote| remote.name == name)
        .ok_or_else(|| WorkbenchError::invalid("Select an existing remote"))?;
    let branch = checked_branch(context, branch)?;
    if remote.provider.as_deref() == Some("overleaf") && !["main", "master"].contains(&branch) {
        return Err(WorkbenchError::invalid("Overleaf uses its existing main or master branch; it cannot publish local review branches as new branches"));
    }
    // The destination belongs to the branch it is chosen on; other branches keep
    // their own, or publish under their own names to the remote they follow.
    let local = context.branch()?;
    let read = |args: &[&str]| context.git.read(args);
    let replaces_earlier = repository::earlier_choice_owner(&read).as_deref() == Some(&*local);
    let key = repository::destination_key(&local);
    let value = format!("{name} {branch} {local}");
    context.local(&["config", "--local", &key, &value])?;
    // This choice replaces the one an earlier version saved for this branch.
    for key in repository::EARLIER_KEYS {
        if replaces_earlier
            && context
                .git
                .read(&["config", "--local", "--get", key])
                .is_ok()
        {
            context.local(&["config", "--local", "--unset-all", key])?;
        }
    }
    Ok(Outcome::notice(
        "Destination selected. Check the remote and compare before publishing.",
    ))
}

pub(super) fn set_identity(
    context: &Context<'_>,
    name: &str,
    email: &str,
) -> WorkbenchResult<Outcome> {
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
pub(super) fn append_lines(path: &Path, lines: &str) -> WorkbenchResult<()> {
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
pub(super) fn exclude_scratch(context: &Context<'_>) -> WorkbenchResult<()> {
    exclude_scratch_with(context.git)
}

/// Lists Pipeline's scratch folders in the repository's own exclude file, so
/// a commit made from a terminal or another program leaves them out too.
pub(in crate::workbench::project::version_control) fn exclude_scratch_with(
    git: &Git,
) -> WorkbenchResult<()> {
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
