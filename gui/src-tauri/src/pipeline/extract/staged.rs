//! Resolve captured LaTeX references without reopening the original project.
use super::{ext_eq, latex, read_utf8_capped, MAX_LATEX_SIZE};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

const MANIFEST: &str = "_pipeline_source_map.json";

/// Commands can refer to different resources with the same extensionless
/// argument. The kind is part of the lookup, including in the build copy.
#[derive(Clone, Copy)]
pub(crate) enum Resource {
    Source,
    Graphic,
    Bibliography,
    Listing,
    Package,
}

impl Resource {
    pub(super) fn for_extensions(extensions: &[&str]) -> Self {
        match extensions {
            ["tex"] => Self::Source,
            ["bib"] => Self::Bibliography,
            ["sty" | "cls"] => Self::Package,
            [] => Self::Listing,
            _ => Self::Graphic,
        }
    }

    fn typed_key(self, legacy: &str) -> String {
        let kind = match self {
            Self::Source => "tex",
            Self::Graphic => "graphic",
            Self::Bibliography => "bib",
            Self::Listing => "listing",
            Self::Package => "package",
        };
        format!("{kind}\n{legacy}")
    }

    pub(super) fn accepts(self, target: &str, path: &Path) -> bool {
        match self {
            Self::Source => {
                ext_eq(path, "tex")
                    || path.extension().is_none()
                    // A macro can stand for the whole name, extension and all.
                    || ((Path::new(target).extension() == path.extension()
                        || target.contains('\\'))
                        && !ext_eq(path, "bib")
                        && !ext_eq(path, "bbl"))
            }
            Self::Bibliography => ext_eq(path, "bib"),
            Self::Graphic => ["pdf", "png", "jpg", "jpeg", "webp", "eps", "svg"]
                .iter()
                .any(|ext| ext_eq(path, ext)),
            Self::Listing | Self::Package => true,
        }
    }
}

#[derive(Default, Serialize, Deserialize)]
pub(crate) struct SourceMap {
    pub main: PathBuf,
    pub references: HashMap<String, PathBuf>,
    /// Authored name and destination at each occurrence in the expanded
    /// paper. A missing image keeps its place in the order.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(super) graphics: Vec<(String, Option<PathBuf>)>,
    /// Per-file commands in the disposable TeX build point to the same
    /// occurrences. A repeated source with two resolutions keeps its own
    /// search paths in that build.
    #[serde(default, skip_serializing_if = "HashMap::is_empty")]
    pub(super) graphic_calls: HashMap<PathBuf, Vec<Option<usize>>>,
    /// Other top-level documents in a selected folder, by name, so the run
    /// can say which file it chose and what else was there.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub also_found: Vec<String>,
}

impl SourceMap {
    pub(super) fn included(&self, directory: &Path, target: &str) -> Option<PathBuf> {
        self.references
            .get(&Resource::Source.typed_key(&key(directory, target)))
            .cloned()
    }

    pub(super) fn record_graphic(
        &mut self,
        source: &Path,
        ordinal: usize,
        name: &str,
        mapped: Option<PathBuf>,
    ) {
        let calls = self.graphic_calls.entry(source.into()).or_default();
        if let Some(previous) = calls.get_mut(ordinal) {
            if previous.is_some_and(|index| self.graphics[index].1 != mapped) {
                *previous = None;
            }
        } else {
            calls.push(Some(self.graphics.len()));
        }
        self.graphics.push((name.into(), mapped));
    }

    /// Keep the first match for consumers that have only a name, including
    /// legacy readers of a captured project.
    pub(super) fn add_graphic(&mut self, directory: &Path, name: &str, path: &Path) {
        for base in [directory, Path::new("")] {
            self.references
                .entry(Resource::Graphic.typed_key(&key(base, name)))
                .or_insert_with(|| path.to_path_buf());
        }
    }

    pub fn insert(&mut self, kind: Resource, directory: &Path, target: &str, destination: PathBuf) {
        self.references
            .insert(kind.typed_key(&key(directory, target)), destination);
    }

    pub fn save(&self, root: &Path) -> Result<(), String> {
        let bytes = serde_json::to_vec(self).map_err(|e| e.to_string())?;
        if bytes.len() > MAX_LATEX_SIZE {
            return Err("Captured LaTeX source map is too large".into());
        }
        fs::write(root.join(MANIFEST), bytes).map_err(|e| e.to_string())
    }
}

fn key(directory: &Path, target: &str) -> String {
    format!(
        "{}\n{target}",
        directory.to_string_lossy().replace('\\', "/")
    )
}

fn load(root: &Path) -> Option<Result<SourceMap, String>> {
    let path = root.join(MANIFEST);
    path.exists().then(|| {
        serde_json::from_str(&read_utf8_capped(&path, MAX_LATEX_SIZE)?).map_err(|e| e.to_string())
    })
}

fn resolve(root: &Path, relative: &Path) -> Option<PathBuf> {
    resolve_with(&root.canonicalize().ok()?, root, relative)
}

/// `resolve` with the root canonicalized once by the caller.
fn resolve_with(canonical_root: &Path, root: &Path, relative: &Path) -> Option<PathBuf> {
    if !relative
        .components()
        .all(|c| matches!(c, std::path::Component::Normal(_)))
    {
        return None;
    }
    let path = root.join(relative).canonicalize().ok()?;
    (path.starts_with(canonical_root) && path.is_file()).then_some(path)
}

#[cfg(test)]
pub(super) fn main_file(root: &Path) -> Option<Option<PathBuf>> {
    main_choice(root).map(|choice| choice.map(|(main, _, _)| main))
}

/// A captured project's main file, its name in the project, and the other
/// documents staging saw beside it. None when `root` was not captured.
pub(super) fn main_choice(root: &Path) -> Option<Option<(PathBuf, String, Vec<String>)>> {
    load(root).map(|map| {
        let map = map.ok()?;
        let main = resolve(root, &map.main)?;
        let name = map.main.to_string_lossy().replace('\\', "/");
        Some((main, name, map.also_found))
    })
}

/// Whether a file at the top of a captured project is staging's own record.
pub(super) fn is_record(relative: &Path) -> bool {
    relative == Path::new(MANIFEST) || relative == Path::new(latex::STAGING_NOTES_FILE)
}

/// What staging left out of a captured project, as extraction quality notes.
pub(super) fn notes(root: &Path) -> Vec<String> {
    if !root.join(MANIFEST).exists() {
        return Vec::new();
    }
    read_utf8_capped(&root.join(latex::STAGING_NOTES_FILE), MAX_LATEX_SIZE)
        .map(|notes| notes.lines().map(str::to_string).collect())
        .unwrap_or_default()
}

/// A project's capture map, read and parsed once for every lookup an
/// extraction or build makes.
pub(crate) enum Captured {
    /// Not a captured project: callers read live paths.
    Live,
    /// The project was captured, but its map cannot be read: resolve nothing.
    Broken,
    Map {
        map: Box<SourceMap>,
        canonical_root: PathBuf,
    },
}

pub(crate) fn open(root: &Path) -> Captured {
    match load(root) {
        None => Captured::Live,
        Some(Err(_)) => Captured::Broken,
        Some(Ok(map)) => match root.canonicalize() {
            Ok(canonical_root) => Captured::Map {
                map: Box::new(map),
                canonical_root,
            },
            Err(_) => Captured::Broken,
        },
    }
}

impl Captured {
    /// Return None for a legacy source, and Some(None) to leave the
    /// authored path alone if there is no unique file to rebase it to.
    pub(super) fn build_graphic(
        &self,
        root: &Path,
        file: &Path,
        ordinal: usize,
        name: &str,
    ) -> Option<Option<PathBuf>> {
        let Self::Map { map, .. } = self else {
            return None;
        };
        let calls = map.graphic_calls.get(file)?;
        Some(
            calls
                .get(ordinal)
                .copied()
                .flatten()
                .and_then(|index| self.graphic(root, index, name).flatten()),
        )
    }

    /// Older maps only indexed graphics by name. A new map is authoritative
    /// even if a file went missing or a supplied name disagrees with it.
    pub(crate) fn graphic(&self, root: &Path, index: usize, name: &str) -> Option<Option<PathBuf>> {
        if let Self::Map {
            map,
            canonical_root,
        } = self
        {
            if !map.graphics.is_empty() {
                return Some(
                    map.graphics
                        .get(index)
                        .filter(|(target, _)| target == name)
                        .and_then(|(_, path)| path.as_deref())
                        .and_then(|path| resolve_with(canonical_root, root, path))
                        .filter(|path| Resource::Graphic.accepts(name, path)),
                );
            }
        }
        self.reference(Resource::Graphic, root, root, name)
    }

    /// Some(None) means a captured project has no such reference: never fall
    /// back to live paths, even when an absolute or parent-relative path still
    /// exists. None means the project was not captured.
    pub(crate) fn reference(
        &self,
        kind: Resource,
        root: &Path,
        directory: &Path,
        target: &str,
    ) -> Option<Option<PathBuf>> {
        match self {
            Captured::Live => None,
            Captured::Broken => Some(None),
            Captured::Map {
                map,
                canonical_root,
            } => Some((|| {
                let relative_dir = directory.strip_prefix(root).ok()?;
                let legacy = key(relative_dir, target);
                // Older snapshots have untyped keys. An ambiguous old mapping
                // must not expand the wrong file or fall back to live input.
                let relative = map
                    .references
                    .get(&kind.typed_key(&legacy))
                    .or_else(|| map.references.get(&legacy))?;
                resolve_with(canonical_root, root, relative)
                    .filter(|file| kind.accepts(target, file))
            })()),
        }
    }
}

/// Resolve a bibliography declared outside the main source directory.
pub(crate) fn reference(root: &Path, directory: &Path, target: &str) -> Option<Option<PathBuf>> {
    open(root).reference(Resource::Bibliography, root, directory, target)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn captured_latex_expands_nearby_includes_after_original_changes() {
        let temp = tempfile::tempdir().unwrap();
        let project = temp.path().join("project");
        fs::create_dir(&project).unwrap();
        fs::write(
            project.join("chosen.tex"),
            "\\documentclass{article}\n\\input{../numbers}",
        )
        .unwrap();
        fs::write(temp.path().join("numbers.tex"), "original results").unwrap();
        let captured = temp.path().join("captured");
        fs::create_dir(&captured).unwrap();
        latex::stage_latex_project(&project.join("chosen.tex"), &project, &captured).unwrap();
        fs::write(temp.path().join("numbers.tex"), "changed results").unwrap();
        let main = main_file(&captured).unwrap().unwrap();
        let mut notes = Vec::new();
        let text =
            latex::extract_latex(&main, &captured.canonicalize().unwrap(), &mut notes).unwrap();
        assert!(text.contains("original results"));
        assert!(!text.contains("changed results"));
        assert_eq!(reference(&captured, &captured, "/etc/passwd"), Some(None));
    }

    #[test]
    fn same_stem_sources_graphics_and_bibliographies_remain_distinct() {
        let temp = tempfile::tempdir().unwrap();
        let project = temp.path().join("project");
        fs::create_dir(&project).unwrap();
        fs::write(
            project.join("chosen.tex"),
            r"\documentclass{article}
\begin{document}
\input{references}
\includegraphics{references}
\bibliography{references}
\end{document}",
        )
        .unwrap();
        fs::write(
            project.join("references.tex"),
            "critical manuscript results",
        )
        .unwrap();
        fs::write(
            project.join("references.bib"),
            "@book{bibonly,title={Bibliography entry}}",
        )
        .unwrap();
        fs::write(project.join("references.png"), "graphic").unwrap();
        let captured = temp.path().join("captured");
        fs::create_dir(&captured).unwrap();
        latex::stage_latex_project(&project.join("chosen.tex"), &project, &captured).unwrap();
        let main = main_file(&captured).unwrap().unwrap();
        let mut notes = Vec::new();
        let text =
            latex::extract_latex(&main, &captured.canonicalize().unwrap(), &mut notes).unwrap();
        assert!(text.contains("critical manuscript results"));
        assert!(!text.contains("Bibliography entry"));
        let root = captured.canonicalize().unwrap();
        let map = open(&root);
        for (kind, ext) in [
            (Resource::Source, "tex"),
            (Resource::Bibliography, "bib"),
            (Resource::Graphic, "png"),
        ] {
            assert_eq!(
                map.reference(kind, &root, &root, "references"),
                Some(Some(root.join(format!("references.{ext}"))))
            );
        }
        let mut old = SourceMap::default();
        old.references.insert(
            key(Path::new(""), "references"),
            PathBuf::from("references.bib"),
        );
        old.save(&root).unwrap();
        assert_eq!(
            open(&root).reference(Resource::Source, &root, &root, "references"),
            Some(None)
        );
        assert_eq!(
            reference(&root, &root, "references"),
            Some(Some(root.join("references.bib")))
        );
    }
}
