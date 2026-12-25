//! Fetch, pull, push, and settling the conflicts a merge leaves.
use super::changes::checked_branch;
use super::{
    checked_path, err, errors, overwrites, repository, status, trash_copy, ConflictChoice, Context,
    Outcome, Step, WorkbenchError, WorkbenchResult, MAX_FILE, NETWORK_TIMEOUT,
};
use std::fs;
use std::path::Path;
use std::sync::atomic::Ordering;

pub(super) fn fetch(
    context: &Context<'_>,
    arrived: &mut Option<repository::Arrived>,
) -> WorkbenchResult<Outcome> {
    let remote = context.remote_name()?;
    let fetched = context
        .fetching(&["--quiet", "--prune"], &remote)
        .and_then(|_| context.git.record_fetch(&remote));
    // First, because a fetch can fail after it brought this branch's commits.
    *arrived = (context.status.as_ref())
        .and_then(|before| repository::arrived_since(before, &|args| context.git.read(args)));
    fetched.map(|_| Outcome::default())
}

/// Fetches, then merges as a separate step. Stop can end only the network part,
/// so it never interrupts Git while it rewrites files in the folder. The fetch
/// runs under the guard and the merge doesn't: a merge needs the repository's
/// filters to write its files correctly. A merge that would write over a file Git
/// isn't tracking doesn't start, but what was fetched stays.
///
/// A renamed folder doesn't take a coauthor's new files with it
/// (`merge.directoryRenames`): Git would then write them where no comparison of the
/// two branches shows, over anything there. They stay in the folder's old name.
pub(super) fn pull(
    context: &Context<'_>,
    arrived: &mut Option<repository::Arrived>,
) -> WorkbenchResult<Outcome> {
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
    fetch(context, arrived)?;
    if context.cancel.load(Ordering::Relaxed) {
        return Ok(Outcome::notice("Stopped. Nothing was merged."));
    }
    let target = format!("refs/remotes/{remote}/{target}");
    overwrites::refuse(context, Step::Pull(&target))?;
    let marked = overwrites::copy_marked(context)?;
    let merged = context
        .git
        .act(
            &[
                "-c",
                "merge.directoryRenames=false",
                "merge",
                "--quiet",
                "--no-edit",
                &target,
            ],
            NETWORK_TIMEOUT,
            None,
        )
        .map_err(|error| context.explained(error));
    match merged {
        Ok(_) => {
            marked.forget();
            Ok(Outcome::default())
        }
        // Git stops here on purpose. The page takes over with the conflict list.
        Err(_) if status::operation(context.git).0.as_deref() == Some("merge") => {
            marked.forget();
            Ok(Outcome::notice(
                "Some files changed on both sides. Choose what to keep below.",
            ))
        }
        Err(error) => Err(marked.put_back(error)),
    }
}

/// Whether a Git setting asks a push to publish submodules too. Each would go to the
/// remote of the same name in its own repository, which nobody chose here. Git obeys
/// whichever of the two settings comes last, so either one counts.
fn publishes_submodules(context: &Context<'_>) -> bool {
    let is = |options: &[&str], wanted: &[&str]| {
        let args = [&["config", "--get"], options].concat();
        let value = context.git.read_text(&args);
        value.is_ok_and(|value| wanted.contains(&value.trim()))
    };
    is(&["push.recurseSubmodules"], &["on-demand", "only"])
        || is(&["--type=bool", "submodule.recurse"], &["true"])
}

/// The only place this app pushes. It reaches the remote the researcher chose for
/// this branch, the one the branch tracks, or the only one there is, and refuses
/// when none of those answers.
pub(super) fn push(context: &Context<'_>) -> WorkbenchResult<Outcome> {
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
    let mut args = vec!["push", "--quiet", "--set-upstream"];
    if publishes_submodules(context) {
        // Refuses instead when a submodule has commits nobody else can get.
        args.push("--recurse-submodules=check");
    }
    args.extend(["--", &remote, &destination]);
    context
        .git
        .act(&args, NETWORK_TIMEOUT, Some(context.cancel))
        .map_err(|error| {
            if tracked {
                context.explained(error)
            } else {
                errors::publish_problem(&error.message, context.remote(), &branch)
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
    let selected = repository::selected_destination(&|args| context.git.read(args), Some(&current));
    let branch = match selected {
        Some(selected) => selected.branch,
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
                         Under Remote destinations, select {remote}/{current} to publish it as \
                         {current}, or {remote}/{tracked} to publish it there."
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

pub(super) fn has_conflict_markers(bytes: &[u8]) -> bool {
    bytes
        .split(|byte| *byte == b'\n')
        .any(|line| line.starts_with(b"<<<<<<< "))
}

pub(super) fn resolve(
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
            if exists {
                overwrites::refuse(context, Step::Resolve(path))?;
            }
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

pub(super) fn abort(context: &Context<'_>) -> WorkbenchResult<Outcome> {
    let (operation, _) = status::operation(context.git);
    let operation = operation.ok_or_else(|| WorkbenchError::invalid("Nothing is in progress."))?;
    overwrites::refuse(context, Step::Abort(&operation))?;
    if operation != "rebase" {
        return context
            .local(&[operation.as_str(), "--abort"])
            .map(|_| Outcome::default())
            .map_err(|error| overwrites::explain_abort(context, &operation, error));
    }
    // Aborting a rebase replaces every tracked file, changed since or not, and even
    // one Git was told to take as unchanged.
    overwrites::refuse_edited(context, &operation)?;
    let marked = overwrites::copy_marked(context)?;
    let aborted = context.local(&["rebase", "--abort"]);
    let restored = marked.restore();
    aborted?;
    restored.map(|_| Outcome::default())
}
