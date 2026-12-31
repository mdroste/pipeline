//! Complete snapshots of private edit copies. An unreadable or changing copy
//! stops export; none of its uncaptured work is silently left out.
//!
//! A copy can hold a file whose name other computers can't use. A file missing
//! from a restored copy would read as one the edit deleted, so a copy travels
//! whole or not at all. An unfinished edit can't be used, or backed up again,
//! without its copy: it stops the export, which names it. A finished edit no
//! longer needs its copy, so the copy is left out and reported, with what only
//! the copy holds: a file written after the last capture.
use super::format::{MAX_ARCHIVE_BYTES, MAX_ARCHIVE_ENTRIES, MAX_ENTRY_BYTES};
use super::{hash_reader, PortablePaths};
use crate::workbench::ids::is_store_id;
use crate::workbench::project::is_settled;
use crate::workbench::store::{is_copy, root_identity, Store, WorkbenchError, WorkbenchResult};
use rusqlite::{params, Connection};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeSet, HashSet};
use std::fs::{self, File};
use std::io::Read;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct CopyFile {
    path: String,
    pub(super) size_bytes: u64,
    sha256: String,
    executable: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct CopyManifest {
    workspace_id: String,
    checkpoint_id: String,
    directories: Vec<String>,
    pub(super) files: Vec<CopyFile>,
}

impl CopyManifest {
    fn relative_root(&self) -> PathBuf {
        Path::new("project-copies")
            .join(&self.workspace_id)
            .join(&self.checkpoint_id)
    }
    pub(super) fn archive_path(&self, file: &CopyFile) -> String {
        format!(
            "project-copies/{}/{}/{}",
            self.workspace_id, self.checkpoint_id, file.path
        )
    }
}

fn err(error: impl std::fmt::Display) -> WorkbenchError {
    WorkbenchError::storage("Could not back up or restore a private project copy", error)
}

fn directory(path: &Path) -> WorkbenchResult<()> {
    let meta = fs::symlink_metadata(path).map_err(err)?;
    if !meta.is_dir() || meta.file_type().is_symlink() {
        return Err(WorkbenchError::invalid(
            "Private project copy folders must be real directories",
        ));
    }
    Ok(())
}
fn executable(meta: &fs::Metadata) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        meta.permissions().mode() & 0o111 != 0
    }
    #[cfg(not(unix))]
    {
        let _ = meta;
        false
    }
}

/// The edit as the project's list of assistant edits shows it, and the project
/// to restore first when it is among the deleted ones.
fn edit_name(db: &Connection, workspace_id: &str, body: &Value) -> (String, Option<String>) {
    let (project, deleted) = db
        .query_row(
            "SELECT COALESCE(p.name||' / ','')||w.name,CASE WHEN p.id IS NULL THEN w.archived_at IS NOT NULL ELSE p.archived_at IS NOT NULL END,COALESCE(p.name,w.name) FROM workspaces w LEFT JOIN workspaces p ON p.id=w.parent_id WHERE w.id=?1",
            [workspace_id],
            |row| {
                let deleted = row.get::<_, bool>(1)?.then(|| row.get::<_, String>(2));
                Ok((row.get::<_, String>(0)?, deleted.transpose()?))
            },
        )
        .unwrap_or_default();
    let title = body["instruction"].as_str().unwrap_or_default();
    let title = title.lines().next().unwrap_or_default().trim();
    let title = title.chars().take(80).collect::<String>();
    (format!("“{title}” in “{project}”"), deleted)
}

/// A few names, and how many more there are.
fn some(names: &[String], limit: usize) -> String {
    let mut listed = names[..names.len().min(limit)].join("; ");
    if names.len() > limit {
        listed.push_str(&format!("; and {} more", names.len() - limit));
    }
    listed
}

/// Where a finished edit's copy is removed by hand.
const REMOVE_COPY: &str = "For a finished or discarded edit, choose Delete the edit’s copy under Changes → Assistant edits.";

fn unfinished_edits_error(edits: &[String], deleted: &BTreeSet<String>) -> WorkbenchError {
    let (these, hold) = if edits.len() == 1 {
        ("an unfinished edit", "holds")
    } else {
        ("unfinished edits", "hold")
    };
    let restore = if deleted.is_empty() {
        String::new()
    } else {
        let names = deleted
            .iter()
            .map(|name| format!("“{name}”"))
            .collect::<Vec<_>>();
        format!(
            "First restore {} from Trash. ",
            some(&names, 8).replace("; ", ", ")
        )
    };
    WorkbenchError::invalid(format!(
        "No backup was saved, because {these} {hold} files whose names other computers can't use: {}. Leaving those files out would look as if the edit had deleted them. {restore}In the project, open Changes → Assistant edits, accept or discard each of these edits, then back up again. To keep this from coming back, rename the files in your project folder too.",
        some(edits, 8)
    ))
}

#[cfg(test)]
thread_local! {
    static AFTER_STAGE: std::cell::RefCell<Option<Box<dyn FnOnce()>>> = const { std::cell::RefCell::new(None) };
}

#[derive(PartialEq)]
struct Listing {
    directories: Vec<String>,
    files: Vec<String>,
    /// Names other computers can't use. A folder is named without its content.
    refused: Vec<String>,
}

/// Older backups can contain an interrupted placement. A missing path must
/// never become an accepted deletion, and local journals are not portable.
fn check_placement(path: &str) -> WorkbenchResult<()> {
    if path
        .rsplit('/')
        .next()
        .is_some_and(|name| name.starts_with(".pipeline-apply-editor_"))
    {
        return Err(err(format!("An interrupted save left {path} in this edit. Recover the original copy before using it. Keep the backup for recovery.")));
    }
    Ok(())
}

/// A complete bounded walk, including empty directories and generated files.
fn listing(root: &Path, git_worktree: bool) -> WorkbenchResult<Listing> {
    let mut directories = Vec::new();
    let mut files = Vec::new();
    let mut refused = Vec::new();
    let mut pending = vec![String::new()];
    let mut names = PortablePaths::default();
    while let Some(relative) = pending.pop() {
        let folder = root.join(&relative);
        directory(&folder)?;
        for entry in fs::read_dir(folder).map_err(err)? {
            let entry = entry.map_err(err)?;
            let name = entry
                .file_name()
                .into_string()
                .map_err(|_| err("Non-UTF-8 copy filename"))?;
            let path = if relative.is_empty() {
                name
            } else {
                format!("{relative}/{name}")
            };
            // Git's host-specific link is not working content. Restored worktrees
            // become ordinary edit copies, without authority over the old repo.
            if git_worktree && path == ".git" {
                continue;
            }
            if files.len() + directories.len() >= MAX_ARCHIVE_ENTRIES
                || path.split('/').count() > 32
            {
                return Err(err(
                    "Private project copy exceeds the archive file/depth limit",
                ));
            }
            check_placement(&path)?;
            let meta = fs::symlink_metadata(entry.path()).map_err(err)?;
            if meta.file_type().is_symlink() || (!meta.is_file() && !meta.is_dir()) {
                return Err(err(format!("Copy contains a link or unsupported file: {path}. Remove it before backing up.")));
            }
            if names.accept(&path, meta.is_file()).is_err() {
                refused.push(if meta.is_dir() {
                    format!("{path} (folder)")
                } else {
                    path
                });
            } else if meta.is_dir() {
                directories.push(path.clone());
                pending.push(path);
            } else {
                files.push(path);
            }
        }
    }
    directories.sort();
    files.sort();
    refused.sort();
    Ok(Listing {
        directories,
        files,
        refused,
    })
}

pub(super) struct Staged {
    pub(super) copies: Vec<CopyManifest>,
    /// Finished edits whose copy can't travel, with the names that stop it.
    pub(super) left_out: Vec<String>,
}

pub(super) fn stage(store: &Store, db: &Connection, staging: &Path) -> WorkbenchResult<Staged> {
    let mut query = db.prepare("SELECT workspace_id,id,body_json FROM project_records WHERE kind='checkpoint' ORDER BY workspace_id,id").map_err(err)?;
    let rows = query
        .query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
            ))
        })
        .map_err(err)?;
    let mut copies = Vec::new();
    let mut left_out = Vec::new();
    let mut unfinished = Vec::new();
    let mut deleted = BTreeSet::new();
    let mut total = 0u64;
    let mut entries = 0usize;
    for row in rows {
        let (workspace_id, checkpoint_id, body) = row.map_err(err)?;
        let body: Value = serde_json::from_str(&body).map_err(err)?;
        if !matches!(body["backend"].as_str(), Some("copy" | "git")) {
            continue;
        }
        let git_worktree = body["backend"] == "git";
        if !is_store_id(&workspace_id) || !is_store_id(&checkpoint_id) {
            return Err(err("Invalid copy identity"));
        }
        let mut copy = CopyManifest {
            workspace_id,
            checkpoint_id,
            directories: vec![],
            files: vec![],
        };
        let relative = copy.relative_root();
        let root = store.root_path().join(&relative);
        // A settled edit no longer needs its copy, which may have been
        // reclaimed: every plain editor save applies and removes its own, and
        // Undo then records `undone`. Its record keeps the path it had before
        // a restore or a data-folder move, so decide this before comparing.
        let settled = body["state"].as_str().is_some_and(is_settled);
        if settled && !root.try_exists().map_err(err)? {
            continue;
        }
        let (edit, deleted_project) = edit_name(db, &copy.workspace_id, &body);
        let recorded = Path::new(body["taskRoot"].as_str().unwrap_or(""));
        if recorded != root {
            if recorded.ends_with(&relative) || root.try_exists().map_err(err)? {
                return Err(err(format!("The working copy of the edit {edit} has moved. Under Changes → Assistant edits, choose Recover the edit’s copy before backing up.")));
            }
            continue; // Legacy external project copies are not private-store files.
        }
        directory(&store.root_path().join("project-copies"))?;
        directory(root.parent().unwrap())?;
        directory(&root)?;
        let identity = root_identity(&root)?;
        let saved = body["taskRootIdentity"].as_str().unwrap_or_default();
        if !is_copy(store.root_path(), saved, &root)? {
            return Err(err("Private project copy was replaced"));
        }
        let listed = listing(&root, git_worktree)
            .map_err(|error| err(format!("Edit {edit}: {}. {REMOVE_COPY}", error.message)))?;
        if !listed.refused.is_empty() {
            let named = format!("{edit}: {}", some(&listed.refused, 3));
            if settled {
                left_out.push(named);
            } else {
                unfinished.push(named);
                deleted.extend(deleted_project);
            }
            continue;
        }
        if !unfinished.is_empty() {
            continue; // Nothing will be saved, so only look for more to name.
        }
        let Listing {
            directories, files, ..
        } = &listed;
        entries += directories.len() + files.len() + 1;
        if entries > MAX_ARCHIVE_ENTRIES {
            return Err(err("Private copies exceed the archive entry limit"));
        }
        for path in files {
            let source = crate::safety::open_regular_file(&root.join(path)).map_err(err)?;
            let meta = source.metadata().map_err(err)?;
            let too_large = || {
                err(format!(
                    "Edit {edit}: private copies exceed the archive size limit. {REMOVE_COPY}"
                ))
            };
            if meta.len() > MAX_ENTRY_BYTES || total.saturating_add(meta.len()) > MAX_ARCHIVE_BYTES
            {
                return Err(too_large());
            }
            let name = format!(
                "project-copies/{}/{}/{path}",
                copy.workspace_id, copy.checkpoint_id
            );
            let target = staging.join(name);
            fs::create_dir_all(target.parent().unwrap()).map_err(err)?;
            let (sha256, size_bytes) = crate::sha256::copy(
                &mut source.take(MAX_ENTRY_BYTES + 1),
                &mut File::create(&target).map_err(err)?,
            )
            .map_err(err)?;
            total = total.saturating_add(size_bytes);
            if size_bytes > MAX_ENTRY_BYTES || total > MAX_ARCHIVE_BYTES {
                return Err(too_large());
            }
            copy.files.push(CopyFile {
                path: path.clone(),
                size_bytes,
                sha256,
                executable: executable(&meta),
            });
        }
        // The UI holds the storage-maintenance gate. Also reject external edits
        // during capture, rather than publish a mixed working-copy snapshot.
        #[cfg(test)]
        AFTER_STAGE.with(|hook| {
            if let Some(hook) = hook.borrow_mut().take() {
                hook();
            }
        });
        if listing(&root, git_worktree)? != listed || root_identity(&root)? != identity {
            return Err(err(
                "Private project copy changed during backup. Retry after edits finish.",
            ));
        }
        for file in &copy.files {
            let source = crate::safety::open_regular_file(&root.join(&file.path)).map_err(err)?;
            let meta = source.metadata().map_err(err)?;
            if meta.len() != file.size_bytes
                || executable(&meta) != file.executable
                || hash_reader(source.take(MAX_ENTRY_BYTES + 1))? != file.sha256
            {
                return Err(err(
                    "Private project copy changed during backup. Retry after edits finish.",
                ));
            }
        }
        copy.directories = listed.directories;
        copies.push(copy);
    }
    if !unfinished.is_empty() {
        return Err(unfinished_edits_error(&unfinished, &deleted));
    }
    Ok(Staged { copies, left_out })
}

pub(super) fn validate(
    copies: &[CopyManifest],
    db: &Connection,
    staging: &Path,
    expected: &mut HashSet<String>,
) -> WorkbenchResult<()> {
    // A refresh may already have removed its claim and still need the
    // operation record to roll back a placement or deletion.
    let interrupted: bool = db.query_row(
        "SELECT EXISTS(SELECT 1 FROM project_operations WHERE operation_id GLOB 'copy-save-*-editor_*')",
        [], |row| row.get(0),
    ).map_err(err)?;
    if interrupted {
        return Err(err("This backup contains an interrupted edit. Keep it for recovery. Open the original copy in Pipeline and back it up again."));
    }
    let mut owners = HashSet::new();
    let mut names = PortablePaths::default();
    let mut entries = 0usize;
    for copy in copies {
        entries += 1 + copy.directories.len() + copy.files.len();
        if entries > MAX_ARCHIVE_ENTRIES
            || !is_store_id(&copy.workspace_id)
            || !is_store_id(&copy.checkpoint_id)
            || !owners.insert((&copy.workspace_id, &copy.checkpoint_id))
        {
            return Err(err("Invalid or duplicate private copy identity"));
        }
        let exists: bool = db.query_row("SELECT EXISTS(SELECT 1 FROM project_records WHERE workspace_id=?1 AND id=?2 AND kind='checkpoint' AND json_extract(body_json,'$.backend') IN ('copy','git'))", params![copy.workspace_id, copy.checkpoint_id], |r| r.get(0)).map_err(err)?;
        if !exists {
            return Err(err("Private copy has no matching checkpoint"));
        }
        names.directory(&format!(
            "project-copies/{}/{}",
            copy.workspace_id, copy.checkpoint_id
        ))?;
        for directory in &copy.directories {
            if !super::safe_archive_name(directory) {
                return Err(err("Invalid copy directory"));
            }
            names.directory(&format!(
                "project-copies/{}/{}/{directory}",
                copy.workspace_id, copy.checkpoint_id
            ))?;
        }
        for file in &copy.files {
            if !super::safe_archive_name(&file.path) {
                return Err(err("Invalid copy file path"));
            }
            check_placement(&file.path)?;
            let name = copy.archive_path(file);
            names.insert(&name)?;
            if !expected.insert(name.clone()) {
                return Err(err("Duplicate private copy file"));
            }
            let path = staging.join(name);
            if fs::metadata(&path).map_err(err)?.len() != file.size_bytes
                || hash_reader(File::open(path).map_err(err)?)? != file.sha256
            {
                return Err(err("Private copy file failed its size or hash check"));
            }
        }
    }
    Ok(())
}

pub(super) fn install(
    store: &Store,
    copies: &[CopyManifest],
    staging: &Path,
    db: &Connection,
    attempt: &mut super::recovery::Attempt,
) -> WorkbenchResult<()> {
    if copies.is_empty() {
        return Ok(());
    }
    let destination = store.root_path().join("project-copies");
    if destination.try_exists().map_err(err)? {
        directory(&destination)?;
        if fs::read_dir(&destination).map_err(err)?.next().is_some() {
            return Err(err("Restore requires an empty private project copy folder"));
        }
        fs::remove_dir(&destination).map_err(err)?;
    }
    let temp = tempfile::tempdir_in(store.root_path()).map_err(err)?;
    for copy in copies {
        let root = temp
            .path()
            .join(&copy.workspace_id)
            .join(&copy.checkpoint_id);
        fs::create_dir_all(&root).map_err(err)?;
        for directory in &copy.directories {
            fs::create_dir_all(root.join(directory)).map_err(err)?;
        }
        for file in &copy.files {
            let target = root.join(&file.path);
            fs::create_dir_all(target.parent().unwrap()).map_err(err)?;
            fs::copy(staging.join(copy.archive_path(file)), &target).map_err(err)?;
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                fs::set_permissions(
                    &target,
                    fs::Permissions::from_mode(if file.executable { 0o700 } else { 0o600 }),
                )
                .map_err(err)?;
            }
        }
    }
    attempt.publish(temp, super::recovery::Tree::Copies)?;
    for copy in copies {
        let root = store.root_path().join(copy.relative_root());
        let identity = root_identity(&root)?;
        // The user explicitly mapped the external project root during restore.
        // Keep checkpoint authority aligned with that choice, not the old host.
        // A location change is a new record revision, too. Reusing the old
        // revision would collide with the history trigger on the next edit.
        db.execute("UPDATE project_records SET revision=revision+1,body_json=json_set(body_json,'$.backend','copy','$.git',NULL,'$.taskRoot',?3,'$.taskRootIdentity',?4,'$.rootIdentity',COALESCE((SELECT root_identity FROM workspaces WHERE id=?1),json_extract(body_json,'$.rootIdentity'))) WHERE workspace_id=?1 AND id=?2 AND kind='checkpoint'", params![copy.workspace_id, copy.checkpoint_id, root.to_string_lossy(), identity]).map_err(err)?;
        // A private-copy update journals file contents against this checkpoint.
        // Relocation changes its revision while preserving those contents.
        db.execute(
            "UPDATE project_copy_updates SET revision=revision+1 WHERE workspace_id=?1 AND checkpoint_id=?2 AND revision=(SELECT revision-1 FROM project_records WHERE id=?2 AND workspace_id=?1)",
            params![copy.workspace_id, copy.checkpoint_id],
        ).map_err(err)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests;
