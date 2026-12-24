//! Writes one suggestion into the LaTeX. Only the words that differ change, so
//! a citation, a cross-reference, or a number from a macro stays as written.
//! When the difference touches something the suggestion can't spell out, the
//! change is refused for the author to make by hand.

use super::super::map::tex::without_comments;
use super::after::{drops_last_sentence, left_behind};
use super::align::{align, Fate, Match};
use super::own;
use super::printed::{stands_for_reference, Origins};
use super::tokens::{self, has_empty_line, is_escaped, Kind, Token, TEXT};
use super::typed::mark;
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
    /// A footnote hangs from the text it changes, or from the end of a sentence
    /// it takes out.
    Note,
    /// It adds or moves a formula.
    Formula,
    /// Formatting, a comment, or an index entry sits in the text it changes.
    Formatting,
    /// Another accepted edit changes the same text.
    Overlap,
    /// The paragraph the author wrote from has changed in the file since.
    Changed,
    /// The author's text has a brace or a dollar sign without its pair, or a
    /// brace in text that isn't LaTeX.
    Braces,
}

/// One replacement in the source, in bytes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Splice {
    pub range: Range<usize>,
    pub text: String,
}

/// The order to make changes in, so that none moves another: the last first. Of
/// two that start at one place, the first puts new text there and goes in front
/// of what the other leaves.
pub(super) fn last_first<'a>(splices: impl Iterator<Item = &'a Splice>) -> Vec<&'a Splice> {
    let mut ordered: Vec<&Splice> = splices.collect();
    ordered.sort_by_key(|splice| std::cmp::Reverse((splice.range.start, splice.range.end)));
    ordered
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

/// The tokens that stay, as pairs of an old and a new one. `same` says which
/// two are.
fn staying(n: usize, m: usize, same: impl Fn(usize, usize) -> bool) -> Vec<(usize, usize)> {
    let at = |i: usize, j: usize| i * (m + 1) + j;
    let mut common = vec![0u32; (n + 1) * (m + 1)];
    for i in (0..n).rev() {
        for j in (0..m).rev() {
            common[at(i, j)] = if same(i, j) {
                common[at(i + 1, j + 1)] + 1
            } else {
                common[at(i + 1, j)].max(common[at(i, j + 1)])
            };
        }
    }
    let mut kept = Vec::new();
    let (mut i, mut j) = (0, 0);
    while i < n && j < m {
        if same(i, j) {
            kept.push((i, j));
            (i, j) = (i + 1, j + 1);
        } else if common[at(i + 1, j)] >= common[at(i, j + 1)] {
            i += 1;
        } else {
            j += 1;
        }
    }
    kept
}

/// A number between dollar signs changes as a whole, since a change to some of
/// its digits would take one of the signs along. `numbers` has the tokens of
/// each, and `side` is where one is in a pair of `kept`.
fn whole_numbers(
    numbers: &[Vec<usize>],
    side: impl Fn(&(usize, usize)) -> usize,
    kept: &mut Vec<(usize, usize)>,
) {
    for number in numbers {
        let inside = |pair: &(usize, usize)| number.contains(&side(pair));
        let pairs: Vec<_> = kept.iter().copied().filter(inside).collect();
        let together = |two: &[(usize, usize)]| (two[0].0 + 1, two[0].1 + 1) == two[1];
        if pairs.len() < number.len() || !pairs.windows(2).all(together) {
            kept.retain(|pair| !inside(pair));
        }
    }
}

/// The tokens of `old` that stay, with those of `new` they are, and the numbers
/// of `new` that go between dollar signs.
fn kept(
    source: &Source,
    old: &Text,
    new: &Text,
    found: &Match,
    origins: &Origins,
    tex: bool,
) -> (Vec<(usize, usize)>, Vec<Range<usize>>) {
    let (n, m) = (old.tokens.len(), new.tokens.len());
    let mut kept = staying(n, m, |i, j| {
        old.tokens[i].same(&new.tokens[j]) && origins.same(i, j)
    });
    let before = kept.clone();
    // What the source has between dollar signs, and what the new text has.
    let first = found.span.start;
    let there: Vec<Vec<usize>> = tokens::numbers(source.raw, &source.tokens[found.span.clone()])
        .into_iter()
        .map(|number| {
            let inside = |i: &usize| {
                let at = found.fates[*i].at();
                at.is_some_and(|at| number.contains(&(at - first)))
            };
            (0..n).filter(inside).collect()
        })
        .collect();
    let around = |part| tokens::number_around(new.raw, &new.tokens, part);
    let minus = |at: &usize| new.raw[new.tokens[*at].start..].starts_with('−');
    let negative = (0..m).filter(minus).filter_map(|at| around(at..at + 1));
    let mut math = tokens::numbers(new.raw, &new.tokens);
    let mut here = if tex { math.clone() } else { Vec::new() };
    math.extend(negative);
    // Text from a PDF only needs them for a minus sign that is new.
    let is_new = |at: usize| !before.iter().any(|(_, new)| *new == at);
    here.extend(
        math.iter()
            .filter(|number| !tex && minus(&number.start) && is_new(number.start))
            .cloned(),
    );
    let here: Vec<Vec<usize>> = here.into_iter().map(Iterator::collect).collect();
    loop {
        let count = kept.len();
        whole_numbers(&there, |pair| pair.0, &mut kept);
        whole_numbers(&here, |pair| pair.1, &mut kept);
        if kept.len() == count {
            break;
        }
    }
    // What a number between dollar signs becomes goes there too.
    for number in &there {
        let mut of = before
            .iter()
            .filter(|pair| number.contains(&pair.0) && !kept.contains(pair));
        if let Some((_, first)) = of.next() {
            let last = of.next_back().map_or(*first, |(_, last)| *last);
            math.extend(around(*first..last + 1));
        }
    }
    (kept, math)
}

/// Stretches that differ, as ranges of the `n` old and the `m` new tokens.
fn differences(kept: &[(usize, usize)], n: usize, m: usize) -> Vec<(Range<usize>, Range<usize>)> {
    let mut found = Vec::new();
    let mut from = (0, 0);
    for (old, new) in kept.iter().copied().chain([(n, m)]) {
        if from != (old, new) {
            found.push((from.0..old, from.1..new));
        }
        from = (old + 1, new + 1);
    }
    found
}

pub(super) fn space_before(text: &str) -> &str {
    &text[..text.len() - text.trim_start().len()]
}

pub(super) fn space_after(text: &str) -> &str {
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

/// The length of the spacing `text` starts with, a tie included.
pub(super) fn spacing(text: &str) -> usize {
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
            break;
        }
    }
    text.len() - rest.len()
}

/// Whether what lies between printed tokens is only spacing.
fn only_spacing(text: &str) -> bool {
    spacing(text) == text.len()
}

/// Plain text as LaTeX, with what it takes from elsewhere in the passage in
/// the source's own writing. `math` has the numbers that go between dollar signs.
fn to_tex(
    source: &Source,
    text: &Text,
    range: Range<usize>,
    bytes: Range<usize>,
    origins: &Origins,
    math: &[Range<usize>],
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
    let numbers = tokens::numbers(text.raw, &text.tokens);
    let mut at = range.start;
    while at < range.end {
        let token = &text.tokens[at];
        gap(&mut out, from, token.start);
        if let Some((written, count)) = origins.whole(at, range.end)? {
            out.push_str(written);
            at += count;
            from = text.tokens[at - 1].end;
            continue;
        }
        if stands_for_reference(&text.tokens, at) {
            return Err(Reason::Reference);
        }
        let plain = |number: &&Range<usize>| {
            number.end <= range.end && !(number.start..number.end).any(|at| origins.prints(at))
        };
        if let Some(number) = math.iter().filter(plain).find(|number| number.start == at) {
            let last = &text.tokens[number.end - 1];
            let digits = tokens::digits(&text.raw[token.start..last.end]);
            let digits = digits.replace('−', "-").replace("\\%", "%");
            out.push_str(&format!("${}$", digits.replace('%', "\\%")));
            from = last.end;
            at = number.end;
            continue;
        }
        let mut raw = &text.raw[token.start..token.end];
        if numbers.iter().any(|number| number.contains(&at)) {
            raw = tokens::digits(raw);
        }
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
                "\"" => {
                    let opens = out
                        .chars()
                        .next_back()
                        .map_or(token.start == 0, |c| c.is_whitespace() || c == '(');
                    out.push_str(if opens { "``" } else { "''" });
                }
                "..." => out.push_str("\\ldots{}"),
                "\\" | "^" | "~" | "{" | "}" => return Err(Reason::Formatting),
                other => out.push_str(mark(other).unwrap_or(other)),
            },
            Kind::Reference | Kind::Macro | Kind::Break => return Err(Reason::Formatting),
        }
        from = token.end;
        at += 1;
    }
    gap(&mut out, from, bytes.end);
    Ok(out)
}

/// Where the footnotes end that hang from token `last` and aren't in a passage
/// that ends there. A citation can hang there too, as "2015.\cite{lee}".
pub(super) fn hanging(raw: &str, tokens: &[Token], last: usize) -> usize {
    let mut end = tokens[last].end;
    for token in &tokens[last + 1..] {
        // A footnote's own text comes later, and starts earlier in the file.
        let Some(between) = raw.get(end..token.start) else {
            break;
        };
        let hangs = match token.kind {
            Kind::Note => !has_empty_line(between),
            Kind::Reference => between.is_empty(),
            _ => false,
        };
        if !hangs {
            break;
        }
        end = token.end;
    }
    end
}

/// Whether the sentence of `old` that ends with token `last`, where a footnote
/// hangs, is still the one there in `new`. A suggestion for one sentence takes
/// its place; `whole` says this is a paragraph the author wrote anew. `kept`
/// pairs the tokens that stay.
fn keeps_sentence(
    old: &Text,
    new: &Text,
    kept: &[(usize, usize)],
    last: usize,
    whole: bool,
) -> bool {
    let start = |text: &Text, last: usize| {
        let ends = |at: &usize| {
            let token = &text.tokens[*at];
            matches!(&*token.key, "." | "?" | "!")
                && text.raw[token.end..]
                    .trim_start_matches(['"', '”', '’', '\'', ')'])
                    .starts_with(char::is_whitespace)
        };
        (0..last).rev().find(ends).map_or(0, |at| at + 1)
    };
    let (n, m) = (old.tokens.len(), new.tokens.len());
    let sentence = start(old, last)..last + 1;
    if sentence == (0..n) && !whole {
        return m > 0;
    }
    // It follows the token before it, or comes before the one after.
    let place = match kept.iter().find(|(old, _)| *old >= last) {
        Some((old, new)) if *old == last => new + 1,
        Some((_, new)) => *new,
        None => m,
    };
    let Some(end) = place.checked_sub(1) else {
        return false;
    };
    let place = start(new, end)..place;
    let word = |at: &usize| old.tokens[*at].kind != Kind::Mark;
    let same = kept
        .iter()
        .filter(|(old, new)| sentence.contains(old) && word(old) && place.contains(new))
        .count();
    same * 2 >= sentence.filter(word).count()
}

/// Take the text at `range` out, with the space or the line it leaves behind.
pub(super) fn without(source: &str, range: Range<usize>) -> Splice {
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
/// `tex` says the passage was itself read as LaTeX, and `anew` that `new` is a
/// whole paragraph in the author's own wording.
pub(super) fn rewrite(
    source: &Source,
    old: &Text,
    new: &Text,
    found: &Match,
    tex: bool,
    anew: bool,
) -> Result<Vec<Splice>, Reason> {
    let bytes = |at: usize| source.tokens[at].start..source.tokens[at].end;
    let whole = bytes(found.span.start).start..bytes(found.span.end - 1).end;
    let mut splices = Vec::new();
    let origins = Origins::new(source, old, new, found)?;
    let (n, m) = (old.tokens.len(), new.tokens.len());
    let (kept, math) = kept(source, old, new, found, &origins, tex);
    let differences = differences(&kept, n, m);
    let notes = hanging(source.raw, source.tokens, found.span.end - 1);
    let mut hosts: Vec<usize> = found
        .span
        .clone()
        .filter(|at| !new.tokens.is_empty() && source.tokens[*at].kind == Kind::Note)
        .filter_map(|note| {
            let before = |i: &usize| found.fates[*i].at().is_some_and(|at| at < note);
            (0..old.tokens.len()).rev().find(before)
        })
        .collect();
    // What follows a sentence that goes is told apart below.
    if notes > whole.end && !new.tokens.is_empty() {
        hosts.push(old.tokens.len() - 1);
    }
    if hosts
        .iter()
        .any(|last| !keeps_sentence(old, new, &kept, *last, anew))
    {
        return Err(Reason::Note);
    }
    // The new tokens that are typed rather than carried over.
    let typed: Vec<usize> = differences
        .iter()
        .flat_map(|(_, added)| added.clone())
        .filter(|at| !origins.prints(*at))
        .collect();
    // How often the passage spells out a token that goes, and the new text has
    // it typed.
    let moves = |token: &Token| {
        let gone = differences.iter().flat_map(|(gone, _)| gone.clone());
        let gone = gone.filter(|at| !origins.prints_old(*at) && old.tokens[*at].same(token));
        gone.count()
            >= typed
                .iter()
                .filter(|at| new.tokens[**at].same(token))
                .count()
    };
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
        let from = left.map_or(found.span.start, |at| at + 1);
        let to = right.unwrap_or(found.span.end);
        // The change is inside what one citation or macro prints, or takes only
        // a part of it.
        let inside = left.filter(|_| left == right).or_else(|| {
            let mut taken = gone.clone().filter_map(|at| found.fates[at].at());
            taken.find(|at| !(from..to).contains(at))
        });
        if let Some(at) = inside {
            return Err(match source.tokens[at].kind {
                Kind::Macro => Reason::Macro,
                Kind::Math => Reason::Formula,
                _ => Reason::Reference,
            });
        }
        if from > to {
            return Err(Reason::NotFound);
        }
        let region = if gone.start == old.tokens.len() {
            // New text at the end goes past the footnotes of what is there.
            notes..notes
        } else {
            outside_groups(
                source.clean,
                left.map_or(whole.start, |at| bytes(at).end)
                    ..right.map_or(whole.end, |at| bytes(at).start),
            )
        };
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
                // The file has a word there that the passage doesn't.
                Kind::Word if shown.is_empty() => return Err(Reason::NotFound),
                _ => continue,
            };
            // It goes only with all the passage shows of it, and never to
            // come back as typed text. What the new text has elsewhere stays.
            let stays = shown.first().is_some_and(|i| origins.stays(*i));
            let retyped = !stays
                && shown.iter().any(|i| {
                    let token = &old.tokens[*i];
                    let telling = token.kind == Kind::Word
                        && (token.key.chars().count() > 3
                            || token.key.starts_with(|c: char| c.is_ascii_digit())
                            || (token.key.len() > 1 && reason != Reason::Reference));
                    let beside = typed
                        .iter()
                        .any(|at| added.contains(at) && new.tokens[*at].same(token));
                    found.fates[*i] == Fate::Inside(at)
                        && (beside || telling && !tex && !moves(token))
                });
            let number = !tex
                && !stays
                && matches!(reason, Reason::Reference | Reason::Macro)
                && typed.iter().any(|at| {
                    added.contains(at)
                        && new.tokens[*at]
                            .key
                            .starts_with(|c: char| c.is_ascii_digit())
                });
            // The stop after a citation that the passage lacks was taken for
            // what the citation prints.
            let unseen = matches!(shown[..], [only] if old.tokens[only].kind == Kind::Mark
                && source.tokens.get(at + 1).is_some_and(|next| next.same(&old.tokens[only])));
            if shown.is_empty()
                || unseen
                || shown.iter().any(|i| !gone.contains(i))
                || retyped
                || number
            {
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
            new.raw[outside_groups(new.raw, slice)].to_string()
        } else {
            to_tex(source, new, added.clone(), slice, &origins, &math)?
        };
        splices.push(spaced(source.raw, region, text));
    }
    if new.tokens.is_empty() || drops_last_sentence(&old.tokens, &new.tokens, &differences) {
        if let Some(reason) = left_behind(source, old, found) {
            return Err(reason);
        }
    }
    if new.tokens.is_empty() {
        return Ok(vec![without(source.raw, whole)]);
    }
    check(source, new, found, &whole, &splices, &origins)?;
    if tex {
        // The words alone don't show a command that came or went.
        own::check(source.raw, whole.start..notes, new.raw, &splices)?;
    }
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

/// How many dollar signs open or close a formula.
fn signs(text: &str) -> usize {
    let open = |(at, _): &(usize, &str)| !is_escaped(text, *at);
    text.match_indices('$').filter(open).count()
}

/// Read the result back: it has to say what the suggestion says, give or take
/// what already differed.
fn check(
    source: &Source,
    new: &Text,
    found: &Match,
    whole: &Range<usize>,
    splices: &[Splice],
    origins: &Origins,
) -> Result<(), Reason> {
    let was = &source.clean[whole.clone()];
    let mut written = was.to_string();
    for Splice { range, text } in last_first(splices.iter()) {
        // As if no footnote came before new text at the end.
        let at = |byte: usize| byte.min(whole.end) - whole.start;
        written.replace_range(at(range.start)..at(range.end), text);
    }
    // A comment would hide the rest of its line, and a dollar sign without its
    // pair would make a formula of what follows.
    if without_comments(&written) != written || signs(&written) % 2 != signs(was) % 2 {
        return Err(Reason::Formatting);
    }
    let tokens = tokens::tex(&written);
    let end = tokens
        .iter()
        .position(|token| token.kind == Kind::Break)
        .unwrap_or(tokens.len());
    let reads = align(&new.tokens, &tokens[..end], 0).ok_or(Reason::NotFound)?;
    let extra = end - reads.span.len();
    // A number that is spelled out still is, and no other.
    let spelled = (0..new.tokens.len()).all(|at| {
        let number = new.tokens[at].key.starts_with(|c: char| c.is_ascii_digit());
        let printed = matches!(reads.fates[at], Fate::Inside(_));
        !number || printed == origins.prints(at)
    });
    if extra == 0 && spelled && reads.cost <= found.cost + 0.35 {
        Ok(())
    } else {
        Err(Reason::Formatting)
    }
}

#[cfg(test)]
mod tests {
    use super::super::{plan, AcceptedChange};
    use super::*;

    fn after(source: &str, old: &str, new: &str, tex: bool) -> Result<String, Reason> {
        let change = AcceptedChange {
            original: old.into(),
            replacement: new.into(),
            copies: 1,
            ..Default::default()
        };
        let made = plan(&[("a.tex".into(), source.into())], &[change], tex);
        match made.unplaced.first() {
            Some(row) => Err(row.reason),
            None => Ok(made.files[0].content.clone()),
        }
    }

    #[test]
    fn a_number_in_dollar_signs_keeps_both() {
        let gap = |number: &str| format!("The gap is {number} percentage points in towns.");
        for (source, old, new, made) in [
            ("$0.43$", "0.43", "0.4", "$0.4$"),
            ("$0.43$", "$ 0.43 $", "$ 1.43 $", "$1.43$"),
            ("$-0.43$", "−0.43", "−0.4", "$-0.4$"),
            ("$-0.43$", "-0.43", "0.43", "$0.43$"),
            ("$12.1\\%$", "12.1%", "12.4%", "$12.4\\%$"),
            ("\\(0.43\\)", "0.43", "0.4", "$0.4$"),
            (
                "$0.43$ to $0.51$",
                "0.43 to 0.51",
                "0.4 to 1.51",
                "$0.4$ to $1.51$",
            ),
            ("4.2", "$ 4.2 $", "$ 4.3 $", "4.3"),
            ("4.2", "4.2", "−4.2", "$-4.2$"),
        ] {
            assert_eq!(
                after(&gap(source), &gap(old), &gap(new), false),
                Ok(gap(made)),
                "{source} {new}"
            );
        }
        // The same in a review of the LaTeX.
        for (source, new) in [("$0.43$", "$0.4$"), ("$0.43$", "0.4"), ("0.43", "$0.4$")] {
            assert_eq!(
                after(&gap(source), &gap(source), &gap(new), true),
                Ok(gap(new)),
                "{source} {new}"
            );
        }
    }

    #[test]
    fn a_percent_sign_in_a_formula_starts_no_comment() {
        let moved = |number: &str, source: &str| {
            after(
                &format!("Small classes drive the gain in attendance of {source}. Costs rise too."),
                &format!("Small classes drive the gain in attendance of {number}."),
                &format!("The {number} gain in attendance comes from small classes."),
                false,
            )
        };
        for (number, source) in [("$5\\%$", "5\\%"), ("$ 5\\% $", "$5\\%$"), ("$5%$", "5\\%")] {
            assert_eq!(
                moved(number, source).as_deref(),
                Ok("The $5\\%$ gain in attendance comes from small classes. Costs rise too."),
                "{number}"
            );
        }
    }
}
