//! Which saved files (`blobs/`) a backup holds, and under what names.
//!
//! A document added from a folder is saved with the names its files had there.
//! One of them can be a name Windows refuses, or differ from another only by
//! letter case. The researcher can't rename a file in private storage, so such
//! a file never stops a backup: it is left out and named with its document.
//! Restore accepts a saved folder that has any of its files. A folder left with
//! none is listed as an omitted reference, and its document comes back as
//! unavailable.
//!
//! A file saved on its own is named by its hash, so only its ending can be
//! refused. It travels whole under its hash, and restore maps its record there.

use super::omissions::{describe, stored_references, PORTABLE_ROOT};
use super::PortablePaths;
use crate::workbench::store::{portable_reference, WorkbenchError, WorkbenchResult};
use rusqlite::Connection;
use std::collections::{BTreeSet, HashMap};
use std::path::{Path, PathBuf};

pub(super) struct SavedFile {
    pub(super) source: PathBuf,
    pub(super) archive_path: String,
    /// The portable form of the reference its records hold.
    pub(super) reference: String,
}

#[derive(Default)]
pub(super) struct SavedFiles {
    pub(super) files: Vec<SavedFile>,
    /// What can't travel: a saved folder's reference, with a path inside it.
    refused: BTreeSet<(String, String)>,
}

/// The names of what a backup leaves out of saved document folders.
#[derive(Default)]
pub(super) struct LeftOutFiles {
    /// From documents that keep other files.
    pub(super) files: Vec<String>,
    /// From documents that lose every file.
    pub(super) documents: Vec<String>,
}

/// The name of a folder document's saved copy, also while it is being staged.
const SAVED_FOLDER: &str = "source-tree-";

impl SavedFiles {
    pub(super) fn plan(blob_root: &Path, mut paths: Vec<PathBuf>) -> WorkbenchResult<Self> {
        // The first of two names that differ only by letter case is kept.
        paths.sort();
        let mut names = PortablePaths::default();
        let mut planned = Self::default();
        for source in paths {
            let relative = source
                .strip_prefix(blob_root)
                .map_err(|_| WorkbenchError::invalid("Blob escaped private storage"))?;
            let parts = relative
                .components()
                .map(|part| part.as_os_str().to_string_lossy().into_owned())
                .collect::<Vec<_>>();
            let archive_path = format!("blobs/{}", parts.join("/"));
            let reference = format!(
                "{PORTABLE_ROOT}/{}",
                relative.to_string_lossy().replace('\\', "/")
            );
            let refused = if relative.to_str().is_none() {
                archive_path.clone()
            } else {
                match names.accept(&archive_path, true) {
                    Ok(()) => {
                        planned.files.push(SavedFile {
                            source,
                            archive_path,
                            reference,
                        });
                        continue;
                    }
                    Err(refused) => refused,
                }
            };
            let folder = parts[..parts.len() - 1]
                .iter()
                .position(|part| part.contains(SAVED_FOLDER))
                .map(|index| parts[..=index].join("/"));
            if let Some(folder) = folder {
                let inside = refused
                    .strip_prefix(&format!("blobs/{folder}/"))
                    .unwrap_or(&refused);
                let inside = if refused == archive_path {
                    inside.to_string()
                } else {
                    format!("{inside} (folder)")
                };
                planned
                    .refused
                    .insert((format!("{PORTABLE_ROOT}/{folder}"), inside));
                continue;
            }
            let name = parts.last().map_or("", String::as_str);
            let hash = name.split('.').next().unwrap_or_default();
            let parent = &archive_path[..archive_path.len() - name.len()];
            let plain = std::iter::once(format!("{parent}{hash}"))
                .chain((2..10).map(|copy| format!("{parent}{hash}.{copy}")))
                .find(|candidate| names.accept(candidate, true).is_ok());
            match plain {
                Some(archive_path) => planned.files.push(SavedFile {
                    source,
                    archive_path,
                    reference,
                }),
                None => {
                    planned.refused.insert((reference, name.to_string()));
                }
            }
        }
        Ok(planned)
    }

    /// What can't travel, each with the document it belongs to. A saved folder
    /// no record refers to is of no use to anyone and isn't named.
    pub(super) fn left_out(&self, snapshot: &Connection) -> WorkbenchResult<LeftOutFiles> {
        let mut left_out = LeftOutFiles::default();
        if self.refused.is_empty() {
            return Ok(left_out);
        }
        let folders = self
            .refused
            .iter()
            .map(|(folder, _)| folder.as_str())
            .collect::<BTreeSet<_>>();
        let mut documents = HashMap::<String, BTreeSet<String>>::new();
        for (rowid, reference) in stored_references(snapshot, "artifacts", "storage_reference")? {
            let reference = portable_reference(&reference);
            if folders.contains(reference.as_str()) {
                let document = describe(snapshot, "artifacts", rowid)?;
                documents.entry(reference).or_default().insert(document);
            }
        }
        let kept = |folder: &str| {
            let inside = format!("{folder}/");
            self.files
                .iter()
                .any(|file| file.reference.starts_with(&inside))
        };
        for (folder, name) in &self.refused {
            let list = if kept(folder) {
                &mut left_out.files
            } else {
                &mut left_out.documents
            };
            for document in documents.get(folder).into_iter().flatten() {
                list.push(format!("{document}: {name}"));
            }
        }
        for list in [&mut left_out.files, &mut left_out.documents] {
            list.sort();
            list.dedup();
        }
        Ok(left_out)
    }
}

#[cfg(test)]
#[path = "saved_files_tests.rs"]
mod tests;
