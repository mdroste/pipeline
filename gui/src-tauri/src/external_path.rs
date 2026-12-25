//! How a path is written for people and for other programs. Pipeline compares
//! and stores canonical paths, which on Windows carry a verbatim prefix (`\\?\`)
//! that the system's opener refuses and nobody types.
use std::path::Path;

/// Forward-slash a canonical path and strip Windows verbatim prefixes
/// (`\\?\C:\…` → `C:/…`, `\\?\UNC\server\share` → `//server/share`), mirroring
/// `pipeline::cli_paths::normalize_canonical_cli_path`. ShellExecute rejects
/// verbatim paths.
pub fn normalize_external_path(path: &str) -> String {
    let normalized = path.replace('\\', "/");
    if let Some(rest) = normalized.strip_prefix("//?/UNC/") {
        format!("//{rest}")
    } else if let Some(rest) = normalized.strip_prefix("//?/") {
        rest.to_string()
    } else {
        normalized
    }
}

/// A Windows path in the form ShellExecute and Explorer accept. A project root
/// is verbatim, and joining a relative path to one leaves its forward slashes.
pub fn windows_system_path(path: &str) -> String {
    normalize_external_path(path).replace('/', "\\")
}

/// `path` as the system's opener and file manager need it.
pub fn system_path(path: &Path) -> std::path::PathBuf {
    #[cfg(windows)]
    if let Some(text) = path.to_str() {
        return windows_system_path(text).into();
    }
    path.to_path_buf()
}

/// `path` as a message to the user shows it. Canonical paths on Windows keep
/// their verbatim prefix (`\\?\`) for comparisons, but nobody types or reads
/// paths that way. Only text changes; store and compare the path itself.
pub fn display_path(path: &Path) -> String {
    system_path(path).to_string_lossy().into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn system_paths_lose_their_verbatim_prefixes_and_keep_their_separators() {
        for (path, expected) in [
            (
                r"\\?\C:\Users\Mike\paper\main.tex",
                r"C:\Users\Mike\paper\main.tex",
            ),
            (
                r"\\?\C:\Users\Mike\paper\sub/main.tex",
                r"C:\Users\Mike\paper\sub\main.tex",
            ),
            (
                r"\\?\UNC\server\share\sub/main.tex",
                r"\\server\share\sub\main.tex",
            ),
            (r"C:\Users\Mike\main.tex", r"C:\Users\Mike\main.tex"),
        ] {
            assert_eq!(windows_system_path(path), expected);
        }
        #[cfg(unix)]
        assert_eq!(system_path(Path::new("/a/b.txt")), Path::new("/a/b.txt"));
    }

    #[test]
    fn displayed_paths_drop_the_verbatim_prefix_on_drive_and_unc_paths() {
        #[cfg(windows)]
        for (path, expected) in [
            (r"\\?\G:\GitHub\jmp\paper.tex", r"G:\GitHub\jmp\paper.tex"),
            (
                r"\\?\G:\GitHub\jmp\sub/paper.tex",
                r"G:\GitHub\jmp\sub\paper.tex",
            ),
            (
                r"\\?\UNC\server\share\jmp\paper.tex",
                r"\\server\share\jmp\paper.tex",
            ),
            (r"G:\GitHub\jmp\paper.tex", r"G:\GitHub\jmp\paper.tex"),
            (r"\\server\share\paper.tex", r"\\server\share\paper.tex"),
        ] {
            assert_eq!(display_path(Path::new(path)), expected);
        }
        #[cfg(unix)]
        assert_eq!(display_path(Path::new("/a/b.txt")), "/a/b.txt");
    }

    /// A real failure under a canonical root: on Windows `canonicalize` adds
    /// the verbatim prefix, and the message must not show it.
    #[test]
    fn a_read_error_under_a_canonical_root_shows_a_plain_path() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap();
        #[cfg(windows)]
        assert!(root.to_string_lossy().starts_with(r"\\?\"));
        let missing = root.join("paper.tex");
        let message = crate::safety::open_regular_file(&missing).unwrap_err();
        assert!(!message.contains(r"\\?\"), "{message}");
        assert!(message.contains(&display_path(&missing)), "{message}");
    }
}
