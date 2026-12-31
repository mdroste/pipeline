//! Macros that stand for part of a file name, such as `\tabdir` in
//! `\input{\tabdir/main_results}`.
//!
//! Only definitions without arguments are read, and only staging replaces
//! them. Staging records each file under the name as written, so expansion and
//! the bundle find it through the capture map without knowing any macro.
//! A macro that takes the file name as an argument is not followed; the ones
//! that place figures are found here, so that the report can say so.

use super::{latex_without_comments, tex_file_name, TEX_GRAPHICS_PATTERN};
use crate::latex_text::braced;
use std::collections::{HashMap, HashSet};
use std::path::Path;

/// The start of a definition, through the name of the macro it defines.
const DEFINITION_PATTERN: &str = r"\\(?:(?:re)?newcommand|providecommand)\*?\s*(?:\{\s*\\([A-Za-z@]+)\s*\}|\\([A-Za-z@]+))|\\[egx]?def\s*\\([A-Za-z@]+)";

/// More definitions than a preamble holds. Names past it stay unresolved.
const MAX_DEFINITIONS: usize = 4_096;
/// A folder or a file name is shorter than this; a longer body is not one.
const MAX_BODY_BYTES: usize = 1_024;
/// A name after its macros are replaced, however they nest.
const MAX_NAME_BYTES: usize = 4_096;
/// Macros defined through other macros, such as `\figdir` as `\outdir/figures`.
const MAX_DEPTH: usize = 8;
/// A macro that places a figure with its caption is shorter than this.
const MAX_WRAPPER_BYTES: usize = 8 * 1_024;
/// Macros of that kind named in one report.
const MAX_WRAPPERS: usize = 16;

#[derive(Default)]
pub(super) struct Macros {
    /// None for a macro that cannot stand for one path: it takes arguments,
    /// its body is not plain text, or the project defines it in two ways.
    definitions: HashMap<String, Option<String>>,
}

impl Macros {
    /// Add the definitions in one source file.
    pub(super) fn read(&mut self, content: &str) {
        let visible = latex_without_comments(content);
        for (name, end) in definitions(&visible) {
            let body = plain_body(&visible[end..]);
            let full = self.definitions.len() >= MAX_DEFINITIONS;
            match self.definitions.get_mut(name.as_str()) {
                // `\renewcommand` in each chapter gives one name two meanings,
                // and which one a use had depends on where TeX was.
                Some(known) => {
                    if *known != body {
                        *known = None;
                    }
                }
                None if full => {}
                None => {
                    self.definitions.insert(name.as_str().to_string(), body);
                }
            }
        }
    }

    /// `authored` with its macros replaced, as a name to look up. None when a
    /// macro in it is unknown or cannot stand for a path, and when the result
    /// names a place by its full path: only files in or beside the project
    /// are read.
    pub(super) fn file_name(&self, authored: &str) -> Option<String> {
        // TeX skips the space that ends a macro's name.
        let uses = crate::regex_cache::regex(r"\\([A-Za-z@]+)\s*");
        let mut name = authored.to_string();
        for _ in 0..MAX_DEPTH {
            if !name.contains('\\') {
                break;
            }
            let mut replaced = String::new();
            let mut last = 0;
            for found in uses.captures_iter(&name) {
                let whole = found.get(0).unwrap();
                let body = self.definitions.get(&found[1])?.as_deref()?;
                replaced.push_str(&name[last..whole.start()]);
                replaced.push_str(body);
                last = whole.end();
                if replaced.len() > MAX_NAME_BYTES {
                    return None;
                }
            }
            if last == 0 {
                // A backslash that is not a macro's name, such as `\_`.
                return None;
            }
            replaced.push_str(&name[last..]);
            name = replaced;
        }
        let name = tex_file_name(&name);
        let usable = !name.is_empty()
            && name.len() <= MAX_NAME_BYTES
            && !name.contains(['\\', '#'])
            && !name.contains("://")
            && !names_a_root(&name);
        usable.then_some(name)
    }
}

/// Each macro `source` defines, with where its definition goes on.
fn definitions(source: &str) -> impl Iterator<Item = (regex::Match<'_>, usize)> {
    crate::regex_cache::regex(DEFINITION_PATTERN)
        .captures_iter(source)
        .filter_map(|head| {
            let name = head.get(1).or(head.get(2)).or(head.get(3))?;
            Some((name, head.get(0)?.end()))
        })
        .collect::<Vec<_>>()
        .into_iter()
}

/// The first `bytes` of `text`, or a little less where a character is cut.
fn up_to(text: &str, bytes: usize) -> &str {
    let mut end = text.len().min(bytes);
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    &text[..end]
}

/// Macros `text` defines and uses that place the figure named by their
/// argument, such as `\newcommand{\fig}[1]{\includegraphics{figures/#1}}`.
pub(super) fn figure_wrappers(text: &str) -> Vec<String> {
    let visible = latex_without_comments(text);
    let defined: Vec<_> = definitions(&visible).collect();
    let heads: HashSet<usize> = defined.iter().map(|(name, _)| name.start()).collect();
    let graphics = crate::regex_cache::regex(TEX_GRAPHICS_PATTERN);
    let mut wrappers = Vec::new();
    for (name, end) in defined {
        if wrappers.len() >= MAX_WRAPPERS || wrappers.iter().any(|known| known == name.as_str()) {
            continue;
        }
        // `[2][\textwidth]` after `\newcommand`, or `#1#2` after `\def`.
        let mut rest = up_to(&visible[end..], MAX_WRAPPER_BYTES).trim_start();
        rest = rest
            .trim_start_matches(|character: char| character == '#' || character.is_ascii_digit());
        while let Some((_, after)) = rest
            .strip_prefix('[')
            .and_then(|options| options.split_once(']'))
        {
            rest = after.trim_start();
        }
        let places_its_argument = braced(rest).is_some_and(|body| {
            graphics
                .captures_iter(body)
                .any(|graphic| graphic[1].contains('#'))
        });
        let command = format!("\\{}", name.as_str());
        let used = || {
            visible.match_indices(&command).any(|(at, _)| {
                let next = visible[at + command.len()..].chars().next();
                !heads.contains(&(at + 1))
                    && !next.is_some_and(|next| next.is_ascii_alphabetic() || next == '@')
            })
        };
        if places_its_argument && used() {
            wrappers.push(name.as_str().to_string());
        }
    }
    wrappers
}

/// The text a definition gives its macro, when what follows the macro's name
/// is one braced group of plain text. `[1]` or `#1` there means it takes
/// arguments.
fn plain_body(rest: &str) -> Option<String> {
    let rest = rest.trim_start();
    if !rest.starts_with('{') {
        return None;
    }
    let body = braced(up_to(rest, MAX_BODY_BYTES + 2))?.trim();
    (!body.contains(['{', '}', '#', '\n'])).then(|| body.to_string())
}

/// `/Users/me/tables`, `~/tables` or `C:/tables`.
fn names_a_root(name: &str) -> bool {
    let bytes = name.as_bytes();
    Path::new(name).is_absolute()
        || name.starts_with(['/', '~'])
        || (bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':')
}

#[cfg(test)]
mod tests;
