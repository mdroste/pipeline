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
//!
//! Only files in use travel, and only they count toward a backup's limits.
//! "In use" is what storage cleanup means by it, read from the same columns: a
//! record names the file, or a folder above it. An unfinished save is left out.
//! While any record names a place outside this data folder, cleanup can't call
//! a file unused and neither can a backup, which then holds every file.

use super::format::{MAX_ARCHIVE_BYTES, MAX_ARCHIVE_ENTRIES, MAX_ENTRY_BYTES};
use super::omissions::{describe, stored_references, FILE_COLUMNS, PORTABLE_ROOT};
use super::PortablePaths;
use crate::workbench::release::retention::MAX_WALK_ENTRIES;
use crate::workbench::store::{
    is_left_out_reference, is_local_reference, portable_reference, WorkbenchError, WorkbenchResult,
    REFERENCE_COLUMNS,
};
use rusqlite::Connection;
use std::collections::{BTreeSet, HashMap, HashSet};
use std::fs;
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
/// How an unfinished save is named, directly under `blobs/`.
const UNFINISHED: &str = ".pending";
/// What a researcher whose research can't fit in a backup can do instead. A
/// deleted project keeps its files, so deleting some makes no room.
pub(super) const OTHER_COPY: &str = "To keep a copy another way, quit Pipeline and copy the whole research data folder. Settings → Data and storage → Open current folder shows it.";

/// What the store's records keep in use, by the names a backup gives files.
struct InUse {
    names: HashSet<String>,
    /// Some record names a place outside this data folder.
    unresolved: bool,
}

impl InUse {
    fn read(connection: &Connection, root: &Path) -> WorkbenchResult<Self> {
        let mut in_use = Self {
            names: HashSet::new(),
            unresolved: false,
        };
        for (table, column) in REFERENCE_COLUMNS {
            for (_, reference) in stored_references(connection, table, column)? {
                // A placeholder names no location, but its file may have
                // returned, and its name is the one that file would have.
                if !is_left_out_reference(&reference) && !is_local_reference(&reference, root) {
                    in_use.unresolved = true;
                }
                in_use.names.insert(portable_reference(&reference));
            }
        }
        Ok(in_use)
    }
}

/// One pass over `blobs/`. It keeps the files in use up to the most a backup
/// holds and goes on counting past that, so a refusal can say by how much.
struct Walk {
    in_use: InUse,
    files: Vec<PathBuf>,
    visited: usize,
    count: usize,
    bytes: u64,
    /// The largest file in use, with the name a backup gives it.
    largest: (u64, String),
}

impl Walk {
    fn visit(&mut self, at: &Path, name: &str, inside_used_folder: bool) -> WorkbenchResult<()> {
        let top = name == PORTABLE_ROOT;
        for entry in fs::read_dir(at).map_err(|error| {
            WorkbenchError::storage("Failed to enumerate immutable blobs", error)
        })? {
            let entry = entry.map_err(|error| {
                WorkbenchError::storage("Failed to read immutable blob entry", error)
            })?;
            self.visited += 1;
            if self.visited > MAX_WALK_ENTRIES {
                return Err(WorkbenchError::invalid(format!(
                    "No backup was saved, because the research data folder holds more than {} saved files and folders, which is too many to check for the ones your research uses. {OTHER_COPY}",
                    grouped(MAX_WALK_ENTRIES)
                )));
            }
            let file_name = entry.file_name().to_string_lossy().into_owned();
            let name = format!("{name}/{file_name}");
            let named = self.in_use.names.contains(&name);
            // Before looking at it: a save can finish or give up meanwhile.
            if top && file_name.ends_with(UNFINISHED) && !named {
                continue;
            }
            let path = entry.path();
            let metadata = fs::symlink_metadata(&path).map_err(|error| {
                WorkbenchError::storage("Failed to inspect immutable blob", error)
            })?;
            if metadata.file_type().is_symlink() {
                return Err(WorkbenchError::invalid(
                    "Immutable blob store contains a symbolic link",
                ));
            }
            let used = inside_used_folder || named;
            if metadata.is_dir() {
                self.visit(&path, &name, used)?;
            } else if metadata.is_file() && used {
                self.count += 1;
                self.bytes = self.bytes.saturating_add(metadata.len());
                if metadata.len() > self.largest.0 {
                    self.largest = (metadata.len(), name);
                }
                if self.count <= MAX_ARCHIVE_ENTRIES {
                    self.files.push(path);
                }
            }
        }
        Ok(())
    }

    /// Why these files can't all go into one backup, when they can't.
    fn refusal(&self, connection: &Connection) -> WorkbenchResult<Option<WorkbenchError>> {
        let mut passed = Vec::new();
        if self.count > MAX_ARCHIVE_ENTRIES {
            passed.push(format!(
                "Your research uses {} saved files and a backup can hold {}, which is {} too many.",
                grouped(self.count),
                grouped(MAX_ARCHIVE_ENTRIES),
                grouped(self.count - MAX_ARCHIVE_ENTRIES)
            ));
        }
        if self.bytes > MAX_ARCHIVE_BYTES {
            passed.push(format!(
                "The saved files your research uses take {} and a backup can hold {}, which is {} too much.",
                size(self.bytes),
                size(MAX_ARCHIVE_BYTES),
                size(self.bytes - MAX_ARCHIVE_BYTES)
            ));
        }
        let (largest, name) = &self.largest;
        if *largest > MAX_ENTRY_BYTES {
            let what = owner(connection, name)?.unwrap_or_else(|| "One saved file".into());
            passed.push(format!(
                "{what} is {} and one file in a backup can be at most {}.",
                size(*largest),
                size(MAX_ENTRY_BYTES)
            ));
        }
        if passed.is_empty() {
            return Ok(None);
        }
        let counted = if self.in_use.unresolved {
            "Files that nothing uses are counted too, because some saved file locations point outside this research data folder. Disk use says how many."
        } else {
            "Files that nothing uses are not counted."
        };
        Ok(Some(WorkbenchError::invalid(format!(
            "No backup was saved. {} {counted} {OTHER_COPY}",
            passed.join(" ")
        ))))
    }
}

/// The saved files a backup holds: those in use, within what a backup can hold.
pub(super) fn files_in_use(connection: &Connection, root: &Path) -> WorkbenchResult<Vec<PathBuf>> {
    let in_use = InUse::read(connection, root)?;
    let every_file = in_use.unresolved;
    let mut walk = Walk {
        in_use,
        files: Vec::new(),
        visited: 0,
        count: 0,
        bytes: 0,
        largest: (0, String::new()),
    };
    let blob_root = root.join("blobs");
    if blob_root.exists() {
        walk.visit(&blob_root, PORTABLE_ROOT, every_file)?;
    }
    match walk.refusal(connection)? {
        Some(refusal) => Err(refusal),
        None => Ok(walk.files),
    }
}

/// What a researcher would call the record that uses the file a backup names
/// `name`.
fn owner(connection: &Connection, name: &str) -> WorkbenchResult<Option<String>> {
    for (table, column) in FILE_COLUMNS {
        for (rowid, reference) in stored_references(connection, table, column)? {
            let reference = portable_reference(&reference);
            let inside = name
                .strip_prefix(reference.as_str())
                .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'));
            if inside {
                return describe(connection, table, rowid).map(Some);
            }
        }
    }
    Ok(None)
}

/// A count as a researcher reads it: 20,412.
pub(super) fn grouped(number: usize) -> String {
    let digits = number.to_string();
    let mut text = String::with_capacity(digits.len() + digits.len() / 3);
    for (index, digit) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index) % 3 == 0 {
            text.push(',');
        }
        text.push(digit);
    }
    text
}

/// A size in the units the guide uses, rounded up so that a total just over a
/// limit never reads as the limit.
pub(super) fn size(bytes: u64) -> String {
    const MB: u64 = 1024 * 1024;
    const GB: u64 = 1024 * MB;
    if bytes < GB {
        return format!("{} MB", bytes.div_ceil(MB));
    }
    let tenths = bytes.saturating_mul(10).div_ceil(GB);
    if tenths % 10 == 0 {
        format!("{} GB", tenths / 10)
    } else {
        format!("{}.{} GB", tenths / 10, tenths % 10)
    }
}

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
