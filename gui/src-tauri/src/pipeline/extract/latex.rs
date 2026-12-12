use super::*;

#[derive(Debug)]
pub(super) struct LatexReference {
    target: String,
    default_extensions: &'static [&'static str],
    recursive: bool,
    /// The `\includegraphics` argument as written. The bundle looks figures
    /// up at the project root by that name, so staging records a root-level
    /// alias for graphicspath rewrites and chapter-file references.
    alias: Option<String>,
}

/// `\includegraphics` in every form TeX accepts. Staging and the bundle must
/// agree, or a figure is copied but never attached to its node.
pub(crate) const TEX_GRAPHICS_PATTERN: &str =
    r"\\includegraphics\*?(?:\s*(?:<[^>]*>|\[[^\]]*\]))*\s*\{([^}]+)\}";

/// `\input name`, which TeX reads up to the next space.
const BARE_INPUT_PATTERN: &str = r"\\input\s+([^\s{}%\\]+)";

/// An include or graphics target as TeX reads it. pdflatex and xelatex accept
/// `\input{"chapters/Chapter 1"}`, and the quotes are not part of the name.
/// Staging, expansion and the bundle all key the capture map with this.
pub(crate) fn tex_file_name(raw: &str) -> String {
    raw.trim().replace('"', "")
}

pub(crate) fn latex_without_comments(content: &str) -> String {
    let mut visible = String::with_capacity(content.len());
    for line in content.split_inclusive('\n') {
        let mut slash_count = 0usize;
        let mut comment_at = None;
        for (index, character) in line.char_indices() {
            if character == '%' && slash_count & 1 == 0 {
                comment_at = Some(index);
                break;
            }
            if character == '\\' {
                slash_count += 1;
            } else {
                slash_count = 0;
            }
        }
        if let Some(index) = comment_at {
            visible.push_str(&line[..index]);
            if line.ends_with('\n') {
                visible.push('\n');
            }
        } else {
            visible.push_str(line);
        }
    }
    visible
}

/// Bibliographies in uncommented source. Both staging and the reference
/// check need the same names, even when a declared file cannot be read.
pub(crate) fn bibliography_targets(visible: &str) -> Vec<String> {
    let declarations = crate::regex_cache::regex(
        r"\\(?:bibliography\s*\{([^}]+)\}|addbibresource(?:\s*\[[^\]]*\])?\s*\{([^}]+)\})",
    );
    let mut names = Vec::new();
    for declaration in declarations.captures_iter(visible) {
        if let Some(list) = declaration.get(1) {
            names.extend(list.as_str().split(',').map(tex_file_name));
        } else {
            names.push(tex_file_name(&declaration[2]));
        }
    }
    names.retain(|name| !name.is_empty() && !name.contains('#'));
    names
}

pub(super) fn latex_references(content: &str) -> Vec<LatexReference> {
    fn collect(
        output: &mut Vec<LatexReference>,
        content: &str,
        pattern: &str,
        capture: usize,
        extensions: &'static [&'static str],
        recursive: bool,
        comma_separated: bool,
    ) {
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
            });
        }
    }
    let import = crate::regex_cache::regex(
        r"\\(?:import|subimport|inputfrom|includefrom)\s*\{([^}]+)\}\s*\{([^}]+)\}",
    );
    for capture in import.captures_iter(&visible) {
        let Some(directory) = capture.get(1).map(|value| tex_file_name(value.as_str())) else {
            continue;
        };
        let Some(file) = capture.get(2).map(|value| tex_file_name(value.as_str())) else {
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
        });
    }
    for target in bibliography_targets(&visible) {
        if !target.contains('\\') && !target.contains("://") {
            references.push(LatexReference {
                target,
                default_extensions: &["bib"],
                recursive: false,
                alias: None,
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
            });
        }
    }
    references
}

/// How many directory levels above the selected project root an explicitly
/// referenced file may live and still be read (e.g. `\input{../output/x.tex}`
/// from a `draft/dev` selection). Everything further away stays blocked.
pub(super) const MAX_EXTERNAL_PARENT_LEVELS: usize = 3;

/// A referenced file outside the selected directory is readable only when it
/// stays near the project: within `MAX_EXTERNAL_PARENT_LEVELS` ancestors of
/// the canonical project root, and never bounded by the filesystem root
/// itself (a shallow project must not open the whole disk).
pub(super) fn within_external_read_bound(canonical: &Path, project_root: &Path) -> bool {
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
pub(super) enum ResolvedLatexReference {
    /// Canonical file inside the selected project directory.
    Internal(PathBuf),
    /// Canonical file outside the selected directory but explicitly
    /// referenced, of the expected file type, and within the read bound.
    External(PathBuf),
}

pub(super) fn resolve_latex_reference(
    reference: &LatexReference,
    current_dir: &Path,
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
    for base in [current_dir, project_root] {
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
    for base in [current_dir, project_root] {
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

pub(super) fn copy_scoped_source_file(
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
                crate::file_viewer::display_path(source)
            )
        })?
        .len();
    if size > per_file_cap {
        return Err(format!(
            "Source file '{}' exceeds the {} MB staging limit",
            crate::file_viewer::display_path(source),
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
                crate::file_viewer::display_path(parent)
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
                crate::file_viewer::display_path(destination)
            )
        })?;
    let mut limited = std::io::Read::take(&mut input, per_file_cap + 1);
    let copied = std::io::copy(&mut limited, &mut output).map_err(|error| {
        format!(
            "Failed to stage '{}': {error}",
            crate::file_viewer::display_path(source)
        )
    })?;
    if copied > per_file_cap {
        return Err(format!(
            "Source file '{}' exceeds the {} MB staging limit",
            crate::file_viewer::display_path(source),
            per_file_cap / (1024 * 1024)
        ));
    }
    if copied != size {
        return Err(format!(
            "Source file '{}' changed while it was being staged",
            crate::file_viewer::display_path(source)
        ));
    }
    *total_bytes = total_bytes.saturating_add(copied);
    Ok(())
}

pub(super) fn stage_latex_project(
    main_file: &Path,
    project_root: &Path,
    destination_root: &Path,
) -> Result<(), String> {
    let main_file = main_file.canonicalize().map_err(|error| {
        format!(
            "Failed to resolve {}: {error}",
            crate::file_viewer::display_path(main_file)
        )
    })?;
    let project_root = project_root.canonicalize().map_err(|error| {
        format!(
            "Failed to resolve {}: {error}",
            crate::file_viewer::display_path(project_root)
        )
    })?;
    if !main_file.starts_with(&project_root) {
        return Err("The selected LaTeX file is outside its project root".to_string());
    }

    // Text the Review reads is staged before figures and other assets, so an
    // asset can only ever use up what the source text left over.
    let mut sources = VecDeque::from([main_file.clone()]);
    let mut assets = VecDeque::new();
    // TeX reads `<main>.bbl` without any command naming it, and a source that
    // ships without its `.bib`, as arXiv sources do, has no other bibliography.
    let compiled_bibliography = main_file.with_extension("bbl");
    if fs::symlink_metadata(&compiled_bibliography).is_ok_and(|metadata| metadata.is_file()) {
        assets.push_back(compiled_bibliography);
    }
    let mut visited = HashSet::new();
    let mut total_bytes = 0u64;
    let mut skipped = Vec::new();
    let mut over_limit = Vec::new();
    let mut source_map = staged::SourceMap {
        main: main_file.strip_prefix(&project_root).unwrap().into(),
        ..Default::default()
    };
    loop {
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
                        crate::file_viewer::display_path(&source),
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
        copy_scoped_source_file(
            &source,
            &destination,
            &mut total_bytes,
            MAX_SCOPED_SOURCE_FILE_BYTES,
        )?;
        if !recurse {
            continue;
        }
        let content = match read_latex_capped(&source, MAX_LATEX_SIZE) {
            Ok((content, _)) => content,
            Err(_) => continue,
        };
        let current_dir = source.parent().unwrap_or(&project_root);
        for reference in latex_references(&content) {
            match resolve_latex_reference(&reference, current_dir, &project_root) {
                Some(
                    ResolvedLatexReference::Internal(path) | ResolvedLatexReference::External(path),
                ) => {
                    let mapped = match path.strip_prefix(&project_root) {
                        Ok(relative) => destination_root.join(relative),
                        Err(_) => {
                            external_staging_destination(&path, &project_root, destination_root)?
                        }
                    };
                    source_map.insert(
                        staged::Resource::for_extensions(reference.default_extensions),
                        destination
                            .parent()
                            .unwrap()
                            .strip_prefix(destination_root)
                            .unwrap(),
                        &reference.target,
                        mapped.strip_prefix(destination_root).unwrap().into(),
                    );
                    if let Some(alias) = &reference.alias {
                        // The bundle resolves \includegraphics names at the
                        // project root; when two files reuse a bare name the
                        // last staged wins, which matches tex_graphic_names.
                        source_map.insert(
                            staged::Resource::Graphic,
                            Path::new(""),
                            alias,
                            mapped.strip_prefix(destination_root).unwrap().into(),
                        );
                    }
                    if reference.recursive {
                        sources.push_back(path);
                    } else {
                        assets.push_back(path);
                    }
                }
                None => {}
            }
        }
    }
    source_map.save(destination_root)?;
    if !over_limit.is_empty() {
        let names = over_limit
            .iter()
            .take(MAX_LISTED_OMISSIONS)
            .map(|path| {
                path.strip_prefix(&project_root)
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
        skipped.push(format!(
            "Left out {} referenced files over the source limits of {MAX_SCOPED_SOURCE_FILES} files and {} MB, so the Review cannot see them: {names}{more}",
            over_limit.len(),
            MAX_SCOPED_SOURCE_TOTAL_BYTES / (1024 * 1024),
        ));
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

/// Written into the staged source root when referenced files were skipped.
pub(super) const STAGING_NOTES_FILE: &str = "_pipeline_staging_notes.txt";
/// Files named in the over-limit note; a thesis can leave out hundreds.
const MAX_LISTED_OMISSIONS: usize = 20;

/// Map a bounded external source file into the private staged view. The
/// `_external/up{N}/` prefix encodes which project-root ancestor the path is
/// relative to, so two distinct external files can never collide.
fn external_staging_destination(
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

/// `Path::parent` of a bare file name is `Some("")`, which canonicalizes to
/// "Failed to resolve : No such file or directory"; treat it as the cwd.
pub(super) fn parent_or_current_dir(selected: &Path) -> &Path {
    selected
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."))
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
                crate::file_viewer::display_path(&selected)
            ));
        }
        return Ok(ScopedSourceContext {
            source_path: Some(selected.clone()),
            read_root: Some(selected),
        });
    }

    let latex_main = if selected.is_dir() {
        find_main_tex(selected)
    } else if ext_eq(selected, "tex") {
        Some(selected.to_path_buf())
    } else {
        None
    };
    let destination_root = private_root.join("source");
    fs::create_dir_all(&destination_root).map_err(|error| {
        format!(
            "Failed to create private source root '{}': {error}",
            crate::file_viewer::display_path(&destination_root)
        )
    })?;
    if let Some(main_file) = latex_main {
        let project_root = if selected.is_dir() {
            selected
        } else {
            parent_or_current_dir(selected)
        };
        stage_latex_project(&main_file, project_root, &destination_root)?;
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

/// Record a quality note once. Repeated includes of the same blocked or
/// external file would otherwise flood the console with identical lines.
fn push_warning(warnings: &mut Vec<String>, message: impl Into<String>) {
    let message = message.into();
    if !warnings.iter().any(|existing| existing == &message) {
        warnings.push(message);
    }
}

/// Extract text from a .tex file, resolving \input{} and \include{} recursively.
pub(super) fn extract_latex(
    path: &Path,
    root_dir: &Path,
    warnings: &mut Vec<String>,
) -> Result<String, String> {
    let mut stack = Vec::new();
    let mut context = ExpandContext {
        captured: staged::open(root_dir),
        visits: 0,
    };
    let text = extract_latex_inner(path, root_dir, warnings, &mut stack, &mut context)?;
    Ok(crate::document_bundle::beamer::annotate(text, warnings))
}

/// Files one extraction may open through includes. A tree where each file
/// includes the next several times would otherwise read exponentially many
/// files while producing almost no text.
const MAX_INCLUDE_VISITS: usize = MAX_SCOPED_SOURCE_FILES * 8;

/// State shared by one `extract_latex` call: the capture map, read once, and
/// the count of included files opened so far.
struct ExpandContext {
    captured: staged::Captured,
    visits: usize,
}

static INCLUDE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(&format!(r"\\(?:input|include|subfile)\s*\{{([^}}]+)\}}|\\(?:import|subimport|inputfrom|includefrom)\s*\{{([^}}]+)\}}\s*\{{([^}}]+)\}}|{BARE_INPUT_PATTERN}"))
        .expect("LaTeX include regex is invalid")
});

fn extract_latex_inner(
    path: &Path,
    root_dir: &Path,
    warnings: &mut Vec<String>,
    stack: &mut Vec<PathBuf>,
    context: &mut ExpandContext,
) -> Result<String, String> {
    if stack.len() > 10 {
        push_warning(
            warnings,
            "LaTeX \\input{} nesting exceeds 10 levels. Output may be incomplete.".to_string(),
        );
        return Ok(String::new());
    }

    let (content, encoding_note) = read_latex_capped(path, MAX_LATEX_SIZE)?;
    if let Some(note) = encoding_note {
        push_warning(warnings, note);
    }
    // Track the chain of files currently being expanded so a circular
    // include is skipped precisely instead of recursing to the depth limit.
    let opened = path.canonicalize().ok();
    if let Some(opened) = &opened {
        stack.push(opened.clone());
    }
    let result = expand_latex_includes(&content, path, root_dir, warnings, stack, context);
    if opened.is_some() {
        stack.pop();
    }
    result
}

/// True when the byte offset falls inside a LaTeX comment (an unescaped `%`
/// earlier on the same line). Mirrors `latex_without_comments`' escape rule:
/// `%` starts a comment unless preceded by an odd run of backslashes.
fn inside_latex_comment(content: &str, offset: usize) -> bool {
    let line_start = content[..offset]
        .rfind('\n')
        .map_or(0, |position| position + 1);
    let mut slash_count = 0usize;
    for character in content[line_start..offset].chars() {
        if character == '%' && slash_count & 1 == 0 {
            return true;
        }
        if character == '\\' {
            slash_count += 1;
        } else {
            slash_count = 0;
        }
    }
    false
}

fn expand_latex_includes(
    content: &str,
    path: &Path,
    root_dir: &Path,
    warnings: &mut Vec<String>,
    stack: &mut Vec<PathBuf>,
    context: &mut ExpandContext,
) -> Result<String, String> {
    let parent = path.parent().unwrap_or(Path::new("."));
    let mut result = String::new();
    let mut last_end = 0;

    for cap in INCLUDE.captures_iter(content) {
        let full_match = cap.get(0).unwrap();
        // A commented-out \input{} is inert LaTeX: expanding it would splice
        // stale content mid-comment into the text every reviewer reads (or
        // emit a spurious file-not-found note). Leaving last_end untouched
        // keeps the commented line verbatim in the output.
        if inside_latex_comment(content, full_match.start()) {
            continue;
        }
        result.push_str(&content[last_end..full_match.start()]);
        last_end = full_match.end();
        if crate::cancellation::is_cancelled() {
            return Err("Pipeline cancelled".into());
        }

        // Named the way staging recorded it in the capture map.
        let include_name = if let Some(name) = cap.get(1).or(cap.get(4)) {
            tex_file_name(name.as_str())
        } else {
            format!(
                "{}/{}",
                tex_file_name(&cap[2]).trim_end_matches('/'),
                tex_file_name(&cap[3]).trim_start_matches('/')
            )
        };
        let include_name = include_name.as_str();
        let mut include_path = parent.join(include_name);
        if include_path.extension().is_none() {
            include_path.set_extension("tex");
        }

        // Includes inside the selected directory are always allowed. A target
        // outside it is read only when it is a nearby regular .tex file this
        // document explicitly references, which keeps traversal like
        // \input{../../../../etc/passwd} blocked while sibling-output layouts
        // (\input{../output/estimates/numbers.tex}) still resolve.
        let canonical = match context.captured.reference(
            staged::Resource::Source,
            root_dir,
            parent,
            include_name,
        ) {
            Some(captured) => captured,
            None => include_path.canonicalize().ok(),
        };
        let internal = canonical
            .as_ref()
            .is_some_and(|resolved| resolved.starts_with(root_dir) && resolved.is_file());
        let external = !internal
            && canonical.as_ref().is_some_and(|resolved| {
                ext_eq(resolved, "tex")
                    && resolved.is_file()
                    && within_external_read_bound(resolved, root_dir)
            });

        if let Some(resolved) = canonical.as_ref().filter(|_| internal || external) {
            if stack.iter().any(|open| open == resolved) {
                push_warning(
                    warnings,
                    format!("\\input{{{include_name}}} — circular include skipped."),
                );
                result.push_str(&content[full_match.start()..full_match.end()]);
            } else if context.visits >= MAX_INCLUDE_VISITS {
                push_warning(
                    warnings,
                    format!(
                        "LaTeX include expansion stopped after {MAX_INCLUDE_VISITS} included files; the remaining includes are left unexpanded."
                    ),
                );
                result.push_str(&content[full_match.start()..full_match.end()]);
            } else {
                context.visits += 1;
                if external {
                    push_warning(
                        warnings,
                        format!(
                            "\\input{{{include_name}}} — read from outside the selected directory ({}).",
                            crate::file_viewer::display_path(resolved)
                        ),
                    );
                }
                match extract_latex_inner(resolved, root_dir, warnings, stack, context) {
                    Ok(included) => result.push_str(&included),
                    Err(error) if crate::cancellation::is_pipeline_cancellation_error(&error) => {
                        return Err(error);
                    }
                    Err(error) => {
                        // Reviewers must know a referenced chapter is absent;
                        // the not-found and blocked paths already warn.
                        push_warning(
                            warnings,
                            format!(
                                "\\input{{{include_name}}} — could not be read ({error}); left unexpanded."
                            ),
                        );
                        result.push_str(&content[full_match.start()..full_match.end()]);
                    }
                }
            }
        } else {
            // Diagnose why the include failed
            if !include_path.exists() {
                push_warning(warnings, format!(
                    "\\input{{{include_name}}} — file not found. If this is a multi-file project, select the project folder instead of a single .tex file.",
                ));
            } else if canonical.is_some() {
                push_warning(warnings, format!(
                    "\\input{{{include_name}}} — resolves outside the selected directory (blocked). Only nearby .tex files explicitly referenced by the project are read from outside it; move this file into the project folder to include it.",
                ));
            }
            result.push_str(&content[full_match.start()..full_match.end()]);
        }

        if result.len() > MAX_LATEX_SIZE {
            return Err(format!(
                "LaTeX extraction exceeded {} byte limit — paper has too many includes",
                MAX_LATEX_SIZE
            ));
        }
    }

    result.push_str(&content[last_end..]);
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_bare_input_is_expanded_and_staged_like_a_braced_one() {
        let project = tempfile::tempdir().unwrap();
        fs::create_dir(project.path().join("tables")).unwrap();
        fs::write(
            project.path().join("main.tex"),
            "Start\n\\input tables/t1\nMiddle\n% \\input stale\n\\input missing.tex\n{\\input t2.tex}\n",
        )
        .unwrap();
        fs::write(project.path().join("tables/t1.tex"), "TABLE ONE\n").unwrap();
        fs::write(project.path().join("t2.tex"), "TABLE TWO\n").unwrap();
        fs::write(project.path().join("stale.tex"), "STALE\n").unwrap();

        let mut warnings = Vec::new();
        let root = project.path().canonicalize().unwrap();
        let text = extract_latex(&project.path().join("main.tex"), &root, &mut warnings).unwrap();
        assert!(text.contains("TABLE ONE"), "{text}");
        assert!(text.contains("TABLE TWO"), "{text}");
        assert!(!text.contains("STALE"), "{text}");
        assert!(
            warnings
                .iter()
                .any(|warning| warning.contains("missing.tex") && warning.contains("not found")),
            "{warnings:?}"
        );

        let staged = tempfile::tempdir().unwrap();
        stage_latex_project(&project.path().join("main.tex"), &root, staged.path()).unwrap();
        assert!(staged.path().join("tables/t1.tex").is_file());
        assert!(staged.path().join("t2.tex").is_file());
        assert!(!staged.path().join("stale.tex").exists());
    }

    #[test]
    fn a_quoted_include_is_expanded_from_the_captured_project() {
        let project = tempfile::tempdir().unwrap();
        fs::create_dir(project.path().join("chapters")).unwrap();
        fs::write(
            project.path().join("main.tex"),
            "\\documentclass{article}\n\\input{\"chapters/Chapter 1\"}\n",
        )
        .unwrap();
        fs::write(
            project.path().join("chapters/Chapter 1.tex"),
            "CHAPTER ONE TEXT\n",
        )
        .unwrap();
        let captured = tempfile::tempdir().unwrap();
        let root = project.path().canonicalize().unwrap();
        stage_latex_project(&root.join("main.tex"), &root, captured.path()).unwrap();
        let captured = captured.path().canonicalize().unwrap();
        let main = staged::main_file(&captured).unwrap().unwrap();
        let mut warnings = Vec::new();
        let text = extract_latex(&main, &captured, &mut warnings).unwrap();
        assert!(text.contains("CHAPTER ONE TEXT"), "{text}");
        assert!(
            !warnings.iter().any(|warning| warning.contains("not found")),
            "{warnings:?}"
        );
    }

    #[test]
    fn include_fan_out_stops_at_the_visit_budget() {
        let project = tempfile::tempdir().unwrap();
        for level in 0..10 {
            let include = format!("\\input{{f{}}}", level + 1);
            fs::write(
                project.path().join(format!("f{level}.tex")),
                include.repeat(4),
            )
            .unwrap();
        }
        fs::write(project.path().join("f10.tex"), "leaf").unwrap();
        let root = project.path().canonicalize().unwrap();
        let started = std::time::Instant::now();
        let mut warnings = Vec::new();
        let text = extract_latex(&root.join("f0.tex"), &root, &mut warnings).unwrap();
        assert!(started.elapsed() < std::time::Duration::from_secs(30));
        assert!(text.contains("leaf"));
        assert!(
            warnings
                .iter()
                .any(|warning| warning.contains("stopped after 4096 included files")),
            "{warnings:?}"
        );
    }
}
