//! Path expressions in R, Python, Julia and MATLAB, read without running them.
//!
//! A path is turned into a template: its literal parts as written, and a
//! wildcard wherever a value is only known at run time. `file.path(out,
//! "t2.tex")` with `out` unknown becomes `<wild>/t2.tex`, which still names
//! the file.

use std::collections::HashMap;

/// Stands for text that is not known until the code runs.
pub(super) const WILD: char = '\u{1}';

/// Variables that hold a path, by name, as templates.
pub(super) type Vars = HashMap<String, String>;

/// Where a template's variables are looked up.
pub(super) trait Scope {
    fn value(&self, name: &str) -> Option<&String>;
}

impl Scope for Vars {
    fn value(&self, name: &str) -> Option<&String> {
        self.get(name)
    }
}

/// A file's own variables, then those every file can see. Looking through
/// both spares copying the shared table, which holds the whole project's.
pub(super) struct Layered<'a>(pub &'a Vars, pub &'a Vars);

impl Scope for Layered<'_> {
    fn value(&self, name: &str) -> Option<&String> {
        self.0.get(name).or_else(|| self.1.get(name))
    }
}

/// The text with comments replaced by spaces, keeping every offset. `marker`
/// starts a comment outside a string.
pub(super) fn without_comments(text: &str, marker: u8) -> String {
    let mut out = Vec::with_capacity(text.len());
    let mut quote: Option<u8> = None;
    let mut comment = false;
    let mut escaped = false;
    for &byte in text.as_bytes() {
        if byte == b'\n' {
            // An unclosed quote is an apostrophe or a transpose, not a string
            // that runs on.
            (quote, comment, escaped) = (None, false, false);
            out.push(byte);
            continue;
        }
        if comment {
            out.push(b' ');
            continue;
        }
        match quote {
            Some(open) => {
                if byte == open && !escaped {
                    quote = None;
                }
                escaped = byte == b'\\' && !escaped;
            }
            None if byte == marker => {
                comment = true;
                out.push(b' ');
                continue;
            }
            None if byte == b'"' || byte == b'\'' => quote = Some(byte),
            None => {}
        }
        out.push(byte);
    }
    String::from_utf8(out).unwrap_or_else(|_| text.to_owned())
}

/// The offset just past the group that opens at `open`, counting nested
/// brackets and skipping strings. `None` when it never closes.
pub(super) fn closing(text: &str, open: usize) -> Option<usize> {
    let bytes = text.as_bytes();
    let mut depth = 0usize;
    let mut quote: Option<u8> = None;
    let mut at = open;
    // A call's arguments rarely run past a screenful.
    let limit = (open + 6_000).min(bytes.len());
    while at < limit {
        let byte = bytes[at];
        match quote {
            Some(open_quote) => {
                if byte == b'\\' {
                    at += 1;
                } else if byte == open_quote {
                    quote = None;
                }
            }
            None => match byte {
                b'"' | b'\'' => quote = Some(byte),
                b'(' | b'[' | b'{' => depth += 1,
                b')' | b']' | b'}' => {
                    depth = depth.saturating_sub(1);
                    if depth == 0 {
                        return Some(at + 1);
                    }
                }
                _ => {}
            },
        }
        at += 1;
    }
    None
}

/// What a method is called on, with where it starts: `out / "t2.tex"` in
/// brackets, `Path("t2.tex")` or `path`. `name` is the method's name at
/// `at`, with any plain names before it, as in `path.write_text`.
pub(super) fn receiver<'a>(text: &'a str, at: usize, name: &'a str) -> Option<(usize, &'a str)> {
    if let Some((before, _)) = name.rsplit_once('.') {
        return Some((at, before));
    }
    let bytes = text.as_bytes();
    let end = at.checked_sub(1).filter(|dot| bytes[*dot] == b'.')?;
    let mut from = end;
    // A path is rarely longer than this.
    let limit = end.saturating_sub(1_000);
    let mut depth = 0usize;
    let mut quote: Option<u8> = None;
    while from > limit {
        let byte = bytes[from - 1];
        match (quote, byte) {
            (Some(open), _) => {
                if byte == open {
                    quote = None;
                }
            }
            (None, b'"' | b'\'') if depth > 0 => quote = Some(byte),
            (None, b')' | b']') => depth += 1,
            (None, b'(' | b'[') if depth > 0 => depth -= 1,
            (None, _) if depth > 0 => {}
            (None, _) if byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'.') => {}
            _ => break,
        }
        from -= 1;
    }
    (depth == 0 && quote.is_none() && from < end).then(|| (from, &text[from..end]))
}

/// Split at each `separator` that is outside strings and brackets.
pub(super) fn split_top(text: &str, separator: u8) -> Vec<&str> {
    let bytes = text.as_bytes();
    let mut parts = Vec::new();
    let mut depth = 0usize;
    let mut quote: Option<u8> = None;
    let mut start = 0;
    let mut at = 0;
    while at < bytes.len() {
        let byte = bytes[at];
        match quote {
            Some(open) => {
                if byte == b'\\' {
                    at += 1;
                } else if byte == open {
                    quote = None;
                }
            }
            None => match byte {
                b'"' | b'\'' => quote = Some(byte),
                b'(' | b'[' | b'{' => depth += 1,
                b')' | b']' | b'}' => depth = depth.saturating_sub(1),
                _ if byte == separator && depth == 0 => {
                    parts.push(&text[start..at]);
                    start = at + 1;
                }
                _ => {}
            },
        }
        at += 1;
    }
    parts.push(&text[start.min(text.len())..]);
    parts
}

/// A call's arguments: the text between its brackets, split at commas.
/// `open` is the offset of the opening bracket.
pub(super) fn arguments(text: &str, open: usize) -> Option<(Vec<&str>, usize)> {
    let end = closing(text, open)?;
    Some((split_top(&text[open + 1..end - 1], b','), end))
}

/// A named argument's name and value, as in `file = "x.csv"`.
fn named(argument: &str) -> Option<(&str, &str)> {
    let parts = split_top(argument, b'=');
    let name = parts.first()?.trim();
    // `==` and `<=` are comparisons, and `x = y = z` is not an argument.
    if parts.len() != 2
        || name.is_empty()
        || !name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'.')
    {
        return None;
    }
    Some((name, parts[1].trim()))
}

/// The inside of a string literal that is the whole of `text`, with any
/// Python prefix such as `f` or `r` removed.
fn literal(text: &str) -> Option<&str> {
    let unprefixed = text.trim_start_matches(['f', 'r', 'b', 'u', 'F', 'R']);
    // A prefix is at most two letters; more is an identifier.
    if text.len() - unprefixed.len() > 2 {
        return None;
    }
    let quote = *unprefixed.as_bytes().first()?;
    if (quote != b'"' && quote != b'\'') || unprefixed.len() < 2 {
        return None;
    }
    let inside = &unprefixed[1..];
    let end = {
        let bytes = inside.as_bytes();
        let mut at = 0;
        loop {
            match bytes.get(at)? {
                b'\\' => at += 2,
                byte if *byte == quote => break at,
                _ => at += 1,
            }
        }
    };
    // Anything after the close means this is more than one literal.
    (end + 1 == inside.len()).then(|| &inside[..end])
}

/// A literal's text as a template: `{name}` and `%s` are run-time values.
fn filled(literal: &str, vars: &dyn Scope) -> String {
    let mut out = String::with_capacity(literal.len());
    let mut rest = literal;
    while let Some(at) = rest.find(['{', '%']) {
        out.push_str(&rest[..at]);
        let tail = &rest[at..];
        if let Some(inner) = tail.strip_prefix('{') {
            match inner.find('}') {
                Some(end) => {
                    let name = inner[..end].trim();
                    match lookup(name, vars) {
                        Some(value) => out.push_str(value),
                        None => out.push(WILD),
                    }
                    rest = &inner[end + 1..];
                }
                None => {
                    out.push('{');
                    rest = inner;
                }
            }
            continue;
        }
        // `%s`, `%d`, `%03d`, `%i`, `%.2f`.
        let spec = tail[1..]
            .find(|c: char| !(c.is_ascii_digit() || c == '.'))
            .map(|i| i + 1);
        match spec {
            Some(end) if matches!(tail.as_bytes()[end], b's' | b'd' | b'i' | b'f' | b'g') => {
                out.push(WILD);
                rest = &tail[end + 1..];
            }
            _ => {
                out.push('%');
                rest = &tail[1..];
            }
        }
    }
    out.push_str(rest);
    out.replace('\\', "/")
}

fn identifier(text: &str) -> bool {
    !text.is_empty()
        && !text.as_bytes()[0].is_ascii_digit()
        && text
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'.' | b'$' | b'@'))
}

/// A variable's template, by its whole name or by the part after `self.`,
/// `cfg$` and the like.
fn lookup<'a>(name: &str, vars: &'a dyn Scope) -> Option<&'a String> {
    vars.value(name).or_else(|| {
        let last = name.rsplit(['.', '$', '@']).next()?;
        (last.len() < name.len())
            .then(|| vars.value(last))
            .flatten()
    })
}

/// Join templates as path parts, leaving out empty ones.
fn joined(parts: impl Iterator<Item = String>) -> String {
    let parts: Vec<String> = parts
        .map(|part| part.trim_matches('/').to_owned())
        .filter(|part| !part.is_empty())
        .collect();
    parts.join("/")
}

/// `expression` as a path template, or `None` when it is not a path this
/// reading understands.
pub(super) fn template(expression: &str, vars: &dyn Scope) -> Option<String> {
    template_at(expression, vars, 0)
}

fn template_at(expression: &str, vars: &dyn Scope, depth: usize) -> Option<String> {
    let expression = expression.trim();
    if expression.is_empty() || depth > 6 {
        return None;
    }
    let part = |text: &str| template_at(text, vars, depth + 1).unwrap_or_else(|| WILD.to_string());
    // Concatenation: `a + "/x.pdf"` in Python, `a * "/x.pdf"` in Julia.
    for operator in *b"+*" {
        let parts = split_top(expression, operator);
        if parts.len() > 1 {
            return Some(parts.iter().map(|text| part(text)).collect());
        }
    }
    // `out_dir / "tables" / "t2.tex"` with pathlib.
    let parts = split_top(expression, b'/');
    if parts.len() > 1 {
        return Some(joined(parts.iter().map(|text| part(text))));
    }
    if let Some(inside) = literal(expression) {
        return Some(filled(inside, vars));
    }
    if expression.starts_with('(') && closing(expression, 0) == Some(expression.len()) {
        return template_at(&expression[1..expression.len() - 1], vars, depth + 1);
    }
    if identifier(expression) {
        return lookup(expression, vars).cloned();
    }
    // A call: `file.path(out, "t2.tex")`, `Path("out").resolve()`.
    let open = expression.find('(')?;
    let name = expression[..open].trim();
    if !identifier(&name.replace("::", ".")) {
        return None;
    }
    let (arguments, end) = arguments(expression, open)?;
    // Method calls after it, such as `.resolve()`, keep the path, but for
    // those that name another file.
    let after = expression[end..].trim();
    if !after.is_empty() && !after.starts_with('.')
        || after.contains(".with_")
        || after.contains(".joinpath")
    {
        return None;
    }
    let name = name.replace("::", ".");
    let last = name.rsplit('.').next().unwrap_or(&name);
    let positional: Vec<&str> = arguments
        .iter()
        .map(|argument| argument.trim())
        .filter(|argument| !argument.is_empty() && named(argument).is_none())
        .collect();
    // `folder.joinpath("t2.tex")` in Python; Julia's `joinpath` has no folder.
    if let Some(folder) = name.strip_suffix(".joinpath") {
        let parts = std::iter::once(folder).chain(positional.iter().copied());
        return Some(joined(parts.map(part)));
    }
    if name.ends_with("file.path")
        || name.ends_with("path.join")
        || matches!(
            last,
            "joinpath" | "fullfile" | "here" | "Path" | "PurePath" | "path" | "path_join"
        )
    {
        return Some(joined(positional.iter().map(|text| part(text))));
    }
    if matches!(last, "paste0" | "str_c" | "string" | "strcat") {
        return Some(positional.iter().map(|text| part(text)).collect());
    }
    if last == "paste" {
        let separator = arguments
            .iter()
            .filter_map(|argument| named(argument))
            .find(|(name, _)| *name == "sep")
            .and_then(|(_, value)| literal(value));
        let separator = match separator {
            Some(separator) => separator.to_owned(),
            // `paste` puts a space between its parts unless told otherwise.
            None => " ".to_owned(),
        };
        return Some(
            positional
                .iter()
                .map(|text| part(text))
                .collect::<Vec<_>>()
                .join(&separator),
        );
    }
    if matches!(
        last,
        "glue"
            | "sprintf"
            | "format"
            | "str"
            | "normalizePath"
            | "abspath"
            | "expanduser"
            | "path.expand"
            | "character"
            | "resolve"
            | "normpath"
            | "realpath"
    ) {
        return positional.first().map(|text| part(text));
    }
    None
}

/// Whether a template ends in a file name with an extension.
pub(super) fn names_a_file(template: &str) -> bool {
    let name = template.rsplit('/').next().unwrap_or(template);
    match name.rsplit_once('.') {
        Some((stem, extension)) => {
            (1..=7).contains(&extension.len())
                && extension.bytes().all(|b| b.is_ascii_alphanumeric())
                // A wildcard alone is no name, whatever its extension: a
                // looped `v'.pdf would otherwise stand for every PDF.
                && stem.chars().any(|c| c != WILD && c != '.')
        }
        None => false,
    }
}

/// The path a call is given. A named argument such as `file =` wins; else the
/// first argument that names a file, unless `named_only`.
pub(super) fn path_argument(
    arguments: &[&str],
    vars: &dyn Scope,
    named_only: bool,
) -> Option<String> {
    const NAMES: &[&str] = &[
        "file",
        "filename",
        "file_name",
        "path",
        "out",
        "output",
        "con",
        "sink",
        "buf",
        "fname",
        "path_or_buf",
        "filepath",
        "filepath_or_buffer",
        "excel_writer",
        "io",
        "dsn",
    ];
    for argument in arguments {
        if let Some((name, value)) = named(argument) {
            if NAMES.contains(&name) {
                if let Some(found) = template(value, vars).filter(|found| names_a_file(found)) {
                    return Some(found);
                }
            }
        }
    }
    if named_only {
        return None;
    }
    arguments
        .iter()
        .filter(|argument| named(argument).is_none())
        .find_map(|argument| template(argument, vars).filter(|found| names_a_file(found)))
}
