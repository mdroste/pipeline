//! Static Stata statement reader shared by the project map and replication checks.
//! Offsets refer to the original UTF-8 source even when comments span lines.

use regex::Regex;
use std::sync::LazyLock;

/// Marks a `///` continuation in blanked Stata text.
const CONTINUES: char = '\u{2}';

/// Whether a `#delimit` line, which Stata lets one shorten to `#d`, ends
/// commands with a semicolon from there on.
fn delimiter(line: &str) -> Option<bool> {
    let rest = line.trim().strip_prefix('#')?;
    let end = rest.find(|c: char| !c.is_ascii_alphabetic());
    let (word, mode) = rest.split_at(end.unwrap_or(rest.len()));
    (!word.is_empty() && "delimit".starts_with(word)).then(|| mode.trim().starts_with(';'))
}

/// Stata text with comments blanked, keeping offsets. A `///` continuation
/// becomes `CONTINUES` so that statements can be joined. Where a semicolon
/// ends commands, a `*` comment runs to it over as many lines as it takes, and
/// a line that only starts with `*` multiplies.
pub(crate) fn stata_without_comments(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut at = 0;
    let mut block = 0usize;
    let mut quoted = false;
    let mut line_start = true;
    let mut semicolons = false;
    while at < bytes.len() {
        let byte = bytes[at];
        if byte == b'\n' {
            quoted = false;
            line_start |= !semicolons;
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
        let first_on_line = || {
            let mut before = bytes[..at].iter().rev().take_while(|&&b| b != b'\n');
            before.all(u8::is_ascii_whitespace)
        };
        if byte == b'#' && first_on_line() {
            let end = rest_of_line(at);
            if let Some(mode) = delimiter(&text[at..end]) {
                semicolons = mode;
                line_start = true;
                out.extend_from_slice(&bytes[at..end]);
                at = end;
                continue;
            }
        }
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
        } else if semicolons && byte == b'*' && line_start {
            let end = bytes[at..].iter().position(|&b| b == b';');
            for &byte in &bytes[at..end.map_or(bytes.len(), |end| at + end)] {
                out.push(if byte == b'\n' { byte } else { b' ' });
                at += 1;
            }
        } else if (bytes[at..].starts_with(b"//") && after_space) || (byte == b'*' && line_start) {
            let end = rest_of_line(at);
            out.resize(out.len() + (end - at), b' ');
            at = end;
        } else {
            if byte == b'"' {
                quoted = true;
            }
            if semicolons && byte == b';' {
                line_start = true;
            } else if !byte.is_ascii_whitespace() {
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
        if let Some(mode) = delimiter(line) {
            if pending.trim().is_empty() {
                pending.clear();
            }
            semicolons = mode;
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
        Regex::new(r"^\s*(?:(?:(?:quietly|qui|noisily|noi|capture|cap)\b(?:\s*:)?|eststo\s*\w*\s*:|xi\s*:|bysort[^:]*:|by[^:]*:)\s*)*").expect("Stata prefix")
    });
    &PREFIX
}

/// What a command may hold before `using`: names, strings and whole groups in
/// parentheses. An option starts at the first comma outside them.
pub(crate) const BEFORE_USING: &str =
    r#"(?:[^,"()]|"[^"\n]*"|\((?:[^()]|\((?:[^()]|\([^()]*\))*\))*\))*?"#;

/// Match only the command and its model list, stopping before any options.
/// An example in a title or a display string is not an export.
pub(crate) fn estimate_export() -> &'static Regex {
    static EXPORT: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(&format!(
            r#"(?i)^(?:esttab|estout)\b{BEFORE_USING}\busing\s+{TOKEN}"#
        ))
        .expect("Stata estimate export")
    });
    &EXPORT
}

/// The options of a command, by name: what follows its first comma, without
/// what each is given in parentheses.
pub(crate) fn stata_options(command: &str) -> Vec<String> {
    let mut names = String::new();
    let (mut depth, mut quoted, mut options) = (0usize, false, false);
    for c in command.chars() {
        match c {
            '"' => quoted = !quoted,
            _ if quoted => {}
            '(' => {
                depth += 1;
                names.push(' ');
            }
            ')' => depth = depth.saturating_sub(1),
            _ if depth > 0 => {}
            ',' => options = true,
            _ if options => names.push(c),
            _ => {}
        }
    }
    names.split_whitespace().map(str::to_owned).collect()
}

/// The extension a command that exports a table adds to a file name without
/// one, from its options. `None` when it adds none that is known.
pub(crate) fn table_extension(command: &str) -> Option<&'static str> {
    let name = command
        .split(|c: char| !c.is_ascii_alphanumeric())
        .find(|word| !word.is_empty())?;
    let options = stata_options(command);
    let given = |names: &[&str]| {
        options
            .iter()
            .any(|option| names.contains(&option.as_str()))
    };
    match name {
        "esttab" if given(&["tex", "booktabs"]) => Some("tex"),
        "esttab" if given(&["rtf"]) => Some("rtf"),
        "esttab" if given(&["csv", "scsv"]) => Some("csv"),
        "esttab" if given(&["html"]) => Some("html"),
        "outreg2" | "frmttable" if given(&["tex"]) => Some("tex"),
        "texsave" => Some("tex"),
        _ => None,
    }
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
    ("qui: esttab m1 using table.tex, replace", Some(1)),
    ("cap noi: esttab using \"table.tex\"", Some(1)),
    ("esttab matrix(R, fmt(3)) using \"table.tex\"", Some(1)),
    ("esttab using table, booktabs replace", Some(1)),
    ("esttab m1 using \"table\", tex", Some(1)),
    ("estout m1 m2", None),
];

#[cfg(test)]
mod tests {
    use super::*;

    fn read(text: &str) -> Vec<String> {
        stata_statements(&stata_without_comments(text))
            .into_iter()
            .map(|(_, command)| command.split_whitespace().collect::<Vec<_>>().join(" "))
            .collect()
    }

    #[test]
    fn a_semicolon_ends_commands_and_comments_after_either_spelling_of_delimit() {
        for delimit in ["#delimit", "#d"] {
            let text = format!(
                "use a\n  {delimit} ;\n* an old line,\n  use b, clear;\ngen x = y\n  * 2;\nuse c, // a note\n  clear; use d;\n{delimit} cr\n* use e\nuse f\n"
            );
            assert_eq!(
                read(&text),
                ["use a", "gen x = y * 2", "use c, clear", "use d", "use f"]
            );
        }
        assert_eq!(read("#define x\nuse a\n"), ["#define x", "use a"]);
    }
}
