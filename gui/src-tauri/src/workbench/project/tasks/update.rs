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

use super::application::{changed, ensure_no_application, original};
use super::{copies::task_root_path, Checkpoint};
use crate::workbench::project::{
    blob, blob_read, decode, err, files, hash, id, put, record, root, version_control::Git,
    FileEntry, ProjectRecord,
};
use crate::workbench::{
    research,
    store::{Store, WorkbenchError, WorkbenchResult},
};
use serde::Serialize;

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
    let mut c: Checkpoint = decode(&r)?;
    if c.state != "review" {
        return Err(WorkbenchError::invalid(
            "Capture task changes before bringing them up to date",
        ));
    }
    let stale = stale_files(store, ws, &c)?;
    if stale.is_empty() {
        return Ok(EditUpdate {
            record: r,
            conflicts: Vec::new(),
        });
    }
    let git = Git::open(&root(store, ws)?).ok_or_else(|| {
        WorkbenchError::invalid(
            "Bringing an edit up to date needs Git, and Pipeline couldn't find it on this computer. Install Git, or ask for the edit again.",
        )
    })?;
    let task_root = task_root_path(store, ws, checkpoint_id, &c)?;
    research::jobs::ensure_copy_free(ws, &task_root)?;
    let copy = files::SafeRoot::open(&task_root)?;
    for file in &stale {
        if copy.optional_read(&file.path)?.as_deref().map(hash) != Some(hash(&file.proposed)) {
            return Err(WorkbenchError::conflict(format!(
                "This edit's copy of {} changed since its changes were last checked. Choose Check for changes, then try again.",
                file.path
            )));
        }
    }
    let mut merged = Vec::new();
    let mut conflicts = Vec::new();
    for file in &stale {
        match merge(&git, file)? {
            Ok(bytes) => merged.push(bytes),
            Err(found) => conflicts.push(FileConflicts {
                path: file.path.clone(),
                conflicts: found,
            }),
        }
    }
    if !conflicts.is_empty() {
        return Ok(EditUpdate {
            record: r,
            conflicts,
        });
    }
    for (file, bytes) in stale.iter().zip(&merged) {
        let before = c.base[&file.path].clone();
        let after = c.proposed[&file.path].clone();
        // An edit that set the executable bit keeps it; otherwise the folder's wins.
        let executable = if after.executable != before.executable {
            after.executable
        } else {
            file.current_executable
        };
        let base = blob(store, ws, &file.current, checkpoint_id)?;
        let proposal = blob(store, ws, bytes, checkpoint_id)?;
        if after.hash.as_deref() != Some(proposal.as_str()) || after.executable != executable {
            let claim = id("update")?;
            copy.replace(
                &file.path,
                after.hash.as_deref(),
                after.executable,
                Some(bytes),
                executable,
                &claim,
            )?;
            copy.clear_claim(&file.path, &claim)?;
        }
        c.base.insert(
            file.path.clone(),
            FileEntry {
                hash: Some(base),
                size: file.current.len() as u64,
                executable: file.current_executable,
                ..before
            },
        );
        c.proposed.insert(
            file.path.clone(),
            FileEntry {
                hash: Some(proposal),
                size: bytes.len() as u64,
                executable,
                ..after
            },
        );
    }
    if !c.limitations.iter().any(|known| known == LIMITATION) {
        c.limitations.push(LIMITATION.into());
    }
    Ok(EditUpdate {
        record: put(store, ws, checkpoint_id, "checkpoint", r.revision, &c)?,
        conflicts: Vec::new(),
    })
}

/// The edit's changed files that differ in the folder from the edit's base.
/// Only text both sides changed can be merged; anything else is refused.
fn stale_files(store: &Store, ws: &str, c: &Checkpoint) -> WorkbenchResult<Vec<Stale>> {
    let source = original(store, ws, &c.root_identity)?;
    let mut stale = Vec::new();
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
        stale.push(file);
    }
    Ok(stale)
}

/// The three-way merge of one file: the merged bytes, or where both sides
/// changed the same lines.
fn merge(git: &Git, file: &Stale) -> WorkbenchResult<Result<Vec<u8>, Vec<Conflict>>> {
    let folder = tempfile::tempdir().map_err(err)?;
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
        Some(1..=127) => Ok(Err(conflicts(&exit.stdout))),
        _ => Err(WorkbenchError::invalid(format!(
            "Git could not merge {}: {}",
            file.path,
            exit.stderr.trim()
        ))),
    }
}

/// The conflicts `git merge-file --diff3` marked in its output.
fn conflicts(merged: &[u8]) -> Vec<Conflict> {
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
                found.push(Conflict {
                    folder: std::mem::take(&mut folder),
                    edit: std::mem::take(&mut edit),
                });
                Part::Outside
            }
            Part::Folder => {
                folder.push_str(line);
                Part::Folder
            }
            Part::Edit => {
                edit.push_str(line);
                Part::Edit
            }
            other => other,
        };
    }
    found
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
        assert_eq!(
            conflicts(merged.as_bytes()),
            vec![Conflict {
                folder: "mine\r\n".into(),
                edit: "theirs\n".into(),
            }]
        );
    }
}
