//! The little YAML a Quarto or R Markdown paper's header and `_quarto.yml`
//! need read: keys, nested keys, short lists and block text. Anchors, tags and
//! multi-line flow collections are not followed; a key that uses them reads
//! as absent.

/// One line of YAML: a key with its value, or a list item.
#[derive(Debug)]
pub(super) struct Entry {
    /// How deep the key sits. A list item's content is two deeper than its dash.
    pub indent: usize,
    pub key: String,
    pub value: String,
}

fn unquote(value: &str) -> String {
    let value = value.trim();
    let inner = |quote: char| {
        (value.len() >= 2 && value.starts_with(quote) && value.ends_with(quote))
            .then(|| &value[1..value.len() - 1])
    };
    if let Some(inner) = inner('"') {
        return inner.replace("\\\"", "\"");
    }
    if let Some(inner) = inner('\'') {
        return inner.replace("''", "'");
    }
    // A comment needs a space before its hash.
    match value.find(" #") {
        Some(at) => value[..at].trim_end().to_owned(),
        None => value.to_owned(),
    }
}

/// `key: value` as its two parts. Text that only looks like one, such as a
/// quoted string or a URL, is a value with no key.
fn split_key(text: &str) -> (&str, &str) {
    if text.starts_with(['"', '\'', '[', '{']) {
        return ("", text);
    }
    let colon = text.char_indices().find(|(at, c)| {
        *c == ':'
            && text[at + 1..]
                .chars()
                .next()
                .is_none_or(char::is_whitespace)
    });
    match colon {
        Some((at, _))
            if !text[..at].is_empty()
                && text[..at]
                    .chars()
                    .all(|c| c.is_alphanumeric() || matches!(c, '_' | '-' | '.' | '@')) =>
        {
            (&text[..at], text[at + 1..].trim())
        }
        _ => ("", text),
    }
}

pub(super) fn read(text: &str) -> Vec<Entry> {
    let mut entries = Vec::new();
    let mut lines = text.lines().peekable();
    while let Some(line) = lines.next() {
        let content = line.trim();
        if content.is_empty() || content.starts_with('#') || content == "---" || content == "..." {
            continue;
        }
        let written = line.len() - line.trim_start().len();
        let mut indent = written;
        let mut rest = content;
        while let Some(after) = rest
            .strip_prefix("- ")
            .or_else(|| (rest == "-").then_some(""))
        {
            indent += 2;
            rest = after.trim_start();
        }
        let (key, value) = split_key(rest);
        let mut value = unquote(value);
        if matches!(value.as_str(), "|" | ">" | "|-" | ">-" | "|+" | ">+") {
            let mut block = Vec::new();
            while let Some(next) = lines.peek() {
                let deeper = next.len() - next.trim_start().len() > written;
                if !next.trim().is_empty() && !deeper {
                    break;
                }
                block.push(next.trim());
                lines.next();
            }
            value = block.join(" ").trim().to_owned();
        }
        entries.push(Entry {
            indent,
            key: key.to_owned(),
            value,
        });
        if entries.len() >= 2_000 {
            break;
        }
    }
    entries
}

/// The entries under `entries[at]`.
pub(super) fn children(entries: &[Entry], at: usize) -> &[Entry] {
    let indent = entries[at].indent;
    let end = entries[at + 1..]
        .iter()
        .position(|entry| entry.indent <= indent)
        .map_or(entries.len(), |next| at + 1 + next);
    &entries[at + 1..end]
}

/// The entry `path` names, one key for each level, with what is under it.
pub(super) fn find<'a>(entries: &'a [Entry], path: &[&str]) -> Option<(&'a Entry, &'a [Entry])> {
    let mut scope = entries;
    let mut found = None;
    for key in path {
        let level = scope.iter().map(|entry| entry.indent).min()?;
        let at = scope
            .iter()
            .position(|entry| entry.indent == level && entry.key == *key)?;
        found = Some((&scope[at], children(scope, at)));
        scope = children(scope, at);
    }
    found
}

/// The value at `path` when it is one piece of text.
pub(super) fn text(entries: &[Entry], path: &[&str]) -> Option<String> {
    find(entries, path)
        .map(|(entry, _)| entry.value.clone())
        .filter(|value| !value.is_empty() && !value.starts_with(['[', '{']))
}

/// Whether the key at `path` is switched on.
pub(super) fn truthy(entries: &[Entry], path: &[&str]) -> bool {
    text(entries, path)
        .is_some_and(|value| matches!(value.to_ascii_lowercase().as_str(), "true" | "yes" | "on"))
}

/// A flow list `[a, b]` as its items.
fn flow(value: &str) -> Option<Vec<String>> {
    let inside = value.strip_prefix('[')?.strip_suffix(']')?;
    Some(
        inside
            .split(',')
            .map(unquote)
            .filter(|item| !item.is_empty())
            .collect(),
    )
}

/// The values at `path`: one, a list of them, or for a list of records the
/// value each gives under one of `named`. Authors are written all three ways.
pub(super) fn list(entries: &[Entry], path: &[&str], named: &[&str]) -> Vec<String> {
    let Some((entry, under)) = find(entries, path) else {
        return Vec::new();
    };
    if !entry.value.is_empty() {
        return flow(&entry.value).unwrap_or_else(|| vec![entry.value.clone()]);
    }
    under
        .iter()
        .filter(|item| !item.value.is_empty() && !item.value.starts_with(['[', '{']))
        .filter(|item| item.key.is_empty() || named.contains(&item.key.as_str()))
        .map(|item| item.value.clone())
        .collect()
}

/// Every key written anywhere under `path`, and every value: enough to tell
/// which formats a paper is rendered to, however the list is laid out.
pub(super) fn words(entries: &[Entry], path: &[&str]) -> Vec<String> {
    let Some((entry, under)) = find(entries, path) else {
        return Vec::new();
    };
    let mut words = vec![entry.value.to_ascii_lowercase()];
    for item in under {
        words.push(item.key.to_ascii_lowercase());
        words.push(item.value.to_ascii_lowercase());
    }
    words.retain(|word| !word.is_empty());
    words
}
