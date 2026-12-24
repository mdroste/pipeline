//! Takes the text of a Word file apart again. `adapters::parse_docx` writes a
//! table twice, as paragraphs where it stands and as a grid at the end, and
//! the notes as one numbered list. Reviews are known by that text and quote
//! it, so it stays as it is. What needs the prose alone, or a table's place,
//! reads it through here.

use std::ops::Range;

/// The headings `parse_docx` writes over what it adds after the document.
pub(super) const TABLES: &str = "Extracted tables";
pub(crate) const NOTES: [&str; 2] = ["Footnotes", "Endnotes"];
pub(super) const REMARK: &str = "> Extraction note: ";

/// A cell with this many words holds a paragraph, not an entry.
const PARAGRAPH: usize = 40;

#[derive(Default)]
struct Table {
    columns: usize,
    /// Its cells in reading order, each as its lines.
    cells: Vec<Vec<String>>,
}

struct Parts<'a> {
    /// The document's own paragraphs.
    body: &'a str,
    tables: Vec<Table>,
    notes: Vec<(&'static str, Vec<String>)>,
}

/// Where the last part with this heading starts, if `opens` starts its text.
fn heading(text: &str, name: &str, opens: &str) -> Option<usize> {
    let whole = format!("## {name}\n\n{opens}");
    text.rmatch_indices(&whole)
        .map(|(at, _)| at)
        .find(|at| text[..*at].is_empty() || text[..*at].ends_with("\n\n"))
}

/// A line without the marks of a heading, which only the running text has.
fn bare(line: &str) -> &str {
    line.trim().trim_start_matches('#').trim_start()
}

/// The cells of a row of a Markdown table, without their escapes.
fn cells(row: &str) -> Vec<Vec<String>> {
    let row = row.replace("\\|", "\u{1f}");
    let row = row.trim().trim_matches('|');
    let lines = |cell: &str| -> Vec<String> {
        cell.split("<br>")
            .map(|line| bare(&line.replace('\u{1f}', "|")).to_string())
            .filter(|line| !line.is_empty())
            .collect()
    };
    row.split('|').map(lines).collect()
}

/// Whether a table only sets text on the page: a box around it, or paragraphs
/// side by side, as in a template's abstract or a reply to referees. What it
/// holds is part of the text.
fn sets_text(table: &Table) -> bool {
    let words = |cell: &Vec<String>| -> usize {
        cell.iter()
            .map(|line| line.split_whitespace().count())
            .sum()
    };
    let all: usize = table.cells.iter().map(words).sum();
    let paragraphs: usize = table
        .cells
        .iter()
        .map(words)
        .filter(|n| *n >= PARAGRAPH)
        .sum();
    table.columns == 1 || paragraphs * 2 > all
}

fn parts(text: &str) -> Parts<'_> {
    let mut end = text.len();
    let mut notes = Vec::new();
    for name in NOTES.into_iter().rev() {
        let Some(at) = heading(&text[..end], name, "1. ") else {
            continue;
        };
        // An author's own list of notes has other parts after it.
        if text[at..end]
            .lines()
            .skip(1)
            .any(|line| line.starts_with('#'))
        {
            continue;
        }
        let mut items: Vec<String> = Vec::new();
        for line in text[at..end].lines().skip(2) {
            if line.trim().is_empty() || line.starts_with(REMARK) {
                continue;
            }
            match line.strip_prefix(&format!("{}. ", items.len() + 1)) {
                Some(item) => items.push(item.to_string()),
                None => {
                    if let Some(item) = items.last_mut() {
                        item.push(' ');
                        item.push_str(line);
                    }
                }
            }
        }
        notes.insert(0, (name, items));
        end = at;
    }
    let mut tables = Vec::new();
    if let Some(at) = heading(&text[..end], TABLES, "### Table 1\n") {
        let mut row = 0;
        for line in text[at..end].lines().skip(2) {
            if line.starts_with("### Table ") {
                tables.push(Table::default());
                row = 0;
            } else if line.starts_with('|') {
                // The second row only divides the first from the rest.
                if row != 1 {
                    if let Some(table) = tables.last_mut() {
                        let cells = cells(line);
                        table.columns = table.columns.max(cells.len());
                        table.cells.extend(cells);
                    }
                }
                row += 1;
            }
        }
        end = at;
    }
    Parts {
        body: &text[..end],
        tables,
        notes,
    }
}

/// Where each table's cells stand in the running text, in the tables' order.
/// None for a table that isn't there line by line, such as one with a text box
/// in a cell, and for a table of one line, which may be anywhere.
fn places(parts: &Parts<'_>) -> Vec<Option<Range<usize>>> {
    let mut offset = 0;
    let mut lines: Vec<(Range<usize>, &str)> = parts
        .body
        .split_inclusive('\n')
        .map(|line| {
            let start = offset;
            offset += line.len();
            (start..offset, bare(line))
        })
        .filter(|(_, line)| !line.is_empty())
        .collect();
    let mut from = 0;
    parts
        .tables
        .iter()
        .map(|table| {
            let cells: Vec<&String> = table.cells.iter().flatten().collect();
            if cells.len() < 2 {
                return None;
            }
            let at = |from: usize| {
                lines[from.min(lines.len())..]
                    .windows(cells.len())
                    .position(|window| {
                        window
                            .iter()
                            .zip(&cells)
                            .all(|((_, line), cell)| line == cell)
                    })
                    .map(|found| from + found)
            };
            // A table inside a cell comes before the one around it.
            let found = at(from).or_else(|| at(0))?;
            let place = lines[found].0.start..lines[found + cells.len() - 1].0.end;
            lines.drain(found..found + cells.len());
            from = found;
            Some(place)
        })
        .collect()
}

/// The last line before each table and the first one after it, where captions
/// are. Empty for a table whose place in the running text isn't known.
pub(crate) fn beside_tables(text: &str) -> Vec<[&str; 2]> {
    let parts = parts(text);
    places(&parts)
        .into_iter()
        .map(|place| {
            let Some(place) = place else {
                return ["", ""];
            };
            let written = |line: &&str| !line.trim().is_empty();
            [
                parts.body[..place.start].lines().rev().find(written),
                parts.body[place.end..].lines().find(written),
            ]
            .map(|line| line.unwrap_or_default().trim())
        })
        .collect()
}

/// The document's prose: no table entries, and each note a paragraph of its
/// own, marked as the prose reader expects one, under a main heading at the end.
pub(crate) fn prose(text: &str) -> String {
    let parts = parts(text);
    let mut places: Vec<_> = places(&parts)
        .into_iter()
        .zip(&parts.tables)
        .filter(|(_, table)| !sets_text(table))
        .filter_map(|(place, _)| place)
        .collect();
    places.sort_by_key(|place| place.start);
    let mut prose = String::with_capacity(text.len());
    let mut at = 0;
    for place in places {
        if place.start >= at {
            prose.push_str(&parts.body[at..place.start]);
        }
        at = at.max(place.end);
    }
    prose.push_str(&parts.body[at..]);
    let level = |line: &str| line.len() - line.trim_start_matches('#').len();
    let main = (1..=6)
        .find(|main| prose.lines().filter(|line| level(line) == *main).count() > 1)
        .unwrap_or(1);
    for (name, notes) in parts.notes {
        prose.push_str(&format!("\n\n{} {name}\n\n", "#".repeat(main)));
        for (index, note) in notes.iter().enumerate() {
            prose.push_str(&format!("$ ^{{{}}} $ {note}\n\n", index + 1));
        }
    }
    prose
        .split_inclusive('\n')
        .filter(|line| !line.starts_with(REMARK))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const TEXT: &str = "# Introduction\n\nBuses run late.\n\nTable 1. Sample\n\nDistrict\n\nWomen | men\n\nHarbor\n\nfirst\nsecond\n\nThe table counts adults.\n\n# References\n\nLee, A. 2019. Buses.\n\n## Extracted tables\n\n### Table 1\n\n| District | Women \\| men |\n| --- | --- |\n| Harbor | first<br>second |\n\n## Footnotes\n\n1. The survey is yearly.\n2. Wages are in 2010 dollars.\n\n> Extraction note: 5 footnotes omitted. Only the first 1000 are read.\n\n";

    #[test]
    fn prose_has_no_cells_and_every_note_by_itself() {
        assert_eq!(
            prose(TEXT),
            "# Introduction\n\nBuses run late.\n\nTable 1. Sample\n\n\nThe table counts adults.\n\n# References\n\nLee, A. 2019. Buses.\n\n\n\n# Footnotes\n\n$ ^{1} $ The survey is yearly.\n\n$ ^{2} $ Wages are in 2010 dollars.\n\n"
        );
    }

    #[test]
    fn a_tables_neighbors_are_the_lines_around_its_cells() {
        assert_eq!(
            beside_tables(TEXT),
            [["Table 1. Sample", "The table counts adults."]]
        );
    }

    #[test]
    fn text_without_tables_or_notes_stays_as_it_is() {
        for text in [
            "",
            "One paragraph.\n\n",
            "## Footnotes\n\nOur own section.\n\n",
        ] {
            assert_eq!(prose(text), text);
            assert!(beside_tables(text).is_empty());
        }
    }

    #[test]
    fn an_authors_own_notes_do_not_take_in_what_follows_them() {
        let own = "## Endnotes\n\n1. See the survey.\n\n## Appendix\n\nWe matched addresses.\n\n";
        assert_eq!(prose(own), own);
        let both = format!("{own}## Footnotes\n\n1. Wages are in dollars.\n\n");
        assert_eq!(
            prose(&both),
            format!("{own}\n\n## Footnotes\n\n$ ^{{1}} $ Wages are in dollars.\n\n")
        );
    }

    #[test]
    fn a_frame_around_one_text_and_cells_out_of_order_stay() {
        let frame = "Boxed text of a memo.\n\n## Extracted tables\n\n### Table 1\n\n| Boxed text of a memo. |\n| --- |\n\n";
        assert_eq!(prose(frame), "Boxed text of a memo.\n\n");
        let long = "The first line cut the trip to the port. ".repeat(6);
        let long = long.trim();
        for (body, grid) in [
            // A box with two paragraphs.
            (
                "Key points\n\nBuses run late.\n\n".to_string(),
                "| Key points<br>Buses run late. |\n| --- |\n".to_string(),
            ),
            // A template's abstract beside its keywords.
            (
                format!("Keywords\n\nbuses\n\n{long}\n\n"),
                format!("| Keywords<br>buses | {long} |\n| --- | --- |\n"),
            ),
        ] {
            let text = format!("{body}## Extracted tables\n\n### Table 1\n\n{grid}\n");
            assert_eq!(prose(&text), body);
        }
        let unordered =
            "b\n\na\n\n## Extracted tables\n\n### Table 1\n\n| a | b |\n| --- | --- |\n\n";
        assert_eq!(prose(unordered), "b\n\na\n\n");
        assert_eq!(beside_tables(unordered), [["", ""]]);
    }
}
