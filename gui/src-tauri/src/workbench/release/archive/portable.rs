//! Preflight names before copying anything onto a case-insensitive filesystem.
//! Names are compared as macOS and Windows volumes compare them: ignoring
//! letter case and Unicode normalization, so `résumé` written either way, or
//! `K` and the Kelvin sign, are one name there.
use super::safe_archive_name;
use crate::workbench::store::{WorkbenchError, WorkbenchResult};
use std::collections::HashMap;
use std::fs::File;
use unicode_normalization::UnicodeNormalization as _;

/// The form of `name` that is the same for every spelling a case-insensitive,
/// normalization-insensitive volume treats as one name: canonical
/// decomposition, then case folded through upper and lower case, recomposed.
fn folded(name: &str) -> String {
    name.nfd()
        .flat_map(char::to_uppercase)
        .flat_map(char::to_lowercase)
        .nfc()
        .collect()
}

/// Relative `/`-separated paths as such a volume would hold them. Parent
/// folders count: `A/x` and `a/y` collide, as do a file `a` and `a/x`.
#[derive(Default)]
pub(in crate::workbench) struct FoldedPaths {
    paths: HashMap<String, (String, bool)>,
}

impl FoldedPaths {
    /// Adds `name`, a file or a folder. On a collision, returns the earlier
    /// path and the prefix of `name` it collides with.
    pub(in crate::workbench) fn insert(
        &mut self,
        name: &str,
        is_file: bool,
    ) -> Result<(), (String, String)> {
        let mut prefix = String::new();
        let components: Vec<_> = name.split('/').collect();
        for (index, part) in components.iter().enumerate() {
            if !prefix.is_empty() {
                prefix.push('/');
            }
            prefix.push_str(part);
            let file = is_file && index + 1 == components.len();
            let key = folded(&prefix);
            if let Some((old, old_file)) = self.paths.get(&key) {
                if old != &prefix || *old_file || file {
                    return Err((old.clone(), prefix));
                }
            } else {
                self.paths.insert(key, (prefix.clone(), file));
            }
        }
        Ok(())
    }
}

/// Whether every computer can hold a file or folder of this name.
pub(in crate::workbench::release) fn portable_component(name: &str) -> bool {
    let stem = name
        .split('.')
        .next()
        .unwrap_or("")
        .trim_end()
        .to_uppercase();
    let device = matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || ["COM", "LPT"].iter().any(|prefix| {
            stem.strip_prefix(prefix).is_some_and(|suffix| {
                matches!(
                    suffix,
                    "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "¹" | "²" | "³"
                )
            })
        });
    !name.is_empty()
        && !matches!(name, "." | "..")
        && !name.ends_with(['.', ' '])
        && name.encode_utf16().count() <= 255
        && !name
            .chars()
            .any(|c| c < ' ' || matches!(c, '<' | '>' | ':' | '"' | '\\' | '|' | '?' | '*'))
        && !device
}

/// The last name of a path that says where a file is on some computer: a path
/// from a root, a Windows share, or a drive, which is a letter, a colon and a
/// separator. None for a relative path. Told by its text, so every computer
/// agrees. A colon anywhere else is part of a name, as in `Draft 12:30.pdf` on
/// a Mac.
pub(in crate::workbench) fn place_name(path: &str) -> Option<&str> {
    let drive = matches!(
        path.as_bytes(),
        [letter, b':', b'/' | b'\\', ..] if letter.is_ascii_alphabetic()
    );
    if !drive && !path.starts_with('/') && !path.starts_with("\\\\") {
        return None;
    }
    path.rsplit(['/', '\\']).next()
}

#[derive(Default)]
pub(in crate::workbench::release) struct PortablePaths {
    paths: FoldedPaths,
}

impl PortablePaths {
    pub(in crate::workbench::release) fn insert(&mut self, name: &str) -> WorkbenchResult<()> {
        self.insert_kind(name, true)
    }

    pub(super) fn directory(&mut self, name: &str) -> WorkbenchResult<()> {
        self.insert_kind(name, false)
    }

    /// Adds a file or folder, or returns the part of its path that another
    /// computer can't hold: the path down to the first refused name.
    pub(super) fn accept(&mut self, name: &str, is_file: bool) -> Result<(), String> {
        let mut prefix = String::new();
        for part in name.split('/') {
            if !prefix.is_empty() {
                prefix.push('/');
            }
            prefix.push_str(part);
            if !portable_component(part) {
                return Err(prefix);
            }
        }
        self.paths
            .insert(name, is_file)
            .map_err(|(_, prefix)| prefix)
    }

    /// For names that must all travel. An archive that breaks this was not
    /// made by Pipeline, so the refusal says what is wrong and nothing to do.
    fn insert_kind(&mut self, name: &str, is_file: bool) -> WorkbenchResult<()> {
        if !safe_archive_name(name) {
            return Err(WorkbenchError::invalid(format!(
                "Archive contains an unsafe traversal path: {name:?}"
            )));
        }
        self.accept(name, is_file).map_err(|refused| {
            WorkbenchError::invalid(if refused.split('/').all(portable_component) {
                format!("This file holds “{refused}” twice, or beside a name that differs from it only by letter case or by how accented letters are stored, so it can't be opened on every computer.")
            } else {
                format!("This file holds the name “{refused}”, which Windows can't use, so it can't be opened on every computer.")
            })
        })
    }
}

pub(in crate::workbench::release) fn validate_entry_paths(
    archive: &mut zip::ZipArchive<File>,
) -> WorkbenchResult<()> {
    let mut paths = PortablePaths::default();
    for index in 0..archive.len() {
        let entry = archive
            .by_index(index)
            .map_err(|e| WorkbenchError::invalid(format!("Invalid archive entry: {e}")))?;
        let name = entry
            .name()
            .map_err(|e| WorkbenchError::invalid(format!("Invalid archive entry name: {e}")))?;
        paths.insert(&name)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_refused_by_windows_are_reported_on_every_host() {
        for name in [
            "notes?.txt",
            "a:b.txt",
            "CON.txt",
            "nul",
            "LPT9.csv",
            "COM¹.txt",
            "trailing.",
            "trailing ",
            "a/./b",
            "a//b",
            "control\u{1}.txt",
        ] {
            assert!(
                PortablePaths::default()
                    .insert(&format!("conversation-files/session/{name}"))
                    .is_err(),
                "{name}"
            );
        }
        PortablePaths::default()
            .insert("conversation-files/session/β result.csv")
            .unwrap();
    }

    #[test]
    fn only_a_path_that_says_where_a_file_is_gives_a_place_name() {
        for place in [
            "/Users/a/p.pdf",
            r"C:\Users\a\p.pdf",
            "c:/Users/a/p.pdf",
            r"\\server\share\p.pdf",
            r"\\?\C:\Users\a\p.pdf",
        ] {
            assert_eq!(place_name(place), Some("p.pdf"), "{place}");
        }
        for name in ["", "p.pdf", "Draft 12:30.pdf", "a:b", "draft/main.tex"] {
            assert_eq!(place_name(name), None, "{name}");
        }
    }

    #[test]
    fn case_aliases_and_file_directory_conflicts_are_refused_before_extraction() {
        for pair in [
            ["a/Results.csv", "a/results.csv"],
            ["A/x", "a/y"],
            ["a", "a/x"],
            ["a/x", "a"],
            ["a/x", "a/x"],
        ] {
            let mut paths = PortablePaths::default();
            paths.insert(pair[0]).unwrap();
            assert!(paths.insert(pair[1]).is_err(), "{pair:?}");
        }
        let mut paths = PortablePaths::default();
        paths.insert("a/x").unwrap();
        paths.insert("a/y").unwrap();
    }

    #[test]
    fn names_a_mac_treats_as_one_are_refused_whatever_their_encoding() {
        for pair in [
            // Composed and decomposed accents.
            ["notes/r\u{e9}sum\u{e9}.md", "notes/re\u{301}sume\u{301}.md"],
            ["r\u{e9}sum\u{e9}/a.md", "RE\u{301}SUME\u{301}/b.md"],
            // The Kelvin sign folds to k, though it has no other upper case.
            ["data/\u{212a}elvin.csv", "data/kelvin.csv"],
        ] {
            let mut paths = PortablePaths::default();
            paths.insert(pair[0]).unwrap();
            let error = paths.insert(pair[1]).unwrap_err();
            assert!(error.message.contains("letter case"), "{pair:?}");
        }
        let mut paths = PortablePaths::default();
        paths.insert("notes/r\u{e9}sum\u{e9}.md").unwrap();
        paths.insert("notes/resume.md").unwrap();
    }
}
