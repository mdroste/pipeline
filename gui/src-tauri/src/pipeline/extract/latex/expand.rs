//! Reads a LaTeX paper as one text, with its included files in place.

use super::super::core::read_latex_with_limit;
use super::macros::figure_wrappers;
use super::references::BARE_INPUT_PATTERN;
use super::{ext_eq, staged, tex_file_name, MAX_LATEX_SIZE, MAX_SCOPED_SOURCE_FILES};
use crate::latex_text::{inside_latex_comment, until_endinput, with_appended_extension};
use crate::pipeline::extract::latex::references::within_external_read_bound;
use regex::Regex;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

/// Record a quality note once. Repeated includes of the same blocked or
/// external file would otherwise flood the console with identical lines.
pub(super) fn push_warning(warnings: &mut Vec<String>, message: impl Into<String>) {
    let message = message.into();
    if !warnings.iter().any(|existing| existing == &message) {
        warnings.push(message);
    }
}

/// Extract text from a .tex file, resolving \input{} and \include{} recursively.
pub(in crate::pipeline::extract) fn extract_latex(
    path: &Path,
    root_dir: &Path,
    warnings: &mut Vec<String>,
) -> Result<String, String> {
    let mut stack = Vec::new();
    let mut context = ExpandContext {
        captured: staged::open(root_dir),
        visits: 0,
        output: String::new(),
    };
    extract_latex_inner(path, root_dir, warnings, &mut stack, &mut context, None)?;
    for name in figure_wrappers(&context.output) {
        push_warning(
            warnings,
            format!("The images placed with \\{name} were left out: it is a macro that takes the file name as an argument, and Pipeline does not follow such macros."),
        );
    }
    crate::document_bundle::beamer::annotate(context.output, warnings, MAX_LATEX_SIZE)
        .ok_or_else(too_large)
}

/// Files one extraction may open through includes. A tree where each file
/// includes the next several times would otherwise read exponentially many
/// files while producing almost no text.
pub(super) const MAX_INCLUDE_VISITS: usize = MAX_SCOPED_SOURCE_FILES * 8;

/// State shared by one `extract_latex` call: the capture map, read once, and
/// the count of included files opened so far.
struct ExpandContext {
    captured: staged::Captured,
    visits: usize,
    output: String,
}

fn too_large() -> String {
    format!("LaTeX extraction exceeded the {MAX_LATEX_SIZE} byte limit")
}

impl ExpandContext {
    /// All levels append into this one buffer. Reserve only after the
    /// cumulative size check, including for a file's last literal segment.
    fn append(&mut self, text: &str) -> Result<(), String> {
        if text.len() > MAX_LATEX_SIZE - self.output.len() {
            return Err(too_large());
        }
        self.output.push_str(text);
        Ok(())
    }
}

pub(super) static INCLUDE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(&format!(r"\\(?:input|include|subfile)\s*\{{([^}}]+)\}}|\\(?:import|subimport|inputfrom|includefrom)\s*\{{([^}}]+)\}}\s*\{{([^}}]+)\}}|{BARE_INPUT_PATTERN}"))
        .expect("LaTeX include regex is invalid")
});

pub(super) fn include_name(cap: &regex::Captures<'_>) -> String {
    if let Some(name) = cap.get(1).or(cap.get(4)) {
        tex_file_name(name.as_str())
    } else {
        format!(
            "{}/{}",
            tex_file_name(&cap[2]).trim_end_matches('/'),
            tex_file_name(&cap[3]).trim_start_matches('/')
        )
    }
}

fn extract_latex_inner(
    path: &Path,
    root_dir: &Path,
    warnings: &mut Vec<String>,
    stack: &mut Vec<PathBuf>,
    context: &mut ExpandContext,
    include: Option<(&str, &str)>,
) -> Result<(), String> {
    if stack.len() > 10 {
        push_warning(
            warnings,
            "LaTeX \\input{} nesting exceeds 10 levels. Output may be incomplete.".to_string(),
        );
        return Ok(());
    }

    let (content, encoding_note) = match read_latex_with_limit(path, MAX_LATEX_SIZE) {
        Ok(Some(read)) => read,
        Ok(None) => return Err(too_large()),
        Err(error) => {
            let Some((name, command)) = include else {
                return Err(error);
            };
            if crate::cancellation::is_pipeline_cancellation_error(&error) {
                return Err(error);
            }
            push_warning(
                warnings,
                format!("\\input{{{name}}} — could not be read ({error}); left unexpanded."),
            );
            return context.append(command);
        }
    };
    if let Some(note) = encoding_note {
        push_warning(warnings, note);
    }
    // TeX stops reading an included file at `\endinput`. Staging stops there
    // too, so both count the same figures.
    let content = if include.is_some() {
        until_endinput(&content)
    } else {
        content.as_str()
    };
    // Track the chain of files currently being expanded so a circular
    // include is skipped precisely instead of recursing to the depth limit.
    let opened = path.canonicalize().ok();
    if let Some(opened) = &opened {
        stack.push(opened.clone());
    }
    let result = expand_latex_includes(content, path, root_dir, warnings, stack, context);
    if opened.is_some() {
        stack.pop();
    }
    result?;
    // A comment on a file's last line ends with the file. Without a line
    // break, what follows the include would join that comment here, and a
    // figure there would be counted by staging and missed by the bundle.
    if include.is_some() && !content.ends_with('\n') && inside_latex_comment(content, content.len())
    {
        context.append("\n")?;
    }
    Ok(())
}

/// Where an uncaptured source reads `name` under `base`: the file as named,
/// or with `.tex` after the whole name, as TeX adds it.
fn include_file(base: &Path, name: &str) -> PathBuf {
    let exact = base.join(name);
    if ext_eq(&exact, "tex") || (exact.extension().is_some() && exact.is_file()) {
        return exact;
    }
    with_appended_extension(&exact, "tex")
}

fn expand_latex_includes(
    content: &str,
    path: &Path,
    root_dir: &Path,
    warnings: &mut Vec<String>,
    stack: &mut Vec<PathBuf>,
    context: &mut ExpandContext,
) -> Result<(), String> {
    let parent = path.parent().unwrap_or(Path::new("."));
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
        context.append(&content[last_end..full_match.start()])?;
        last_end = full_match.end();
        if crate::cancellation::is_cancelled() {
            return Err("Pipeline cancelled".into());
        }

        // Named the way staging recorded it in the capture map.
        let include_name = include_name(&cap);
        let include_name = include_name.as_str();
        // Uncaptured sources follow TeX: `\input` names come from the project
        // root first. Captured ones follow the map staging recorded.
        let mut include_path = include_file(parent, include_name);
        if cap.get(1).or(cap.get(4)).is_some() {
            let from_root = include_file(root_dir, include_name);
            if from_root.is_file() {
                include_path = from_root;
            }
        }
        // A macro, or a macro's argument, is never a path on disk. Staging
        // resolves the macros it can and records them under the name as
        // written, so only the map can answer for such a name.
        let symbolic = include_name.contains(['\\', '#']);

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
            None if symbolic => None,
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
                context.append(full_match.as_str())?;
            } else if context.visits >= MAX_INCLUDE_VISITS {
                push_warning(
                    warnings,
                    format!(
                        "LaTeX include expansion stopped after {MAX_INCLUDE_VISITS} included files; the remaining includes are left unexpanded."
                    ),
                );
                context.append(full_match.as_str())?;
            } else {
                context.visits += 1;
                if external {
                    push_warning(
                        warnings,
                        format!(
                            "\\input{{{include_name}}} — read from outside the selected directory ({}).",
                            crate::external_path::display_path(resolved)
                        ),
                    );
                }
                extract_latex_inner(
                    resolved,
                    root_dir,
                    warnings,
                    stack,
                    context,
                    Some((include_name, full_match.as_str())),
                )?;
            }
        } else {
            // Diagnose why the include failed
            if include_name.contains('#') {
                push_warning(warnings, format!(
                    "\\input{{{include_name}}} — this name is part of a macro that takes an argument. Pipeline does not follow such macros, so any file it brings in was left out.",
                ));
            } else if symbolic {
                push_warning(warnings, format!(
                    "\\input{{{include_name}}} — the file name uses a macro that Pipeline could not resolve to a file in the project, so the file was left out.",
                ));
            } else if !include_path.exists() {
                // A captured project already holds every file the paper
                // names that could be found, whatever was selected.
                let advice = if matches!(context.captured, staged::Captured::Live) {
                    " If this is a multi-file project, select the project folder instead of a single .tex file."
                } else {
                    ""
                };
                push_warning(
                    warnings,
                    format!("\\input{{{include_name}}} — file not found.{advice}"),
                );
            } else if canonical.is_some() {
                push_warning(warnings, format!(
                    "\\input{{{include_name}}} — resolves outside the selected directory (blocked). Only nearby .tex files explicitly referenced by the project are read from outside it; move this file into the project folder to include it.",
                ));
            }
            context.append(full_match.as_str())?;
        }
    }

    context.append(&content[last_end..])
}
