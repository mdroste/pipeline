//! Static Stata statement reader shared by the project map and replication checks.
//! Offsets refer to the original UTF-8 source even when comments span lines.

use regex::Regex;
use std::sync::LazyLock;

/// Marks a `///` continuation in blanked Stata text.
const CONTINUES: char = '\u{2}';

/// Stata text with comments blanked, keeping offsets. A `///` continuation
/// becomes `CONTINUES` so that statements can be joined.
pub(crate) fn stata_without_comments(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut at = 0;
    let mut block = 0usize;
    let mut quoted = false;
    let mut line_start = true;
    while at < bytes.len() {
        let byte = bytes[at];
        if byte == b'\n' {
            quoted = false;
            line_start = true;
            // A block comment can join both halves of a single command.
            // Preserve the newline itself for statement line numbers.
            if block > 0 && out.last() == Some(&b' ') {
                *out.last_mut().unwrap() = CONTINUES as u8;
            }
            out.push(byte);
            at += 1;
            continue;
        }
        if block > 0 {
            if bytes[at..].starts_with(b"*/") {
                block -= 1;
                out.extend_from_slice(b"  ");
                at += 2;
            } else if bytes[at..].starts_with(b"/*") {
                block += 1;
                out.extend_from_slice(b"  ");
                at += 2;
            } else {
                out.push(b' ');
                at += 1;
            }
            continue;
        }
        if quoted {
            quoted = byte != b'"';
            out.push(byte);
            at += 1;
            continue;
        }
        let rest_of_line = |from: usize| {
            bytes[from..]
                .iter()
                .position(|&b| b == b'\n')
                .map_or(bytes.len(), |i| from + i)
        };
        let after_space = at == 0 || bytes[at - 1].is_ascii_whitespace();
        if bytes[at..].starts_with(b"/*") {
            block = 1;
            out.extend_from_slice(b"  ");
            at += 2;
        } else if bytes[at..].starts_with(b"///") && after_space {
            let end = rest_of_line(at);
            out.push(CONTINUES as u8);
            out.resize(out.len() + (end - at - 1), b' ');
            at = end;
        } else if (bytes[at..].starts_with(b"//") && after_space) || (byte == b'*' && line_start) {
            let end = rest_of_line(at);
            out.resize(out.len() + (end - at), b' ');
            at = end;
        } else {
            if byte == b'"' {
                quoted = true;
            }
            if !byte.is_ascii_whitespace() {
                line_start = false;
            }
            out.push(byte);
            at += 1;
        }
    }
    String::from_utf8(out).unwrap_or_else(|_| text.to_owned())
}

/// Each statement with the offset it starts at. Continuations are joined,
/// and under `#delimit ;` a statement runs to its semicolon.
pub(crate) fn stata_statements(text: &str) -> Vec<(usize, String)> {
    let mut statements = Vec::new();
    let mut pending = String::new();
    let mut semicolons = false;
    let mut offset = 0;
    let mut start = 0;
    for line in text.split_inclusive('\n') {
        if let Some(mode) = line.trim().strip_prefix("#delimit") {
            if pending.trim().is_empty() {
                pending.clear();
            }
            semicolons = mode.trim().starts_with(';');
            offset += line.len();
            continue;
        }
        if pending.is_empty() {
            start = offset;
        }
        // A statement is one line to the patterns. Each byte keeps its place,
        // so the command's offset still points into the original source.
        let mut quoted = false;
        for (index, c) in line.char_indices() {
            match c {
                ';' if semicolons && !quoted => {
                    if !pending.trim().is_empty() {
                        statements.push((start, std::mem::take(&mut pending)));
                    }
                    pending.clear();
                    start = offset + index + 1;
                }
                CONTINUES | '\n' => pending.push(' '),
                '"' => {
                    quoted = !quoted;
                    pending.push(c);
                }
                _ => pending.push(c),
            }
        }
        offset += line.len();
        if !semicolons && !line.contains(CONTINUES) && !line.trim().is_empty() {
            if !pending.trim().is_empty() {
                statements.push((start, std::mem::take(&mut pending)));
            }
            pending.clear();
        }
    }
    if !pending.trim().is_empty() {
        statements.push((start, pending));
    }
    statements
}

/// A file name in a Stata command: quoted, compound-quoted, or bare.
pub(crate) const TOKEN: &str = r#"(`"[^"\n]*"'|"[^"\n]*"|[^\s,"()]+)"#;

pub(crate) fn stata_prefix() -> &'static Regex {
    static PREFIX: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"^\s*(?:(?:quietly|qui|noisily|noi|capture|cap|eststo\s*\w*\s*:|xi\s*:|bysort[^:]*:|by[^:]*:)\s*)*").expect("Stata prefix")
    });
    &PREFIX
}

/// Match only the command and its model list, stopping before any options.
/// An example in a title or a display string is not an export.
pub(crate) fn estimate_export() -> &'static Regex {
    static EXPORT: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(&format!(
            r#"(?i)^(?:esttab|estout)\s+(?:[^\s,"]+\s+)*?using\s+{TOKEN}"#
        ))
        .expect("Stata estimate export")
    });
    &EXPORT
}

#[cfg(test)]
pub(crate) const EXPORT_CASES: &[(&str, Option<usize>)] = &[
    ("esttab using table.tex, replace", Some(1)),
    ("estout using table.tex", Some(1)),
    ("esttab m1 m2 using \"table.tex\", replace", Some(1)),
    ("estout m* using table.tex", Some(1)),
    ("esttab m1 /* comment */ m2 using table.tex", Some(1)),
    ("esttab m1 /* comment\n */ m2 using table.tex", Some(1)),
    (
        "#delimit ;\ndi \"a;b\"; esttab m1 using table.tex;",
        Some(2),
    ),
    (
        "* header\nqui esttab m1 /// continue\n m2 using table.tex",
        Some(2),
    ),
    (
        "#delimit ;\ncap noi estout m1\n using table.tex;\n#delimit cr",
        Some(2),
    ),
    (
        "* esttab m1 using table.tex\n// estout using table.tex",
        None,
    ),
    ("/*\nesttab m1 using table.tex\n*/", None),
    ("display \"estout using table.tex\"", None),
    ("#delimit ;\ndi \"example; esttab using table.tex;\";", None),
    ("esttab m1, title(\"estout using table.tex\")", None),
    ("estout m1 m2", None),
];
