//! Explicit recovery and disposal of private copies; never touch the source tree.
use super::copies::git;
use super::Checkpoint;
use crate::workbench::project::git_process::git_path;
use crate::workbench::project::{decode, err, put, record, root, ProjectRecord};
use crate::workbench::{
    research,
    store::{is_copy, root_identity, Store, WorkbenchError, WorkbenchResult},
};
use std::{
    fs,
    path::{Path, PathBuf},
};

fn private_root(store: &Store, ws: &str, id: &str, c: &Checkpoint) -> WorkbenchResult<PathBuf> {
    if [ws, id].iter().any(|s| {
        s.is_empty()
            || s.len() > 128
            || !s
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"_-".contains(&b))
    }) {
        return Err(WorkbenchError::invalid("Invalid private copy identity"));
    }
    let relative = Path::new("project-copies").join(ws).join(id);
    if !Path::new(&c.task_root).ends_with(&relative) {
        return Err(WorkbenchError::invalid(
            "Only a private edit copy can be recovered or removed here",
        ));
    }
    let target = store.root_path().join(relative);
    for path in [
        store.root_path().join("project-copies"),
        target.parent().unwrap().to_path_buf(),
        target.clone(),
    ] {
        let meta = match fs::symlink_metadata(&path) {
            Err(error) if path == target && error.kind() == std::io::ErrorKind::NotFound => {
                continue
            }
            other => other.map_err(err)?,
        };
        if !meta.is_dir() || meta.file_type().is_symlink() {
            return Err(WorkbenchError::invalid(
                "The private edit copy must be a real directory",
            ));
        }
    }
    Ok(target)
}

/// The researcher explicitly selects recovery after moving/copying the store.
/// A replacement at the original path is never silently authorized by this action.
pub(in crate::workbench::project) fn recover_copy(
    store: &Store,
    ws: &str,
    id: &str,
    revision: i64,
) -> WorkbenchResult<ProjectRecord> {
    ensure_idle(store, ws, id)?;
    let r = record(store, ws, id, "checkpoint")?;
    if r.revision != revision {
        return Err(WorkbenchError::conflict(
            "The edit changed; refresh before recovering it",
        ));
    }
    let mut c: Checkpoint = decode(&r)?;
    if c.copy_discarded || !matches!(c.backend.as_str(), "copy" | "git") {
        return Err(WorkbenchError::invalid(
            "This edit has no recoverable private copy",
        ));
    }
    let target = private_root(store, ws, id, &c)?;
    if Path::new(&c.task_root) == target {
        return Err(WorkbenchError::conflict(
            "This copy has not moved. A replacement folder cannot be adopted as the original edit",
        ));
    }
    if !store.is_folder(ws, &c.root_identity, &root(store, ws)?)? {
        return Err(WorkbenchError::conflict(
            "Restore the original project folder before recovering its edit",
        ));
    }
    research::jobs::ensure_copy_free(ws, &target)?;
    research::jobs::ensure_copy_free(ws, Path::new(&c.task_root))?;
    // Open the new root with the same confinement used by subsequent file reads.
    let _reader = super::super::files::SafeRoot::for_records(&target)?;
    let link = target.join(".git");
    let old_link = if c.backend == "git" && link.try_exists().map_err(err)? {
        let meta = fs::symlink_metadata(&link).map_err(err)?;
        if !meta.is_file() || meta.file_type().is_symlink() || meta.len() > 32_768 {
            return Err(WorkbenchError::invalid(
                "The copied Git worktree has an invalid metadata link",
            ));
        }
        let text = fs::read_to_string(&link).map_err(err)?;
        if !text.starts_with("gitdir: ") {
            return Err(WorkbenchError::invalid("Invalid Git worktree link"));
        }
        Some(text)
    } else {
        None
    };
    c.task_root = target.to_string_lossy().into_owned();
    c.task_root_identity = root_identity(&target)?;
    c.backend = "copy".into();
    c.git = None;
    c.checked_execution_ids.clear();
    if c.state == "review" {
        c.state = "isolated".into();
    }
    c.limitations.push("Recovered from the selected data folder. Inspect the files and rerun checks before accepting changes.".into());
    // Remove only the worktree's host-specific link, never its target or working files.
    if old_link.is_some() {
        fs::remove_file(&link).map_err(err)?;
    }
    let saved = crate::workbench::project::records::put_checked(
        store,
        ws,
        id,
        "checkpoint",
        revision,
        &c,
        |tx| {
            tx.execute("UPDATE project_copy_updates SET revision=revision+1 WHERE workspace_id=?1 AND checkpoint_id=?2 AND revision=?3", rusqlite::params![ws,id,revision]).map_err(err)?;
            Ok(())
        },
    );
    match saved {
        Ok(saved) => Ok(saved),
        Err(error) => {
            if let Some(text) = old_link {
                fs::write(link, text).map_err(err)?;
            }
            Err(error)
        }
    }
}

pub(in crate::workbench::project) fn discard_settled_copy(
    store: &Store,
    ws: &str,
    id: &str,
    revision: i64,
) -> WorkbenchResult<ProjectRecord> {
    ensure_idle(store, ws, id)?;
    let r = record(store, ws, id, "checkpoint")?;
    if r.revision != revision {
        return Err(WorkbenchError::conflict(
            "The edit changed; refresh before removing its copy",
        ));
    }
    let mut c: Checkpoint = decode(&r)?;
    if !super::is_settled(&c.state) {
        return Err(WorkbenchError::conflict(
            "Finish or discard the edit before removing its copy",
        ));
    }
    if c.copy_discarded {
        return Ok(r);
    }
    let target = private_root(store, ws, id, &c)?;
    if target != Path::new(&c.task_root)
        || (target.try_exists().map_err(err)?
            && !is_copy(store.root_path(), &c.task_root_identity, &target)?)
    {
        return Err(WorkbenchError::conflict(
            "Recover the moved copy before removing it; a replaced folder cannot be removed",
        ));
    }
    research::jobs::ensure_copy_free(ws, &target)?;
    if target.try_exists().map_err(err)? {
        fs::remove_dir_all(&target).map_err(err)?;
    }
    if c.backend == "git" {
        forget_worktree(store, ws, &target, &c);
    }
    super::refresh::forget(id);
    c.copy_discarded = true;
    put(store, ws, id, "checkpoint", revision, &c)
}

/// Drops a removed Git copy's entry from the repository's worktree list and its
/// `codex/` branch, so neither lingers in the Branch menu. Best effort. The
/// branch goes only while it holds nothing that isn't merged, as `branch -d`
/// decides; files in the project folder are never touched.
fn forget_worktree(store: &Store, ws: &str, target: &Path, c: &Checkpoint) {
    let Ok(source) = root(store, ws) else {
        return;
    };
    let path = git_path(target).to_string_lossy().into_owned();
    let _ = git(&source, &["worktree", "remove", "--force", &path]);
    let branch = c
        .git
        .as_ref()
        .and_then(|state| state.get("taskBranch"))
        .and_then(|branch| branch.as_str())
        .filter(|branch| branch.starts_with("codex/"));
    if let Some(branch) = branch {
        let _ = git(&source, &["branch", "-d", "--", branch]);
    }
}

fn ensure_idle(store: &Store, ws: &str, id: &str) -> WorkbenchResult<()> {
    let unfinished: bool = store.connection()?.query_row(
        "SELECT EXISTS(SELECT 1 FROM project_records WHERE workspace_id=?1 AND kind='application' AND json_extract(body_json,'$.checkpointId')=?2 AND json_extract(body_json,'$.state') IN ('applying','recovery_required'))",
        rusqlite::params![ws, id], |row| row.get(0),
    ).map_err(err)?;
    if unfinished {
        Err(WorkbenchError::conflict(
            "Finish the interrupted acceptance or undo before changing its private copy",
        ))
    } else {
        Ok(())
    }
}
