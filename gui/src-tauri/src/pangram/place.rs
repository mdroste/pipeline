//! Finds Pangram's labeled segments in the document.
//!
//! Pangram may tidy the text before it reads it and gives positions in its own
//! copy, so a position can't be used on the sent text as it is. The two copies
//! are lined up letter by letter, ignoring spaces and the shape of quotation
//! marks and dashes. When too little of them matches, nothing is placed: the
//! report then shows Pangram's copy, whose labels are certain.

use super::client::Window;
use super::text::Selection;
use unicode_normalization::UnicodeNormalization;

/// Letters that must match for the labels to be trusted on the document.
const ENOUGH: f64 = 0.98;
/// How far to look for the next match after a difference, and how many
/// letters in a row settle it.
const REACH: usize = 200;
const AGREE: usize = 8;

/// A run of a paragraph under one label.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Piece {
    pub text: String,
    /// The segment's position in Pangram's list, if one covers this text.
    pub segment: Option<usize>,
}

struct Letter {
    value: char,
    /// Its bytes in the text it came from.
    start: usize,
    end: usize,
}

fn letters(text: &str) -> Vec<Letter> {
    let mut letters = Vec::with_capacity(text.len());
    for (start, character) in text.char_indices() {
        let end = start + character.len_utf8();
        for value in std::iter::once(character).nfkc() {
            let value = match value {
                '‘' | '’' | '‚' | '′' | '`' | '´' => '\'',
                '“' | '”' | '„' | '″' | '«' | '»' => '"',
                '‐' | '‑' | '‒' | '–' | '—' | '―' | '−' => '-',
                other => other,
            };
            if !value.is_whitespace() && !matches!(value, '\u{ad}' | '\u{200b}' | '\u{feff}') {
                letters.push(Letter { value, start, end });
            }
        }
    }
    letters
}

fn agree(sent: &[Letter], returned: &[Letter]) -> bool {
    let length = AGREE.min(sent.len()).min(returned.len());
    length > 0
        && sent[..length]
            .iter()
            .zip(&returned[..length])
            .all(|(a, b)| a.value == b.value)
}

/// For each returned letter, the sent letter it matches.
fn line_up(sent: &[Letter], returned: &[Letter]) -> Vec<Option<usize>> {
    let mut matched = vec![None; returned.len()];
    let (mut s, mut r) = (0, 0);
    while s < sent.len() && r < returned.len() {
        if sent[s].value == returned[r].value {
            matched[r] = Some(s);
            s += 1;
            r += 1;
            continue;
        }
        // The nearest place where both read the same again.
        let next = (1..=REACH).find_map(|distance| {
            (0..=distance).find_map(|skip| {
                let (ahead, back) = (s + skip, r + distance - skip);
                (ahead < sent.len()
                    && back < returned.len()
                    && agree(&sent[ahead..], &returned[back..]))
                .then_some((ahead, back))
            })
        });
        match next {
            Some((ahead, back)) => {
                s = ahead;
                r = back;
            }
            None => break,
        }
    }
    matched
}

/// Byte ranges of the windows in the returned text. Pangram's positions count
/// characters; which kind is checked against each window's own text.
fn ranges(text: &str, windows: &[Window]) -> Option<Vec<(usize, usize)>> {
    let points: Vec<usize> = text
        .char_indices()
        .map(|(at, _)| at)
        .chain(std::iter::once(text.len()))
        .collect();
    let mut units = Vec::with_capacity(points.len());
    for (at, character) in text.char_indices() {
        units.extend(std::iter::repeat_n(at, character.len_utf16()));
    }
    units.push(text.len());
    let bytes: Vec<usize> = (0..=text.len()).collect();
    [points, units, bytes].into_iter().find_map(|index| {
        let mut last = 0;
        windows
            .iter()
            .map(|window| {
                let start = *index.get(window.start_index)?;
                let end = *index.get(window.end_index)?;
                let slice = text.get(start..end)?;
                // Segments follow one another. An overlap would count words
                // twice and leave a passage with two labels.
                (start >= last && (window.text.is_empty() || slice.trim() == window.text.trim()))
                    .then(|| {
                        last = end;
                        (start, end)
                    })
            })
            .collect::<Option<Vec<_>>>()
    })
}

/// Each paragraph of the selection cut into labeled pieces, or `None` when
/// the labels can't be placed on it with confidence.
pub(super) fn on_document(
    selection: &Selection,
    returned: &str,
    windows: &[Window],
) -> Option<Vec<Vec<Piece>>> {
    let ranges = ranges(returned, windows)?;
    let sent_letters = letters(&selection.text);
    let returned_letters = letters(returned);
    let matched = line_up(&sent_letters, &returned_letters);
    let found = matched.iter().flatten().count();
    let longest = sent_letters.len().max(returned_letters.len());
    if longest == 0 || (found as f64) < ENOUGH * longest as f64 {
        return None;
    }
    // The label of each sent byte.
    let mut labels: Vec<Option<usize>> = vec![None; selection.text.len()];
    for (segment, (start, end)) in ranges.iter().enumerate() {
        let first = returned_letters.partition_point(|letter| letter.start < *start);
        let last = returned_letters.partition_point(|letter| letter.start < *end);
        let mut inside = matched[first..last].iter().flatten();
        let Some(from) = inside.next() else { continue };
        let to = inside.next_back().unwrap_or(from);
        labels[sent_letters[*from].start..sent_letters[*to].end].fill(Some(segment));
    }
    Some(
        selection
            .paragraphs
            .iter()
            .map(|paragraph| {
                pieces(
                    &paragraph.text,
                    &paragraph.map,
                    &labels[paragraph.start..paragraph.end],
                )
            })
            .collect(),
    )
}

/// Cuts a paragraph where the label of its sent bytes changes. Markup that
/// wasn't sent, such as a formula's dollar signs, goes with the text before
/// it, or after it at the start.
fn pieces(text: &str, map: &[usize], labels: &[Option<usize>]) -> Vec<Piece> {
    let mut cuts: Vec<(usize, Option<usize>)> = Vec::new();
    for (at, label) in map.iter().zip(labels) {
        if cuts.last().is_none_or(|(_, last)| last != label) {
            cuts.push((*at, *label));
        }
    }
    if let Some(first) = cuts.first_mut() {
        first.0 = 0;
    }
    // A cut inside a formula would leave half of it on each side.
    for (at, _) in cuts.iter_mut().skip(1) {
        while !text.is_char_boundary(*at) {
            *at -= 1;
        }
        if text[..*at].matches('$').count() % 2 == 1 {
            *at = text[..*at].rfind('$').unwrap_or(*at);
        }
    }
    let ends: Vec<usize> = cuts
        .iter()
        .skip(1)
        .map(|(at, _)| *at)
        .chain(std::iter::once(text.len()))
        .collect();
    let mut pieces: Vec<Piece> = Vec::new();
    for ((start, segment), end) in cuts.into_iter().zip(ends) {
        let part = &text[start.min(end)..end];
        match pieces.last_mut() {
            _ if part.is_empty() => {}
            // Spaces between two passages belong to neither.
            Some(last) if part.trim().is_empty() || last.segment == segment => {
                last.text.push_str(part);
            }
            _ => pieces.push(Piece {
                text: part.to_string(),
                segment,
            }),
        }
    }
    pieces
}

/// Pangram's own copy, cut the same way, when the document can't be marked.
pub(super) fn on_returned(returned: &str, windows: &[Window]) -> Option<Vec<Vec<Piece>>> {
    let ranges = ranges(returned, windows)?;
    let mut paragraphs = Vec::new();
    let mut offset = 0;
    for part in returned.split("\n\n") {
        let (start, end) = (offset, offset + part.len());
        offset = end + 2;
        if part.trim().is_empty() {
            continue;
        }
        let map: Vec<usize> = (0..part.len()).collect();
        let mut labels = vec![None; part.len()];
        for (segment, (from, to)) in ranges.iter().enumerate() {
            let (from, to) = ((*from).max(start), (*to).min(end));
            if from < to {
                labels[from - start..to - start].fill(Some(segment));
            }
        }
        paragraphs.push(pieces(part, &map, &labels));
    }
    Some(paragraphs)
}

#[cfg(test)]
mod tests {
    use super::super::text::select;
    use super::*;

    fn window(text: &str, whole: &str) -> Window {
        let at = whole.find(text).unwrap();
        let start = whole[..at].chars().count();
        Window {
            text: text.into(),
            start_index: start,
            end_index: start + text.chars().count(),
            ..Default::default()
        }
    }

    const PAPER: &str = "# Introduction\n\nWages rose by $\\beta = 0.04$ in “towns” near the line. The effect is large and stable. Nobody expected it.\n\nThe city chose the order of its routes from a survey of road width.\n";

    fn texts(paragraph: &[Piece]) -> Vec<(&str, Option<usize>)> {
        paragraph
            .iter()
            .map(|piece| (piece.text.as_str(), piece.segment))
            .collect()
    }

    #[test]
    fn labels_land_on_the_documents_own_words() {
        let selection = select(PAPER, "llm", false);
        let sent = selection.text.clone();
        let windows = [
            window("Wages rose by β = 0.04 in “towns” near the line. ", &sent),
            window("The effect is large and stable. ", &sent),
            window(
                "Nobody expected it.\n\nThe city chose the order of its routes from a survey of road width.",
                &sent,
            ),
        ];
        let placed = on_document(&selection, &sent, &windows).unwrap();
        assert_eq!(
            texts(&placed[0]),
            [
                (
                    "Wages rose by $\\beta = 0.04$ in “towns” near the line. ",
                    Some(0)
                ),
                ("The effect is large and stable. ", Some(1)),
                ("Nobody expected it.", Some(2)),
            ]
        );
        // One segment can run on into the next paragraph.
        assert_eq!(placed[1].len(), 1);
        assert_eq!(placed[1][0].segment, Some(2));
        // Nothing of the document is lost or added.
        for (paragraph, pieces) in selection.paragraphs.iter().zip(&placed) {
            let joined: String = pieces.iter().map(|piece| piece.text.as_str()).collect();
            assert_eq!(joined, paragraph.text);
        }
    }

    #[test]
    fn a_tidied_copy_still_lines_up() {
        let selection = select(PAPER, "llm", false);
        // Straight quotes, collapsed breaks, and a dropped symbol.
        let returned = selection
            .text
            .replace(['“', '”'], "\"")
            .replace("\n\n", " ")
            .replace("β = ", "= ");
        let windows = [
            window(
                "Wages rose by = 0.04 in \"towns\" near the line.",
                &returned,
            ),
            window("The effect is large and stable.", &returned),
        ];
        let placed = on_document(&selection, &returned, &windows).unwrap();
        assert_eq!(placed[0][0].segment, Some(0));
        assert!(placed[0][0].text.ends_with("near the line. "));
        assert_eq!(placed[0][1].segment, Some(1));
        // Text no segment covers has no label.
        assert_eq!(placed[1][0].segment, None);
    }

    #[test]
    fn a_copy_that_reads_differently_is_not_placed() {
        let selection = select(PAPER, "llm", false);
        let returned = "Something else entirely came back from the service this time.";
        let windows = [window("Something else entirely", returned)];
        assert_eq!(on_document(&selection, returned, &windows), None);
        let own = on_returned(returned, &windows).unwrap();
        assert_eq!(own[0][0].text, "Something else entirely");
        assert_eq!(own[0][1].segment, None);
    }

    #[test]
    fn positions_may_count_utf16_units_and_must_fit_their_text() {
        let text = "𝛽 rose. It fell.";
        let units = |start, end, text: &str| Window {
            text: text.into(),
            start_index: start,
            end_index: end,
            ..Default::default()
        };
        // The first letter takes two units, so "It" starts one later.
        assert_eq!(
            ranges(text, &[units(9, 17, "It fell.")]).unwrap(),
            [(text.find("It").unwrap(), text.len())]
        );
        assert_eq!(ranges(text, &[units(9, 90, "It fell.")]), None);
        // Overlapping segments would label a passage twice.
        let overlap = [units(0, 7, "𝛽 rose."), units(2, 7, "rose.")];
        assert_eq!(ranges(text, &overlap), None);
    }
}
