//! Reads a LaTeX paper as one text, with its included files in place.

use super::references::BARE_INPUT_PATTERN;
use super::{
    ext_eq, read_latex_capped, staged, tex_file_name, MAX_LATEX_SIZE, MAX_SCOPED_SOURCE_FILES,
};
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
        let with_extension = |base: &Path| {
            let mut path = base.join(include_name);
            if path.extension().is_none() {
                path.set_extension("tex");
            }
            path
        };
        // Uncaptured sources follow TeX: `\input` names come from the project
        // root first. Captured ones follow the map staging recorded.
        let mut include_path = with_extension(parent);
        if cap.get(1).or(cap.get(4)).is_some() {
            let from_root = with_extension(root_dir);
            if from_root.is_file() {
                include_path = from_root;
            }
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
                            crate::external_path::display_path(resolved)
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
