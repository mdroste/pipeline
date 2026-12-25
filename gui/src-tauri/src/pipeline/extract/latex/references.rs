//! Finds the files a LaTeX source names and where each one is on disk.

use super::{
    bibliography_targets, ext_eq, latex_without_comments, tex_file_name, LatexReference, Lookup,
    TEX_GRAPHICS_PATTERN,
};
use std::path::{Path, PathBuf};

/// `\input name`, which TeX reads up to the next space.
pub(super) const BARE_INPUT_PATTERN: &str = r"\\input\s+([^\s{}%\\]+)";

pub(in crate::pipeline::extract) fn latex_references(content: &str) -> Vec<LatexReference> {
    fn collect(
        output: &mut Vec<LatexReference>,
        content: &str,
        pattern: &str,
        capture: usize,
        extensions: &'static [&'static str],
        recursive: bool,
        comma_separated: bool,
    ) {
        let lookup = if extensions == ["tex"] {
            Lookup::Input
        } else {
            Lookup::Nearby
        };
        let regex = crate::regex_cache::regex(pattern);
        for captures in regex.captures_iter(content) {
            let Some(value) = captures.get(capture) else {
                continue;
            };
            let values: Vec<&str> = if comma_separated {
                value.as_str().split(',').collect()
            } else {
                vec![value.as_str()]
            };
            output.extend(values.into_iter().filter_map(|value| {
                let target = tex_file_name(value);
                let target = target.as_str();
                if target.is_empty()
                    || target.contains('#')
                    || target.contains('\\')
                    || target.contains("://")
                {
                    return None;
                }
                Some(LatexReference {
                    target: target.to_string(),
                    default_extensions: extensions,
                    recursive,
                    // Graphics keep their authored name for root lookups.
                    alias: extensions.contains(&"png").then(|| target.to_string()),
                    lookup,
                })
            }));
        }
    }

    let visible = latex_without_comments(content);
    let mut references = Vec::new();
    collect(
        &mut references,
        &visible,
        r"\\(?:input|include|subfile)\s*\{([^}]+)\}",
        1,
        &["tex"],
        true,
        false,
    );
    collect(
        &mut references,
        &visible,
        BARE_INPUT_PATTERN,
        1,
        &["tex"],
        true,
        false,
    );
    collect(
        &mut references,
        &visible,
        TEX_GRAPHICS_PATTERN,
        1,
        &["pdf", "png", "jpg", "jpeg", "webp", "eps", "svg"],
        false,
        false,
    );
    let graphics_paths = crate::regex_cache::regex(r"\\graphicspath\s*\{((?:\s*\{[^{}]*\})+)\s*\}")
        .captures_iter(&visible)
        .flat_map(|capture| {
            crate::regex_cache::regex(r"\{([^{}]+)\}")
                .captures_iter(capture.get(1).map(|value| value.as_str()).unwrap_or(""))
                .filter_map(|entry| entry.get(1).map(|value| tex_file_name(value.as_str())))
                .collect::<Vec<_>>()
        })
        .filter(|path| !path.is_empty() && !path.contains('#') && !path.contains('\\'))
        .collect::<Vec<_>>();
    let graphics = crate::regex_cache::regex(TEX_GRAPHICS_PATTERN);
    for capture in graphics.captures_iter(&visible) {
        let Some(target) = capture.get(1).map(|value| tex_file_name(value.as_str())) else {
            continue;
        };
        for directory in &graphics_paths {
            references.push(LatexReference {
                target: format!(
                    "{}/{}",
                    directory.trim_end_matches('/'),
                    target.trim_start_matches('/')
                ),
                default_extensions: &["pdf", "png", "jpg", "jpeg", "webp", "eps", "svg"],
                recursive: false,
                alias: Some(target.to_string()),
                lookup: Lookup::Nearby,
            });
        }
    }
    let import = crate::regex_cache::regex(
        r"\\(import|subimport|inputfrom|includefrom)\s*\{([^}]+)\}\s*\{([^}]+)\}",
    );
    for capture in import.captures_iter(&visible) {
        let Some(directory) = capture.get(2).map(|value| tex_file_name(value.as_str())) else {
            continue;
        };
        let Some(file) = capture.get(3).map(|value| tex_file_name(value.as_str())) else {
            continue;
        };
        if directory.contains('#')
            || directory.contains('\\')
            || file.contains('#')
            || file.contains('\\')
        {
            continue;
        }
        references.push(LatexReference {
            target: format!(
                "{}/{}",
                directory.trim_end_matches('/'),
                file.trim_start_matches('/')
            ),
            default_extensions: &["tex"],
            recursive: true,
            alias: None,
            lookup: if &capture[1] == "subimport" {
                Lookup::SubImport
            } else {
                Lookup::Import
            },
        });
    }
    for target in bibliography_targets(&visible) {
        if !target.contains('\\') && !target.contains("://") {
            references.push(LatexReference {
                target,
                default_extensions: &["bib"],
                recursive: false,
                alias: None,
                lookup: Lookup::Nearby,
            });
        }
    }
    collect(
        &mut references,
        &visible,
        r"\\usepackage(?:\s*\[[^\]]*\])?\s*\{([^}]+)\}",
        1,
        &["sty"],
        true,
        true,
    );
    collect(
        &mut references,
        &visible,
        r"\\documentclass(?:\s*\[[^\]]*\])?\s*\{([^}]+)\}",
        1,
        &["cls"],
        true,
        false,
    );
    collect(
        &mut references,
        &visible,
        r"\\(?:lstinputlisting|verbatiminput)(?:\s*\[[^\]]*\])?\s*\{([^}]+)\}",
        1,
        &[],
        false,
        false,
    );
    collect(
        &mut references,
        &visible,
        r"\\inputminted(?:\s*\[[^\]]*\])?\s*\{[^}]+\}\s*\{([^}]+)\}",
        1,
        &[],
        false,
        false,
    );
    let themes = crate::regex_cache::regex(
        r"\\use(?:(outer|inner|color|font))?theme(?:\s*\[[^\]]*\])?\s*\{([^}]+)\}",
    );
    for capture in themes.captures_iter(&visible) {
        let kind = capture.get(1).map_or("", |value| value.as_str());
        for name in capture[2]
            .split(',')
            .map(str::trim)
            .filter(|name| !name.is_empty())
        {
            references.push(LatexReference {
                target: format!("beamer{kind}theme{name}"),
                default_extensions: &["sty"],
                recursive: true,
                alias: None,
                lookup: Lookup::Nearby,
            });
        }
    }
    references
}

/// How many directory levels above the selected project root an explicitly
/// referenced file may live and still be read (e.g. `\input{../output/x.tex}`
/// from a `draft/dev` selection). Everything further away stays blocked.
pub(in crate::pipeline::extract) const MAX_EXTERNAL_PARENT_LEVELS: usize = 3;

/// A referenced file outside the selected directory is readable only when it
/// stays near the project: within `MAX_EXTERNAL_PARENT_LEVELS` ancestors of
/// the canonical project root, and never bounded by the filesystem root
/// itself (a shallow project must not open the whole disk).
pub(in crate::pipeline::extract) fn within_external_read_bound(
    canonical: &Path,
    project_root: &Path,
) -> bool {
    let mut ancestor = project_root.to_path_buf();
    for _ in 0..MAX_EXTERNAL_PARENT_LEVELS {
        if !ancestor.pop() || ancestor.parent().is_none() {
            return false;
        }
        if canonical.starts_with(&ancestor) {
            return true;
        }
    }
    false
}

fn external_reference_extension_allowed(reference: &LatexReference, resolved: &Path) -> bool {
    !reference.default_extensions.is_empty()
        && reference
            .default_extensions
            .iter()
            .any(|extension| ext_eq(resolved, extension))
}

#[derive(Debug)]
pub(in crate::pipeline::extract) enum ResolvedLatexReference {
    /// Canonical file inside the selected project directory.
    Internal(PathBuf),
    /// Canonical file outside the selected directory but explicitly
    /// referenced, of the expected file type, and within the read bound.
    External(PathBuf),
}

/// Resolve a reference from a file in `current_dir`. `including_imported`
/// says that file came in through the import package.
pub(in crate::pipeline::extract) fn resolve_latex_reference(
    reference: &LatexReference,
    current_dir: &Path,
    project_root: &Path,
    including_imported: bool,
) -> Option<ResolvedLatexReference> {
    let bases = if reference.nearby_first(including_imported) {
        [current_dir, project_root]
    } else {
        [project_root, current_dir]
    };
    resolve_from(reference, &bases, project_root)
}

/// A different project file the other lookup order would have read, so
/// staging can say which of two same-named sources the review used.
pub(super) fn shadowed_source(
    reference: &LatexReference,
    current_dir: &Path,
    project_root: &Path,
    including_imported: bool,
    chosen: &Path,
) -> Option<PathBuf> {
    if reference.lookup == Lookup::Nearby || current_dir == project_root {
        return None;
    }
    let other = if reference.nearby_first(including_imported) {
        project_root
    } else {
        current_dir
    };
    match resolve_from(reference, &[other], project_root)? {
        ResolvedLatexReference::Internal(path) if path != chosen => Some(path),
        _ => None,
    }
}

fn resolve_from(
    reference: &LatexReference,
    bases: &[&Path],
    project_root: &Path,
) -> Option<ResolvedLatexReference> {
    let raw = Path::new(&reference.target);
    if raw.is_absolute() {
        return None;
    }
    let mut relative_candidates = vec![raw.to_path_buf()];
    if raw.extension().is_none() {
        relative_candidates.extend(reference.default_extensions.iter().map(|extension| {
            let mut candidate = raw.to_path_buf();
            candidate.set_extension(extension);
            candidate
        }));
    }
    // A match inside the selected directory always wins over an equally
    // valid resolution outside it.
    for base in bases {
        for relative in &relative_candidates {
            let candidate = base.join(relative);
            let Ok(canonical) = candidate.canonicalize() else {
                continue;
            };
            if canonical.starts_with(project_root) && canonical.is_file() {
                return Some(ResolvedLatexReference::Internal(canonical));
            }
        }
    }
    for base in bases {
        for relative in &relative_candidates {
            let candidate = base.join(relative);
            let Ok(canonical) = candidate.canonicalize() else {
                continue;
            };
            if canonical.is_file()
                && external_reference_extension_allowed(reference, &canonical)
                && within_external_read_bound(&canonical, project_root)
            {
                return Some(ResolvedLatexReference::External(canonical));
            }
        }
    }
    None
}

/// The project files a top-level document includes, for ranking candidate
/// main files by how much source each one actually reads.
pub(in crate::pipeline::extract) fn resolved_source_includes(
    content: &str,
    project_root: &Path,
) -> Vec<PathBuf> {
    latex_references(content)
        .into_iter()
        .filter(LatexReference::includes_source)
        .filter_map(|reference| {
            match resolve_latex_reference(&reference, project_root, project_root, false) {
                Some(ResolvedLatexReference::Internal(path)) => Some(path),
                _ => None,
            }
        })
        .collect()
}
