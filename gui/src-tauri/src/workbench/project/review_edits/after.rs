//! What follows a sentence that a change takes out. A note, a citation, or an
//! index entry right after it would pass to the sentence before, so the change
//! is left for the author to make by hand.

use super::super::map::tex::braced;
use super::align::Match;
use super::rewrite::{spacing, Reason, Source, Text};
use super::tokens::{math_key, Kind, Token, QUIET, TEXT};
use std::ops::Range;

fn is_stop(token: &Token) -> bool {
    token.kind == Kind::Mark && matches!(token.key.as_str(), "." | "!" | "?" | "…")
}

/// Why the passage's last sentence can't go: a note, a citation, or an index
/// entry follows it and would pass to the sentence before.
pub(super) fn left_behind(source: &Source, old: &Text, found: &Match) -> Option<Reason> {
    // Commands that leave what follows them where it is.
    const CLOSE: [&str; 6] = [
        "\\protect",
        "\\relax",
        "\\unskip",
        "\\ignorespaces",
        "\\nobreak",
        "\\label",
    ];
    let end = source.tokens[found.span.end - 1].end;
    let mut at = end;
    // Whether a space comes before what follows.
    let mut apart = false;
    loop {
        let space = spacing(&source.clean[at..]);
        apart |= space > 0;
        at += space;
        let rest = &source.clean[at..];
        let Some(length) = unseen(rest) else {
            break;
        };
        apart |= rest.starts_with('\\') && !CLOSE.iter().any(|name| rest.starts_with(name));
        at += length;
    }
    let rest = &source.clean[at..];
    if let Some(length) = raised_mark(rest) {
        // "$^{13}$C" opens the next sentence, and a mark after an empty line
        // the next note.
        let mut lines = source.raw[end..at].split('\n').skip(1).peekable();
        let mut broken = false;
        while let Some(line) = lines.next() {
            broken |= lines.peek().is_some() && line.trim().is_empty();
        }
        let carries_on = rest[length..].starts_with(|c: char| c.is_alphanumeric() || c == '$');
        return (!(broken || apart && carries_on)).then_some(Reason::Note);
    }
    let name = rest.strip_prefix('\\').unwrap_or_default();
    let name = &name[..name.bytes().take_while(u8::is_ascii_alphabetic).count()];
    match name {
        "footnotetext" | "endnotetext" | "tnote" => return Some(Reason::Note),
        "index" if !apart => return Some(Reason::Formatting),
        _ => {}
    }
    let index = (found.span.end..source.tokens.len())
        .take_while(|index| {
            let token = &source.tokens[*index];
            token.kind != Kind::Break && (end..=at).contains(&token.start)
        })
        .find(|index| source.tokens[*index].start == at)?;
    let next = &source.tokens[index];
    match next.kind {
        Kind::Note => Some(Reason::Note),
        Kind::Reference => {
            // After a stop and a space it may open the next sentence instead.
            let stopped = old
                .tokens
                .iter()
                .rfind(|token| !matches!(token.key.as_str(), "\"" | "'" | ")" | "note"))
                .is_some_and(is_stop);
            let opens = source.tokens.get(index + 1).is_some_and(|after| {
                let between = source.clean.get(next.end..after.start).unwrap_or_default();
                between.matches('\n').count() < 2
                    && match after.kind {
                        Kind::Word => after.key.starts_with(char::is_lowercase),
                        Kind::Break => false,
                        _ => !is_stop(after),
                    }
            });
            (!(apart && stopped && opens)).then_some(Reason::Reference)
        }
        _ => None,
    }
}

/// Whether the passage's last sentence goes while others stay, as when a new
/// version of two sentences is only the first of them.
pub(super) fn drops_last_sentence(
    old: &[Token],
    new: &[Token],
    differences: &[(Range<usize>, Range<usize>)],
) -> bool {
    let starts = |tokens: &[Token]| -> Vec<usize> {
        (1..tokens.len())
            .filter(|at| {
                is_stop(&tokens[at - 1])
                    && tokens[*at].kind == Kind::Word
                    && tokens[*at].key.starts_with(char::is_uppercase)
            })
            .collect()
    };
    let sentences = starts(old);
    let Some(last) = sentences.last().copied() else {
        return false;
    };
    let words: Vec<usize> = (last..old.len())
        .filter(|at| old[*at].kind == Kind::Word)
        .collect();
    let kept = words
        .iter()
        .filter(|at| !differences.iter().any(|(gone, _)| gone.contains(at)))
        .count();
    // A word or two in common isn't the sentence.
    starts(new).len() < sentences.len() && kept * 4 < words.len()
}

/// The length of what `text` starts with when it shows nothing of its own: a
/// brace, a space of some width, a setting, or a command that only formats what
/// follows. A label is one, since it names the section and not the sentence.
fn unseen(text: &str) -> Option<usize> {
    if text.starts_with(['{', '}']) {
        return Some(1);
    }
    let rest = text.strip_prefix('\\')?;
    if rest.starts_with('!') {
        return Some(2);
    }
    let length = rest.bytes().take_while(u8::is_ascii_alphabetic).count();
    let name = &rest[..length];
    let end = 1 + length;
    match name {
        "label" | "hspace" | "vspace" => {
            let end = end + usize::from(text[end..].starts_with('*'));
            braced(text, end).map(|(_, end)| end)
        }
        "kern" | "hskip" => {
            let size = text[end..].trim_start_matches(|c: char| {
                c.is_ascii_digit() || c.is_whitespace() || matches!(c, '-' | '.')
            });
            // Two letters name the unit.
            let unit = size.bytes().take(2).take_while(u8::is_ascii_alphabetic);
            Some(text.len() - size.len() + unit.count())
        }
        "emph" | "underline" | "uline" | "mbox" | "hbox" => Some(end),
        _ if QUIET.contains(&name) || (name.starts_with("text") && TEXT.contains(&name)) => {
            Some(end)
        }
        _ => None,
    }
}

/// The length of the note mark that `text` starts with, when it is only a
/// raised number, letter, or symbol: `$^{a}$`, `$^\dagger$`, or
/// `\textsuperscript{1}`. An exponent has its base in the same formula.
fn raised_mark(text: &str) -> Option<usize> {
    const FONTS: [&str; 10] = [
        "\\textit",
        "\\textbf",
        "\\textrm",
        "\\textnormal",
        "\\text",
        "\\mathrm",
        "\\mathit",
        "\\mathbf",
        "\\rm",
        "\\it",
    ];
    // A name comes before any that it starts with.
    const SYMBOLS: [&str; 20] = [
        "\\ddagger",
        "\\dagger",
        "\\ddag",
        "\\dag",
        "\\star",
        "\\sharp",
        "\\parallel",
        "\\#",
        "\\|",
        "\\S",
        "\\P",
        "*",
        "†",
        "‡",
        "§",
        "¶",
        "[",
        "]",
        "(",
        ")",
    ];
    // What a formula raises, when it holds nothing else.
    let raised = |open: &str, close: &str| {
        let inner = text.strip_prefix(open)?;
        let length = inner.find(close)?;
        let mark = inner[..length].trim();
        let mark = mark.strip_prefix("{}").unwrap_or(mark).trim_start();
        let mark = mark.strip_prefix('^')?.trim_start();
        let whole = match braced(mark, 0) {
            Some((_, end)) => end == mark.len(),
            None => {
                mark.chars().count() == 1
                    || mark.strip_prefix('\\').is_some_and(|name| {
                        name.len() == 1 || name.bytes().all(|b| b.is_ascii_alphabetic())
                    })
            }
        };
        whole.then(|| (mark, open.len() + length + close.len()))
    };
    let (mark, end) = match text.strip_prefix("\\textsuperscript") {
        Some(rest) => {
            let (mark, end) = braced(rest, 0)?;
            (mark, text.len() - rest.len() + end)
        }
        None => raised("$", "$").or_else(|| raised("\\(", "\\)"))?,
    };
    let mark = math_key(mark);
    let mark = FONTS
        .iter()
        .find_map(|font| mark.strip_prefix(font))
        .unwrap_or(&mark);
    let mut plain = mark.to_string();
    for symbol in SYMBOLS {
        plain = plain.replace(symbol, "");
    }
    let plain = plain.replace(',', "");
    (!mark.is_empty() && plain.len() < 4 && plain.bytes().all(|b| b.is_ascii_alphanumeric()))
        .then_some(end)
}
