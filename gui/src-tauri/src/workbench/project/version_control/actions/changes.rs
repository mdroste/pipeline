//! Commits, discarded changes, ignored files, and branches.
use super::setup::{append_lines, exclude_scratch};
use super::{
    checked_path, file_browser, overwrites, selected, status, with_paths, Context, Outcome,
    SetAside, Step, WorkbenchError, WorkbenchResult,
};
use std::fs;
use std::path::Path;

pub(super) fn commit(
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

/// Moves the working copies aside, returns the files to their last committed
/// state, then moves the copies to the Trash. New files are simply gone from
/// the folder. If Git fails, the copies go back where they were.
pub(super) fn discard(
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
        if !restore.is_empty() {
            overwrites::refuse(context, Step::Discard(&restore))?;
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
pub(super) fn ignore_pattern(path: &str) -> WorkbenchResult<String> {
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

pub(super) fn ignore(context: &Context<'_>, path: &str) -> WorkbenchResult<Outcome> {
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

pub(super) fn undo_commit(context: &Context<'_>) -> WorkbenchResult<Outcome> {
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
    })
}

pub(super) fn checked_branch<'a>(context: &Context<'_>, name: &'a str) -> WorkbenchResult<&'a str> {
    let name = name.trim();
    context
        .git
        .read(&["check-ref-format", "--branch", name])
        .map_err(|_| {
            WorkbenchError::invalid(format!("\"{name}\" can't be used as a branch name."))
        })?;
    Ok(name)
}

pub(super) fn switch_branch(context: &Context<'_>, name: &str) -> WorkbenchResult<Outcome> {
    let name = checked_branch(context, name)?;
    let local = format!("refs/heads/{name}");
    if context
        .git
        .read(&["rev-parse", "--verify", "--quiet", &local])
        .is_ok()
    {
        overwrites::refuse(context, Step::Switch { name, to: &local })?;
        context.local(&["switch", "--quiet", name])?;
        return Ok(Outcome::default());
    }
    let branch = status::branches(context.git)
        .into_iter()
        .find(|branch| branch.name == name)
        .ok_or_else(|| WorkbenchError::invalid("That branch no longer exists."))?;
    match &branch.remote_ref {
        Some(remote) => {
            let to = format!("refs/remotes/{remote}");
            overwrites::refuse(context, Step::Switch { name, to: &to })?;
            context.local(&["switch", "--quiet", "--track", remote])?
        }
        None => context.local(&["switch", "--quiet", name])?,
    };
    Ok(Outcome::default())
}

pub(super) fn create_branch(context: &Context<'_>, name: &str) -> WorkbenchResult<Outcome> {
    let name = checked_branch(context, name)?;
    context.local(&["switch", "--quiet", "-c", name])?;
    Ok(Outcome::default())
}
