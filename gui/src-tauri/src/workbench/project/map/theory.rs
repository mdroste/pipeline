//! Theorem-like statements, and the proofs and statements that rely on them.
//!
//! This reads which statement a proof cites, never whether a proof is right.
//! Environments come from `\newtheorem` and `\declaretheorem`, with the usual
//! names as a fallback when a class defines them.

use super::paper::{label, reference, Document};
use super::tex::{self, regex};
use super::{ProofSpan, Statement};
use regex::Regex;
use std::collections::HashMap;
use std::sync::OnceLock;

/// The kinds a theory paper's argument is built from. Remarks, examples and
/// exercises are left out: nothing relies on them.
const KINDS: &[&str] = &[
    "Theorem",
    "Lemma",
    "Proposition",
    "Corollary",
    "Assumption",
    "Definition",
    "Claim",
    "Conjecture",
    "Hypothesis",
    "Axiom",
    "Condition",
    "Result",
];

/// Common environment names, for classes that define them without
/// `\newtheorem` in the source.
const FALLBACK: &[(&str, &str)] = &[
    ("theorem", "Theorem"),
    ("thm", "Theorem"),
    ("lemma", "Lemma"),
    ("lem", "Lemma"),
    ("proposition", "Proposition"),
    ("prop", "Proposition"),
    ("corollary", "Corollary"),
    ("cor", "Corollary"),
    ("assumption", "Assumption"),
    ("definition", "Definition"),
    ("defn", "Definition"),
    ("claim", "Claim"),
    ("conjecture", "Conjecture"),
    ("hypothesis", "Hypothesis"),
];

/// The most statements read, so a generated appendix cannot flood the card.
const MAX_STATEMENTS: usize = 300;

fn new_theorem() -> &'static Regex {
    static PATTERN: OnceLock<Regex> = OnceLock::new();
    regex(
        &PATTERN,
        r"\\newtheorem\*?\s*\{([A-Za-z@*]+)\}\s*(?:\[[^\]]*\])?\s*\{([^{}]*)\}",
    )
}

fn declare_theorem() -> &'static Regex {
    static PATTERN: OnceLock<Regex> = OnceLock::new();
    regex(
        &PATTERN,
        r"\\declaretheorem\s*(?:\[([^\]]*)\])?\s*\{([A-Za-z@*]+)\}\s*(?:\[([^\]]*)\])?",
    )
}

fn begin() -> &'static Regex {
    static PATTERN: OnceLock<Regex> = OnceLock::new();
    regex(&PATTERN, r"\\begin\{([A-Za-z@]+\*?)\}")
}

/// A statement kind's name as the reader sees it, when it is one the
/// argument is built from.
fn kind_of(display: &str) -> Option<&'static str> {
    let display = tex::plain(display, 40);
    let first = display.split_whitespace().next()?;
    KINDS
        .iter()
        .find(|kind| kind.eq_ignore_ascii_case(first))
        .copied()
}

/// Environment name to kind, from the source's own definitions.
fn kinds(text: &str) -> HashMap<String, &'static str> {
    let mut kinds: HashMap<String, &'static str> = HashMap::new();
    for found in new_theorem().captures_iter(text) {
        if let Some(kind) = kind_of(&found[2]) {
            kinds.insert(found[1].trim_end_matches('*').to_owned(), kind);
        }
    }
    for found in declare_theorem().captures_iter(text) {
        let options = [found.get(1), found.get(3)]
            .into_iter()
            .flatten()
            .map(|option| option.as_str())
            .collect::<Vec<_>>()
            .join(",");
        let name = options
            .split(',')
            .find_map(|option| option.trim().strip_prefix("name"))
            .and_then(|rest| rest.trim_start().strip_prefix('='))
            .map(|name| name.trim().trim_matches(['{', '}']).to_owned())
            .unwrap_or_else(|| found[2].to_owned());
        if let Some(kind) = kind_of(&name) {
            kinds.insert(found[2].trim_end_matches('*').to_owned(), kind);
        }
    }
    for (name, kind) in FALLBACK {
        kinds.entry((*name).to_owned()).or_insert(kind);
    }
    kinds
}

/// Where `\end{name}` closes the environment opened just before `from`.
fn close(text: &str, name: &str, from: usize, to: usize) -> usize {
    let open = format!("\\begin{{{name}}}");
    let close = format!("\\end{{{name}}}");
    let mut depth = 1;
    let mut at = from;
    loop {
        let next_close = text[at..to].find(&close).map(|i| at + i);
        let next_open = text[at..to].find(&open).map(|i| at + i);
        match (next_open, next_close) {
            (Some(open_at), Some(close_at)) if open_at < close_at => {
                depth += 1;
                at = open_at + open.len();
            }
            (_, Some(close_at)) => {
                depth -= 1;
                at = close_at + close.len();
                if depth == 0 {
                    return at;
                }
            }
            (_, None) => return to,
        }
    }
}

/// Labels cited in `text`.
fn cited(text: &str) -> Vec<String> {
    let mut labels = Vec::new();
    for found in reference().captures_iter(text) {
        let names = found.get(2).or(found.get(3)).expect("group");
        for name in names.as_str().split(',').map(str::trim) {
            if !name.is_empty() && !labels.iter().any(|known| known == name) {
                labels.push(name.to_owned());
            }
        }
    }
    labels
}

/// Sectioning, of any level: a proof under a heading of its own is not the
/// proof of whatever statement happens to come before it.
fn heading() -> &'static Regex {
    static PATTERN: OnceLock<Regex> = OnceLock::new();
    regex(
        &PATTERN,
        r"\\(?:chapter|(?:sub){0,2}section|(?:sub)?paragraph|appendix)\b\*?|\\begin\{appendi(?:x|ces)\}",
    )
}

/// `Theorem 1` or `Lemmas A.2` typed out, as kind and number.
fn typed(text: &str) -> Option<(&'static str, String)> {
    static PATTERN: OnceLock<Regex> = OnceLock::new();
    regex(
        &PATTERN,
        r"\b([A-Z][a-z]+?)s?\.?(?:~|\s|\\,|\\ )+([A-Z]{0,2}\.?\d+(?:\.\d+)*)",
    )
    .captures_iter(text)
    .find_map(|found| Some((kind_of(&found[1])?, found[2].to_owned())))
}

struct Found {
    statement: Statement,
    end: usize,
    cites: Vec<String>,
    /// The macro that prints a `restatable` statement again.
    again: Option<String>,
}

/// The statement a proof's title or heading names: one it cites, the first
/// without a proof when it cites several, or one whose kind and number in
/// LaTeX's last run it gives.
fn named(found: &[Found], text: &str) -> Option<usize> {
    let cites: Vec<usize> = cited(text)
        .iter()
        .filter_map(|name| {
            found
                .iter()
                .position(|item| item.statement.label.as_ref() == Some(name))
        })
        .collect();
    let open = cites
        .iter()
        .find(|&&index| found[index].statement.proof.is_none());
    if let Some(index) = open.or(cites.first()) {
        return Some(*index);
    }
    let (kind, number) = typed(text)?;
    found.iter().position(|item| {
        item.statement.kind == kind && item.statement.number.as_deref() == Some(&number)
    })
}

/// Which statement the proof at `start` belongs to: the one its title names,
/// the one printed again just above it, the one the heading above it names,
/// or the statement before it when no heading stands between them. `None`
/// when nothing says, which is better than a guess. `headings` are where each
/// heading's command starts and ends.
fn owner(
    text: &str,
    found: &[Found],
    headings: &[(usize, usize)],
    start: usize,
    title: Option<&str>,
) -> Option<usize> {
    if let Some(index) = title.and_then(|title| named(found, title)) {
        return Some(index);
    }
    let before = found.iter().rposition(|item| item.end <= start);
    let heading = headings
        .partition_point(|(from, _)| *from < start)
        .checked_sub(1)
        .map(|index| headings[index])
        .filter(|(from, _)| before.is_none_or(|index| found[index].end <= *from));
    let from = heading
        .map(|(_, end)| end)
        .or(before.map(|index| found[index].end))?;
    let again = tex::commands(&text[from..start])
        .filter_map(|(name, _, _)| {
            found
                .iter()
                .position(|item| item.again.as_deref() == Some(name))
        })
        .last();
    if again.is_some() {
        return again;
    }
    if heading.is_some() {
        let mut at = from;
        while let Some((_, next)) = tex::bracketed(text, at) {
            at = next;
        }
        return tex::braced(text, at).and_then(|(title, _)| named(found, title));
    }
    before.filter(|&index| {
        let statement = &found[index].statement;
        let other = title.and_then(typed).is_some_and(|(kind, number)| {
            let known = statement.number.as_ref();
            statement.kind != kind || known.is_some_and(|known| *known != number)
        });
        statement.proof.is_none() && !other
    })
}

/// The paper's statements in order, each with its proof and what it uses.
pub(super) fn statements(document: &Document, body: usize, end: usize) -> Vec<Statement> {
    let flat = &document.flat;
    let text = flat.text.as_str();
    let kinds = kinds(&text[..body]);
    let mut found: Vec<Found> = Vec::new();
    let mut proofs: Vec<(usize, usize, Option<String>)> = Vec::new();
    let headings: Vec<(usize, usize)> = heading()
        .find_iter(&text[body..end])
        .map(|found| (body + found.start(), body + found.end()))
        .collect();
    let mut at = body;
    while let Some(opened) = begin().captures(&text[at..end]) {
        let whole = opened.get(0).expect("match");
        let start = at + whole.start();
        let after = at + whole.end();
        let name = opened[1].to_owned();
        let base = name.trim_end_matches('*');
        if base == "proof" {
            let finish = close(text, &name, after, end);
            let title = tex::bracketed(text, after).map(|(title, _)| title.to_owned());
            proofs.push((start, finish, title));
            at = finish;
            continue;
        }
        let title = tex::bracketed(text, after);
        // `\begin{restatable}[title]{lemma}{single}` is a lemma that
        // `\single*` prints again.
        let (base, again) = if base == "restatable" {
            let kind = tex::braced(text, title.map_or(after, |(_, next)| next));
            let again = kind.and_then(|(_, next)| tex::braced(text, next));
            (
                kind.map_or("", |(kind, _)| kind.trim()),
                again.map(|(name, _)| name.trim().to_owned()),
            )
        } else {
            (base, None)
        };
        let Some(kind) = kinds.get(base) else {
            at = after;
            continue;
        };
        let finish = close(text, &name, after, end);
        let inside = &text[after..finish];
        let title = title
            .map(|(title, _)| tex::plain(title, 100))
            .filter(|title| !title.is_empty());
        let label_name = label()
            .captures(inside)
            .map(|found| found[1].trim().to_owned());
        let (path, line) = flat.locate(start);
        let (last_path, last_line) = flat.locate(finish.saturating_sub(1));
        found.push(Found {
            statement: Statement {
                id: format!("st{}", found.len() + 1),
                kind: (*kind).to_owned(),
                number: label_name
                    .as_ref()
                    .and_then(|name| document.aux.get(name))
                    .map(|(number, _)| number.clone()),
                label: label_name,
                title,
                path: path.to_owned(),
                line,
                to: if last_path == path { last_line } else { line },
                section: document.section_at(start).map(str::to_owned),
                proof: None,
                uses: Vec::new(),
            },
            end: finish,
            cites: cited(inside),
            again,
        });
        if found.len() >= MAX_STATEMENTS {
            break;
        }
        // Statements may hold a proof sketch; read past the whole statement.
        at = finish;
    }

    for (start, finish, title) in proofs {
        let Some(owner) = owner(text, &found, &headings, start, title.as_deref()) else {
            continue;
        };
        // A second proof of the same statement adds what it cites; the
        // first one stays the place to reread.
        if found[owner].statement.proof.is_none() {
            let (path, line) = flat.locate(start);
            let (last_path, last_line) = flat.locate(finish.saturating_sub(1));
            found[owner].statement.proof = Some(ProofSpan {
                path: path.to_owned(),
                line,
                to: if last_path == path { last_line } else { line },
            });
        }
        let cites = cited(&text[start..finish]);
        found[owner].cites.extend(cites);
    }

    let by_label: HashMap<String, String> = found
        .iter()
        .filter_map(|item| {
            item.statement
                .label
                .clone()
                .map(|name| (name, item.statement.id.clone()))
        })
        .collect();
    found
        .into_iter()
        .map(|mut item| {
            let own = item.statement.id.clone();
            for name in &item.cites {
                if let Some(id) = by_label.get(name) {
                    if *id != own && !item.statement.uses.contains(id) {
                        item.statement.uses.push(id.clone());
                    }
                }
            }
            item.statement
        })
        .collect()
}
