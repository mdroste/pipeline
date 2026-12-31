//! Changes the researcher asks for: commits, branches, sync, and conflict
//! resolution. Each action refreshes and returns the page's state.
use super::super::{
    err, file_browser, lock_waiting, research, Store, WorkbenchError, WorkbenchResult, MAX_FILE,
};
use super::overwrites::{self, trash_copy, SetAside, Step};
use super::{
    checked_path, errors, repository, status, view, ActionGuard, Git, RepositoryStatus,
    VersionControl, LOCAL_TIMEOUT, NETWORK_TIMEOUT,
};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::io::Write;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

mod changes;
mod setup;
mod sync;

#[cfg(test)]
use changes::ignore_pattern;
use changes::{commit, create_branch, discard, ignore, switch_branch, undo_commit};
#[cfg(test)]
use setup::remote_address;
use setup::{add_remote, clone_into_empty, initialize, select_remote, set_identity, set_remote};
#[cfg(test)]
use sync::has_conflict_markers;
use sync::{abort, fetch, pull, push, resolve};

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

/// Takes the project lock for an action that changes files, waiting briefly for a
/// save or a folder check to finish, and refuses one that could reach a local
/// job's files. A running job holds the lock only while it is
/// prepared, so the lock alone would let a branch switch rewrite what the job is
/// reading, or leave another branch's bytes to be recorded as the job's output.
pub(crate) fn claim_project(
    store: &Store,
    workspace_id: &str,
    root: &Path,
    action: &Action,
) -> WorkbenchResult<crate::workbench::project::FileLock> {
    let lock = lock_waiting(store, workspace_id)?;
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
}

#[derive(Default)]
pub(super) struct Outcome {
    pub(super) notice: Option<String>,
    pub(super) undone_message: Option<String>,
}

impl Outcome {
    fn notice(text: impl Into<String>) -> Self {
        Self {
            notice: Some(text.into()),
            ..Self::default()
        }
    }
}

/// Runs one action. `arrived` receives the commits a fetch or pull brought to the
/// remote branch, for automations, even when the action then fails: a merge can be
/// refused after its fetch, and the next fetch would find nothing new to report.
pub fn perform(
    root: &Path,
    action: Action,
    arrived: &mut Option<repository::Arrived>,
) -> WorkbenchResult<ActionResult> {
    let git = Git::open(root).ok_or_else(|| WorkbenchError::invalid("Git is not installed"))?;
    let guard = ActionGuard::claim(root)?;
    let trash = |path: &Path| file_browser::system_trash(path);
    let outcome = run(&git, action, &guard.cancel, &trash, arrived)?;
    drop(guard);
    Ok(ActionResult {
        state: view(&git)?,
        notice: outcome.notice,
        undone_message: outcome.undone_message,
    })
}

pub(super) struct Context<'a> {
    pub(super) git: &'a Git,
    pub(super) status: Option<RepositoryStatus>,
    cancel: &'a AtomicBool,
}

impl Context<'_> {
    fn remote(&self) -> Option<&repository::RepositoryRemote> {
        self.status.as_ref()?.remote.as_ref()
    }

    fn explained(&self, error: WorkbenchError) -> WorkbenchError {
        errors::problem(&error.message, self.remote())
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
        const UNCONNECTED: &str = "Connect a remote first.";
        match &self.status {
            Some(status) => repository::remote_name(status, UNCONNECTED),
            None => Err(WorkbenchError::invalid(UNCONNECTED)),
        }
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
    arrived: &mut Option<repository::Arrived>,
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
        Action::Fetch => fetch(&context, arrived),
        Action::Pull => pull(&context, arrived),
        Action::Push => push(&context),
        Action::Resolve { path, choice } => resolve(&context, &path, choice, trash),
        Action::AbortOperation => abort(&context),
    }
}

/// A NUL-separated list of literal paths. A file instead of arguments keeps a
/// first commit of thousands of files under the command-line limit.
fn path_list(paths: &[&str]) -> WorkbenchResult<tempfile::NamedTempFile> {
    let mut list = crate::private_temp::file(".paths").map_err(err)?;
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
