//! A page of a live workbook for the file viewer, which shows a sheet as it is.
//! Columns start at column A, whatever the first row names, so a table with an
//! index, a title above it, or a note beside it keeps all its cells. The first
//! non-empty row heads the columns; names may be blank or repeated.

use super::super::file_table::FileTable;
use super::super::profile::{cell_text, MissingCell, Window, MAX_COLUMNS, PREVIEW_COLUMNS};
use super::dates::date_text;
use super::sheet::{worksheet, Rows, Value};
use super::{bad, cells, Book, MAX_LISTED_SHEETS, MAX_SHEET_XML};
use crate::workbench::store::{WorkbenchError, WorkbenchResult};
use std::collections::BTreeMap;

struct Page<'a> {
    formats: &'a [String],
    date1904: bool,
    header: Option<usize>,
    /// Columns up to the last one that holds a value.
    width: usize,
    rows: usize,
    /// Its rows are as long as the file's until `finish`.
    window: Window,
    /// Column, then stored number, then the date it shows and how many cells
    /// show it that way.
    dates: BTreeMap<usize, BTreeMap<String, (String, usize)>>,
}
impl Page<'_> {
    fn date(&self, value: &Value) -> Option<String> {
        let Value::Number(stored, style) = value else {
            return None;
        };
        date_text(self.formats.get(*style)?, stored, self.date1904)
    }
    fn name_columns(&mut self, cells: &[(usize, Value)]) {
        let shown = self.width.min(PREVIEW_COLUMNS);
        self.window.columns = vec![String::new(); shown];
        for (column, value) in cells.iter().take_while(|(column, _)| *column < shown) {
            let text = match value.content() {
                Ok(text) => text,
                Err("empty") => continue,
                Err(code) => code,
            };
            self.window.columns[*column] =
                self.date(value).unwrap_or_else(|| cell_text(text.trim()));
        }
    }
    /// Every column has a name and every row a cell for it, blank where the
    /// file has none. A stored number that is a date in one cell and something
    /// else in another is left as the number.
    fn finish(mut self, sheet: &str, sheets: Vec<String>) -> FileTable {
        let shown = self.width.min(PREVIEW_COLUMNS);
        self.window.columns.resize(shown, String::new());
        for row in &mut self.window.rows {
            row.resize(shown, None);
        }
        let rows = self.window.rows;
        let alike = |column: usize, stored: &str| {
            rows.iter()
                .filter(|row| row[column].as_deref() == Some(stored))
                .count()
        };
        let mut value_labels = BTreeMap::new();
        for (column, dates) in self.dates {
            let dates: BTreeMap<_, _> = dates
                .into_iter()
                .filter(|(stored, (_, cells))| alike(column, stored) == *cells)
                .map(|(stored, (date, _))| (stored, date))
                .collect();
            if !dates.is_empty() {
                value_labels.insert(column, dates);
            }
        }
        FileTable {
            columns: self.window.columns,
            rows,
            start: self.window.start,
            page_size: self.window.limit,
            total_rows: self.rows,
            column_count: Some(self.width),
            sheet: Some(sheet.to_string()),
            sheets,
            missing_codes: self.window.missing_codes,
            value_labels,
            preview: None,
        }
    }
}
impl Rows for Page<'_> {
    fn row(&mut self, number: usize, cells: Vec<(usize, Value)>) -> WorkbenchResult<()> {
        let Some((last, _)) = cells.iter().rev().find(|(_, value)| !value.blank()) else {
            return Ok(());
        };
        let width = last + 1;
        if width > MAX_COLUMNS {
            return Err(WorkbenchError::invalid(
                "This worksheet has more than 2,000 columns, the most Pipeline can show. Open it externally.",
            ));
        }
        self.width = self.width.max(width);
        let Some(header) = self.header else {
            self.header = Some(number);
            self.name_columns(&cells);
            return Ok(());
        };
        let index = number - header - 1;
        // Blank rows inside the sheet keep their place on the page.
        let from = self.rows.max(self.window.start);
        let blank = index.min(self.window.end()).saturating_sub(from);
        for _ in 0..blank {
            self.window.rows.push(Vec::new());
        }
        self.rows = index + 1;
        if !self.window.wants(index) {
            return Ok(());
        }
        let line = self.window.rows.len();
        let kept = width.min(PREVIEW_COLUMNS);
        let mut row = vec![None; kept];
        for (column, value) in cells.iter().take_while(|(column, _)| *column < kept) {
            match value.content() {
                Ok(text) => {
                    let text = cell_text(text);
                    if let Some(date) = self.date(value) {
                        let known = self.dates.entry(*column).or_default();
                        let (shown, cells) = known
                            .entry(text.clone())
                            .or_insert_with(|| (date.clone(), 0));
                        *cells += usize::from(*shown == date);
                    }
                    row[*column] = Some(text);
                }
                Err("empty") => {}
                Err(code) => self.window.missing_codes.push(MissingCell {
                    row: line,
                    column: *column,
                    code: cell_text(code),
                }),
            }
        }
        self.window.rows.push(row);
        Ok(())
    }
}

fn read_sheet(
    book: &mut Book,
    sheet: &(String, String),
    left: &mut u64,
    window: Window,
) -> WorkbenchResult<FileTable> {
    let path = book.cells_part(sheet)?;
    let sheets = book.listed();
    let mut page = Page {
        formats: &book.formats,
        date1904: book.date1904,
        header: None,
        width: 0,
        rows: 0,
        window,
        dates: BTreeMap::new(),
    };
    let cells = cells(&mut book.archive, &path)?;
    worksheet(cells, left, &book.shared, &mut page)?;
    Ok(page.finish(&sheet.0, sheets))
}
/// `limit` rows of a sheet from data row `start`. With no sheet named, the first
/// one that has rows opens: an empty sheet, a chart or a damaged sheet in front
/// must not hide the sheets behind it.
pub(in crate::workbench::data) fn page(
    bytes: &[u8],
    sheet: Option<&str>,
    start: usize,
    limit: usize,
) -> WorkbenchResult<FileTable> {
    let mut book = Book::open(bytes)?;
    let candidates = match sheet {
        Some(wanted) => vec![book.sheet_named(wanted)?],
        None => book
            .sheets
            .iter()
            .take(MAX_LISTED_SHEETS)
            .cloned()
            .collect(),
    };
    // Shared by every sheet tried, so a long list of them costs no more to read.
    let mut left = MAX_SHEET_XML;
    let mut blank: Option<FileTable> = None;
    let mut failure = None;
    for chosen in &candidates {
        let window = Window::with_limit(start, limit);
        match read_sheet(&mut book, chosen, &mut left, window) {
            Ok(table) if table.total_rows > 0 => return Ok(table),
            // One line of text, such as a title, is more to show than nothing.
            Ok(table) => {
                let better =
                    |kept: &FileTable| kept.columns.is_empty() && !table.columns.is_empty();
                if blank.as_ref().is_none_or(better) {
                    blank = Some(table);
                }
            }
            Err(error) => failure = failure.or(Some(error)),
        }
    }
    blank.ok_or_else(|| failure.unwrap_or_else(|| bad("it has no worksheets")))
}
