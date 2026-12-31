//! Bring an edit up to date with files that changed in the project folder after
//! it started, such as a coauthor's commit arriving with a pull.
//!
//! Each such file gets a three-way merge by `git merge-file` of the edit's base,
//! the folder's file, and the edit's proposal. A clean merge becomes the edit's
//! new proposal, reviewed against the folder's file as its new base. It also
//! lands in the edit's copy, so the assistant continues from it and a later
//! capture keeps it. The project folder changes only when the edit is accepted.
//! When the folder and the edit changed the same lines, the overlaps come back
//! to be shown, and nothing changes at all.

use super::application::{changed, ensure_no_application, original, WAITING};
use super::{copies::task_root_path, Checkpoint};
use crate::workbench::project::{
    blob, blob_read, decode, err, files, hash, id, record, root, version_control::Git, FileEntry,
    ProjectRecord,
};
use crate::workbench::{
    research,
    store::{Store, WorkbenchError, WorkbenchResult},
};
use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};

/// An edit after an attempt to bring it up to date. With no conflicts the
/// record is the updated edit; otherwise it is the edit as it was.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EditUpdate {
    #[serde(flatten)]
    pub record: ProjectRecord,
    pub conflicts: Vec<FileConflicts>,
}

/// The places in one file where the folder and the edit changed the same lines.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FileConflicts {
    pub path: String,
    pub conflicts: Vec<Conflict>,
}

/// One place where the folder and the edit changed the same lines.
#[derive(Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Conflict {
    /// The lines as the project folder has them now.
    pub folder: String,
    /// The lines as the edit proposes them.
    pub edit: String,
}

const LIMITATION: &str = "This edit was brought up to date with changes made in your folder after it started. Prior task checks do not certify the merged files.";

/// Conflict markers this long, rather than Git's 7, so that a file holding
/// markers of its own is not read as conflicting here.
const MARKER: usize = 15;

/// A file of the edit that changed in the folder since the edit started.
struct Stale {
    path: String,
    base: Vec<u8>,
    proposed: Vec<u8>,
    current: Vec<u8>,
    current_executable: bool,
}

#[derive(Serialize, Deserialize)]
struct Replacement {
    path: String,
    base: FileEntry,
    proposal: FileEntry,
    claim: String,
}

fn pending(store: &Store, ws: &str, checkpoint_id: &str) -> WorkbenchResult<Option<(i64, String)>> {
    store
        .connection()?
        .query_row(
            "SELECT revision,files_json FROM project_copy_updates WHERE checkpoint_id=?1 AND workspace_id=?2",
            params![checkpoint_id, ws],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()
        .map_err(err)
}

/// Puts back each file of the copy that an update set aside and never replaced,
/// for an edit that is being discarded with its update unfinished. A copy that
/// is gone, or is no longer the edit's, has nothing to put back.
pub(super) fn put_back(store: &Store, ws: &str, checkpoint_id: &str, c: &Checkpoint) {
    let _ = (|| -> WorkbenchResult<()> {
        let Some((_, json)) = pending(store, ws, checkpoint_id)? else {
            return Ok(());
        };
        let files: Vec<Replacement> = serde_json::from_str(&json).map_err(err)?;
        let path = super::copies::validated_task_root(store, ws, checkpoint_id, c)?;
        let copy = files::SafeRoot::open(&path)?;
        for change in files {
            let _ = copy.recover_claim(&change.path, &change.claim);
        }
        Ok(())
    })();
}

/// Finishes an update that stopped partway, if there is one. Each step first
/// looks at what is there, so it can stop and start again anywhere.
pub(in crate::workbench::project) fn resume_update(
    store: &Store,
    ws: &str,
    checkpoint_id: &str,
) -> WorkbenchResult<Option<ProjectRecord>> {
    let Some((expected, json)) = pending(store, ws, checkpoint_id)? else {
        return Ok(None);
    };
    let files: Vec<Replacement> = serde_json::from_str(&json).map_err(err)?;
    let r = record(store, ws, checkpoint_id, "checkpoint")?;
    if r.revision != expected {
        return Err(WorkbenchError::conflict(
            "This edit changed before Pipeline finished bringing it up to date, so that can't be completed. Discard the edit, then ask for it again",
        ));
    }
    let mut c: Checkpoint = decode(&r)?;
    let path = super::copies::validated_task_root(store, ws, checkpoint_id, &c)?;
    research::jobs::ensure_copy_free(ws, &path)?;
    let copy = files::SafeRoot::open(&path)?;
    for change in files {
        let path = &change.path;
        let before = c
            .proposed
            .get(path)
            .ok_or_else(|| WorkbenchError::invalid("Missing original edit proposal"))?;
        copy.recover_claim(path, &change.claim)?;
        let current = copy.optional_read(path)?.as_deref().map(hash);
        let mode = copy.executable(path)?;
        if current != change.proposal.hash || mode != change.proposal.executable {
            if current != before.hash || mode != before.executable {
                return Err(WorkbenchError::conflict(format!("A separate edit to {path} prevents resuming the private copy update. Restore its reviewed contents before retrying.")));
            }
            let hash = change
                .proposal
                .hash
                .as_deref()
                .ok_or_else(|| WorkbenchError::invalid("Missing merged file"))?;
            let bytes = blob_read(store, ws, hash)?;
            copy.replace(
                path,
                before.hash.as_deref(),
                before.executable,
                Some(&bytes),
                change.proposal.executable,
                &change.claim,
            )?;
        }
        copy.clear_claim(path, &change.claim)?;
        c.newer_in_folder.retain(|newer| newer != path);
        c.base.insert(path.clone(), change.base);
        c.proposed.insert(path.clone(), change.proposal);
    }
    if !c.limitations.iter().any(|known| known == LIMITATION) {
        c.limitations.push(LIMITATION.into());
    }
    super::super::records::put_checked(store, ws, checkpoint_id, "checkpoint", expected, &c, |tx| {
        tx.execute("DELETE FROM project_copy_updates WHERE checkpoint_id=?1 AND workspace_id=?2 AND revision=?3", params![checkpoint_id,ws,expected]).map_err(err)?;
        Ok(())
    }).map(Some)
}

pub(in crate::workbench::project) fn bring_up_to_date(
    store: &Store,
    ws: &str,
    checkpoint_id: &str,
    expected: i64,
) -> WorkbenchResult<EditUpdate> {
    if !files::REPLACEMENT {
        return Err(WorkbenchError::invalid("Edits can't be brought up to date on this platform; safe replacement has not been qualified."));
    }
    ensure_no_application(store, ws, checkpoint_id)?;
    let r = record(store, ws, checkpoint_id, "checkpoint")?;
    if r.revision != expected {
        return Err(WorkbenchError::conflict(
            "Change set changed; refresh before bringing it up to date",
        ));
    }
    if let Some(record) = resume_update(store, ws, checkpoint_id)? {
        return Ok(EditUpdate {
            record,
            conflicts: Vec::new(),
        });
    }
    let c: Checkpoint = decode(&r)?;
    if c.state != "review" {
        return Err(WorkbenchError::invalid(
            "Capture task changes before bringing them up to date",
        ));
    }
    let mut workspace = None;
    let mut conflicts = Vec::new();
    let mut replacements = Vec::new();
    let mut preview_left = 2 * 1024 * 1024usize;
    let mut staged_left = crate::workbench::project::MAX_CAPTURE;
    visit_stale(store, ws, &c, |file| {
        let (git, copy, staging) = match &workspace {
            Some(ready) => ready,
            None => {
                let git = Git::open(&root(store, ws)?).ok_or_else(|| {
                    WorkbenchError::invalid(
                        "Bringing an edit up to date needs Git, and Pipeline couldn't find it on this computer. Install Git, or ask for the edit again.",
                    )
                })?;
                let task_root = task_root_path(store, ws, checkpoint_id, &c)?;
                research::jobs::ensure_copy_free(ws, &task_root)?;
                let copy = files::SafeRoot::open(&task_root)?;
                &*workspace.insert((git, copy, crate::private_temp::dir("update-").map_err(err)?))
            }
        };
        if copy.optional_read(&file.path)?.as_deref().map(hash) != Some(hash(&file.proposed))
            || copy.executable(&file.path)? != c.proposed[&file.path].executable
        {
            return Err(WorkbenchError::conflict(format!("This edit's copy of {} changed since its changes were last checked. Choose Check for changes, then try again.",file.path)));
        }
        let bytes = match merge(git, &file, &mut preview_left)? {
            Ok(bytes) => bytes,
            Err(found) => {
                conflicts.push(FileConflicts {
                    path: file.path,
                    conflicts: found,
                });
                return Ok(());
            }
        };
        if !conflicts.is_empty() {
            return Ok(());
        }
        if bytes.len() as u64 > crate::workbench::project::MAX_FILE {
            return Err(WorkbenchError::invalid(format!(
                "The merged {} exceeds 32 MiB. Split the file and try again.",
                file.path
            )));
        }
        staged_left = staged_left.checked_sub(bytes.len() as u64).ok_or_else(|| {
            WorkbenchError::invalid(
                "The merged files exceed 256 MiB. Split the edit and try again.",
            )
        })?;
        let before = c.base[&file.path].clone();
        let after = c.proposed[&file.path].clone();
        let executable = if after.executable != before.executable {
            after.executable
        } else {
            file.current_executable
        };
        let claim = id("update")?;
        std::fs::write(staging.path().join(&claim), &bytes).map_err(err)?;
        replacements.push(Replacement {
            path: file.path,
            claim,
            base: FileEntry {
                hash: Some(hash(&file.current)),
                size: file.current.len() as u64,
                executable: file.current_executable,
                ..before
            },
            proposal: FileEntry {
                hash: Some(hash(&bytes)),
                size: bytes.len() as u64,
                executable,
                ..after
            },
        });
        Ok(())
    })?;
    if !conflicts.is_empty() || replacements.is_empty() {
        return Ok(EditUpdate {
            record: r,
            conflicts,
        });
    }
    let (_, copy, staging) =
        workspace.ok_or_else(|| WorkbenchError::conflict("Missing staged merges"))?;
    let source = original(store, ws, &c.root_identity, WAITING)?;
    for change in &replacements {
        let current = source.optional_read(&change.path)?.ok_or_else(|| {
            WorkbenchError::conflict(format!("{} disappeared during the merge.", change.path))
        })?;
        if Some(hash(&current)) != change.base.hash
            || source.executable(&change.path)? != change.base.executable
            || copy.optional_read(&change.path)?.as_deref().map(hash)
                != c.proposed[&change.path].hash
            || copy.executable(&change.path)? != c.proposed[&change.path].executable
        {
            return Err(WorkbenchError::conflict(format!(
                "{} changed during the merge. Check for changes and try again.",
                change.path
            )));
        }
        let bytes = std::fs::read(staging.path().join(&change.claim)).map_err(err)?;
        if Some(hash(&bytes)) != change.proposal.hash {
            return Err(WorkbenchError::conflict(
                "The staged merge changed. Try again.",
            ));
        }
        blob(store, ws, &current, checkpoint_id)?;
        blob(store, ws, &bytes, checkpoint_id)?;
    }
    store.connection()?.execute(
        "INSERT INTO project_copy_updates(checkpoint_id,workspace_id,revision,files_json) VALUES(?1,?2,?3,?4)",
        params![checkpoint_id,ws,r.revision,serde_json::to_string(&replacements).map_err(err)?],
    ).map_err(err)?;
    let record = resume_update(store, ws, checkpoint_id)?
        .ok_or_else(|| WorkbenchError::conflict("Missing private copy update"))?;
    Ok(EditUpdate {
        record,
        conflicts: Vec::new(),
    })
}

/// The edit's changed files that differ in the folder from the edit's base.
/// Only text both sides changed can be merged; anything else is refused.
fn visit_stale(
    store: &Store,
    ws: &str,
    c: &Checkpoint,
    mut visit: impl FnMut(Stale) -> WorkbenchResult<()>,
) -> WorkbenchResult<()> {
    let source = original(store, ws, &c.root_identity, WAITING)?;

    for path in changed(c) {
        let before = c.base.get(&path);
        let current = source.optional_read(&path)?;
        let current_executable = source.executable(&path)?;
        if current.as_deref().map(hash) == before.and_then(|f| f.hash.clone())
            && current_executable == before.is_some_and(|f| f.executable)
        {
            continue;
        }
        let base = before.and_then(|f| f.hash.as_deref());
        let proposed = c.proposed.get(&path).and_then(|f| f.hash.as_deref());
        let (Some(base), Some(proposed), Some(current)) = (base, proposed, current) else {
            return Err(WorkbenchError::invalid(format!(
                "{path} was added or deleted, in your folder or in this edit, since the edit started. Only a file both sides changed can be brought up to date."
            )));
        };
        let file = Stale {
            base: blob_read(store, ws, base)?,
            proposed: blob_read(store, ws, proposed)?,
            current,
            current_executable,
            path,
        };
        if [&file.base, &file.proposed, &file.current]
            .iter()
            .any(|bytes| bytes.contains(&0))
        {
            return Err(WorkbenchError::invalid(format!(
                "{} isn't a text file, so this edit can't be merged with your folder's copy.",
                file.path
            )));
        }
        visit(file)?;
    }
    Ok(())
}

/// The three-way merge of one file: the merged bytes, or where both sides
/// changed the same lines.
fn merge(
    git: &Git,
    file: &Stale,
    preview_left: &mut usize,
) -> WorkbenchResult<Result<Vec<u8>, Vec<Conflict>>> {
    let folder = crate::private_temp::dir("merge-").map_err(err)?;
    let mut paths = Vec::new();
    for (name, bytes) in [
        ("folder", &file.current),
        ("base", &file.base),
        ("edit", &file.proposed),
    ] {
        let path = folder.path().join(name);
        std::fs::write(&path, bytes).map_err(err)?;
        paths.push(path.to_str().map(str::to_owned).ok_or_else(|| {
            WorkbenchError::invalid("The temporary folder's path can't be passed to Git")
        })?);
    }
    let marker = format!("--marker-size={MARKER}");
    // The merge prints each part of each input at most once, plus four marker
    // lines around each conflict.
    let limit = 3 * (file.current.len() + file.base.len() + file.proposed.len()) as u64 + (1 << 20);
    let exit = git.read_exit(
        &[
            "merge-file",
            "-p",
            "--diff3",
            &marker,
            "-L",
            "folder",
            "-L",
            "base",
            "-L",
            "edit",
            &paths[0],
            &paths[1],
            &paths[2],
        ],
        limit,
    )?;
    // Git exits with the number of conflicts, at most 127, and otherwise fails.
    match exit.code {
        Some(0) => Ok(Ok(exit.stdout)),
        Some(1..=127) => Ok(Err(conflicts(&exit.stdout, preview_left)?)),
        _ => Err(WorkbenchError::invalid(format!(
            "Git could not merge {}: {}",
            file.path,
            exit.stderr.trim()
        ))),
    }
}

/// The conflicts `git merge-file --diff3` marked in its output.
fn conflicts(merged: &[u8], preview_left: &mut usize) -> WorkbenchResult<Vec<Conflict>> {
    let mut charge = |bytes| {
        *preview_left = preview_left.checked_sub(bytes).ok_or_else(|| {
            WorkbenchError::invalid(
                "These conflicts are too large to display. Resolve the files in smaller groups.",
            )
        })?;
        Ok::<_, WorkbenchError>(())
    };
    fn marker(line: &str, sign: char) -> bool {
        let line = line.trim_end_matches(['\n', '\r']);
        let rest = line.trim_start_matches(sign);
        line.len() - rest.len() == MARKER && (rest.is_empty() || rest.starts_with(' '))
    }
    enum Part {
        Outside,
        Folder,
        Base,
        Edit,
    }
    let text = String::from_utf8_lossy(merged);
    let mut part = Part::Outside;
    let mut found = Vec::new();
    let (mut folder, mut edit) = (String::new(), String::new());
    for line in text.split_inclusive('\n') {
        part = match part {
            Part::Outside if marker(line, '<') => Part::Folder,
            Part::Folder if marker(line, '|') => Part::Base,
            Part::Folder | Part::Base if marker(line, '=') => Part::Edit,
            Part::Edit if marker(line, '>') => {
                charge(std::mem::size_of::<Conflict>())?;
                found.push(Conflict {
                    folder: std::mem::take(&mut folder),
                    edit: std::mem::take(&mut edit),
                });
                Part::Outside
            }
            Part::Folder => {
                charge(line.len())?;
                folder.push_str(line);
                Part::Folder
            }
            Part::Edit => {
                charge(line.len())?;
                edit.push_str(line);
                Part::Edit
            }
            other => other,
        };
    }
    Ok(found)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn conflicts_are_read_from_long_markers_only() {
        let long = |sign: char| sign.to_string().repeat(MARKER);
        let merged = format!(
            "intro\n<<<<<<< not ours\n{} folder\r\nmine\r\n{} base\nold\n{}\ntheirs\n{} edit\noutro\n",
            long('<'),
            long('|'),
            long('='),
            long('>'),
        );
        let mut remaining = 14 + std::mem::size_of::<Conflict>();
        assert_eq!(
            conflicts(merged.as_bytes(), &mut remaining).unwrap(),
            vec![Conflict {
                folder: "mine\r\n".into(),
                edit: "theirs\n".into(),
            }]
        );
        assert_eq!(remaining, 1);
        assert!(conflicts(merged.as_bytes(), &mut remaining).is_err());
    }
}
