//! LaTeX source as text: its comments, file names, figures and tables. Which
//! files a document is made of belongs to `pipeline::extract`.

use crate::models::ExhibitKind;
use regex::Regex;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

/// `\includegraphics` in every form TeX accepts, including a base name in its
/// own braces, `{{fig_beta0.5}.pdf}`. Staging and the bundle must agree, or a
/// figure is copied but never attached to its node.
pub(crate) const TEX_GRAPHICS_PATTERN: &str =
    r"\\includegraphics\*?(?:\s*(?:<[^>]*>|\[[^\]]*\]))*\s*\{(\{[^{}]*\}[^{}]*|[^}]+)\}";

/// An include or graphics target as TeX reads it. pdflatex and xelatex accept
/// `\input{"chapters/Chapter 1"}`, and the quotes are not part of the name.
/// Braces around a figure's base name hide its dots from graphicx and are not
/// part of the name either. Staging, expansion and the bundle all key the
/// capture map with this.
pub(crate) fn tex_file_name(raw: &str) -> String {
    let name = raw.trim().replace('"', "");
    if let Some((base, rest)) = name
        .strip_prefix('{')
        .and_then(|inner| inner.split_once('}'))
    {
        return format!("{}{rest}", base.trim());
    }
    name
}

/// `path` with `.extension` after the whole of its name. TeX adds a default
/// extension this way, so `results_v1.2` is `results_v1.2.tex`, where
/// `Path::set_extension` would replace the `.2`.
pub(crate) fn with_appended_extension(path: &Path, extension: &str) -> PathBuf {
    let mut whole = path.as_os_str().to_os_string();
    whole.push(".");
    whole.push(extension);
    whole.into()
}

/// The files an `\includegraphics` name can stand for, in the order to look.
/// graphicx adds its extensions after a name whose suffix it does not know,
/// so `fig_3.1` is `fig_3.1.pdf`. A name that already ends in one of
/// `extensions` is only itself, because staging counts every lookup.
pub(crate) fn graphic_file_names(name: &Path, extensions: &[&str]) -> Vec<PathBuf> {
    let suffix = name.extension();
    let mut names = Vec::new();
    if suffix.is_some() {
        names.push(name.to_path_buf());
    }
    if !suffix.is_some_and(|suffix| {
        extensions
            .iter()
            .any(|known| suffix.eq_ignore_ascii_case(known))
    }) {
        let whole = |extension: &&str| with_appended_extension(name, extension);
        names.extend(extensions.iter().map(whole));
    }
    names
}

/// True when the byte offset falls inside a LaTeX comment (an unescaped `%`
/// earlier on the same line). Mirrors `latex_without_comments`' escape rule:
/// `%` starts a comment unless preceded by an odd run of backslashes.
pub(crate) fn inside_latex_comment(content: &str, offset: usize) -> bool {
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

/// The part of an included file TeX reads: through the line that holds
/// `\endinput`. Only a line with nothing else on it counts, and only outside
/// an open `\if`, where TeX may pass over it: reading too much of a file is
/// better than leaving out part of the paper.
pub(crate) fn until_endinput(content: &str) -> &str {
    if !content.contains("\\endinput") {
        return content;
    }
    let conditionals = crate::regex_cache::regex(r"\\(if[A-Za-z@]*|fi)\b");
    let mut open = 0usize;
    let mut end = 0;
    for line in content.split_inclusive('\n') {
        end += line.len();
        let code = latex_without_comments(line);
        if open == 0 && code.trim() == "\\endinput" {
            return &content[..end];
        }
        for command in conditionals.captures_iter(&code) {
            match &command[1] {
                "fi" => open = open.saturating_sub(1),
                // An arrow in a formula, and a test that takes its two
                // branches as arguments. Neither has a `\fi`.
                "iff" | "ifthenelse" => {}
                _ => open += 1,
            }
        }
    }
    content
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

/// A figure or table. Sources and the document overview that reviews are
/// planned from both read them here.
pub(crate) struct LatexFloat<'a> {
    pub kind: ExhibitKind,
    /// TeX numbers floats in order, so the number is known until the source
    /// starts an appendix or changes the numbering itself.
    pub number: Option<usize>,
    pub appendix: bool,
    /// The caption as written. Empty without one.
    pub caption: String,
    /// What stands between its `\begin` and `\end`.
    pub body: &'a str,
    /// Byte offset of the body in the source supplied to latex_floats.
    pub body_start: usize,
}

static FLOAT: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"\\begin\{(?:sideways|wrap)?(figure|table|longtable)\*?\}|\\(appendix)\b|\\begin\{(appendices)\}|(\\(?:counterwithin|numberwithin|setcounter)\*?\s*\{(?:figure|table)\}|\\thefigure|\\thetable)")
        .unwrap()
});
static CAPTION: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\\caption(\*?)").unwrap());
static PANEL: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?s)\\begin\{sub(?:figure|table)\}.*?\\end\{sub(?:figure|table)\}").unwrap()
});

/// The floats of `source`, which is without its comments, in order.
pub(crate) fn latex_floats(source: &str) -> Vec<LatexFloat<'_>> {
    let mut found = Vec::new();
    let (mut figures, mut tables) = (0usize, 0usize);
    let (mut numbered, mut appendix) = (true, false);
    let mut from = 0;
    while let Some(opening) = FLOAT.captures_at(source, from) {
        let whole = opening.get(0).expect("a match has a whole");
        from = whole.end();
        let Some(environment) = opening.get(1) else {
            numbered = false;
            appendix |= opening.get(2).or(opening.get(3)).is_some();
            continue;
        };
        let name = whole.as_str().trim_start_matches("\\begin");
        let Some(length) = source[from..].find(&format!("\\end{name}")) else {
            continue;
        };
        let body = &source[from..from + length];
        from += length;
        let (kind, count) = if environment.as_str() == "figure" {
            (ExhibitKind::Figure, &mut figures)
        } else {
            (ExhibitKind::Table, &mut tables)
        };
        // A subfigure's caption letters a panel; it takes no number.
        let outer = PANEL.replace_all(body, "");
        let captions: Vec<(bool, &str)> = CAPTION
            .captures_iter(&outer)
            .filter_map(|caption| {
                let text = braced(&outer[caption.get(0)?.end()..])?;
                Some((caption[1].is_empty(), text))
            })
            .collect();
        let first = *count + 1;
        *count += captions.iter().filter(|(counted, _)| *counted).count();
        let counted = captions.first().is_some_and(|(counted, _)| *counted);
        found.push(LatexFloat {
            kind,
            number: (numbered && counted).then_some(first),
            appendix,
            caption: captions
                .first()
                .map_or_else(String::new, |(_, text)| text.trim().to_string()),
            body,
            body_start: from - length,
        });
    }
    found
}

/// The braced argument `text` starts with, after an optional bracketed one.
pub(crate) fn braced(text: &str) -> Option<&str> {
    let mut text = text.trim_start();
    if text.starts_with('[') {
        text = text[text.find(']')? + 1..].trim_start();
    }
    if !text.starts_with('{') {
        return None;
    }
    let mut depth = 0usize;
    let mut escaped = false;
    for (index, character) in text.char_indices() {
        match character {
            _ if escaped => escaped = false,
            '\\' => escaped = true,
            '{' => depth += 1,
            '}' => {
                depth -= 1;
                if depth == 0 {
                    return Some(&text[1..index]);
                }
            }
            _ => {}
        }
    }
    None
}
