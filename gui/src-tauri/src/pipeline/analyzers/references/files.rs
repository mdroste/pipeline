//! The bibliography files of a LaTeX source: which ones it names or holds,
//! their text, and what to say about those that could not be read.

use super::SkippedBibFile;
use std::path::{Path, PathBuf};

pub(super) const MAX_BIB_FILES: usize = 20;
pub(super) const MAX_BIB_BYTES: u64 = 4 * 1024 * 1024;

/// What a LaTeX source's bibliography files gave up. Each `(file, text)` pair
/// names the file relative to the source folder.
#[derive(Default)]
pub(super) struct BibliographySources {
    pub(super) bib: Vec<(String, String)>,
    pub(super) bbl: Vec<(String, String)>,
    pub(super) skipped: Vec<SkippedBibFile>,
}

/// Every `.bib` and `.bbl` within three levels of the source folder.
fn project_bibliography_files(root: &Path) -> (Vec<PathBuf>, Vec<PathBuf>) {
    let mut bib = Vec::new();
    let mut bbl = Vec::new();
    let mut stack = vec![(root.to_path_buf(), 0usize)];
    while let Some((dir, depth)) = stack.pop() {
        let Ok(read) = std::fs::read_dir(&dir) else {
            continue;
        };
        let mut entries: Vec<_> = read.flatten().collect();
        entries.sort_by_key(|entry| entry.file_name());
        for entry in entries {
            let name = entry.file_name().to_string_lossy().to_ascii_lowercase();
            let Ok(kind) = entry.file_type() else {
                continue;
            };
            if name.starts_with('.') || kind.is_symlink() {
                continue;
            }
            if kind.is_dir() && depth < 3 {
                stack.push((entry.path(), depth + 1));
            } else if kind.is_file() && name.ends_with(".bib") {
                bib.push(entry.path());
            } else if kind.is_file() && name.ends_with(".bbl") {
                bbl.push(entry.path());
            }
        }
    }
    bib.sort();
    bbl.sort();
    (bib, bbl)
}

/// UTF-8, or Latin-1 for the older files that are not. Citation keys are ASCII
/// either way, and each Latin-1 byte maps to a character, so nothing is dropped.
pub(in crate::pipeline::analyzers) fn decode_bibliography(bytes: Vec<u8>) -> String {
    String::from_utf8(bytes).unwrap_or_else(|error| {
        error
            .as_bytes()
            .iter()
            .map(|byte| char::from(*byte))
            .collect()
    })
}

fn read_bibliography_file(path: &Path, root: &Path) -> Result<String, String> {
    let metadata = std::fs::symlink_metadata(path).map_err(|_| "not found".to_string())?;
    if !metadata.is_file() {
        return Err("not a regular file".into());
    }
    if metadata.len() > MAX_BIB_BYTES {
        return Err(format!(
            "larger than the {} MB limit",
            MAX_BIB_BYTES / (1024 * 1024)
        ));
    }
    let canonical = path
        .canonicalize()
        .ok()
        .filter(|canonical| canonical.starts_with(root))
        .ok_or("outside the project folder")?;
    std::fs::read(&canonical)
        .map(decode_bibliography)
        .map_err(|_| "could not be read".to_string())
}

fn read_bibliography_files(
    paths: Vec<PathBuf>,
    root: &Path,
    skipped: &mut Vec<SkippedBibFile>,
) -> Vec<(String, String)> {
    let mut files = Vec::new();
    for path in paths {
        let file = path
            .strip_prefix(root)
            .map(|relative| relative.to_string_lossy().replace('\\', "/"))
            .unwrap_or_default();
        let read = if files.len() == MAX_BIB_FILES {
            Err(format!("beyond the limit of {MAX_BIB_FILES} files"))
        } else {
            read_bibliography_file(&path, root)
        };
        match read {
            Ok(text) => files.push((file, text)),
            Err(reason) => skipped.push(SkippedBibFile { file, reason }),
        }
    }
    files
}

/// `.bib` files named by `\bibliography`/`\addbibresource`, or every `.bib`
/// within three levels of the source folder when none is named, plus any
/// compiled `.bbl`, which no command names. Everything that could not be read
/// is recorded, because a citation may be defined in it.
pub(super) fn bib_files(source_path: &str, latex: &str) -> BibliographySources {
    let source = Path::new(source_path);
    let root = if source.is_dir() {
        source.to_path_buf()
    } else {
        source.parent().map(Path::to_path_buf).unwrap_or_default()
    };
    if root.as_os_str().is_empty() {
        return BibliographySources::default();
    }
    let Ok(root) = root.canonicalize() else {
        return BibliographySources::default();
    };
    let mut sources = BibliographySources::default();
    let visible = crate::latex_text::latex_without_comments(latex);
    let mut candidates = Vec::new();
    let declarations = crate::latex_text::bibliography_targets(&visible);
    for name in &declarations {
        let file = if name.ends_with(".bib") {
            name.clone()
        } else {
            format!("{name}.bib")
        };
        let by_macro = name.contains('\\');
        if name.contains("://") || Path::new(name).is_absolute() {
            sources.skipped.push(SkippedBibFile {
                file,
                reason: "not a local project file".into(),
            });
        } else if !by_macro && !name.contains("..") {
            candidates.push(root.join(file));
        } else {
            // A captured project keeps a nearby file, and one whose name
            // uses a macro, under the name as written.
            match crate::pipeline::extract::captured_reference(&root, &root, name) {
                Some(Some(captured)) => candidates.push(captured),
                _ => sources.skipped.push(SkippedBibFile {
                    file,
                    reason: if by_macro {
                        "its name uses a macro that Pipeline could not resolve"
                    } else {
                        "outside the project folder"
                    }
                    .into(),
                }),
            }
        }
    }
    let (found_bib, found_bbl) = project_bibliography_files(&root);
    if declarations.is_empty() {
        candidates = found_bib;
    }
    sources.bib = read_bibliography_files(candidates, &root, &mut sources.skipped);
    sources.bbl = read_bibliography_files(found_bbl, &root, &mut sources.skipped);
    sources
}

/// What to say when `\cite` keys could not be compared with a whole
/// bibliography. A key missing from a partial read may be in the unread part.
pub(super) fn unread_bibliography_note(any_read: bool, skipped: &[SkippedBibFile]) -> String {
    let unread = skipped
        .iter()
        .map(|file| format!("{} ({})", file.file, file.reason))
        .collect::<Vec<_>>()
        .join("; ");
    if any_read {
        format!(
            "Part of the bibliography could not be read: {unread}. A citation missing from the part that was read may be in the rest, so undefined citations are not reported."
        )
    } else if unread.is_empty() {
        "No bibliography file was found for this LaTeX source, so its citations could not be compared with one. Undefined citations are not reported.".to_string()
    } else {
        format!(
            "No bibliography could be read for this LaTeX source: {unread}. Its citations could not be compared with one, so undefined citations are not reported."
        )
    }
}
