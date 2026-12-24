//! Generated tables as grids of cells, so that a number in the prose can be
//! compared with the cell it came from.

use super::paths;
use super::tex::{self, regex};
use super::{Exhibit, Folder};
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::OnceLock;

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Grid {
    /// A heading for each data column, from the rows above the first label.
    pub columns: Vec<String>,
    pub rows: Vec<Row>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Row {
    /// The first cell. A row without one takes the label above it.
    pub label: String,
    /// 0 for the labelled row, 1 for the row under it, and so on: standard
    /// errors sit under their estimate.
    pub line: usize,
    pub cells: Vec<String>,
}

/// A cell that holds one number, as digits without sign, separators or stars.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Number {
    pub digits: String,
    pub decimals: usize,
    pub value: f64,
}

/// The signed number a cell or a word holds, if it holds exactly one.
pub(super) fn number(text: &str) -> Option<Number> {
    let decorated: String = text
        .chars()
        .filter(|c| !matches!(c, '*' | '$' | ',' | ' ' | '(' | ')' | '[' | ']' | '%'))
        .collect();
    let negative = decorated.starts_with(['-', '−']);
    let cleaned = decorated
        .strip_prefix(['-', '−', '+'])
        .unwrap_or(&decorated);
    if cleaned.is_empty()
        || !cleaned.bytes().all(|b| b.is_ascii_digit() || b == b'.')
        || cleaned.matches('.').count() > 1
        || !cleaned.bytes().any(|b| b.is_ascii_digit())
    {
        return None;
    }
    let decimals = cleaned
        .split_once('.')
        .map_or(0, |(_, fraction)| fraction.len());
    let value: f64 = cleaned.parse().ok()?;
    Some(Number {
        digits: cleaned.to_owned(),
        decimals,
        value: if negative { -value } else { value },
    })
}

/// The rows of a grid by name, so a row of one reading can be found in
/// another. `earlier.ts` holds the same rule for the comparison on screen.
pub(super) struct Rows<'a> {
    pub grid: &'a Grid,
    /// For each row, the heading above it, such as `Panel A`: the last row
    /// that holds a label or one text cell and nothing else.
    panels: Vec<&'a str>,
    /// For each column, all that heads it.
    headings: Vec<String>,
    /// The rows of each label and line, in order.
    named: HashMap<(&'a str, usize), Vec<usize>>,
}

/// Where a row of another reading is in this one.
#[derive(Debug, PartialEq)]
pub(super) enum Place {
    At(usize),
    /// Rows of its name are here, and nothing says which it was.
    Unclear,
    Gone,
}

impl<'a> Rows<'a> {
    pub(super) fn new(grid: &'a Grid) -> Self {
        let mut panel = "";
        let mut panels = Vec::with_capacity(grid.rows.len());
        let mut named: HashMap<(&str, usize), Vec<usize>> = HashMap::new();
        for (at, row) in grid.rows.iter().enumerate() {
            let mut filled = row.cells.iter().filter(|cell| !cell.is_empty());
            match (filled.next(), filled.next()) {
                (None, _) if row.line == 0 => panel = row.label.as_str(),
                (Some(only), None) if row.line > 0 && only.contains(char::is_alphabetic) => {
                    panel = only.as_str();
                }
                _ => {}
            }
            panels.push(panel);
            named.entry((&row.label, row.line)).or_default().push(at);
        }
        Rows {
            grid,
            panels,
            headings: headings(grid),
            named,
        }
    }

    /// How many lines the labelled row that row `at` belongs to has.
    fn lines(&self, at: usize) -> usize {
        let first = at - self.grid.rows[at].line.min(at);
        self.grid.rows[first..]
            .iter()
            .enumerate()
            .take_while(|(line, row)| row.line == *line)
            .count()
    }

    /// The rows named like `row`.
    fn like<'b>(&'b self, row: &'b Row) -> &'b [usize] {
        self.named
            .get(&(row.label.as_str(), row.line))
            .map_or(&[], Vec::as_slice)
    }

    /// Where row `at` of `other` is here. A name both hold once is that row.
    /// One that repeats is told apart by its panel, then by its order there. A
    /// row that went from one panel to another is another row, and a line
    /// under a row that has more or fewer of them now may be another line.
    pub(super) fn find(&self, other: &Rows<'_>, at: usize) -> Place {
        let row = &other.grid.rows[at];
        let (here, there) = (self.like(row), other.like(row));
        if here.is_empty() {
            return Place::Gone;
        }
        let same_lines = |found: usize| match row.line {
            0 => Place::At(found),
            _ if self.lines(found) == other.lines(at) => Place::At(found),
            _ => Place::Unclear,
        };
        let panel = other.panels[at];
        if let ([only], [_]) = (here, there) {
            let now = self.panels[*only];
            let moved =
                now != panel && (self.panels.contains(&panel) || other.panels.contains(&now));
            return match moved {
                true => Place::Unclear,
                false => same_lines(*only),
            };
        }
        let here: Vec<usize> = here
            .iter()
            .copied()
            .filter(|at| self.panels[*at] == panel)
            .collect();
        let there: Vec<usize> = there
            .iter()
            .copied()
            .filter(|at| other.panels[*at] == panel)
            .collect();
        match there.iter().position(|place| *place == at) {
            Some(place) if here.len() == there.len() => same_lines(here[place]),
            _ => Place::Unclear,
        }
    }

    /// Where column `at` of `other` is here. Where the headings are not the
    /// same, a column is the one of its heading, and `None` when that does not
    /// say: `(1)` heads the first column whatever it holds.
    pub(super) fn column(&self, other: &Rows<'_>, at: usize) -> Option<usize> {
        if self.headings == other.headings {
            return Some(at);
        }
        let heading = other.headings.get(at)?;
        let only = |headings: &[String]| {
            let mut places = (0..headings.len()).filter(|at| headings[*at] == *heading);
            places.next().filter(|_| places.next().is_none())
        };
        only(&other.headings)
            .and(only(&self.headings))
            .filter(|_| heading.contains(char::is_alphabetic))
    }

    /// The row's name for a reader: with its panel when the label repeats.
    pub(super) fn name(&self, at: usize) -> String {
        let row = &self.grid.rows[at];
        let panel = self.panels[at];
        let mut name = row.label.clone();
        if self.like(row).len() > 1 && !panel.is_empty() && panel != row.label {
            name = format!("{panel}, {name}");
        }
        if row.line > 0 {
            name.push_str(&format!(", line {}", row.line + 1));
        }
        name
    }
}

/// What heads each column: its heading, and the text above the first row of
/// numbers when a label starts those rows. A column's number, `(1)`, counts
/// only when it is all there is.
fn headings(grid: &Grid) -> Vec<String> {
    let counted = |cell: &str| {
        cell.strip_prefix('(')
            .and_then(|cell| cell.strip_suffix(')'))
            .is_some_and(|cell| !cell.is_empty() && cell.bytes().all(|b| b.is_ascii_digit()))
    };
    let above: Vec<&Row> = grid
        .rows
        .iter()
        .take_while(|row| {
            row.cells
                .iter()
                .all(|cell| counted(cell) || number(cell).is_none())
        })
        .collect();
    grid.columns
        .iter()
        .enumerate()
        .map(|(at, column)| {
            let unnamed = *column == format!("column {}", at + 1);
            let words: Vec<&str> = (!unnamed)
                .then_some(column.as_str())
                .into_iter()
                .chain(
                    above
                        .iter()
                        .filter_map(|row| Some(row.cells.get(at)?.as_str())),
                )
                .flat_map(str::split_whitespace)
                .collect();
            let named: Vec<&str> = words
                .iter()
                .copied()
                .filter(|word| !counted(word))
                .collect();
            if named.is_empty() { words } else { named }.join(" ")
        })
        .collect()
}

const MAX_ROWS: usize = 400;
const MAX_COLUMNS: usize = 40;

/// Split at `\\` row ends or `&` cell ends that are outside braces.
fn split_outside_braces<'a>(text: &'a str, separator: &str) -> Vec<&'a str> {
    let bytes = text.as_bytes();
    let separator = separator.as_bytes();
    let mut parts = Vec::new();
    let mut depth = 0usize;
    let mut start = 0;
    let mut at = 0;
    while at < bytes.len() {
        if depth == 0 && bytes[at..].starts_with(separator) {
            parts.push(&text[start..at]);
            at += separator.len();
            start = at;
            continue;
        }
        match bytes[at] {
            // An escaped character is never a separator or a brace.
            b'\\' => at += 1,
            b'{' => depth += 1,
            b'}' => depth = depth.saturating_sub(1),
            _ => {}
        }
        at += 1;
    }
    parts.push(&text[start.min(text.len())..]);
    parts
}

/// One cell's text and how many columns it spans.
fn cell(source: &str) -> (String, usize) {
    static MULTI: OnceLock<Regex> = OnceLock::new();
    static MARKS: OnceLock<Regex> = OnceLock::new();
    static RULES: OnceLock<Regex> = OnceLock::new();
    let mut source = source.trim();
    let mut span = 1;
    // Most cells are numbers, and start with no command.
    if source.starts_with('\\') {
        // The rule above a row is written at the start of its first cell.
        let rules = regex(
            &RULES,
            r"^(?:\s*\\(?:hline|toprule|midrule|addlinespace\s*(?:\[[^\]]*\])?|cmidrule\s*(?:\([^)]*\))?\s*\{[^{}]*\}|cline\s*\{[^{}]*\}))+",
        );
        source = source[rules.find(source).map_or(0, |found| found.end())..].trim();
        if let Some(found) = regex(&MULTI, r"^\\multicolumn\s*\{\s*(\d+)\s*\}").captures(source) {
            span = found[1].parse().unwrap_or(1).clamp(1, MAX_COLUMNS);
            let after = found.get(0).expect("match").end();
            // `{c}` then the content.
            if let Some((_, next)) = tex::braced(source, after) {
                if let Some((inside, _)) = tex::braced(source, next) {
                    source = inside;
                }
            }
        }
    }
    // Significance stars and other superscripts are not part of the value.
    let marks = regex(
        &MARKS,
        r"\\sym\s*\{[^{}]*\}|\\textsuperscript\s*\{[^{}]*\}|\^\s*\{[^{}]*\}|\^\S|\\(?:hline|toprule|midrule|bottomrule|addlinespace|hspace\*?\s*\{[^{}]*\}|cmidrule\s*(?:\([^)]*\))?\s*\{[^{}]*\}|cline\s*\{[^{}]*\}|noalign\s*\{[^{}]*\})",
    );
    let cleaned = marks.replace_all(source, " ");
    (tex::plain(&cleaned, 80), span)
}

fn from_tex(text: &str) -> Grid {
    static BEGIN: OnceLock<Regex> = OnceLock::new();
    static END: OnceLock<Regex> = OnceLock::new();
    static SPACING: OnceLock<Regex> = OnceLock::new();
    let text = tex::without_comments(text);
    let begin = regex(&BEGIN, r"\\begin\{(tabular[x*y]?|longtable|tabularx)\}");
    let end = regex(&END, r"\\end\{(?:tabular[x*y]?|longtable|tabularx)\}");
    let mut body = text.as_str();
    if let Some(found) = begin.find(body) {
        let mut at = found.end();
        // The column specification, and a width before it for `tabularx`.
        loop {
            if let Some((_, next)) = tex::braced(body, at) {
                at = next;
            } else if let Some((_, next)) = tex::bracketed(body, at) {
                at = next;
            } else {
                break;
            }
        }
        let close = end
            .find_iter(body)
            .last()
            .map_or(body.len(), |found| found.start());
        body = &body[at.min(close)..close];
    }
    // `\\[1em]` adds space after a row.
    let body = regex(&SPACING, r"\\\\\s*\[[^\]]*\]").replace_all(body, r"\\");
    let mut grid = Grid::default();
    let mut header: Vec<Vec<String>> = Vec::new();
    let mut last_label = String::new();
    let mut line = 0;
    for row in split_outside_braces(&body, r"\\")
        .into_iter()
        .take(MAX_ROWS * 2)
    {
        let mut cells: Vec<String> = Vec::new();
        for part in split_outside_braces(row, "&") {
            let (text, span) = cell(part);
            cells.push(text);
            cells.extend(std::iter::repeat_n(String::new(), span - 1));
            if cells.len() > MAX_COLUMNS {
                break;
            }
        }
        if cells.iter().all(String::is_empty) {
            continue;
        }
        let label = cells.remove(0);
        if label.is_empty() && last_label.is_empty() {
            header.push(cells);
            continue;
        }
        if label.is_empty() {
            line += 1;
        } else {
            last_label = label;
            line = 0;
        }
        grid.rows.push(Row {
            label: last_label.clone(),
            line,
            cells,
        });
        if grid.rows.len() >= MAX_ROWS {
            break;
        }
    }
    let width = grid
        .rows
        .iter()
        .map(|row| row.cells.len())
        .max()
        .unwrap_or(0);
    grid.columns = (0..width)
        .map(|column| {
            let heading = header
                .iter()
                .filter_map(|row| row.get(column))
                .filter(|cell| !cell.is_empty())
                .cloned()
                .collect::<Vec<_>>()
                .join(" ");
            if heading.is_empty() {
                format!("column {}", column + 1)
            } else {
                tex::clip(&heading, 60)
            }
        })
        .collect();
    grid
}

fn from_csv(text: &str) -> Grid {
    let mut rows = text
        .lines()
        .filter(|line| !line.trim().is_empty())
        .map(|line| {
            let mut cells = Vec::new();
            let mut cell = String::new();
            let mut quoted = false;
            for c in line.chars() {
                match c {
                    '"' => quoted = !quoted,
                    ',' | '\t' if !quoted => {
                        cells.push(std::mem::take(&mut cell).trim().to_owned())
                    }
                    c => cell.push(c),
                }
            }
            cells.push(cell.trim().to_owned());
            cells
        });
    let mut grid = Grid::default();
    if let Some(header) = rows.next() {
        grid.columns = header.into_iter().skip(1).take(MAX_COLUMNS).collect();
    }
    for mut cells in rows.take(MAX_ROWS) {
        let label = cells.remove(0);
        cells.truncate(MAX_COLUMNS);
        grid.rows.push(Row {
            label,
            line: 0,
            cells,
        });
    }
    grid
}

/// Rows of cells typed into a paper as a grid: the first row heads the
/// columns, and the first cell of each row names it. A row without a name
/// is a line of the row above, as a standard error sits under its estimate.
pub(super) fn from_rows(rows: &[Vec<String>]) -> Grid {
    let mut grid = Grid::default();
    let mut last = String::new();
    let mut line = 0;
    for (place, row) in rows.iter().take(MAX_ROWS).enumerate() {
        let mut cells: Vec<String> = row.iter().take(MAX_COLUMNS + 1).cloned().collect();
        if cells.is_empty() {
            continue;
        }
        let label = cells.remove(0);
        if place == 0 {
            grid.columns = cells;
            continue;
        }
        if cells.iter().all(String::is_empty) && label.is_empty() {
            continue;
        }
        if label.is_empty() {
            line += 1;
        } else {
            last = label;
            line = 0;
        }
        grid.rows.push(Row {
            label: last.clone(),
            line,
            cells,
        });
    }
    grid
}

/// A table file as a grid, or `None` when it holds no cells.
pub(super) fn parse(path: &str, text: &str) -> Option<Grid> {
    let grid = match paths::extension(path).as_str() {
        "csv" | "tsv" => from_csv(text),
        _ => from_tex(text),
    };
    grid.rows
        .iter()
        .any(|row| row.cells.iter().any(|cell| number(cell).is_some()))
        .then_some(grid)
}

/// The grid of every table file the exhibits use.
pub(super) fn read_all(folder: &Folder<'_>, exhibits: &[Exhibit]) -> HashMap<String, Grid> {
    let mut grids = HashMap::new();
    for exhibit in exhibits.iter().filter(|exhibit| exhibit.kind == "table") {
        for file in &exhibit.files {
            if !file.exists
                || grids.len() >= 200
                || !matches!(paths::extension(&file.path).as_str(), "tex" | "csv" | "tsv")
            {
                continue;
            }
            if let Some(grid) = (folder.read)(&file.path).and_then(|text| parse(&file.path, &text))
            {
                grids.insert(file.path.clone(), grid);
            }
        }
    }
    grids
}
