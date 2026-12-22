//! Writes one suggestion into the LaTeX. Only the words that differ change, so
//! a citation, a cross-reference, or a number from a macro stays as written.
//! When the difference touches something the suggestion can't spell out, the
//! change is refused for the author to make by hand.

use super::align::{align, Fate, Match};
use super::tokens::{self, Kind, Token, TEXT};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::ops::Range;

/// Why a suggestion was not written into the LaTeX.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Reason {
    /// The passage isn't in the source, or reads differently there.
    NotFound,
    /// It is there more than once and nothing tells the copies apart.
    Several,
    /// It changes or moves a citation or cross-reference.
    Reference,
    /// It changes text that a command prints.
    Macro,
    /// A footnote hangs from the text it changes.
    Note,
    /// It adds or moves a formula.
    Formula,
    /// Formatting or a comment sits inside the text it changes.
    Formatting,
    /// Another accepted edit changes the same text.
    Overlap,
}

/// One replacement in the source, in bytes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Splice {
    pub range: Range<usize>,
    pub text: String,
}

/// A passage or suggestion with its tokens.
pub(super) struct Text<'a> {
    pub raw: &'a str,
    pub tokens: Vec<Token>,
}

pub(super) struct Source<'a> {
    pub raw: &'a str,
    /// The same bytes with comments blanked.
    pub clean: &'a str,
    pub tokens: &'a [Token],
    /// How the paper writes each formula in it.
    pub formulas: &'a HashMap<String, String>,
}

/// What a citation, cross-reference, or macro in the passage prints, so it can
/// move with the words around it.
struct Printed {
    /// Its tokens in the passage.
    run: Range<usize>,
    /// The word before them, such as "Table".
    after: String,
    kind: Kind,
    /// Its writing in the source.
    written: String,
}

fn printed(source: &Source, old: &Text, found: &Match) -> Vec<Printed> {
    let mut all: Vec<(usize, Range<usize>)> = Vec::new();
    for (at, fate) in found.fates.iter().enumerate() {
        let Fate::Inside(token) = fate else { continue };
        match all.last_mut() {
            Some((last, run)) if last == token && run.end == at => run.end += 1,
            _ => all.push((*token, at..at + 1)),
        }
    }
    all.into_iter()
        .map(|(token, run)| {
            let token = &source.tokens[token];
            let mut written = source.raw[token.start..token.end].to_string();
            if written.ends_with(|c: char| c.is_ascii_alphabetic()) {
                // A bare command would swallow the space after it.
                written.push_str("{}");
            }
            Printed {
                after: word_before(&old.tokens, run.start),
                run,
                kind: token.kind,
                written,
            }
        })
        .collect()
}

fn word_before(tokens: &[Token], at: usize) -> String {
    at.checked_sub(1)
        .map(|before| tokens[before].key.to_lowercase())
        .unwrap_or_default()
}

/// The one thing the tokens at `at` stand for, and how many they are.
fn carried<'a>(
    known: &'a [Printed],
    old: &[Token],
    new: &[Token],
    at: usize,
    end: usize,
) -> Option<(&'a Printed, usize)> {
    let fits = |item: &&Printed| {
        let run = &old[item.run.clone()];
        at + run.len() <= end
            && run
                .iter()
                .any(|token| token.kind == Kind::Word || token.key == "?")
            && run.iter().zip(&new[at..]).all(|(a, b)| a.same(b))
    };
    // "Table 3" is the same table; a 3 elsewhere is only a number.
    let beside = |item: &&Printed| {
        let next = new.get(at + item.run.len());
        item.after == word_before(new, at)
            || (item.kind != Kind::Reference
                && next.is_some_and(|next| old.get(item.run.end).is_some_and(|t| t.same(next))))
    };
    let one = |found: Vec<&'a Printed>| {
        let first = *found.first()?;
        found
            .iter()
            .all(|item| item.written == first.written)
            .then(|| (first, first.run.len()))
    };
    let telling = |item: &&Printed| item.run.len() > 2;
    let found: Vec<&Printed> = known.iter().filter(fits).collect();
    one(found.iter().copied().filter(beside).collect())
        .or_else(|| one(found.into_iter().filter(telling).collect()))
}

/// Whether `tokens`, typed as they are, would stand in for a citation or
/// cross-reference.
fn stands_for_reference(tokens: &[Token], at: usize, before: &str) -> bool {
    const NAMES: [&str; 12] = [
        "figure",
        "figures",
        "fig",
        "table",
        "tables",
        "section",
        "sections",
        "equation",
        "equations",
        "eq",
        "appendix",
        "footnote",
    ];
    let token = &tokens[at];
    if token.key == "?" {
        let next = |step: usize| tokens.get(at + step).map(|token| token.key.as_str());
        return next(1) == Some("?") || (before == "(" && next(1) == Some(")"));
    }
    token.kind == Kind::Word
        && NAMES.contains(&before)
        && token.key.contains(|c: char| c.is_ascii_digit())
}

/// Stretches that differ, as ranges of the old and the new tokens.
fn differences(old: &[Token], new: &[Token]) -> Vec<(Range<usize>, Range<usize>)> {
    let (n, m) = (old.len(), new.len());
    let at = |i: usize, j: usize| i * (m + 1) + j;
    let mut common = vec![0u32; (n + 1) * (m + 1)];
    for i in (0..n).rev() {
        for j in (0..m).rev() {
            common[at(i, j)] = if old[i].same(&new[j]) {
                common[at(i + 1, j + 1)] + 1
            } else {
                common[at(i + 1, j)].max(common[at(i, j + 1)])
            };
        }
    }
    let mut found: Vec<(Range<usize>, Range<usize>)> = Vec::new();
    let (mut i, mut j) = (0, 0);
    while i < n || j < m {
        if i < n && j < m && old[i].same(&new[j]) {
            (i, j) = (i + 1, j + 1);
            continue;
        }
        let start = (i, j);
        while i < n || j < m {
            if i < n && j < m && old[i].same(&new[j]) {
                break;
            }
            if j == m || (i < n && common[at(i + 1, j)] >= common[at(i, j + 1)]) {
                i += 1;
            } else {
                j += 1;
            }
        }
        found.push((start.0..i, start.1..j));
    }
    found
}

fn space_before(text: &str) -> &str {
    &text[..text.len() - text.trim_start().len()]
}

fn space_after(text: &str) -> &str {
    &text[text.trim_end().len()..]
}

/// Leave out of `range` a group that closes right where it starts, and one
/// that opens right where it ends: `\emph{word}` stays whole beside a change.
fn outside_groups(source: &str, range: Range<usize>) -> Range<usize> {
    let mut start = range.start;
    while start < range.end && source[start..].starts_with('}') {
        start += 1;
    }
    let mut end = range.end;
    while let Some(before) = source[start..end].strip_suffix('{') {
        let command = before.trim_end_matches(|c: char| c.is_ascii_alphabetic());
        let name = &before[command.len()..];
        end = start
            + match command.strip_suffix('\\') {
                Some(before) if TEXT.contains(&name) => before.len(),
                _ => return start..end,
            };
    }
    start..end
}

/// Whether what lies between printed tokens is only spacing.
fn only_spacing(text: &str) -> bool {
    let mut rest = text;
    while let Some(c) = rest.chars().next() {
        if c.is_whitespace() || c == '~' {
            rest = &rest[c.len_utf8()..];
        } else if let Some(next) = ["\\ ", "\\,", "\\;", "\\:", "\\/", "\\-"]
            .iter()
            .find_map(|space| rest.strip_prefix(space))
        {
            rest = next;
        } else {
            return false;
        }
    }
    true
}

/// Plain text as LaTeX, with what it takes from elsewhere in the passage in
/// the source's own writing.
fn to_tex(
    source: &Source,
    old: &Text,
    text: &Text,
    range: Range<usize>,
    bytes: Range<usize>,
    known: &[Printed],
) -> Result<String, Reason> {
    let mut out = String::new();
    let mut from = bytes.start;
    // PDF text has spaces around a formula that print nothing.
    let gap = |out: &mut String, from: usize, to: usize| {
        let formula = text.raw[..from].ends_with('$')
            && text.raw[to..].starts_with([')', ']', ',', '.', ';', ':', '?', '!']);
        if text.raw[from..to].contains(char::is_whitespace)
            && !out.ends_with([' ', '(', '['])
            && !formula
        {
            out.push(' ');
        }
    };
    let mut at = range.start;
    while at < range.end {
        let token = &text.tokens[at];
        gap(&mut out, from, token.start);
        if let Some((item, count)) = carried(known, &old.tokens, &text.tokens, at, range.end) {
            out.push_str(&item.written);
            at += count;
            from = text.tokens[at - 1].end;
            continue;
        }
        if stands_for_reference(&text.tokens, at, &word_before(&text.tokens, at)) {
            return Err(Reason::Reference);
        }
        let raw = &text.raw[token.start..token.end];
        match token.kind {
            Kind::Word => out.push_str(raw),
            Kind::Math => {
                out.push_str(source.formulas.get(&token.key).ok_or(Reason::Formula)?);
            }
            Kind::Note => return Err(Reason::Note),
            Kind::Mark => match raw {
                "%" | "&" | "#" | "_" | "$" => {
                    out.push('\\');
                    out.push_str(raw);
                }
                "“" | "«" | "„" => out.push_str("``"),
                "”" | "»" => out.push_str("''"),
                "‘" | "‚" => out.push('`'),
                "’" => out.push('\''),
                "\"" => {
                    let opens = out
                        .chars()
                        .next_back()
                        .map_or(token.start == 0, |c| c.is_whitespace() || c == '(');
                    out.push_str(if opens { "``" } else { "''" });
                }
                "—" => out.push_str("---"),
                "–" => out.push_str("--"),
                "−" => out.push_str("$-$"),
                "…" | "..." => out.push_str("\\ldots{}"),
                "‐" | "‑" => out.push('-'),
                "\\" | "^" | "~" | "{" | "}" => return Err(Reason::Formatting),
                other => out.push_str(other),
            },
            Kind::Reference | Kind::Macro | Kind::Break => return Err(Reason::Formatting),
        }
        from = token.end;
        at += 1;
    }
    gap(&mut out, from, bytes.end);
    Ok(out)
}

/// Take the text at `range` out, with the space or the line it leaves behind.
fn without(source: &str, range: Range<usize>) -> Splice {
    let line_start = source[..range.start].rfind('\n').map_or(0, |at| at + 1);
    let line_end = source[range.end..]
        .find('\n')
        .map_or(source.len(), |at| range.end + at);
    let before_blank = source[line_start..range.start].trim().is_empty();
    let after = &source[range.end..line_end];
    let range = if before_blank && after.trim().is_empty() {
        // The whole line goes: a blank one would end the paragraph.
        line_start..(line_end + 1).min(source.len())
    } else if !after.starts_with(char::is_whitespace) || after.trim().is_empty() {
        // At the end of a line or a group, the space before it goes.
        range.start - space_after(&source[line_start..range.start]).len()..range.end
    } else {
        range.start..range.end + space_before(after).len()
    };
    Splice {
        range,
        text: String::new(),
    }
}

/// The splices that turn `old`, found in the source at `found`, into `new`.
/// `tex` says the passage was itself read as LaTeX.
pub(super) fn rewrite(
    source: &Source,
    old: &Text,
    new: &Text,
    found: &Match,
    tex: bool,
) -> Result<Vec<Splice>, Reason> {
    let bytes = |at: usize| source.tokens[at].start..source.tokens[at].end;
    let whole = bytes(found.span.start).start..bytes(found.span.end - 1).end;
    let mut splices = Vec::new();
    let differences = differences(&old.tokens, &new.tokens);
    let known = printed(source, old, found);
    // The new tokens that are typed rather than carried over.
    let mut typed = Vec::new();
    for (_, added) in &differences {
        let mut at = added.start;
        while at < added.end {
            match carried(&known, &old.tokens, &new.tokens, at, added.end) {
                Some((_, count)) => at += count,
                None => {
                    typed.push(at);
                    at += 1;
                }
            }
        }
    }
    for (gone, added) in differences.iter().cloned() {
        // The source between the last token kept before and the first after.
        let left = match gone.start.checked_sub(1) {
            None => None,
            Some(before) => Some(found.fates[before].at().ok_or(Reason::NotFound)?),
        };
        let right = match found.fates.get(gone.end) {
            None => None,
            Some(fate) => Some(fate.at().ok_or(Reason::NotFound)?),
        };
        if left.is_some() && left == right {
            // The change is inside what one citation or macro prints.
            return Err(match source.tokens[left.unwrap_or_default()].kind {
                Kind::Macro => Reason::Macro,
                Kind::Math => Reason::Formula,
                _ => Reason::Reference,
            });
        }
        let from = left.map_or(found.span.start, |at| at + 1);
        let to = right.unwrap_or(found.span.end);
        if from > to {
            return Err(Reason::NotFound);
        }
        let region = outside_groups(
            source.clean,
            left.map_or(whole.start, |at| bytes(at).end)
                ..right.map_or(whole.end, |at| bytes(at).start),
        );
        if source.raw[region.clone()] != source.clean[region.clone()] {
            return Err(Reason::Formatting);
        }
        // Nothing hidden may go or be cut in two along with the words.
        let mut cursor = region.start;
        for at in from..to {
            let token = &source.tokens[at];
            if token.start < cursor || !only_spacing(&source.clean[cursor..token.start]) {
                return Err(Reason::Formatting);
            }
            cursor = token.end;
            let shown: Vec<usize> = (0..found.fates.len())
                .filter(|i| found.fates[*i].at() == Some(at))
                .collect();
            let reason = match token.kind {
                Kind::Break => return Err(Reason::Formatting),
                Kind::Note => Reason::Note,
                Kind::Reference => Reason::Reference,
                Kind::Macro => Reason::Macro,
                Kind::Math if shown.iter().any(|i| found.fates[*i] == Fate::Inside(at)) => {
                    Reason::Formula
                }
                _ => continue,
            };
            // It goes only with all the passage shows of it, and never to
            // come back as typed text.
            let retyped = !tex
                && shown.iter().any(|i| {
                    let token = &old.tokens[*i];
                    let telling = token.key.chars().count() > 3
                        || (token.key.len() > 1 && reason != Reason::Reference);
                    token.kind == Kind::Word
                        && telling
                        && typed.iter().any(|at| new.tokens[*at].same(token))
                });
            let number = !tex
                && reason == Reason::Macro
                && typed.iter().any(|at| {
                    added.contains(at)
                        && new.tokens[*at]
                            .key
                            .starts_with(|c: char| c.is_ascii_digit())
                });
            if shown.is_empty() || shown.iter().any(|i| !gone.contains(i)) || retyped || number {
                return Err(reason);
            }
        }
        if !only_spacing(&source.clean[cursor..region.end]) {
            return Err(Reason::Formatting);
        }
        let slice = added
            .start
            .checked_sub(1)
            .map_or(0, |at| new.tokens[at].end)
            ..new
                .tokens
                .get(added.end)
                .map_or(new.raw.len(), |token| token.start);
        let text = if tex {
            new.raw[slice].to_string()
        } else {
            to_tex(source, old, new, added.clone(), slice, &known)?
        };
        splices.push(spaced(source.raw, region, text));
    }
    if new.tokens.is_empty() {
        // A footnote left with no text goes with its command.
        let note = found.span.start.checked_sub(1).map(|at| &source.tokens[at]);
        let alone = source
            .tokens
            .get(found.span.end)
            .is_none_or(|token| token.kind == Kind::Break);
        return Ok(vec![match note {
            Some(note) if alone && note.kind == Kind::Break && note.key == "note" => Splice {
                range: note.start..note.end,
                text: String::new(),
            },
            _ => without(source.raw, whole),
        }]);
    }
    check(source, new, found, &whole, &splices)?;
    Ok(splices)
}

/// Keep the source's own spacing, such as a line break or a tie, where the
/// new text has a space.
fn spaced(source: &str, range: Range<usize>, text: String) -> Splice {
    let old = &source[range.clone()];
    let (lead, trail) = (space_before(old), space_after(old));
    let body = text.trim();
    let starts = text.starts_with(char::is_whitespace);
    let ends = text.ends_with(char::is_whitespace);
    let spacing = |kept: &str, wanted: bool| match (wanted, kept.is_empty()) {
        (false, _) => String::new(),
        (true, true) => " ".to_string(),
        (true, false) => kept.to_string(),
    };
    let text = if body.is_empty() {
        spacing(if lead.is_empty() { trail } else { lead }, starts || ends)
    } else if old.trim().is_empty() {
        format!("{}{body}{}", spacing(lead, starts), spacing("", ends))
    } else {
        format!("{}{body}{}", spacing(lead, starts), spacing(trail, ends))
    };
    Splice { range, text }
}

/// Read the result back: it has to say what the suggestion says, give or take
/// what already differed.
fn check(
    source: &Source,
    new: &Text,
    found: &Match,
    whole: &Range<usize>,
    splices: &[Splice],
) -> Result<(), Reason> {
    let mut written = source.clean[whole.clone()].to_string();
    for splice in splices.iter().rev() {
        written.replace_range(
            splice.range.start - whole.start..splice.range.end - whole.start,
            &splice.text,
        );
    }
    let tokens = tokens::tex(&written);
    let end = tokens
        .iter()
        .position(|token| token.kind == Kind::Break)
        .unwrap_or(tokens.len());
    let reads = align(&new.tokens, &tokens[..end], 0).ok_or(Reason::NotFound)?;
    let extra = end - reads.span.len();
    if extra == 0 && reads.cost <= found.cost + 0.35 {
        Ok(())
    } else {
        Err(Reason::Formatting)
    }
}
