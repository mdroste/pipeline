//! The author's own LaTeX for a whole passage. `shown` is the LaTeX a passage
//! has in the project, for the author to write from. `find` and `replace` put
//! what they wrote in its place.
//!
//! The passage has to read as it did when the author wrote. Two things don't
//! count, because the author never saw them:
//!
//! - Comments. `shown` leaves them out.
//! - In a review of LaTeX, also footnotes and line breaks after a sentence,
//!   labels, and layout commands. The review reads those apart from the
//!   paragraph.
//!
//! They stay where they are, or go in front of the words that replace those
//! around them. A footnote has to keep its sentence, also one after the last
//! word. Of the rest only the words that differ change, so line breaks stay and
//! a footnote inside the paragraph can have an edit of its own.

use super::rewrite::{last_first, space_after, space_before, without, Reason, Splice};
use super::tokens::{is_escaped, unpaired};
use crate::workbench::project::map::tex::{group, without_comments};
use std::ops::Range;

/// A shorter run of words that two texts share is a coincidence, unless it ends
/// a sentence.
const SHORTEST: usize = 3;
/// More pairs of words than this aren't compared; the passage changes whole.
const MAX_PAIRS: usize = 4_000_000;
/// Groups that open or close outside a passage.
const MAX_GROUPS: usize = 8;

/// What a review of LaTeX leaves out between two sentences, and whether it
/// takes arguments.
const LEFT_OUT: &[(&str, bool)] = &[
    ("footnote", true),
    ("footnotetext", true),
    ("label", true),
    ("todo", true),
    ("vspace", true),
    ("hspace", true),
    ("color", true),
    ("noindent", false),
    ("indent", false),
    ("centering", false),
    ("raggedright", false),
    ("doublespacing", false),
    ("onehalfspacing", false),
    ("singlespacing", false),
    ("phantomsection", false),
    ("hfill", false),
    ("vfill", false),
];

const NOTES: &[&str] = &["footnote", "footnotemark", "footnotetext", "endnote"];

/// A stretch without spaces, and whether a new paragraph starts with it.
struct Word {
    range: Range<usize>,
    opens: bool,
}

fn words(text: &str) -> Vec<Word> {
    let mut found = Vec::new();
    let mut at = 0;
    loop {
        let space = space_before(&text[at..]);
        at += space.len();
        if at == text.len() {
            return found;
        }
        let end = text[at..]
            .find(char::is_whitespace)
            .map_or(text.len(), |length| at + length);
        found.push(Word {
            range: at..end,
            opens: !found.is_empty() && opens_paragraph(space),
        });
        at = end;
    }
}

fn opens_paragraph(space: &str) -> bool {
    space.matches('\n').count() > 1
}

/// `space` of the file without the empty line in it, if it has one. `new_line`
/// says a comment ends the line before it.
fn joined(space: &str, new_line: bool) -> &str {
    if space.matches('\n').count() + usize::from(new_line) < 2 {
        space
    } else if new_line {
        ""
    } else if space.contains("\r\n") {
        "\r\n"
    } else {
        "\n"
    }
}

/// The changes that take every empty line out of `range`, around what the
/// author didn't see.
fn without_empty_lines(raw: &str, range: Range<usize>, hidden: &[Range<usize>]) -> Vec<Splice> {
    let ends = hidden.iter().map(|hidden| hidden.start).chain([range.end]);
    let starts = [range.start].into_iter();
    starts
        .chain(hidden.iter().map(|hidden| hidden.end))
        .zip(ends)
        .filter_map(|(start, end)| {
            let space = &raw[start..end];
            let text = joined(space, raw[..start].ends_with('\n'));
            (text != space).then(|| Splice {
                range: start..end,
                text: text.into(),
            })
        })
        .collect()
}

fn ends_sentence(word: &str) -> bool {
    word.trim_end_matches(['"', '”', '’', '\'', ')', '}'])
        .ends_with(['.', '!', '?'])
}

/// Whether a comment starts at `at`. `clean` is `raw` with comments blanked.
fn is_comment(raw: &str, clean: &str, at: usize) -> bool {
    raw[at..].starts_with('%') && !clean[at..].starts_with('%')
}

/// Past the comment at `at` and the line break that goes with it.
fn past_comment(raw: &str, at: usize) -> usize {
    raw[at..].find('\n').map_or(raw.len(), |end| at + end + 1)
}

/// The command at `at` if a review of LaTeX leaves it out: its name's end, and
/// its own.
fn left_out(clean: &str, at: usize) -> Option<(usize, usize)> {
    let rest = clean[at..].strip_prefix('\\')?;
    let length = rest.bytes().take_while(u8::is_ascii_alphabetic).count();
    let (_, takes) = LEFT_OUT.iter().find(|(name, _)| *name == &rest[..length])?;
    let name = at + 1 + length;
    let end = if *takes {
        arguments(clean, name)
    } else {
        name + usize::from(clean[name..].starts_with('*'))
    };
    Some((name, end))
}

/// The `\\` at `at`, which a review of LaTeX leaves out after a sentence: where
/// its name ends, and where its space, as in `\\[2pt]`, does.
fn line_break(clean: &str, at: usize) -> Option<(usize, usize)> {
    let name = at + clean[at..].starts_with("\\\\").then_some(2)?;
    let end = group(clean, name, b'[', b']').map_or(name, |(_, end)| end);
    Some((name, end))
}

/// Past the star and the arguments after a command's name, which ends at `at`.
fn arguments(clean: &str, mut at: usize) -> usize {
    at += usize::from(clean[at..].starts_with('*'));
    let argument = |at| group(clean, at, b'[', b']').or_else(|| group(clean, at, b'{', b'}'));
    while let Some((_, past)) = argument(at) {
        at = past;
    }
    at
}

/// What lies between two words of a file.
#[derive(Default)]
struct Gap {
    /// Comments and commands the author didn't see.
    hidden: Vec<Range<usize>>,
    end: usize,
}

/// The gap at `at`. `next` is the author's text from there on: what it shows
/// isn't hidden.
fn gap(raw: &str, clean: &str, mut at: usize, next: &str) -> Gap {
    let mut hidden = Vec::new();
    loop {
        at += space_before(&raw[at..]).len();
        let line = |text: &str| text.lines().next().map(|line| line.trim().to_string());
        let end = if is_comment(raw, clean, at) && line(&raw[at..]) != line(next) {
            past_comment(raw, at)
        } else {
            let after = !hidden.is_empty() || ends_sentence(clean[..at].trim_end());
            let found = left_out(clean, at).or_else(|| line_break(clean, at).filter(|_| after));
            match found {
                Some((name, end)) if !next.starts_with(&raw[at..name]) => end,
                _ => return Gap { hidden, end: at },
            }
        };
        hidden.push(at..end);
        at = end;
    }
}

/// The footnotes that hang from a word that ends at `at`, with what the author
/// didn't see between them. A citation can hang there too, as "2015.\cite{lee}".
fn hanging(raw: &str, clean: &str, mut at: usize) -> Gap {
    let mut found = Gap {
        hidden: Vec::new(),
        end: at,
    };
    let mut hidden = Vec::new();
    loop {
        let space = space_before(&raw[at..]);
        let new_line = usize::from(!hidden.is_empty() && raw[..at].ends_with('\n'));
        if space.matches('\n').count() + new_line > 1 {
            return found;
        }
        at += space.len();
        let name = clean[at..].strip_prefix('\\').map_or("", |rest| {
            let length = rest.bytes().take_while(u8::is_ascii_alphabetic).count();
            &rest[..length]
        });
        let hangs = NOTES.contains(&name) || space.is_empty() && name.contains("cite");
        let end = if is_comment(raw, clean, at) {
            past_comment(raw, at)
        } else if hangs {
            arguments(clean, at + 1 + name.len())
        } else if let Some((_, end)) = left_out(clean, at) {
            end
        } else {
            return found;
        };
        hidden.push(at..end);
        at = end;
        if hangs {
            found.hidden.clone_from(&hidden);
            found.end = end;
        }
    }
}

/// A passage in a file.
#[derive(Default)]
pub(super) struct Found {
    /// Each word of the passage in the file.
    words: Vec<Range<usize>>,
    /// What lies before each of them, and the footnotes after the last.
    gaps: Vec<Gap>,
    /// Comments inside each of them, where two lines make one word.
    inside: Vec<Vec<Range<usize>>>,
}

impl Found {
    pub fn range(&self) -> Range<usize> {
        self.words[0].start..self.words[self.words.len() - 1].end
    }

    /// Whether an empty line comes before word `at` in `raw`.
    fn apart(&self, raw: &str, at: usize) -> bool {
        at > 0 && {
            let space = self.words[at - 1].end..self.words[at].start;
            !without_empty_lines(raw, space, &self.gaps[at].hidden).is_empty()
        }
    }

    /// What `gone`, a run of words, takes with it that the author didn't see.
    fn among(&self, gone: &Range<usize>) -> Vec<&Range<usize>> {
        let mut hidden: Vec<&Range<usize>> = Vec::new();
        for word in gone.clone() {
            if word > gone.start {
                hidden.extend(&self.gaps[word].hidden);
            }
            hidden.extend(&self.inside[word]);
        }
        hidden
    }
}

/// Reads `source`, which has `words`, in the file from `at` on.
fn read_at(raw: &str, clean: &str, mut at: usize, source: &str, words: &[Word]) -> Option<Found> {
    let mut found = Found::default();
    for word in words {
        let mut before = Gap::default();
        if !found.words.is_empty() {
            before = gap(raw, clean, at, &source[word.range.start..]);
            if before.end == at {
                return None;
            }
            at = before.end;
        }
        let from = at;
        let mut inside = Vec::new();
        let mut rest = &source[word.range.clone()];
        while let Some(letter) = rest.chars().next() {
            if raw[at..].starts_with(letter) {
                at += letter.len_utf8();
                rest = &rest[letter.len_utf8()..];
                continue;
            }
            let mut join = gap(raw, clean, at, rest);
            if at == from || join.hidden.is_empty() {
                return None;
            }
            at = join.end;
            inside.append(&mut join.hidden);
        }
        found.words.push(from..at);
        found.gaps.push(before);
        found.inside.push(inside);
    }
    found.gaps.push(hanging(raw, clean, at));
    Some(found)
}

/// Every place `source` is in a file with the same paragraphs, whatever its
/// line breaks.
pub(super) fn find(raw: &str, clean: &str, source: &str) -> Vec<Found> {
    let words = words(source);
    let Some(first) = words
        .first()
        .and_then(|word| source[word.range.clone()].chars().next())
    else {
        return Vec::new();
    };
    let within = |at: usize| {
        let inner = |c: Option<char>| c.is_some_and(char::is_alphanumeric);
        inner(raw[..at].chars().next_back()) && inner(raw[at..].chars().next())
    };
    raw.match_indices(first)
        .filter(|(at, _)| clean[*at..].starts_with(first) && !within(*at))
        .filter_map(|(at, _)| read_at(raw, clean, at, source, &words))
        .filter(|found| !within(found.range().end))
        .filter(|found| (1..words.len()).all(|at| found.apart(raw, at) == words[at].opens))
        .collect()
}

/// The words of `new` that are kept, each with the word of `old` it is.
fn kept(old: &[&str], new: &[Option<&str>]) -> Vec<Option<usize>> {
    let (n, m) = (old.len(), new.len());
    let mut pairs = vec![None; m];
    if n * m > MAX_PAIRS {
        return pairs;
    }
    let at = |i: usize, j: usize| i * (m + 1) + j;
    let mut common = vec![0u32; (n + 1) * (m + 1)];
    for i in (0..n).rev() {
        for j in (0..m).rev() {
            common[at(i, j)] = if new[j] == Some(old[i]) {
                common[at(i + 1, j + 1)] + 1
            } else {
                common[at(i + 1, j)].max(common[at(i, j + 1)])
            };
        }
    }
    let (mut i, mut j) = (0, 0);
    while i < n && j < m {
        if new[j] == Some(old[i]) {
            pairs[j] = Some(i);
            (i, j) = (i + 1, j + 1);
        } else if common[at(i + 1, j)] >= common[at(i, j + 1)] {
            i += 1;
        } else {
            j += 1;
        }
    }
    let mut start = 0;
    while start < m {
        let Some(first) = pairs[start] else {
            start += 1;
            continue;
        };
        let length = (start..m)
            .take_while(|j| pairs[*j] == Some(first + j - start))
            .count();
        if length < SHORTEST.min(n) {
            let end = (first..first + length).rfind(|at| ends_sentence(old[*at]));
            let stay = end.map_or(0, |end| end + 1 - first);
            pairs[start + stay..start + length].fill(None);
        }
        start += length;
    }
    pairs
}

/// Whether the footnote before word `at` of the passage, or after its last word,
/// still has its sentence.
fn keeps_sentence(old: &[&str], new: &[&str], pairs: &[Option<usize>], at: usize) -> bool {
    let place = |word: usize| {
        let kept = pairs.iter().position(|pair| *pair == Some(word));
        kept.or((word == old.len()).then_some(new.len()))
    };
    // It follows the word before it, or comes before the one after.
    let Some(last) = at
        .checked_sub(1)
        .and_then(place)
        .or_else(|| place(at)?.checked_sub(1))
    else {
        return false;
    };
    let start = |words: &[&str], last: usize| {
        words[..last]
            .iter()
            .rposition(|word| ends_sentence(word))
            .map_or(0, |end| end + 1)
    };
    let sentence = start(old, at - 1)..at;
    let word = |at: &usize| old[*at].contains(char::is_alphanumeric);
    let same = pairs[start(new, last)..=last]
        .iter()
        .flatten()
        .filter(|at| sentence.contains(at) && word(at))
        .count();
    let words = sentence.filter(word).count();
    same * 2 >= words && ends_sentence(old[at - 1]) == ends_sentence(new[last])
}

/// Puts what the author didn't see in front of the words that take over. A
/// comment gets a line of its own; `new_line` says `out` starts on one.
fn carry(out: &mut String, hidden: &str, new_line: bool) {
    if hidden.starts_with('%') {
        out.truncate(out.trim_end_matches([' ', '\t']).len());
        if !(out.ends_with('\n') || out.is_empty() && new_line) {
            out.push('\n');
        }
        out.push_str(hidden);
    } else {
        out.push_str(hidden);
        out.push(' ');
    }
}

/// The splices that put `new` where `found` has `source`.
pub(super) fn replace(
    raw: &str,
    found: &Found,
    source: &str,
    new: &str,
) -> Result<Vec<Splice>, Reason> {
    let is_note = |hidden: &Range<usize>| raw[hidden.start..].starts_with("\\footnote");
    let whole = found.range();
    let hanging = &found.gaps[found.words.len()];
    let new = new.trim();
    if new.is_empty() {
        let hidden = found.gaps.iter().flat_map(|gap| &gap.hidden);
        return match hidden.map(is_note).max() {
            _ if !hanging.hidden.is_empty() => Err(Reason::Note),
            Some(true) => Err(Reason::Note),
            Some(false) => Err(Reason::Formatting),
            None => Ok(vec![without(raw, whole)]),
        };
    }
    let clean = without_comments(new);
    if unpaired(&clean) != (0, 0) {
        return Err(Reason::Braces);
    }
    let (old_words, new_words) = (words(source), words(new));
    let old_text: Vec<&str> = old_words
        .iter()
        .map(|word| &source[word.range.clone()])
        .collect();
    let new_text: Vec<&str> = new_words
        .iter()
        .map(|word| &new[word.range.clone()])
        .collect();
    // A word in a comment the author typed isn't one of the paragraph's.
    let said: Vec<Option<&str>> = new_words
        .iter()
        .zip(&new_text)
        .map(|(word, text)| clean.get(word.range.clone()).filter(|clean| clean == text))
        .collect();
    let pairs = kept(&old_text, &said);
    for at in 0..=old_words.len() {
        let gap = found.gaps[at].hidden.iter().any(is_note)
            || at == old_words.len() && !hanging.hidden.is_empty();
        let inside = found
            .inside
            .get(at)
            .is_some_and(|inside| inside.iter().any(is_note));
        if gap && !keeps_sentence(&old_text, &new_text, &pairs, at)
            || inside && !pairs.contains(&Some(at))
        {
            return Err(Reason::Note);
        }
        // A line break needs a line before it, and one after.
        let ends_line = |hidden: &Range<usize>| raw[hidden.start..].starts_with("\\\\");
        if at < old_words.len() && found.gaps[at].hidden.iter().any(ends_line) {
            let before = pairs.iter().position(|pair| *pair == Some(at - 1));
            if before.is_none_or(|before| before + 1 == new_words.len()) {
                return Err(Reason::Formatting);
            }
        }
    }

    // The words that are kept, new and old, between the ends of the passage.
    let mut edges = vec![None];
    edges.extend(
        pairs
            .iter()
            .enumerate()
            .filter_map(|(new, old)| Some(Some((new, (*old)?)))),
    );
    edges.push(None);
    let mut splices = Vec::new();
    for pair in edges.windows(2) {
        let (left, right) = (pair[0], pair[1]);
        let gone = left.map_or(0, |(_, old): (usize, usize)| old + 1)
            ..right.map_or(old_words.len(), |(_, old)| old);
        let typed = left.map_or(0, |(new, _)| new_words[new].range.end)
            ..right.map_or(new.len(), |(new, _)| new_words[new].range.start);
        let text = &new[typed.clone()];
        let body = text.trim();
        let same_break =
            right.is_none_or(|(new, old)| new_words[new].opens == old_words[old].opens);
        if gone.is_empty() && body.is_empty() && same_break {
            continue;
        }
        // What the author didn't see stays beside the words that are kept.
        let hidden = |gap: usize| found.gaps.get(gap).map_or(&[][..], |gap| &gap.hidden);
        let before = left.map_or(&[][..], |_| hidden(gone.start));
        let after = right
            .filter(|_| !gone.is_empty())
            .map_or(&[][..], |_| hidden(gone.end));
        // New text at the end goes past the footnotes of the last word.
        let next = match right {
            Some((_, old)) => found.words[old].start,
            None if gone.is_empty() => hanging.end,
            None => whole.end,
        };
        let start = left.map_or(whole.start, |(_, old)| found.words[old].end);
        let region = before.last().map_or(start, |last| last.end)
            ..after.first().map_or(next, |first| first.start);

        // The file's own spacing, such as a line break, goes for a space.
        let (mut lead, mut trail) = (
            space_before(&raw[region.clone()]),
            space_after(&raw[region.clone()]),
        );
        let blank = [' ', '\t'];
        let new_line = raw[..region.start].trim_end_matches(blank).ends_with('\n');
        // An empty line goes where the author joined two paragraphs.
        let joins = |gap: usize, space: &str| {
            !opens_paragraph(space) && old_words.get(gap).is_some_and(|word| word.opens)
        };
        if left.is_some() && joins(gone.start, space_before(text)) {
            lead = joined(lead, new_line);
            if let Some(last) = before.last() {
                let earlier = &before[..before.len() - 1];
                splices.extend(without_empty_lines(raw, start..last.start, earlier));
            }
        }
        if right.is_some() && joins(gone.end, space_after(text)) {
            trail = joined(trail, false);
            if let Some(first) = after.first() {
                splices.extend(without_empty_lines(raw, first.end..next, &after[1..]));
            }
        }
        // A comment the author typed has a line of its own, and nothing of the
        // file may end up behind it.
        let comment = text != &clean[typed];
        let mut out = String::new();
        if left.is_some() && !text.is_empty() {
            let space = space_before(text);
            out.push_str(if opens_paragraph(space) {
                "\n\n"
            } else if new_line || !lead.is_empty() && !comment {
                lead
            } else if comment {
                space
            } else {
                " "
            });
        }
        for hidden in found.among(&gone) {
            carry(&mut out, &raw[hidden.clone()], new_line);
        }
        out.push_str(body);
        if right.is_some() {
            let opens = opens_paragraph(space_after(text));
            match after {
                [] if opens && !body.is_empty() => out.push_str("\n\n"),
                [] if body.is_empty() => {}
                [] if comment || trail.is_empty() => out.push_str(space_after(text)),
                [] => out.push_str(trail),
                [first, .., last] | [first @ last] => {
                    if comment {
                        out.push_str(space_after(text));
                    } else if is_note(first) {
                        // It hangs from the word before it.
                        if out.trim().is_empty() {
                            out.clear();
                        }
                    } else if !body.is_empty() {
                        out.push_str(if trail.is_empty() { " " } else { trail });
                    }
                    if opens {
                        splices.push(Splice {
                            range: last.end..next,
                            text: "\n\n".into(),
                        });
                    }
                }
            }
        } else {
            // A comment ends its line, and an empty line starts a paragraph.
            let line_ends = raw[region.end..].starts_with(['\n', '\r']);
            if body.is_empty() && line_ends {
                out.truncate(out.trim_end_matches(['\n', '\r']).len());
            } else if body.lines().last().is_some_and(starts_comment) && !line_ends {
                out.push('\n');
            }
        }
        if raw[region.clone()] != out {
            splices.push(Splice {
                range: region,
                text: out,
            });
        }
    }
    let apart = read_back(raw, whole.start..hanging.end, new, &splices)?;
    // An empty line the author took out is gone.
    if apart
        .iter()
        .zip(&new_words)
        .any(|(apart, word)| *apart && !word.opens)
    {
        return Err(Reason::Formatting);
    }
    Ok(splices)
}

fn starts_comment(line: &str) -> bool {
    line.trim_start().starts_with('%')
}

/// Read the result back: it has to say what the author wrote, paragraph by
/// paragraph, and the rest of the file's line has to say what it did.
pub(super) fn check(
    raw: &str,
    whole: Range<usize>,
    new: &str,
    splices: &[Splice],
) -> Result<(), Reason> {
    read_back(raw, whole, new, splices).map(|_| ())
}

/// The same, with whether an empty line comes before each word of `new`.
fn read_back(
    raw: &str,
    whole: Range<usize>,
    new: &str,
    splices: &[Splice],
) -> Result<Vec<bool>, Reason> {
    // From the start of its line, where a comment would show.
    let line = raw[..whole.start].rfind('\n').map_or(0, |at| at + 1);
    let end = raw[whole.end..]
        .find('\n')
        .map_or(raw.len(), |at| whole.end + at);
    let mut written = raw[line..end].to_string();
    for Splice { range, text } in last_first(splices.iter()) {
        written.replace_range(range.start - line..range.end - line, text);
    }
    let clean = without_comments(&written);
    let start = gap(&written, &clean, whole.start - line, new).end;
    let words = words(new);
    let found = read_at(&written, &clean, start, new, &words).ok_or(Reason::Formatting)?;
    let said = without_comments(new);
    let apart: Vec<bool> = (0..words.len())
        .map(|at| found.apart(&written, at))
        .collect();
    let shown = (0..words.len()).all(|at| {
        let (word, place) = (&words[at], &found.words[at]);
        let first = said[word.range.start..].chars().next();
        let same = first == Some(' ') || clean[place.start..].chars().next() == first;
        same && (!word.opens || apart[at])
    });
    let rest = end - whole.end;
    let was = without_comments(&raw[line..end]);
    let (is, was) = (&clean[clean.len() - rest..], &was[was.len() - rest..]);
    if shown && is.trim_end() == was.trim_end() {
        Ok(apart)
    } else {
        Err(Reason::Formatting)
    }
}

/// Where the group that holds `at` opens, if that is in the same paragraph.
fn opener(clean: &str, at: usize) -> Option<usize> {
    let mut depth = 0usize;
    for (at, c) in clean[..at].char_indices().rev() {
        match c {
            '}' if !is_escaped(clean, at) => depth += 1,
            '{' if !is_escaped(clean, at) && depth == 0 => return Some(at),
            '{' if !is_escaped(clean, at) => depth -= 1,
            '\n' if opens_paragraph(space_after(&clean[..=at])) => return None,
            _ => {}
        }
    }
    None
}

/// Where the group that holds `at` closes, if that is in the same paragraph.
fn closer(clean: &str, at: usize) -> Option<usize> {
    let mut depth = 0usize;
    for (offset, c) in clean[at..].char_indices() {
        let here = at + offset;
        match c {
            '{' if !is_escaped(clean, here) => depth += 1,
            '}' if !is_escaped(clean, here) && depth == 0 => return Some(here),
            '}' if !is_escaped(clean, here) => depth -= 1,
            '\n' if opens_paragraph(space_before(&clean[here..])) => return None,
            _ => {}
        }
    }
    None
}

/// Where the command whose group opens at `open` starts, such as `\emph{`.
fn command_start(clean: &str, open: usize) -> usize {
    let mut at = open;
    loop {
        let before = clean[..at].trim_end_matches('*');
        let name = before.trim_end_matches(|c: char| c.is_ascii_alphabetic());
        if name.len() < before.len() && name.ends_with('\\') {
            return name.len() - 1;
        }
        let earlier = match clean[..at].chars().next_back() {
            Some('}') => opener(clean, at - 1),
            Some(']') => clean[..at].rfind('['),
            _ => None,
        };
        match earlier {
            Some(earlier) => at = earlier,
            None => return open,
        }
    }
}

/// `span` with every command and group in it whole.
fn whole(clean: &str, mut span: Range<usize>) -> Option<Range<usize>> {
    for _ in 0..MAX_GROUPS {
        let (closes, opens) = unpaired(&clean[span.clone()]);
        if closes > 0 {
            span.start = command_start(clean, opener(clean, span.start)?);
        } else if opens > 0 {
            span.end = closer(clean, span.end)? + 1;
        } else {
            let slice = &clean[span.clone()];
            let whole = slice.matches("\\begin{").count() == slice.matches("\\end{").count();
            return whole.then_some(span);
        }
    }
    None
}

/// The LaTeX at `span` for the author to write from: on one line, without
/// comments, and with every command whole.
pub(super) fn shown(raw: &str, clean: &str, span: Range<usize>) -> Result<String, Reason> {
    let span = whole(clean, span).ok_or(Reason::Formatting)?;
    let mut text = String::new();
    let mut at = span.start;
    while let Some(c) = raw[at..span.end].chars().next() {
        if !is_comment(raw, clean, at) {
            text.push(c);
            at += c.len_utf8();
            continue;
        }
        // LaTeX goes on with the next line as if it were the same one.
        at = past_comment(raw, at).min(span.end);
        at += raw[at..span.end].len() - raw[at..span.end].trim_start_matches([' ', '\t']).len();
        if raw[at..span.end].starts_with(['\n', '\r']) {
            text.push('\n');
        }
    }
    let mut out = String::new();
    for word in words(&text) {
        if !out.is_empty() {
            out.push_str(if word.opens { "\n\n" } else { " " });
        }
        out.push_str(&text[word.range]);
    }
    Ok(out)
}
