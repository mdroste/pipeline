//! Where a link in an answer points. A link names a file in the folder the
//! conversation works in, or in another of its project's folders, by that
//! folder's name (`@Code/main.do`) or by full path. The assistant is told to use
//! both forms. Files in other folders are only read here: saving and running
//! stay with the conversation's own folder.
use super::file_browser::{stat_workspace_files, FileStamp, FileStatRequest};
use super::file_workspace::conversation_relative_path;
use super::files::{self, SafeRoot};
use super::{WorkbenchError, WorkbenchResult};
use crate::workbench::store::{split_folder_path, RuntimeFileOwner, Store};
use std::path::{Path, PathBuf};

pub(super) struct Linked {
    pub root: PathBuf,
    pub path: String,
    /// Who owns the conversation's own folder; absent for another folder.
    pub owner: Option<RuntimeFileOwner>,
}

pub(super) fn resolve(store: &Store, session_id: &str, value: &str) -> WorkbenchResult<Linked> {
    let (root, owner) = store.runtime_file_scope(session_id)?;
    let own = conversation_relative_path(&root, value);
    // A folder that really is called @Code comes before the project folder.
    if own.as_ref().is_ok_and(|path| {
        !path.starts_with('@')
            || SafeRoot::open(&root)
                .and_then(|folder| folder.stat(path))
                .is_ok_and(|found| found.is_some())
    }) {
        return Ok(Linked {
            root,
            path: own?,
            owner: Some(owner),
        });
    }
    let snapshot = store.session_snapshot(session_id)?;
    let others = store.readable_folders(&snapshot)?;
    if let Some(((_, other), path)) = split_folder_path(value, &others, |(folder, _)| &folder.name)
    {
        files::relative(path)?;
        return Ok(Linked {
            root: other.clone(),
            path: path.to_owned(),
            owner: None,
        });
    }
    if let Some(working) = snapshot.working_folder() {
        let project = working.parent_id.as_deref().unwrap_or(&working.id);
        let mut folders = store.project_folders(project)?;
        folders.retain(|folder| folder.id == working.id);
        if let Some((_, path)) = split_folder_path(value, &folders, |folder| &folder.name) {
            files::relative(path)?;
            return Ok(Linked {
                root,
                path: path.to_owned(),
                owner: Some(owner),
            });
        }
    }
    if Path::new(value).is_absolute() {
        for (_, other) in &others {
            if let Ok(path) = conversation_relative_path(other, value) {
                return Ok(Linked {
                    root: other.clone(),
                    path,
                    owner: None,
                });
            }
        }
    }
    let path = own.map_err(|error| {
        if others.is_empty() {
            error
        } else {
            WorkbenchError::invalid(
                "Conversation links can open only files in this project's folders",
            )
        }
    })?;
    Ok(Linked {
        root,
        path,
        owner: Some(owner),
    })
}

/// The path that was asked for, and the folder and path it stands for.
type Location = (String, WorkbenchResult<(PathBuf, String)>);

/// The files to check for changes, each with the folder it is in. The checks
/// themselves run off the database workers, however slow the volume.
pub fn conversation_file_locations(
    store: &Store,
    session_id: &str,
    paths: Vec<String>,
) -> WorkbenchResult<Vec<Location>> {
    let (root, _) = store.runtime_file_scope(session_id)?;
    Ok(paths
        .into_iter()
        .map(|path| {
            let found = if path.is_empty() {
                Ok((root.clone(), String::new()))
            } else {
                resolve(store, session_id, &path).map(|linked| (linked.root, linked.path))
            };
            (path, found)
        })
        .collect())
}

/// The stamps `stat_workspace_files` gives, under the paths that were asked for.
pub fn stat_conversation_files(locations: Vec<Location>) -> Vec<FileStamp> {
    locations
        .into_iter()
        .map(|(asked, found)| {
            let stamp = found.and_then(|(root, path)| {
                stat_workspace_files(
                    &root,
                    FileStatRequest {
                        workspace_id: String::new(),
                        paths: vec![path],
                        checkpoint_id: None,
                    },
                )
            });
            match stamp.map(|mut stamps| stamps.pop()) {
                Ok(Some(stamp)) => FileStamp {
                    path: asked,
                    ..stamp
                },
                Ok(None) => FileStamp::unavailable(asked, "This file could not be checked".into()),
                Err(error) => FileStamp::unavailable(asked, error.message),
            }
        })
        .collect()
}
