//! Reading a paper from its LaTeX source: which files it names, a private copy
//! of them, and their combined text.

use super::{
    ext_eq, open_regular_file, read_latex_capped, select_main_tex, staged, ScopedSourceContext,
    MAX_LATEX_SIZE, MAX_SCOPED_SOURCE_FILES, MAX_SCOPED_SOURCE_FILE_BYTES,
    MAX_SCOPED_SOURCE_TOTAL_BYTES, MAX_STAGED_PDF_BYTES,
};
use crate::latex_text::{
    bibliography_targets, latex_without_comments, tex_file_name, TEX_GRAPHICS_PATTERN,
};
use std::path::Path;

mod expand;
mod references;
mod staging;

pub(super) use expand::extract_latex;
pub(super) use references::{
    latex_references, resolve_latex_reference, resolved_source_includes, ResolvedLatexReference,
};
#[cfg(test)]
pub(super) use staging::stage_latex_project;
pub(crate) use staging::stage_selected_source;
pub(super) use staging::{copy_scoped_source_file, staged_original};

#[derive(Debug)]
pub(super) struct LatexReference {
    target: String,
    default_extensions: &'static [&'static str],
    recursive: bool,
    /// The `\includegraphics` argument as written. The bundle looks figures
    /// up at the project root by that name, so staging records a root-level
    /// alias for graphicspath rewrites and chapter-file references.
    alias: Option<String>,
    lookup: Lookup,
}

/// Where a relative name is looked up first.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Lookup {
    /// Graphics, bibliographies, packages and listings: the including file's
    /// folder, then the project root.
    Nearby,
    /// `\input`, `\include` and `\subfile`: TeX reads names from the
    /// project root, so a stale copy beside a chapter file must not win.
    /// Inside a file brought in by the import package, its own folder.
    Input,
    /// `\import`, `\inputfrom`, `\includefrom`: the folder is named from the
    /// project root, and the imported file reads names from its own folder.
    Import,
    /// `\subimport`: the folder is named from the including file's folder.
    SubImport,
}

impl LatexReference {
    /// Whether it brings in another source file, as `\input` does.
    pub(super) fn includes_source(&self) -> bool {
        self.default_extensions == ["tex"]
    }

    /// True when the including file's folder is searched before the root.
    fn nearby_first(&self, including_imported: bool) -> bool {
        match self.lookup {
            Lookup::Nearby | Lookup::SubImport => true,
            Lookup::Input => including_imported,
            Lookup::Import => false,
        }
    }

    /// The target reads its own relative names from its folder.
    fn imports(&self) -> bool {
        matches!(self.lookup, Lookup::Import | Lookup::SubImport)
    }
}

/// Written into the staged source root when referenced files were skipped.
pub(super) const STAGING_NOTES_FILE: &str = "_pipeline_staging_notes.txt";

/// `Path::parent` of a bare file name is `Some("")`, which canonicalizes to
/// "Failed to resolve : No such file or directory"; treat it as the cwd.
pub(super) fn parent_or_current_dir(selected: &Path) -> &Path {
    selected
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."))
}

#[cfg(test)]
mod tests;
