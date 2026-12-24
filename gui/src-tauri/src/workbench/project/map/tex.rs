//! Small readers for LaTeX source. None of them expands macros; they read what
//! is written.

use regex::Regex;
use std::sync::OnceLock;

/// Compile a pattern once. Patterns are literals in this module tree, so a bad
/// one is a programming error found by the first test that reaches it.
pub(super) fn regex(cell: &'static OnceLock<Regex>, pattern: &str) -> &'static Regex {
    cell.get_or_init(|| Regex::new(pattern).expect("map pattern"))
}

/// The text with every comment replaced by spaces. Its length and line breaks
/// are unchanged, so a byte offset means the same in both.
pub(in crate::workbench::project) fn without_comments(text: &str) -> String {
    let mut out = Vec::with_capacity(text.len());
    let mut in_comment = false;
    let mut escaped = false;
    for &byte in text.as_bytes() {
        if byte == b'\n' {
            in_comment = false;
            escaped = false;
            out.push(byte);
            continue;
        }
        if in_comment {
            out.push(b' ');
            continue;
        }
        if byte == b'%' && !escaped {
            in_comment = true;
            out.push(b' ');
            continue;
        }
        escaped = byte == b'\\' && !escaped;
        out.push(byte);
    }
    // Only whole comment bytes were replaced, and a comment runs to the end of
    // its line, so no multi-byte character was split.
    String::from_utf8(out).unwrap_or_else(|_| text.to_owned())
}

/// Environments whose content LaTeX prints as typed.
const TYPED: &[&str] = &[
    "verbatim",
    "verbatim*",
    "Verbatim",
    "lstlisting",
    "minted",
    "filecontents",
    "filecontents*",
];

/// The text without what LaTeX never typesets as source: `comment`
/// environments, `\iffalse ... \fi`, and the content of `verbatim` and the
/// like. Every byte left out becomes a space, so offsets and line breaks are
/// unchanged. `text` has no comments in it.
pub(in crate::workbench::project) fn without_inactive(text: String) -> String {
    let marks = [
        "\\iffalse",
        "\\verb",
        "{comment}",
        "{verbatim",
        "{Verbatim}",
        "{lstlisting}",
        "{minted}",
        "{filecontents",
    ];
    if !marks.iter().any(|mark| text.contains(mark)) {
        return text;
    }
    let mut hidden: Vec<(usize, usize)> = Vec::new();
    let mut at = 0;
    for (name, start, after) in commands(&text) {
        if start < at {
            continue;
        }
        at = after;
        match name {
            "begin" => {
                let Some((environment, inside)) = braced(&text, after) else {
                    continue;
                };
                let comment = environment == "comment";
                if !comment && !TYPED.contains(&environment) {
                    continue;
                }
                // A listing's options, its label among them, are not typed out.
                let inside = match environment {
                    "lstlisting" => bracketed(&text, inside).map_or(inside, |(_, end)| end),
                    _ => inside,
                };
                let close = format!("\\end{{{environment}}}");
                // An environment the file never closes runs to its end.
                let end = text[inside..]
                    .find(&close)
                    .map_or(text.len(), |i| inside + i);
                at = (end + close.len()).min(text.len());
                hidden.push(if comment { (start, at) } else { (inside, end) });
            }
            "iffalse" => {
                // Without its `\fi` in this file, nothing says where it ends.
                if let Some(end) = branch_end(&text, after) {
                    hidden.push((start, end));
                    at = end;
                }
            }
            "verb" => {
                let from = after + usize::from(text[after..].starts_with('*'));
                let line = text[from..].split('\n').next().unwrap_or("");
                let mut characters = line.char_indices();
                let Some((_, delimiter)) = characters.next() else {
                    continue;
                };
                if let Some((end, _)) = characters.find(|(_, c)| *c == delimiter) {
                    at = from + end + delimiter.len_utf8();
                    hidden.push((from, at));
                }
            }
            _ => {}
        }
    }
    blanked(text, &hidden)
}

/// The text with spaces in place of `ranges`, which start and end at
/// character boundaries. Line breaks stay.
pub(super) fn blanked(text: String, ranges: &[(usize, usize)]) -> String {
    let mut out = text.into_bytes();
    for (from, to) in ranges {
        for byte in &mut out[*from..*to] {
            if !matches!(*byte, b'\n' | b'\r') {
                *byte = b' ';
            }
        }
    }
    String::from_utf8(out).expect("blanked whole characters")
}

/// Where the part of a conditional that starts at `from` ends: just past its
/// own `\else` or `\fi`.
fn branch_end(text: &str, from: usize) -> Option<usize> {
    let mut depth = 0usize;
    for (name, _, after) in commands(&text[from..]) {
        let after = from + after;
        match name {
            "fi" | "else" if depth == 0 => return Some(after),
            "fi" => depth -= 1,
            // `\iff` is an arrow, and `\ifthenelse{...}` and its like take
            // arguments and have no `\fi`.
            _ if name.starts_with("if") && name != "iff" && !text[after..].starts_with('{') => {
                depth += 1;
            }
            _ => {}
        }
    }
    None
}

/// Each command of `text`: its name, where it starts, and where it ends.
pub(super) fn commands(text: &str) -> impl Iterator<Item = (&str, usize, usize)> {
    let mut at = 0;
    std::iter::from_fn(move || {
        let start = at + text[at..].find('\\')?;
        let (name, after) = command(text, start);
        at = after;
        Some((name, start, after))
    })
}

/// The command at the backslash `at`: its name, empty for a control symbol
/// such as `\%`, and the offset just past it.
pub(super) fn command(text: &str, at: usize) -> (&str, usize) {
    let from = at + 1;
    let length = text.as_bytes()[from..]
        .iter()
        .take_while(|byte| byte.is_ascii_alphabetic() || **byte == b'@')
        .count();
    let to = match length {
        0 => from + text[from..].chars().next().map_or(0, char::len_utf8),
        length => from + length,
    };
    (&text[from..from + length], to)
}

/// Skip spaces and line breaks.
pub(in crate::workbench::project) fn skip_space(text: &str, mut at: usize) -> usize {
    let bytes = text.as_bytes();
    while bytes.get(at).is_some_and(u8::is_ascii_whitespace) {
        at += 1;
    }
    at
}

/// One balanced group starting at `at`, which must hold `open`. Returns its
/// inside and the offset just past its close.
pub(in crate::workbench::project) fn group(
    text: &str,
    at: usize,
    open: u8,
    close: u8,
) -> Option<(&str, usize)> {
    let bytes = text.as_bytes();
    if bytes.get(at) != Some(&open) {
        return None;
    }
    let mut depth = 0usize;
    let mut braces = 0usize;
    let mut i = at;
    while let Some(&byte) = bytes.get(i) {
        if byte == b'\\' {
            i += 2;
            continue;
        }
        // Inside `[...]`, a bracket within braces does not close the option.
        if open != b'{' {
            if byte == b'{' {
                braces += 1;
            } else if byte == b'}' {
                braces = braces.saturating_sub(1);
            }
        }
        if braces == 0 {
            if byte == open {
                depth += 1;
            } else if byte == close {
                depth -= 1;
                if depth == 0 {
                    return Some((&text[at + 1..i], i + 1));
                }
            }
        }
        i += 1;
    }
    None
}

/// A braced argument after optional space: `{...}`.
pub(in crate::workbench::project) fn braced(text: &str, at: usize) -> Option<(&str, usize)> {
    group(text, skip_space(text, at), b'{', b'}')
}

/// An optional argument after optional space: `[...]`.
pub(in crate::workbench::project) fn bracketed(text: &str, at: usize) -> Option<(&str, usize)> {
    group(text, skip_space(text, at), b'[', b']')
}

/// Commands whose arguments are not prose.
pub(in crate::workbench::project) fn silent(command: &str) -> bool {
    matches!(
        command,
        "label"
            | "input"
            | "include"
            | "subfile"
            | "import"
            | "subimport"
            | "includegraphics"
            | "bibliography"
            | "bibliographystyle"
            | "addbibresource"
            | "usepackage"
            | "documentclass"
            | "begin"
            | "end"
            | "vspace"
            | "hspace"
            | "setcounter"
            | "addtocounter"
            | "setlength"
            | "pagestyle"
            | "thispagestyle"
            | "url"
            | "newcommand"
            | "renewcommand"
            | "providecommand"
            | "def"
            | "graphicspath"
            | "hypersetup"
            | "geometry"
            | "thanks"
            | "todo"
            | "color"
            | "rule"
            | "includepdf"
            | "externaldocument"
            | "newtheorem"
            | "numberwithin"
            | "counterwithin"
    ) || command.ends_with("ref")
        || command.contains("cite")
}

/// The stretches of `text[from..to]` a reader would see as words: outside
/// command names, and outside the arguments of commands that take none.
/// `skip` holds ranges to leave out whole, in order.
pub(super) fn prose(
    text: &str,
    from: usize,
    to: usize,
    skip: &[(usize, usize)],
) -> Vec<(usize, usize)> {
    let bytes = text.as_bytes();
    let mut ranges = Vec::new();
    let mut skip = skip.iter().copied().peekable();
    let mut start = from;
    let mut at = from;
    fn close(ranges: &mut Vec<(usize, usize)>, start: usize, end: usize) {
        if end > start {
            ranges.push((start, end));
        }
    }
    while at < to {
        while skip.peek().is_some_and(|range| range.1 <= at) {
            skip.next();
        }
        if let Some(&(skip_from, skip_to)) = skip.peek() {
            if skip_from <= at {
                close(&mut ranges, start, at.min(skip_from).max(start));
                at = skip_to.min(to);
                start = at;
                continue;
            }
        }
        let byte = bytes[at];
        if byte != b'\\' {
            at += 1;
            continue;
        }
        close(&mut ranges, start, at);
        let name_from = at + 1;
        let mut name_to = name_from;
        while bytes.get(name_to).is_some_and(u8::is_ascii_alphabetic) {
            name_to += 1;
        }
        if name_to == name_from {
            // A control symbol such as `\%` or `\\`: one character, no word.
            at = (name_from + 1).min(to);
            // Keep to a character boundary after a non-ASCII control symbol.
            while at < to && !text.is_char_boundary(at) {
                at += 1;
            }
            start = at;
            continue;
        }
        at = name_to;
        if bytes.get(at) == Some(&b'*') {
            at += 1;
        }
        let command = &text[name_from..name_to];
        // Options are never prose: `\section[short]{long}` counts the long form.
        while let Some((_, end)) = bracketed(text, at) {
            at = end;
        }
        if silent(command) {
            while let Some((_, end)) = braced(text, at) {
                at = end;
                // A definition's body is the last group; an option may sit
                // between the groups of `\newcommand{\x}[1]{...}`.
                while let Some((_, end)) = bracketed(text, at) {
                    at = end;
                }
            }
        }
        at = at.min(to);
        start = at;
    }
    close(&mut ranges, start, to.max(start));
    ranges
}

/// How many words a stretch of prose holds. Braces and ties separate nothing
/// a reader would notice, so they count as spaces.
pub(super) fn words(text: &str) -> usize {
    text.split(|c: char| c.is_whitespace() || matches!(c, '~' | '{' | '}' | '/'))
        .filter(|word| word.chars().any(char::is_alphanumeric))
        .count()
}

/// LaTeX as a reader would see it, on one line: for titles and captions.
pub(super) fn plain(tex: &str, limit: usize) -> String {
    let tex = without_notes(tex)
        .replace("\\\\", " ")
        .replace("\\and", ", ");
    let mut out = String::new();
    for (from, to) in prose(&tex, 0, tex.len(), &[]) {
        out.push_str(&tex[from..to]);
    }
    let cleaned: String = out
        .chars()
        .map(|c| {
            if matches!(c, '{' | '}' | '$' | '~') {
                ' '
            } else {
                c
            }
        })
        .collect();
    let mut text = cleaned.split_whitespace().collect::<Vec<_>>().join(" ");
    text = text.replace(" ,", ",").replace(" .", ".");
    let text = text.trim_matches(|c: char| c == ',' || c.is_whitespace());
    clip(text, limit)
}

/// The text without its footnotes, which are not part of a title or caption.
fn without_notes(tex: &str) -> String {
    let mut out = String::with_capacity(tex.len());
    let mut rest = tex;
    while let Some(at) = rest.find("\\footnote") {
        let after = at + "\\footnote".len();
        // `\footnotesize` and `\footnotemark` are other commands.
        let Some((_, end)) = braced(rest, after)
            .filter(|_| !rest[after..].starts_with(|c: char| c.is_ascii_alphabetic()))
        else {
            out.push_str(&rest[..after]);
            rest = &rest[after..];
            continue;
        };
        out.push_str(&rest[..at]);
        rest = &rest[end..];
    }
    out.push_str(rest);
    out
}

/// At most `limit` characters, with an ellipsis when cut.
pub(super) fn clip(text: &str, limit: usize) -> String {
    if text.chars().count() <= limit {
        return text.to_owned();
    }
    let mut cut: String = text.chars().take(limit.saturating_sub(1)).collect();
    cut.truncate(cut.trim_end().len());
    cut.push('…');
    cut
}

/// The line holding `at`, trimmed, for showing beside a finding.
pub(super) fn line_at(text: &str, at: usize) -> &str {
    let from = text[..at].rfind('\n').map_or(0, |i| i + 1);
    let to = text[at..].find('\n').map_or(text.len(), |i| at + i);
    text[from..to].trim()
}
