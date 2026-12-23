//! Project-relative paths: lookups that ignore case, and names with wildcards.

use super::SourceFile;
use std::collections::HashMap;

/// Every listed file, findable by path, by path tail and by file name, without
/// regard to case: Stata, R and LaTeX on Windows and macOS do not regard it.
pub(super) struct Index<'a> {
    by_path: HashMap<String, &'a SourceFile>,
    by_name: HashMap<String, Vec<&'a str>>,
}

impl<'a> Index<'a> {
    pub(super) fn new(files: &'a [SourceFile]) -> Self {
        let mut by_path = HashMap::with_capacity(files.len());
        let mut by_name: HashMap<String, Vec<&'a str>> = HashMap::new();
        for file in files {
            by_path.insert(file.path.to_ascii_lowercase(), file);
            by_name
                .entry(file_name(&file.path).to_ascii_lowercase())
                .or_default()
                .push(&file.path);
        }
        Self { by_path, by_name }
    }

    /// The listed spelling of `path`, when it is a project file.
    pub(super) fn exact(&self, path: &str) -> Option<&'a str> {
        self.by_path
            .get(&path.to_ascii_lowercase())
            .map(|file| file.path.as_str())
    }

    pub(super) fn size(&self, path: &str) -> Option<u64> {
        self.by_path
            .get(&path.to_ascii_lowercase())
            .map(|file| file.size)
    }

    /// Files with this file name, in any folder.
    pub(super) fn named(&self, name: &str) -> &[&'a str] {
        self.by_name
            .get(&name.to_ascii_lowercase())
            .map_or(&[], Vec::as_slice)
    }

    /// Files whose path ends with `tail` at a folder boundary.
    pub(super) fn ending(&self, tail: &str) -> Vec<&'a str> {
        let tail = tail.to_ascii_lowercase();
        self.named(file_name(&tail))
            .iter()
            .copied()
            .filter(|path| {
                let path = path.to_ascii_lowercase();
                path == tail || path.ends_with(&format!("/{tail}"))
            })
            .collect()
    }

    /// Files whose name matches `pattern`, where `*` stands for any text.
    pub(super) fn matching(&self, pattern: &str) -> Vec<&'a str> {
        let pattern = pattern.to_ascii_lowercase();
        let mut found: Vec<&'a str> = self
            .by_name
            .iter()
            .filter(|(name, _)| glob(&pattern, name))
            .flat_map(|(_, paths)| paths.iter().copied())
            .collect();
        found.sort_unstable();
        found
    }
}

/// `path` with `.` and `..` resolved and `/` separators, or `None` when it
/// leaves the project or names a drive or a root.
pub(super) fn normalize(path: &str) -> Option<String> {
    let path = path.replace('\\', "/");
    if path.starts_with('/') || path.starts_with('~') || path.contains(':') {
        return None;
    }
    let mut parts: Vec<&str> = Vec::new();
    for part in path.split('/') {
        match part {
            "" | "." => {}
            // Above another of the project's folders is outside the project,
            // not the main folder. `@Name` is such a folder only at the top.
            ".." if parts.len() == 1 && parts[0].starts_with('@') => return None,
            ".." => {
                parts.pop()?;
            }
            part => parts.push(part),
        }
    }
    (!parts.is_empty()).then(|| parts.join("/"))
}

/// `relative` as seen from `folder`, where `folder` is `""` at the top level.
pub(super) fn join(folder: &str, relative: &str) -> Option<String> {
    if folder.is_empty() {
        normalize(relative)
    } else {
        normalize(&format!("{folder}/{relative}"))
    }
}

/// The folder part of a path, `""` at the top level.
pub(super) fn folder(path: &str) -> &str {
    path.rsplit_once('/').map_or("", |(folder, _)| folder)
}

pub(super) fn file_name(path: &str) -> &str {
    path.rsplit_once('/').map_or(path, |(_, name)| name)
}

/// The extension in lower case, without its dot; empty when there is none.
pub(super) fn extension(path: &str) -> String {
    file_name(path)
        .rsplit_once('.')
        .filter(|(stem, _)| !stem.is_empty())
        .map_or(String::new(), |(_, ext)| ext.to_ascii_lowercase())
}

/// Whether `name` matches `pattern`, where each `*` stands for any text. Both
/// are expected in lower case.
pub(super) fn glob(pattern: &str, name: &str) -> bool {
    let mut parts = pattern.split('*');
    let first = parts.next().unwrap_or("");
    let Some(mut rest) = name.strip_prefix(first) else {
        return false;
    };
    let mut parts: Vec<&str> = parts.collect();
    let Some(last) = parts.pop() else {
        // No wildcard at all.
        return rest.is_empty();
    };
    for part in parts {
        match rest.find(part) {
            Some(at) => rest = &rest[at + part.len()..],
            None => return false,
        }
    }
    rest.ends_with(last)
}

/// How many single-character edits turn `a` into `b`, up to `limit`.
pub(super) fn distance(a: &str, b: &str, limit: usize) -> usize {
    let a: Vec<char> = a.chars().collect();
    let b: Vec<char> = b.chars().collect();
    if a.len().abs_diff(b.len()) > limit {
        return limit + 1;
    }
    let mut previous: Vec<usize> = (0..=b.len()).collect();
    for (i, x) in a.iter().enumerate() {
        let mut current = vec![i + 1];
        for (j, y) in b.iter().enumerate() {
            let change = previous[j] + usize::from(x != y);
            current.push(change.min(previous[j + 1] + 1).min(current[j] + 1));
        }
        previous = current;
    }
    previous[b.len()]
}

/// The folder `relative` names as seen from `folder`; `""` is the top level.
/// `None` when it leaves the project.
pub(super) fn join_folder(folder: &str, relative: &str) -> Option<String> {
    let probe = join(folder, &format!("{relative}/x"))?;
    Some(probe.strip_suffix("/x").unwrap_or("").to_owned())
}
