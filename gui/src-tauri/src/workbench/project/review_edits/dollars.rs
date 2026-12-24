//! What a dollar sign opens: a formula, or an amount of money. LaTeX pairs them
//! in order; the text of a PDF, or an author who doesn't think of LaTeX, writes
//! "$5" beside "$x$".

use super::tokens::{has_empty_line, is_escaped, unpaired};
use std::ops::Range;

/// Every formula of LaTeX between dollar signs, and whether each sign has its
/// partner.
pub(super) fn paired(tex: &str) -> (Vec<&str>, bool) {
    let sign = |from: usize| {
        let mut signs = tex[from..].match_indices('$').map(|(at, _)| from + at);
        signs.find(|at| !is_escaped(tex, *at))
    };
    let mut found = Vec::new();
    let mut at = 0;
    while let Some(open) = sign(at) {
        // `\verb|$|` prints one.
        let word = tex[..open].rfind(char::is_whitespace).unwrap_or(0);
        if tex[word..open].contains("\\verb") {
            at = open + 1;
            continue;
        }
        let width = if tex[open..].starts_with("$$") { 2 } else { 1 };
        let Some(close) = sign(open + width) else {
            return (found, false);
        };
        at = (close + width).min(tex.len());
        if has_empty_line(&tex[open..close]) || !tex[close..at].bytes().all(|sign| sign == b'$') {
            return (found, false);
        }
        found.push(&tex[open..at]);
    }
    (found, true)
}

/// What a formula has and prose doesn't.
const MATHS: [char; 6] = ['\\', '=', '^', '_', '<', '>'];

/// The formula that the dollar sign at `at` opens: what is inside, and where it
/// ends, past its close. None for a price or a sign without a partner, as in
/// "$3,350 per $1 million", "$5-$6", "$5 ($x$)", and "US$ and A$".
pub(super) fn formula(text: &str, at: usize) -> Option<(Range<usize>, usize)> {
    let sign = if text[at..].starts_with("$$") {
        "$$"
    } else {
        "$"
    };
    let from = at + sign.len();
    let mut to = from + text[from..].find(sign)?;
    while is_escaped(text, to) {
        to += 1 + text[to + 1..].find(sign)?;
    }
    let (inner, end) = (&text[from..to], to + sign.len());
    if inner.trim().is_empty() || has_empty_line(inner) || unpaired(inner) != (0, 0) {
        return None;
    }
    // Ordinary words, outside the groups and commands of a formula.
    let (mut depth, mut command) = (0usize, false);
    let mut bare = String::new();
    for c in inner.chars() {
        command = c == '\\' || command && c.is_ascii_alphabetic();
        depth += usize::from(c == '{');
        bare.push(match c {
            _ if depth > 0 => ' ',
            '\\' => ' ',
            // As good as a sign.
            _ if command => '=',
            c => c,
        });
        depth = depth.saturating_sub(usize::from(c == '}'));
    }
    let word = |word: &&str| {
        let word = word.trim_matches(|c: char| c.is_ascii_punctuation());
        word.len() > 1 && word.bytes().all(|b| b.is_ascii_alphabetic())
    };
    let words = bare.split_whitespace().filter(word).count();
    let (starts, ends) = (
        inner.starts_with(char::is_whitespace),
        inner.ends_with(char::is_whitespace),
    );
    let next = text[end..].chars().next();
    let digit = next.is_some_and(|c| c.is_ascii_digit());
    // "US$", and a next sign that opens something of its own.
    let currency = starts && text[..at].ends_with(|c: char| c.is_ascii_uppercase());
    let opens =
        ends && (!starts || words > 0) && next.is_some_and(|c| c.is_alphanumeric() || c == '\\');
    let amount = inner
        .trim_start()
        .trim_start_matches('.')
        .starts_with(|c: char| c.is_ascii_digit());
    let signs = inner.contains(MATHS);
    let price = if amount {
        // The next sign opens a formula of its own: "$5 ($x$)" and "$5-$x$".
        let count = |marks: [char; 2]| inner.matches(marks).count();
        let begins = next.is_some_and(|c| c.is_alphanumeric() || matches!(c, '\\' | '^'));
        let unfinished = count(['(', '[']) != count([')', ']'])
            || inner.ends_with(['–', '—'])
            || [" US", " NZ", " HK", " AU"]
                .iter()
                .any(|end| inner.ends_with(end))
            || (begins || next == Some('-'))
                && inner.ends_with(['-', '/', ',', ';', ':', '+', '=']);
        // In "0 < ab < 1" the word stands beside a sign, as no word of prose does.
        let sign = |at: usize, text: &[&str]| {
            text.get(at).is_some_and(|text| {
                text.starts_with(['=', '<', '>', '+', '-', '*', '/'])
                    || text.ends_with(['=', '<', '>', '+', '*', '/'])
            })
        };
        let parts: Vec<&str> = bare.split_whitespace().collect();
        let alone = |at: usize| !sign(at.wrapping_sub(1), &parts) && !sign(at + 1, &parts);
        let text = ["\\emph", "cite", "\\ref", "\\footnote", "\\$"];
        let prose = (0..parts.len()).any(|at| word(&parts[at]) && (begins || alone(at)))
            || text.iter().any(|command| inner.contains(command));
        digit || ends && !starts || unfinished || prose
    } else {
        let prose = starts && (!ends || digit || words > 1);
        words > 0 && (opens || prose && !signs)
    };
    (sign == "$$" || !price && !currency).then_some((from..to, end))
}
