//! The code folder and the paper's source, listed as one folder for the
//! project map. Nothing is run; files are only read.

use crate::workbench::project::map::SourceFile;
use std::collections::HashMap;
use std::path::{Path, PathBuf};

/// Text files longer than this are listed but not read, as in a project.
const MAX_TEXT_BYTES: u64 = 2 * 1024 * 1024;
/// A Word paper, and the pictures it may hold copies of, are read whole, up
/// to the size a project reads one.
const MAX_RAW_BYTES: u64 = 128 * 1024 * 1024;
/// A Review's copy of a folder holds at most 2,000 files; the paper's own
/// source is small. This bounds a folder read without a copy.
const MAX_FILES: usize = 20_000;
const SKIPPED_DIRS: &[&str] = &[
    ".git",
    "node_modules",
    "__pycache__",
    ".venv",
    "venv",
    ".Rproj.user",
    ".ipynb_checkpoints",
];

struct Entry {
    /// Where the file is on disk. `None` for a file the copy left out.
    absolute: Option<PathBuf>,
    size: u64,
}

/// Files by the path the project map sees, each with forward slashes.
#[derive(Default)]
pub(super) struct Tree {
    files: HashMap<String, Entry>,
    /// The folder held more files than are listed.
    pub truncated: bool,
    /// Files and folders the Review's copy of the code folder left out.
    pub left_out: Vec<String>,
}

impl Tree {
    /// List every file under `root` as `prefix` followed by its path inside
    /// `root`. Hidden files, links, and dependency folders are not listed.
    pub fn add(&mut self, root: &Path, prefix: &str) {
        let mut stack = vec![root.to_path_buf()];
        while let Some(folder) = stack.pop() {
            let Ok(entries) = std::fs::read_dir(&folder) else {
                continue;
            };
            let mut entries: Vec<_> = entries.flatten().collect();
            entries.sort_by_key(|entry| entry.file_name());
            for entry in entries {
                let name = entry.file_name().to_string_lossy().into_owned();
                let Ok(kind) = entry.file_type() else {
                    continue;
                };
                if kind.is_symlink() || name.starts_with('.') {
                    continue;
                }
                let path = entry.path();
                if kind.is_dir() {
                    if !SKIPPED_DIRS.contains(&name.as_str()) {
                        stack.push(path);
                    }
                    continue;
                }
                if !kind.is_file() {
                    continue;
                }
                let Some(relative) = relative(root, &path) else {
                    continue;
                };
                if self.files.len() >= MAX_FILES {
                    self.truncated = true;
                    return;
                }
                let size = entry.metadata().map(|meta| meta.len()).unwrap_or(0);
                self.files.insert(
                    format!("{prefix}{relative}"),
                    Entry {
                        absolute: Some(path),
                        size,
                    },
                );
            }
        }
    }

    /// List one file as `name`.
    pub fn add_file(&mut self, path: &Path, name: &str) {
        let Ok(meta) = std::fs::metadata(path) else {
            return;
        };
        if meta.is_file() {
            self.files.insert(
                name.to_owned(),
                Entry {
                    absolute: Some(path.to_path_buf()),
                    size: meta.len(),
                },
            );
        }
    }

    /// Add what a Review's copy of `root` left out: large files are part of
    /// the folder, so a script that reads one is not reading a missing file.
    pub fn add_left_out(&mut self, root: &Path) {
        let omissions = crate::pipeline::extract::folder_omissions(root);
        for folder in omissions.folders {
            self.left_out.push(format!("{folder}/"));
        }
        for file in omissions.too_large {
            self.left_out.push(file.path.clone());
            self.files.entry(file.path).or_insert(Entry {
                absolute: None,
                size: file.bytes,
            });
        }
    }

    pub fn source_files(&self) -> Vec<SourceFile> {
        let mut files: Vec<SourceFile> = self
            .files
            .iter()
            .map(|(path, entry)| SourceFile {
                path: path.clone(),
                size: entry.size,
            })
            .collect();
        files.sort_by(|a, b| a.path.cmp(&b.path));
        files
    }

    pub fn contains(&self, path: &str) -> bool {
        self.files.contains_key(path)
    }

    pub fn is_empty(&self) -> bool {
        self.files.is_empty()
    }

    /// The file's bytes. `None` for a file larger than a text file is read.
    pub fn bytes(&self, path: &str) -> Option<Vec<u8>> {
        self.bytes_up_to(path, MAX_TEXT_BYTES)
    }

    /// The bytes of a Word paper or a picture, which may be larger than any
    /// text file read.
    pub fn raw(&self, path: &str) -> Option<Vec<u8>> {
        self.bytes_up_to(path, MAX_RAW_BYTES)
    }

    fn bytes_up_to(&self, path: &str, most: u64) -> Option<Vec<u8>> {
        let entry = self.files.get(path)?;
        if entry.size > most {
            return None;
        }
        let bytes = std::fs::read(entry.absolute.as_ref()?).ok()?;
        (bytes.len() as u64 <= most).then_some(bytes)
    }

    /// The file's text. `None` for a large or binary file.
    pub fn read(&self, path: &str) -> Option<String> {
        let bytes = self.bytes(path)?;
        if bytes.iter().take(8_192).any(|byte| *byte == 0) {
            return None;
        }
        // Stata and older LaTeX files are often not UTF-8.
        Some(match String::from_utf8(bytes) {
            Ok(text) => text,
            Err(error) => String::from_utf8_lossy(error.as_bytes()).into_owned(),
        })
    }

    /// Paths ending in `name`, for finding the paper inside the code folder.
    pub fn named(&self, name: &str) -> Vec<String> {
        let mut found: Vec<String> = self
            .files
            .keys()
            .filter(|path| path.rsplit('/').next() == Some(name))
            .cloned()
            .collect();
        found.sort();
        found
    }
}

fn relative(root: &Path, path: &Path) -> Option<String> {
    let inside = path.strip_prefix(root).ok()?;
    let parts: Vec<String> = inside
        .components()
        .map(|part| part.as_os_str().to_string_lossy().into_owned())
        .collect();
    (!parts.is_empty()).then(|| parts.join("/"))
}

/// A path a model wrote, as the tree names files: forward slashes, no
/// leading `./`, and nothing that climbs out of the folder.
pub(super) fn clean_path(path: &str) -> Option<String> {
    let path = path.trim().replace('\\', "/");
    let path = path.trim_start_matches("./");
    if path.is_empty() || path.starts_with('/') || path.contains(':') {
        return None;
    }
    if path
        .split('/')
        .any(|part| part.is_empty() || part == "." || part == "..")
    {
        return None;
    }
    Some(path.to_owned())
}

/// Lines `from..=to` of `text`, each with its line number, bounded in size.
pub(super) fn numbered(text: &str, from: usize, to: usize, max_bytes: usize) -> (String, usize) {
    let mut out = String::new();
    let mut last = from.saturating_sub(1);
    for (index, line) in text.lines().enumerate() {
        let number = index + 1;
        if number < from {
            continue;
        }
        if number > to {
            break;
        }
        let line = line.trim_end();
        if out.len() + line.len() + 8 > max_bytes {
            break;
        }
        out.push_str(&format!("{number:>5}| {line}\n"));
        last = number;
    }
    (out, last)
}
