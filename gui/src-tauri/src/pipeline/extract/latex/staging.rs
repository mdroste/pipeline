//! Copies a paper and the files it names into a private folder, and notes
//! what was left out.

use super::expand::push_warning;
use super::graphics::Graphics;
use super::macros::Macros;
use super::references::{all_references, shadowed_source};
use super::{
    ext_eq, open_regular_file, parent_or_current_dir, read_latex_capped, resolve_latex_reference,
    select_main_tex, staged, LatexReference, ResolvedLatexReference, ScopedSourceContext,
    MAX_LATEX_SIZE, MAX_SCOPED_SOURCE_FILES, MAX_SCOPED_SOURCE_FILE_BYTES,
    MAX_SCOPED_SOURCE_TOTAL_BYTES, MAX_STAGED_PDF_BYTES, STAGING_NOTES_FILE,
};
use crate::latex_text::until_endinput;
use crate::pipeline::extract::latex::references::MAX_EXTERNAL_PARENT_LEVELS;
use std::collections::{HashSet, VecDeque};
use std::fs;
use std::path::{Path, PathBuf};

pub(in crate::pipeline::extract) fn copy_scoped_source_file(
    source: &Path,
    destination: &Path,
    total_bytes: &mut u64,
    per_file_cap: u64,
) -> Result<(), String> {
    let mut input = open_regular_file(source)?;
    let size = input
        .metadata()
        .map_err(|error| {
            format!(
                "Failed to inspect {}: {error}",
                crate::external_path::display_path(source)
            )
        })?
        .len();
    if size > per_file_cap {
        return Err(format!(
            "Source file '{}' exceeds the {} MB staging limit",
            crate::external_path::display_path(source),
            per_file_cap / (1024 * 1024)
        ));
    }
    if total_bytes.saturating_add(size) > MAX_SCOPED_SOURCE_TOTAL_BYTES {
        return Err(format!(
            "Referenced source files exceed the {} MB total limit",
            MAX_SCOPED_SOURCE_TOTAL_BYTES / (1024 * 1024)
        ));
    }
    if let Some(parent) = destination.parent() {
        fs::create_dir_all(parent).map_err(|error| {
            format!(
                "Failed to create private source directory '{}': {error}",
                crate::external_path::display_path(parent)
            )
        })?;
    }
    let mut output = fs::OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(destination)
        .map_err(|error| {
            format!(
                "Failed to create private source file '{}': {error}",
                crate::external_path::display_path(destination)
            )
        })?;
    let mut limited = std::io::Read::take(&mut input, per_file_cap + 1);
    let copied = std::io::copy(&mut limited, &mut output)
        .map_err(|error| {
            format!(
                "Failed to stage '{}': {error}",
                crate::external_path::display_path(source)
            )
        })
        .and_then(|copied| {
            if copied > per_file_cap {
                Err(format!(
                    "Source file '{}' exceeds the {} MB staging limit",
                    crate::external_path::display_path(source),
                    per_file_cap / (1024 * 1024)
                ))
            } else if copied != size {
                Err(format!(
                    "Source file '{}' changed while it was being staged",
                    crate::external_path::display_path(source)
                ))
            } else {
                Ok(copied)
            }
        });
    let copied = match copied {
        Ok(copied) => copied,
        Err(error) => {
            // Never leave a partial copy that a later read could mistake
            // for the staged file.
            drop(output);
            let _ = fs::remove_file(destination);
            return Err(error);
        }
    };
    *total_bytes = total_bytes.saturating_add(copied);
    Ok(())
}

#[cfg(test)]
pub(in crate::pipeline::extract) fn stage_latex_project(
    main_file: &Path,
    project_root: &Path,
    destination_root: &Path,
) -> Result<(), String> {
    stage_latex_closure(main_file, project_root, destination_root, Vec::new())
}

/// A name one source file gives another file, with what looking it up needs
/// to know about the file that names it.
struct Named {
    reference: LatexReference,
    /// The name to look up, when the one written holds macros.
    resolved: Option<LatexReference>,
    source: PathBuf,
    /// The folder of that file's copy, under the destination root.
    directory: PathBuf,
    including_imported: bool,
}

/// Names waiting for their macros at one time. More are left unresolved.
const MAX_HELD_NAMES: usize = 4_096;

/// Stage `main_file`'s bounded closure. `also_found` names the other
/// documents of a selected folder, recorded so later reads can say what the
/// folder held besides the chosen file.
fn stage_latex_closure(
    main_file: &Path,
    project_root: &Path,
    destination_root: &Path,
    also_found: Vec<String>,
) -> Result<(), String> {
    let main_file = main_file.canonicalize().map_err(|error| {
        format!(
            "Failed to resolve {}: {error}",
            crate::external_path::display_path(main_file)
        )
    })?;
    let project_root = project_root.canonicalize().map_err(|error| {
        format!(
            "Failed to resolve {}: {error}",
            crate::external_path::display_path(project_root)
        )
    })?;
    if !main_file.starts_with(&project_root) {
        return Err("The selected LaTeX file is outside its project root".to_string());
    }

    // Text the Review reads is staged before figures and other assets, so an
    // asset can only ever use up what the source text left over.
    let mut sources = VecDeque::from([main_file.clone()]);
    let mut assets = VecDeque::new();
    let mut graphics = Graphics::default();
    // TeX reads `<main>.bbl` without any command naming it, and a source that
    // ships without its `.bib`, as arXiv sources do, has no other bibliography.
    let compiled_bibliography = main_file.with_extension("bbl");
    if fs::symlink_metadata(&compiled_bibliography).is_ok_and(|metadata| metadata.is_file()) {
        assets.push_back(compiled_bibliography);
    }
    let mut visited = HashSet::new();
    // Sources brought in by the import package read names from their folder.
    let mut imported = HashSet::new();
    let mut total_bytes = 0u64;
    let mut skipped = Vec::new();
    let mut over_limit = Vec::new();
    let mut source_map = staged::SourceMap {
        main: main_file.strip_prefix(&project_root).unwrap().into(),
        also_found,
        ..Default::default()
    };
    // A name written with a macro waits here. The macro is often defined in
    // a preamble file the main file includes, so such names are looked up
    // once every file named outright has been read, and again after the files
    // that brought in.
    let mut macros = Macros::default();
    let mut held: Vec<Named> = Vec::new();
    let mut unresolved: Vec<Named> = Vec::new();
    let mut ready: Vec<Named> = Vec::new();
    let mut names_settled = false;
    loop {
        for named in std::mem::take(&mut ready) {
            let lookup = named.resolved.as_ref().unwrap_or(&named.reference);
            let current_dir = named.source.parent().unwrap_or(&project_root);
            let Some(
                ResolvedLatexReference::Internal(path) | ResolvedLatexReference::External(path),
            ) = resolve_latex_reference(
                lookup,
                current_dir,
                &project_root,
                named.including_imported,
            )
            else {
                if named.resolved.is_some() {
                    unresolved.push(named);
                }
                continue;
            };
            if let Some(unused) = shadowed_source(
                lookup,
                current_dir,
                &project_root,
                named.including_imported,
                &path,
            ) {
                // The same slashes on every platform, as TeX writes them.
                let relative = |file: &Path| {
                    file.strip_prefix(&project_root)
                        .unwrap_or(file)
                        .components()
                        .map(|part| part.as_os_str().to_string_lossy())
                        .collect::<Vec<_>>()
                        .join("/")
                };
                push_warning(
                    &mut skipped,
                    format!(
                        "Two files match '{}' in {}: the Review reads {}, as TeX does, not {}.",
                        named.reference.target,
                        relative(&named.source),
                        relative(&path),
                        relative(&unused)
                    ),
                );
            }
            if named.reference.imports() {
                imported.insert(path.clone());
            }
            let mapped = match path.strip_prefix(&project_root) {
                Ok(relative) => destination_root.join(relative),
                Err(_) => external_staging_destination(&path, &project_root, destination_root)?,
            };
            // Under the name as written, macros and all: expansion and the
            // bundle ask for it by that name.
            source_map.insert(
                staged::Resource::for_extensions(named.reference.default_extensions),
                &named.directory,
                &named.reference.target,
                mapped.strip_prefix(destination_root).unwrap().into(),
            );
            if named.reference.recursive {
                sources.push_back(path);
            } else {
                assets.push_back(path);
            }
        }
        if sources.is_empty() && !names_settled {
            let mut waiting = Vec::new();
            for mut named in std::mem::take(&mut held) {
                match macros.file_name(&named.reference.target) {
                    Some(name) => {
                        named.resolved = Some(named.reference.renamed(name));
                        ready.push(named);
                    }
                    None => waiting.push(named),
                }
            }
            held = waiting;
            if !ready.is_empty() {
                continue;
            }
            // Figures are walked last: a source brought in by a macro has
            // its place in the paper only once it is in the map.
            names_settled = true;
            if !graphics.is_empty() {
                assets.extend(std::mem::take(&mut graphics).resolve(
                    &project_root,
                    destination_root,
                    &mut source_map,
                    &mut skipped,
                    &macros,
                )?);
            }
        }
        let (source, recurse) = match sources.pop_front() {
            Some(source) => (source, true),
            None => match assets.pop_front() {
                Some(asset) => (asset, false),
                None => break,
            },
        };
        if !visited.insert(source.clone()) {
            continue;
        }
        if visited.len() > MAX_SCOPED_SOURCE_FILES {
            if recurse {
                return Err(format!(
                    "LaTeX source closure exceeds the {MAX_SCOPED_SOURCE_FILES}-file limit"
                ));
            }
            over_limit.push(source);
            continue;
        }
        // An oversized referenced file (a scanned figure, a data set) costs
        // that one file, not the whole source view. Only the main file over
        // the cap remains fatal.
        if source != main_file {
            let size = fs::metadata(&source).map(|metadata| metadata.len()).ok();
            if size.is_some_and(|size| size > MAX_SCOPED_SOURCE_FILE_BYTES) {
                push_warning(
                    &mut skipped,
                    format!(
                        "Skipped referenced source file '{}' ({} MB): it exceeds the {} MB per-file staging limit",
                        crate::external_path::display_path(&source),
                        size.unwrap_or_default() / (1024 * 1024),
                        MAX_SCOPED_SOURCE_FILE_BYTES / (1024 * 1024)
                    ),
                );
                continue;
            }
            if !recurse
                && size.is_some_and(|size| {
                    total_bytes.saturating_add(size) > MAX_SCOPED_SOURCE_TOTAL_BYTES
                })
            {
                over_limit.push(source);
                continue;
            }
        }
        let destination = match source.strip_prefix(&project_root) {
            Ok(relative) => destination_root.join(relative),
            Err(_) => external_staging_destination(&source, &project_root, destination_root)?,
        };
        if let Err(error) = copy_scoped_source_file(
            &source,
            &destination,
            &mut total_bytes,
            MAX_SCOPED_SOURCE_FILE_BYTES,
        ) {
            // Text the Review reads must stage. A figure, bibliography or
            // other asset that cannot be read (no permission, an offline
            // cloud placeholder) costs only that file, as it would in a
            // folder Review.
            if recurse {
                return Err(error);
            }
            push_warning(
                &mut skipped,
                format!("Skipped a referenced file that could not be staged: {error}"),
            );
            continue;
        }
        if !recurse {
            continue;
        }
        let content = match read_latex_capped(&source, MAX_LATEX_SIZE) {
            Ok((content, _)) => content,
            Err(_) => continue,
        };
        // TeX stops reading an included file at `\endinput`, and so does
        // expansion. A figure counted here and not there would put every
        // later figure one place off.
        let content = if source == main_file {
            content.as_str()
        } else {
            until_endinput(&content)
        };
        let directory = destination
            .parent()
            .unwrap()
            .strip_prefix(destination_root)
            .unwrap();
        graphics.record(
            destination.strip_prefix(destination_root).unwrap(),
            &source,
            content,
        )?;
        macros.read(content);
        let including_imported = imported.contains(&source);
        for reference in all_references(content) {
            let waits = reference.named_by_macro();
            let named = Named {
                reference,
                resolved: None,
                source: source.clone(),
                directory: directory.to_path_buf(),
                including_imported,
            };
            if !waits {
                ready.push(named);
            } else if held.len() < MAX_HELD_NAMES {
                held.push(named);
            }
        }
    }
    // An unresolved `\input` is named where the text is expanded, and a
    // figure where figures are looked up. A bibliography has no other place.
    for named in held.iter().chain(&unresolved) {
        if named.reference.default_extensions == ["bib"] {
            push_warning(
                &mut skipped,
                format!(
                    "Could not find the bibliography '{}': its name uses a macro that Pipeline could not resolve to a file in the project.",
                    named.reference.target
                ),
            );
        }
    }
    source_map.save(destination_root)?;
    if !over_limit.is_empty() {
        skipped.push(over_limit_note(&over_limit, &project_root));
    }
    // This stage has no console channel, so record skips inside the staged
    // view itself: the models reading this root (and any user inspecting it)
    // see why a referenced file is absent, and extraction of this root turns
    // them into quality notes. Best-effort — a project file that already
    // claimed the name wins.
    if !skipped.is_empty() {
        let _ = fs::write(
            destination_root.join(STAGING_NOTES_FILE),
            skipped.join("\n") + "\n",
        );
    }
    Ok(())
}

/// Files named in the over-limit note; a thesis can leave out hundreds.
const MAX_LISTED_OMISSIONS: usize = 20;

fn over_limit_note(over_limit: &[PathBuf], project_root: &Path) -> String {
    let names = over_limit
        .iter()
        .take(MAX_LISTED_OMISSIONS)
        .map(|path| {
            path.strip_prefix(project_root)
                .unwrap_or(path)
                .display()
                .to_string()
        })
        .collect::<Vec<_>>()
        .join(", ");
    let unlisted = over_limit.len().saturating_sub(MAX_LISTED_OMISSIONS);
    let more = if unlisted > 0 {
        format!(" and {unlisted} more")
    } else {
        String::new()
    };
    format!(
        "Left out {} referenced files over the source limits of {MAX_SCOPED_SOURCE_FILES} files and {} MB, so the Review cannot see them: {names}{more}",
        over_limit.len(),
        MAX_SCOPED_SOURCE_TOTAL_BYTES / (1024 * 1024),
    )
}

/// Map a bounded external source file into the private staged view. The
/// `_external/up{N}/` prefix encodes which project-root ancestor the path is
/// relative to, so two distinct external files can never collide.
pub(super) fn external_staging_destination(
    source: &Path,
    project_root: &Path,
    destination_root: &Path,
) -> Result<PathBuf, String> {
    for (level, ancestor) in project_root.ancestors().skip(1).enumerate() {
        if level >= MAX_EXTERNAL_PARENT_LEVELS {
            break;
        }
        if let Ok(relative) = source.strip_prefix(ancestor) {
            return Ok(destination_root
                .join("_external")
                .join(format!("up{}", level + 1))
                .join(relative));
        }
    }
    Err("A referenced LaTeX source escaped the project root".to_string())
}

/// Where a staged file came from: the inverse of the two mappings above.
pub(in crate::pipeline::extract) fn staged_original(
    relative: &Path,
    project_root: &Path,
) -> Option<PathBuf> {
    let Ok(external) = relative.strip_prefix("_external") else {
        return Some(project_root.join(relative));
    };
    let mut parts = external.components();
    let level = parts.next()?.as_os_str().to_str()?.strip_prefix("up")?;
    let ancestor = project_root.ancestors().nth(level.parse().ok()?)?;
    Some(ancestor.join(parts.as_path()))
}

pub(crate) fn stage_selected_source(
    selected: &Path,
    input_mode: &str,
    private_root: &Path,
) -> Result<ScopedSourceContext, String> {
    if input_mode == "none" || selected.as_os_str().is_empty() {
        return Ok(ScopedSourceContext::default());
    }
    if input_mode == "folder" {
        let selected = selected
            .canonicalize()
            .map_err(|error| format!("Failed to resolve selected folder: {error}"))?;
        if !selected.is_dir() {
            return Err(format!(
                "Selected folder '{}' is not a directory",
                crate::external_path::display_path(&selected)
            ));
        }
        return Ok(ScopedSourceContext {
            source_path: Some(selected.clone()),
            read_root: Some(selected),
        });
    }

    // A folder that could mean several documents stops here: the
    // researcher selects the main file rather than Pipeline guessing.
    let latex_main = if selected.is_dir() {
        select_main_tex(selected)
            .chosen()?
            .map(|choice| (choice.main, choice.others))
    } else if ext_eq(selected, "tex") {
        Some((selected.to_path_buf(), Vec::new()))
    } else {
        None
    };
    let destination_root = private_root.join("source");
    fs::create_dir_all(&destination_root).map_err(|error| {
        format!(
            "Failed to create private source root '{}': {error}",
            crate::external_path::display_path(&destination_root)
        )
    })?;
    if let Some((main_file, also_found)) = latex_main {
        let project_root = if selected.is_dir() {
            selected
        } else {
            parent_or_current_dir(selected)
        };
        stage_latex_closure(&main_file, project_root, &destination_root, also_found)?;
        return Ok(ScopedSourceContext {
            source_path: Some(destination_root.clone()),
            read_root: Some(destination_root),
        });
    }

    let name = selected
        .file_name()
        .filter(|name| !name.is_empty())
        .unwrap_or_else(|| std::ffi::OsStr::new("source"));
    let destination = destination_root.join(name);
    let mut total_bytes = 0u64;
    // The primary selected document gets the PDF staging budget, not the
    // LaTeX-closure per-file cap: scanned PDFs routinely exceed 32 MB, and
    // losing this root silently removes visual Read evidence for every step.
    copy_scoped_source_file(
        selected,
        &destination,
        &mut total_bytes,
        MAX_STAGED_PDF_BYTES,
    )?;
    Ok(ScopedSourceContext {
        source_path: Some(destination),
        read_root: Some(destination_root),
    })
}
