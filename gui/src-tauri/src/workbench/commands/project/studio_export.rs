//! Write policy for studio text exports: findings packages, response letters
//! and draft reviews.
//!
//! The destination always comes from a save dialog opened by Rust; the webview
//! names only a suggested file. The bytes land in a temporary file in the
//! destination folder and are then renamed over the destination, so a failed
//! write leaves an existing file unchanged. A destination that is a link or a
//! folder is refused, and so is any destination inside Pipeline's own data
//! folders (settings, credentials and the research store), whatever the dialog
//! returned.

use crate::workbench::store::{WorkbenchError, WorkbenchResult};
use std::io::Write as _;
use std::path::{Path, PathBuf};

pub(super) const MAX_EXPORT_BYTES: usize = 8 * 1024 * 1024;

/// The dialog filter label and extension for a suggested file name.
pub(super) fn kind(suggested_name: &str) -> WorkbenchResult<(&'static str, &'static str)> {
    let extension = Path::new(suggested_name)
        .extension()
        .and_then(|extension| extension.to_str())
        .map(str::to_ascii_lowercase);
    match extension.as_deref() {
        Some("md") => Ok(("Markdown", "md")),
        Some("tex") => Ok(("TeX", "tex")),
        Some("json") => Ok(("JSON", "json")),
        _ => Err(WorkbenchError::invalid(
            "Only Markdown, TeX and JSON files can be exported here.",
        )),
    }
}

/// Folders an export must never land in: the research store and Pipeline's
/// local settings folder (which holds the keyfile and profiles).
pub(super) fn protected_roots(store_root: &Path) -> Vec<PathBuf> {
    let mut roots = vec![store_root.to_path_buf()];
    roots.extend(crate::storage::local_root().ok());
    roots.extend(crate::storage::data_root().ok());
    roots
}

fn inside(folder: &Path, root: &Path) -> bool {
    folder.starts_with(root)
        || root
            .canonicalize()
            .is_ok_and(|canonical| folder.starts_with(canonical))
}

pub(super) fn write(
    destination: &Path,
    extension: &str,
    protected: &[PathBuf],
    bytes: &[u8],
) -> WorkbenchResult<()> {
    let matches = destination
        .extension()
        .and_then(|found| found.to_str())
        .is_some_and(|found| found.eq_ignore_ascii_case(extension));
    let (Some(parent), Some(name)) = (destination.parent(), destination.file_name()) else {
        return Err(WorkbenchError::invalid("Choose a file to export to."));
    };
    if !destination.is_absolute() || !matches {
        return Err(WorkbenchError::invalid(format!(
            "Choose a .{extension} file to export to."
        )));
    }
    let folder = parent
        .canonicalize()
        .map_err(|error| WorkbenchError::storage("Cannot open the export folder", error))?;
    if protected.iter().any(|root| inside(&folder, root)) {
        return Err(WorkbenchError::invalid(
            "Pipeline does not save exports inside its own data folders. Choose another folder, such as Documents.",
        ));
    }
    let target = folder.join(name);
    match std::fs::symlink_metadata(&target) {
        Ok(metadata) if !metadata.file_type().is_file() => {
            return Err(WorkbenchError::invalid(
                "That name belongs to a link or folder. Choose a new file name.",
            ));
        }
        Ok(_) => {}
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => {
            return Err(WorkbenchError::storage(
                "Cannot check the export destination",
                error,
            ))
        }
    }
    let failed = |error: &dyn std::fmt::Display| {
        WorkbenchError::storage("Failed to export research document", error)
    };
    let mut builder = tempfile::Builder::new();
    builder.prefix(".pipeline-export-").suffix(".partial");
    // Exports are ordinary documents; let the umask decide, as a plain write would.
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        builder.permissions(std::fs::Permissions::from_mode(0o666));
    }
    let mut file = builder.tempfile_in(&folder).map_err(|e| failed(&e))?;
    file.write_all(bytes).map_err(|e| failed(&e))?;
    crate::safety::sync_file(file.as_file()).map_err(|e| failed(&e))?;
    crate::safety::persist_file(file, &target).map_err(|e| failed(&e.error))?;
    if let Ok(directory) = std::fs::File::open(&folder) {
        crate::safety::sync_landed(&directory);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_markdown_tex_and_json_names_are_offered() {
        assert_eq!(kind("letter.tex").unwrap(), ("TeX", "tex"));
        assert_eq!(kind("findings.JSON").unwrap(), ("JSON", "json"));
        assert_eq!(kind("notes.md").unwrap(), ("Markdown", "md"));
        assert!(kind("notes.txt").is_err());
        assert!(kind("notes").is_err());
    }

    #[test]
    fn an_export_replaces_the_chosen_file_completely() {
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("letter.md");
        std::fs::write(&target, "old letter that is longer than the new one").unwrap();
        write(&target, "md", &[], b"new").unwrap();
        assert_eq!(std::fs::read_to_string(&target).unwrap(), "new");
        let leftovers: Vec<_> = std::fs::read_dir(dir.path())
            .unwrap()
            .flatten()
            .map(|entry| entry.file_name())
            .collect();
        assert_eq!(leftovers, vec![std::ffi::OsString::from("letter.md")]);
    }

    #[test]
    fn a_destination_inside_the_store_is_refused() {
        let store = tempfile::tempdir().unwrap();
        let nested = store.path().join("profiles");
        std::fs::create_dir(&nested).unwrap();
        let target = nested.join("settings.json");
        std::fs::write(&target, "{\"keep\":true}").unwrap();
        let protected = vec![store.path().to_path_buf()];
        let error = write(&target, "json", &protected, b"{}").unwrap_err();
        assert!(error.message.contains("own data folders"), "{error:?}");
        assert_eq!(std::fs::read_to_string(&target).unwrap(), "{\"keep\":true}");
    }

    #[test]
    fn a_wrong_extension_or_relative_path_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        assert!(write(&dir.path().join("notes.txt"), "md", &[], b"x").is_err());
        assert!(write(Path::new("notes.md"), "md", &[], b"x").is_err());
    }

    #[cfg(unix)]
    #[test]
    fn a_link_is_refused_and_its_target_is_unchanged() {
        let dir = tempfile::tempdir().unwrap();
        let real = dir.path().join("main.tex");
        std::fs::write(&real, "manuscript").unwrap();
        let link = dir.path().join("letter.tex");
        std::os::unix::fs::symlink(&real, &link).unwrap();
        assert!(write(&link, "tex", &[], b"letter").is_err());
        assert_eq!(std::fs::read_to_string(&real).unwrap(), "manuscript");
        assert!(std::fs::symlink_metadata(&link)
            .unwrap()
            .file_type()
            .is_symlink());
    }

    #[cfg(unix)]
    #[test]
    fn a_failed_write_leaves_the_existing_file_unchanged() {
        use std::os::unix::fs::PermissionsExt as _;
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join("locked");
        std::fs::create_dir(&folder).unwrap();
        let target = folder.join("letter.md");
        std::fs::write(&target, "previous letter").unwrap();
        // A folder that refuses new entries makes the temporary file fail.
        std::fs::set_permissions(&folder, std::fs::Permissions::from_mode(0o555)).unwrap();
        if std::fs::write(folder.join("probe"), "").is_ok() {
            // Running as a superuser ignores folder permissions; nothing to prove.
            std::fs::set_permissions(&folder, std::fs::Permissions::from_mode(0o755)).unwrap();
            return;
        }
        let result = write(&target, "md", &[], b"new letter");
        std::fs::set_permissions(&folder, std::fs::Permissions::from_mode(0o755)).unwrap();
        assert!(result.is_err());
        assert_eq!(std::fs::read_to_string(&target).unwrap(), "previous letter");
    }
}
