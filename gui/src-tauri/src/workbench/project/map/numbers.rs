//! Numbers in the prose that equal a table's cell, and numbers that used to.
//!
//! Only one thing is ever reported as a problem: a number that matched a cell
//! of an earlier reading of a table, where that cell has since changed and
//! the prose has not. A number that matches nothing is never reported; most
//! numbers in a paper come from no table.

use super::paper::{Document, Format};
use super::tables::{self, Grid, Number};
use super::tex::{self, regex};
use super::{Context, Exhibit, NumberNote};
use regex::Regex;
use std::collections::{HashMap, HashSet};
use std::sync::OnceLock;

/// A number as the prose writes it.
struct Written {
    at: usize,
    text: String,
    number: Number,
    /// Followed by a percent sign or the word, so it may be a cell times 100.
    percent: bool,
    decrease: bool,
    /// How many digits carry information: `0.03` has one, `4.1` has two.
    significant: usize,
}

/// One numeric cell of a table.
struct Cell<'a> {
    table: &'a str,
    row: &'a str,
    line: usize,
    column: usize,
    number: Number,
}

/// Levels and critical values that appear in every paper and match cells by
/// chance.
const COMMON: &[&str] = &[
    "0.01", "0.05", "0.1", "0.10", "0.5", "0.50", "0.001", "1.96", "1.645", "2.58", "0.95", "0.90",
    "0.99",
];

fn written(document: &Document) -> Vec<Written> {
    static PATTERN: OnceLock<Regex> = OnceLock::new();
    let pattern = regex(&PATTERN, r"[+−-]?\d[\d,]*(?:\.\d+)?");
    let text = document.flat.text.as_str();
    let bytes = text.as_bytes();
    let mut found = Vec::new();
    for &(from, to) in &document.prose {
        for hit in pattern.find_iter(&text[from..to]) {
            let (start, mut end) = (from + hit.start(), from + hit.end());
            // Part of a name or a version, as in `t3`, `v1.2` or `2SLS`.
            let before = start.checked_sub(1).map(|i| bytes[i]);
            if before.is_some_and(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'.' | b'\\'))
                || bytes.get(end).is_some_and(u8::is_ascii_alphabetic)
            {
                continue;
            }
            // A comma that ends a clause is not a separator.
            while text[start..end].ends_with(',') {
                end -= 1;
            }
            let word = &text[start..end];
            let Some(number) = tables::number(word) else {
                continue;
            };
            let whole = number.decimals == 0;
            if whole {
                // Small counts match cells by chance, and a year is a year.
                let year = !word.contains(',') && (1800.0..=2100.0).contains(&number.value);
                if number.value.abs() < 1000.0 || year {
                    continue;
                }
            }
            if COMMON.contains(&number.digits.as_str()) {
                continue;
            }
            let after = text[end..].trim_start_matches(['~', ' ']);
            let significant = number
                .digits
                .trim_start_matches(['0', '.'])
                .bytes()
                .filter(u8::is_ascii_digit)
                .count();
            // An unsigned amount following "lowers ... by" states the magnitude
            // of a decrease. Keep that direction only within the same sentence.
            static DECREASE: OnceLock<Regex> = OnceLock::new();
            let cut = start.saturating_sub(180).max(from);
            let cut = (cut..=start)
                .find(|&at| text.is_char_boundary(at))
                .unwrap_or(start);
            let preceding = &text[cut..start];
            let clause = preceding
                .rsplit_once("\n\n")
                .map_or(preceding, |(_, tail)| tail);
            let clause = clause.rsplit_once(". ").map_or(clause, |(_, tail)| tail);
            let decrease = !word.starts_with(['-', '−', '+'])
                && regex(&DECREASE, r"(?is)\b(?:lowers?|lowered|reduces?|reduced|decreases?|decreased|falls?|fell|declines?|declined|drops?|dropped)\b[^.!?;]{0,65}\bby\s+(?:\d[\d.,]*[^.!?;]{0,60}\b(?:against|versus)\s+)?$").is_match(clause);
            found.push(Written {
                decrease,
                at: start,
                text: word.to_owned(),
                number,
                percent: after.starts_with("\\%")
                    || after.starts_with('%')
                    || after.starts_with("percent")
                    || after.starts_with("per cent"),
                significant,
            });
            if found.len() >= 5_000 {
                return found;
            }
        }
    }
    found
}

/// Whether the prose's number is the cell's, as written or rounded.
fn same(written: &Written, cell: &Number) -> bool {
    let close = |value: f64, decimals: usize| {
        // Prose more exact than the table was not taken from it.
        if decimals > cell.decimals {
            return false;
        }
        let half = 0.5 * 10f64.powi(-(decimals as i32));
        (cell.value - value).abs() <= half * (1.0 + 1e-9) + 1e-12
    };
    let value = if written.decrease {
        -written.number.value
    } else {
        written.number.value
    };
    if cell.value != 0.0
        && value != 0.0
        && cell.value.is_sign_negative() != value.is_sign_negative()
    {
        return false;
    }
    close(value, written.number.decimals)
        // `4.1 percent` from a cell of `0.041`.
        || (written.percent
            && close(value / 100.0, written.number.decimals + 2))
}

fn cells<'a>(table: &'a str, grid: &'a Grid) -> Vec<Cell<'a>> {
    let mut cells = Vec::new();
    for row in &grid.rows {
        for (column, raw) in row.cells.iter().enumerate() {
            if let Some(number) = tables::number(raw) {
                cells.push(Cell {
                    table,
                    row: &row.label,
                    line: row.line,
                    column,
                    number,
                });
            }
        }
    }
    cells
}

/// The paragraph around `at`: up to the blank lines on either side.
fn paragraph(text: &str, at: usize) -> &str {
    let from = text[..at].rfind("\n\n").map_or(0, |i| i + 2);
    let to = text[at..].find("\n\n").map_or(text.len(), |i| at + i);
    // A paragraph of a paper is a few thousand characters at most.
    let from = from.max(at.saturating_sub(4_000));
    let to = to.min(at + 4_000);
    let from = (from..=at)
        .find(|i| text.is_char_boundary(*i))
        .unwrap_or(at);
    let to = (at..=to)
        .rev()
        .find(|i| text.is_char_boundary(*i))
        .unwrap_or(at);
    &text[from..to]
}

/// Whether `line` names `Table 3` or `Figure 3`, the number ending there.
fn named(line: &str, noun: &str, number: &str) -> bool {
    let wanted = format!("{noun} {number}").to_lowercase();
    let line = line.to_lowercase().replace('\u{a0}', " ");
    line.match_indices(&wanted).any(|(at, found)| {
        !line[at + found.len()..].starts_with(|c: char| c.is_ascii_alphanumeric())
    })
}

/// A short, stable name for one number in one sentence.
fn key(value: &str, table: &str, snippet: &str) -> String {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in value
        .bytes()
        .chain([0])
        .chain(table.bytes())
        .chain([0])
        .chain(snippet.bytes().filter(|b| !b.is_ascii_whitespace()))
    {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    format!("{hash:016x}")
}

fn column_name(grid: &Grid, column: usize) -> String {
    grid.columns
        .get(column)
        .cloned()
        .unwrap_or_else(|| format!("column {}", column + 1))
}

fn row_name(label: &str, line: usize) -> String {
    match line {
        0 => label.to_owned(),
        line => format!("{label}, line {}", line + 1),
    }
}

/// `typed` names the exhibit, by index, of each table typed into the paper,
/// whose grid is among `grids` under a name of its own.
pub(super) fn notes(
    document: &Document,
    exhibits: &[Exhibit],
    grids: &HashMap<String, Grid>,
    typed: &HashMap<String, usize>,
    context: &Context,
) -> Vec<NumberNote> {
    if grids.is_empty() {
        return Vec::new();
    }
    let text = document.flat.text.as_str();
    // The exhibit each table file belongs to.
    let mut owner: HashMap<&str, &Exhibit> = exhibits
        .iter()
        .flat_map(|exhibit| {
            exhibit
                .files
                .iter()
                .map(move |file| (file.path.as_str(), exhibit))
        })
        .collect();
    for (key, at) in typed {
        if let Some(exhibit) = exhibits.get(*at) {
            owner.insert(key.as_str(), exhibit);
        }
    }
    let mut tables: Vec<(&str, &Grid)> = grids
        .iter()
        .map(|(path, grid)| (path.as_str(), grid))
        .collect();
    tables.sort_by_key(|(path, _)| *path);
    let all: Vec<Cell<'_>> = tables
        .iter()
        .flat_map(|(path, grid)| cells(path, grid))
        .collect();
    let dismissed: HashSet<&str> = context.dismissed.iter().map(String::as_str).collect();
    let numbers = written(document);

    // Whether the prose near a number points at a table: by a reference in
    // the same paragraph, or by sitting in the section that discusses it.
    // LaTeX writes `\ref{label}` and Quarto `@label`; a Word paragraph is one
    // line, and names the table by its number.
    let format = document.format;
    let beside = |written: &Written, table: &str| {
        let section = document.section_at(written.at);
        section.is_some()
            && owner.get(table).and_then(|exhibit| {
                exhibit
                    .discussed_in
                    .as_deref()
                    .or(exhibit.section.as_deref())
            }) == section
    };

    let mut notes = Vec::new();
    let mut tied: HashSet<usize> = HashSet::new();
    let note = |written: &Written, cell: &Cell<'_>, status: &str, now: Option<String>| {
        let (path, line) = document.flat.locate(written.at);
        let snippet = tex::clip(tex::line_at(text, written.at), 220);
        let grid = grids.get(cell.table)?;
        let exhibit = owner.get(cell.table)?;
        let key = key(&written.text, cell.table, &snippet);
        (!dismissed.contains(key.as_str())).then(|| NumberNote {
            key,
            status: status.to_owned(),
            value: written.text.clone(),
            path: path.to_owned(),
            line,
            snippet,
            section: document.section_at(written.at).map(str::to_owned),
            exhibit: exhibit.id.clone(),
            table: cell.table.to_owned(),
            row: row_name(cell.row, cell.line),
            column: column_name(grid, cell.column),
            now,
        })
    };

    let cited_tables: Vec<HashSet<&str>> = numbers
        .iter()
        .map(|written| {
            let around = if format == Format::Word {
                tex::line_at(text, written.at)
            } else {
                paragraph(text, written.at)
            };
            let mut labels = HashSet::new();
            if format != Format::Word {
                for found in super::paper::reference().captures_iter(around) {
                    let names = found.get(2).or(found.get(3)).expect("reference labels");
                    labels.extend(names.as_str().split(',').map(str::trim));
                }
                if format == Format::Markdown {
                    for found in super::markdown::quarto_reference().captures_iter(around) {
                        let name = found.get(1).or(found.get(2)).expect("reference label");
                        labels.insert(name.as_str().trim_end_matches(['.', ':', '-']));
                    }
                }
            }
            owner
                .iter()
                .filter_map(|(&table, exhibit)| {
                    let cited = if format == Format::Word {
                        exhibit.number.as_deref().is_some_and(|number| {
                            named(
                                around,
                                if exhibit.kind == "figure" {
                                    "Figure"
                                } else {
                                    "Table"
                                },
                                number,
                            )
                        })
                    } else {
                        exhibit
                            .label
                            .as_deref()
                            .is_some_and(|label| labels.contains(label))
                    };
                    cited.then_some(table)
                })
                .collect()
        })
        .collect();
    for (index, written) in numbers.iter().enumerate() {
        let scope = &cited_tables[index];
        let hits: Vec<&Cell<'_>> = all
            .iter()
            .filter(|cell| {
                (scope.is_empty() || scope.contains(cell.table)) && same(written, &cell.number)
            })
            .collect();
        if hits.is_empty() {
            continue;
        }
        tied.insert(index);
        let mut from: Vec<&str> = hits.iter().map(|cell| cell.table).collect();
        from.dedup();
        // Several tables hold this value: the one the prose points at wins.
        let table = match from.as_slice() {
            [only] => Some(*only),
            many => {
                let pick = |near: &dyn Fn(&str) -> bool| {
                    let mut near = many.iter().copied().filter(|table| near(table));
                    match (near.next(), near.next()) {
                        (Some(table), None) => Some(table),
                        _ => None,
                    }
                };
                pick(&|table| scope.contains(table))
                    .or_else(|| pick(&|table| beside(written, table)))
            }
        };
        let Some(table) = table else {
            continue;
        };
        // One digit of information matches too much to say where it is from.
        if written.significant < 2 && !scope.contains(table) {
            continue;
        }
        if notes.len() < 300 {
            let cell = hits
                .iter()
                .find(|cell| cell.table == table)
                .expect("a hit in the table");
            notes.extend(note(written, cell, "matches", None));
        }
    }

    let mut changed = 0;
    for (table, grid) in &tables {
        let Some(earlier) = context.earlier_tables.get(*table) else {
            continue;
        };
        let now: HashMap<(&str, usize, usize), &str> = grid
            .rows
            .iter()
            .flat_map(|row| {
                row.cells.iter().enumerate().map(move |(column, raw)| {
                    ((row.label.as_str(), row.line, column), raw.as_str())
                })
            })
            .collect();
        let mut reported: HashSet<usize> = HashSet::new();
        for before in earlier.iter().take(5) {
            for old in cells(table, before) {
                let Some(current) = now.get(&(old.row, old.line, old.column)) else {
                    continue;
                };
                if tables::number(current).is_none_or(|current| current == old.number) {
                    continue;
                }
                for (index, written) in numbers.iter().enumerate() {
                    if (!cited_tables[index].is_empty() && !cited_tables[index].contains(table))
                        || tied.contains(&index)
                        || reported.contains(&index)
                        || !same(written, &old.number)
                    {
                        continue;
                    }
                    let near = cited_tables[index].contains(table) || beside(written, table);
                    if !(near || written.significant >= 3) || changed >= 100 {
                        continue;
                    }
                    if let Some(found) = note(written, &old, "changed", Some((*current).to_owned()))
                    {
                        notes.push(found);
                        reported.insert(index);
                        changed += 1;
                    }
                }
            }
        }
    }
    notes.sort_by(|a, b| {
        (b.status == "changed")
            .cmp(&(a.status == "changed"))
            .then((&a.path, a.line).cmp(&(&b.path, b.line)))
    });
    notes
}
