//! A bounded BibTeX reader for reference checks: entry type, key, and the
//! fields a lookup needs. Macros and `@string` expansion are not performed;
//! unreadable entries are skipped rather than guessed. Keys also come from
//! `\bibitem` and compiled `.bbl` files, which define citations without
//! giving fields to check.

use std::collections::BTreeMap;

/// Above what a file under the reference check's 4 MB limit can hold in real
/// entries, which leaves this as a bound on hand-made input.
const MAX_ENTRIES: usize = 100_000;
const MAX_FIELD_CHARS: usize = 2_000;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BibEntry {
    pub kind: String,
    pub key: String,
    pub fields: BTreeMap<String, String>,
}

/// What one file yielded, and why reading ended early if it did.
pub struct Parsed {
    pub entries: Vec<BibEntry>,
    pub stopped: Option<String>,
}

/// Reads a balanced `{...}` or `"..."` value starting at `start`, returning
/// the inner text and the index after it.
fn delimited(chars: &[char], start: usize) -> Option<(String, usize)> {
    let open = *chars.get(start)?;
    let mut value = String::new();
    if open == '"' {
        let mut depth = 0i32;
        let mut i = start + 1;
        while i < chars.len() {
            match chars[i] {
                '{' => depth += 1,
                '}' => depth -= 1,
                '"' if depth == 0 => return Some((value, i + 1)),
                _ => {}
            }
            value.push(chars[i]);
            i += 1;
        }
        return None;
    }
    if open != '{' {
        return None;
    }
    let mut depth = 1i32;
    let mut i = start + 1;
    while i < chars.len() {
        match chars[i] {
            '{' => depth += 1,
            '}' => {
                depth -= 1;
                if depth == 0 {
                    return Some((value, i + 1));
                }
            }
            _ => {}
        }
        value.push(chars[i]);
        i += 1;
    }
    None
}

fn skip_space(chars: &[char], mut i: usize) -> usize {
    while i < chars.len() && chars[i].is_whitespace() {
        i += 1;
    }
    i
}

/// Parses the fields of one entry body (after the key and comma).
fn fields(chars: &[char], mut i: usize, end: usize) -> BTreeMap<String, String> {
    let mut fields = BTreeMap::new();
    while i < end {
        i = skip_space(chars, i);
        let name_start = i;
        while i < end && (chars[i].is_alphanumeric() || matches!(chars[i], '_' | '-' | ':')) {
            i += 1;
        }
        if i == name_start {
            i += 1;
            continue;
        }
        let name: String = chars[name_start..i]
            .iter()
            .collect::<String>()
            .to_lowercase();
        i = skip_space(chars, i);
        if chars.get(i) != Some(&'=') {
            continue;
        }
        i = skip_space(chars, i + 1);
        let mut value = String::new();
        // Concatenations (`a # "b"`) keep each literal part in order.
        loop {
            match chars.get(i) {
                Some('{') | Some('"') => match delimited(chars, i) {
                    Some((part, next)) => {
                        value.push_str(&part);
                        i = next;
                    }
                    None => return fields,
                },
                Some(c) if c.is_alphanumeric() => {
                    let begin = i;
                    while i < end && (chars[i].is_alphanumeric() || chars[i] == '_') {
                        i += 1;
                    }
                    value.extend(&chars[begin..i]);
                }
                _ => break,
            }
            i = skip_space(chars, i);
            if chars.get(i) == Some(&'#') {
                i = skip_space(chars, i + 1);
                continue;
            }
            break;
        }
        if !value.is_empty() {
            fields.insert(name, value.chars().take(MAX_FIELD_CHARS).collect());
        }
        i = skip_space(chars, i);
        if chars.get(i) == Some(&',') {
            i += 1;
        }
    }
    fields
}

pub fn parse(text: &str) -> Parsed {
    let chars: Vec<char> = text.chars().collect();
    let mut entries = Vec::new();
    let mut stopped = None;
    let mut i = 0;
    while i < chars.len() {
        if chars[i] != '@' {
            i += 1;
            continue;
        }
        let kind_start = i + 1;
        let mut j = kind_start;
        while j < chars.len() && chars[j].is_alphabetic() {
            j += 1;
        }
        let kind: String = chars[kind_start..j]
            .iter()
            .collect::<String>()
            .to_lowercase();
        j = skip_space(&chars, j);
        if kind.is_empty() || !matches!(chars.get(j), Some('{') | Some('(')) {
            i = j.max(i + 1);
            continue;
        }
        if matches!(kind.as_str(), "comment" | "preamble" | "string") {
            i = j + 1;
            continue;
        }
        // The entry body ends at the brace matching the opening one.
        let Some((body, next)) = (if chars[j] == '{' {
            delimited(&chars, j)
        } else {
            chars[j + 1..].iter().position(|c| *c == ')').map(|offset| {
                (
                    chars[j + 1..j + 1 + offset].iter().collect(),
                    j + offset + 2,
                )
            })
        }) else {
            stopped = Some("reading stopped at an unfinished entry".to_string());
            break;
        };
        let body: Vec<char> = body.chars().collect();
        let comma = body.iter().position(|c| *c == ',').unwrap_or(body.len());
        let key: String = body[..comma].iter().collect::<String>().trim().to_string();
        if !key.is_empty() {
            if entries.len() == MAX_ENTRIES {
                stopped = Some(format!("reading stopped after {MAX_ENTRIES} entries"));
                break;
            }
            entries.push(BibEntry {
                kind,
                key,
                fields: fields(&body, (comma + 1).min(body.len()), body.len()),
            });
        }
        i = next;
    }
    Parsed { entries, stopped }
}

/// A letter TeX writes as a command, which would vanish with the command.
fn letter_command(name: &str) -> Option<&'static str> {
    Some(match name {
        "o" => "ø",
        "O" => "Ø",
        "ss" => "ß",
        "ae" => "æ",
        "AE" => "Æ",
        "oe" => "œ",
        "OE" => "Œ",
        "aa" => "å",
        "AA" => "Å",
        "l" => "ł",
        "L" => "Ł",
        "i" => "i",
        "j" => "j",
        "dh" => "ð",
        "DH" => "Ð",
        "dj" => "đ",
        "DJ" => "Đ",
        "th" => "þ",
        "TH" => "Þ",
        "ng" => "ŋ",
        "NG" => "Ŋ",
        _ => return None,
    })
}

/// An accent TeX names with a letter (`\c c`, `\v s`, `\H o`). The letter it
/// goes on can follow after a space, which belongs to the command.
fn accent_command(name: &str) -> bool {
    matches!(name, "c" | "v" | "u" | "H" | "k" | "r" | "b" | "d" | "t")
}

/// Field text without braces, LaTeX commands, ties, or doubled whitespace.
/// Letter commands become their letters. Case is kept; matching folds it
/// separately.
pub fn plain(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    let chars: Vec<char> = value.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        match chars[i] {
            '{' | '}' | '$' => {}
            '~' => out.push(' '),
            '\\' => {
                let mut j = i + 1;
                while j < chars.len() && chars[j].is_ascii_alphabetic() {
                    j += 1;
                }
                if j == i + 1 && j < chars.len() {
                    // Accent commands (\"o, \'e) drop the accent; escaped
                    // symbols (\&, \%) keep the symbol.
                    if !matches!(chars[j], '"' | '\'' | '`' | '^' | '~' | '=' | '.') {
                        out.push(chars[j]);
                    }
                    j += 1;
                } else {
                    let name: String = chars[i + 1..j].iter().collect();
                    let letter = letter_command(&name);
                    out.push_str(letter.unwrap_or_default());
                    // TeX ends a command name at the space after it. After
                    // any other command the space stays, so the words around
                    // one that is dropped don't run together.
                    if letter.is_some() || accent_command(&name) {
                        while j < chars.len() && chars[j].is_whitespace() {
                            j += 1;
                        }
                    }
                }
                i = j;
                continue;
            }
            c => out.push(c),
        }
        i += 1;
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Family names from a BibTeX `author` field. BibTeX separates names by the
/// word `and` with any white space around it, so a list wrapped after each
/// `and` (the layout DBLP exports) holds as many authors as one on a single line.
pub fn family_names(authors: &str) -> Vec<String> {
    let authors = authors.split_whitespace().collect::<Vec<_>>().join(" ");
    authors
        .split(" and ")
        .map(str::trim)
        .filter(|author| !author.is_empty() && !author.eq_ignore_ascii_case("others"))
        .map(|author| {
            let author = plain(author);
            // "Lucas Jr., Robert" and "Robert Lucas Jr." name Lucas; "John
            // Van Reenen" names Van Reenen, as the citation writes it.
            let mut words: Vec<&str> = match author.split_once(',') {
                Some((family, _)) => family.split_whitespace().collect(),
                None => author.split_whitespace().collect(),
            };
            while words.len() > 1
                && words
                    .last()
                    .is_some_and(|word| super::crossref::name_suffix(word))
            {
                words.pop();
            }
            if author.contains(',') {
                return words.join(" ");
            }
            let mut start = words.len().saturating_sub(1);
            while start > 0 && super::crossref::name_particle(words[start - 1]) {
                start -= 1;
            }
            words[start..].join(" ")
        })
        .filter(|family| !family.is_empty())
        .collect()
}

/// The offset just past a `\bibitem[...]` label, which can hold braces,
/// brackets, and line breaks.
fn label_end(text: &str) -> Option<usize> {
    let mut depth = 0usize;
    for (index, character) in text.char_indices() {
        match character {
            '{' => depth += 1,
            '}' => depth = depth.saturating_sub(1),
            ']' if depth == 0 => return Some(index + 1),
            _ => {}
        }
    }
    None
}

fn bibitem_key(after_command: &str) -> Option<String> {
    let mut rest = after_command.trim_start();
    if rest.starts_with('[') {
        rest = rest[label_end(rest)?..].trim_start();
    }
    let body = rest.strip_prefix('{')?;
    let key = body[..body.find('}')?].trim();
    (!key.is_empty()).then(|| key.to_string())
}

/// Keys defined by `\bibitem`, skipping commented-out items.
pub fn bibitem_keys(source: &str) -> Vec<String> {
    const COMMAND: &str = "\\bibitem";
    let visible = crate::latex_text::latex_without_comments(source);
    visible
        .match_indices(COMMAND)
        .filter_map(|(start, _)| bibitem_key(&visible[start + COMMAND.len()..]))
        .collect()
}

/// Keys a compiled `.bbl` defines: `\bibitem` from BibTeX, `\entry` from Biber.
pub fn compiled_keys(bbl: &str) -> Vec<String> {
    let pattern = regex::Regex::new(r"(?m)^\s*\\entry\{([^{}]+)\}\{[^{}]*\}\{")
        .expect("valid compiled entry pattern");
    let mut keys = bibitem_keys(bbl);
    keys.extend(
        pattern
            .captures_iter(bbl)
            .map(|capture| capture[1].trim().to_string()),
    );
    keys
}

/// Source text outside `thebibliography`, where item labels can use commands
/// such as `\citeauthoryear` that name no citation key.
pub fn outside_bibliography(source: &str) -> std::borrow::Cow<'_, str> {
    regex::Regex::new(r"(?s)\\begin\{thebibliography\}.*?\\end\{thebibliography\}")
        .expect("valid bibliography pattern")
        .replace_all(source, "")
}

/// Commands whose braces hold citation keys: LaTeX, natbib, biblatex, apacite,
/// and harvard. Others with "cite" in their names, such as `\setcitestyle`,
/// take settings.
const CITATION_COMMANDS: &[&str] = &[
    "cite",
    "Cite",
    "nocite",
    "citet",
    "Citet",
    "citep",
    "Citep",
    "citealt",
    "Citealt",
    "citealp",
    "Citealp",
    "citeauthor",
    "Citeauthor",
    "citefullauthor",
    "Citefullauthor",
    "citeyear",
    "citeyearpar",
    "citenum",
    "citetitle",
    "Citetitle",
    "citedate",
    "citeurl",
    "cites",
    "Cites",
    "parencite",
    "Parencite",
    "parencites",
    "Parencites",
    "footcite",
    "Footcite",
    "footcites",
    "Footcites",
    "footcitetext",
    "Footcitetext",
    "footfullcite",
    "fullcite",
    "textcite",
    "Textcite",
    "textcites",
    "Textcites",
    "smartcite",
    "Smartcite",
    "smartcites",
    "Smartcites",
    "autocite",
    "Autocite",
    "autocites",
    "Autocites",
    "supercite",
    "supercites",
    "volcite",
    "Volcite",
    "pvolcite",
    "Pvolcite",
    "fvolcite",
    "Fvolcite",
    "tvolcite",
    "Tvolcite",
    "avolcite",
    "Avolcite",
    "citeA",
    "citeNP",
    "citeN",
    "citeyearNP",
    "citeauthorNP",
    "shortcite",
    "shortciteA",
    "shortciteNP",
    "shortciteN",
    "fullciteA",
    "fullciteNP",
    "citeasnoun",
    "Citeasnoun",
    "possessivecite",
    "Possessivecite",
];

/// biblatex commands that take several key groups, each with its own
/// optional notes: `\textcites[see][]{a}[p.~2]{b}`.
const MULTICITE_COMMANDS: &[&str] = &[
    "cites",
    "Cites",
    "parencites",
    "Parencites",
    "footcites",
    "Footcites",
    "textcites",
    "Textcites",
    "smartcites",
    "Smartcites",
    "autocites",
    "Autocites",
    "supercites",
];

/// One key group with up to two optional notes before it.
const CITATION_GROUP: &str = r"(?:\s*\[[^\]]*\]){0,2}\s*\{([^}]*)\}";

/// Citation keys used by citation commands in LaTeX source. Comments are not
/// source LaTeX sees, and a macro's `#1` names no key.
pub fn cited_keys(source: &str) -> Vec<String> {
    let visible = crate::latex_text::latex_without_comments(source);
    // Multicite commands come first so they claim every group, including the
    // global `(pre)(post)` notes; leftmost-first matching keeps that order.
    let pattern = regex::Regex::new(&format!(
        r"\\(?:{multi})\*?(?:\s*\([^)]*\)){{0,2}}((?:{groups})+)|\\(?:{single})\*?{group}",
        multi = MULTICITE_COMMANDS.join("|"),
        single = CITATION_COMMANDS.join("|"),
        groups = CITATION_GROUP.replace("([^}]*)", "(?:[^}]*)"),
        group = CITATION_GROUP,
    ))
    .expect("valid citation pattern");
    let group = crate::regex_cache::regex(CITATION_GROUP);
    let mut keys = Vec::new();
    for capture in pattern.captures_iter(&visible) {
        let lists: Vec<&str> = match (capture.get(1), capture.get(2)) {
            (Some(groups), _) => group
                .captures_iter(groups.as_str())
                .filter_map(|group| group.get(1).map(|list| list.as_str()))
                .collect(),
            (None, Some(list)) => vec![list.as_str()],
            (None, None) => Vec::new(),
        };
        for key in lists.iter().flat_map(|list| list.split(',')) {
            let key = key.trim();
            let usable = !key.is_empty()
                && key != "*"
                && !key.contains(['#', '=', '\\'])
                && !key.contains(char::is_whitespace);
            if usable && !keys.iter().any(|known: &String| known == key) {
                keys.push(key.to_string());
            }
        }
    }
    keys
}
