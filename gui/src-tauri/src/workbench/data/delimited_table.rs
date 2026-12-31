//! Streaming preview of a live CSV or TSV file, for the file viewer. It stops as
//! soon as a page is full, so a file of any size opens at once. Rows are never
//! counted ahead: `total_rows` is a total only once `end_reached` says so.
//!
//! The dialect is the one `csv` reads, with quoted separators and newlines,
//! doubled quotes, and LF, CR, or CRLF endings. That reader rejects what it cannot
//! catalog. This one shows the file as it is: ragged rows stay ragged, cells keep
//! their exact text, and a stray quote is an ordinary character. Only blank lines
//! are skipped, because a line ending would otherwise read as a row.
//!
//! Memory is bounded per cell, per row, and per column count, and bytes scanned
//! are bounded per request. Load more resumes at a row's byte offset, so it costs
//! the same at any depth. The stamp stops an offset from an older version of the
//! file being applied to a newer one.
use super::file_table::FileTable;
use crate::workbench::store::{WorkbenchError, WorkbenchResult};
use serde::{Deserialize, Serialize};
use std::borrow::Cow;
use std::io::{Read, Seek, SeekFrom};

pub(super) const PREVIEW_ROWS: usize = 100;
const MAX_COLUMNS: usize = 200;
const MAX_CELL_CHARS: usize = 2_000;
/// Every character needs at most four bytes, so this holds `MAX_CELL_CHARS`.
const MAX_CELL_BYTES: usize = MAX_CELL_CHARS * 4;
const MAX_ROW_BYTES: usize = 64 * 1024;
const MAX_SCAN_BYTES: u64 = 16 * 1024 * 1024;
const CHUNK_BYTES: u64 = 64 * 1024;
const BOM: &[u8] = b"\xef\xbb\xbf";

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct TableResume {
    pub offset: u64,
    pub stamp: String,
}
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TablePreview {
    /// Where the next page starts: a byte offset here, a row number for a Stata
    /// file. None at the end of the file, and at a row too long to pass.
    pub next_offset: Option<u64>,
    pub end_reached: bool,
    /// The widest row in this page, counting columns that are not shown.
    pub column_count: usize,
    /// Cut cells as (data row, column). A None row is the header.
    pub clipped: Vec<(Option<usize>, usize)>,
    /// Some bytes were not UTF-8, so those characters are replacements.
    pub approximate: bool,
    pub stamp: String,
}

#[derive(Default)]
struct Row {
    cells: Vec<String>,
    clipped: Vec<usize>,
    width: usize,
    approximate: bool,
}
#[derive(Default)]
enum State {
    #[default]
    Field,
    Quoted,
    /// A quote inside a quoted field: it closes the field or doubles a quote.
    QuoteEnd,
}
#[derive(Default)]
struct Scanner {
    separator: u8,
    state: State,
    cell: Vec<u8>,
    /// The current cell has content, even if none of it was kept.
    cell_seen: bool,
    cell_clipped: bool,
    row: Row,
    row_bytes: usize,
}
impl Scanner {
    fn keep(&mut self, byte: u8) {
        self.cell_seen = true;
        if self.row.width < MAX_COLUMNS
            && self.cell.len() < MAX_CELL_BYTES
            && self.row_bytes < MAX_ROW_BYTES
        {
            self.cell.push(byte);
            self.row_bytes += 1;
        } else {
            self.cell_clipped = true;
        }
    }
    fn end_cell(&mut self) {
        if self.row.width < MAX_COLUMNS {
            // A byte cap can land inside a character: drop that partial
            // character rather than call a valid file "not UTF-8".
            let bytes = match std::str::from_utf8(&self.cell) {
                Err(e) if self.cell_clipped && e.error_len().is_none() => {
                    &self.cell[..e.valid_up_to()]
                }
                _ => &self.cell[..],
            };
            let text = String::from_utf8_lossy(bytes);
            self.row.approximate |= matches!(text, Cow::Owned(_));
            let cut = text.char_indices().nth(MAX_CELL_CHARS).map(|(at, _)| at);
            if self.cell_clipped || cut.is_some() {
                self.row.clipped.push(self.row.width);
            }
            let text = &text[..cut.unwrap_or(text.len())];
            self.row.cells.push(text.to_string());
        }
        self.row.width += 1;
        self.cell.clear();
        self.cell_seen = false;
        self.cell_clipped = false;
        self.state = State::Field;
    }
    /// Take one byte, and report whether it ended a row.
    fn feed(&mut self, byte: u8) -> bool {
        match self.state {
            State::Quoted if byte == b'"' => self.state = State::QuoteEnd,
            State::Quoted => self.keep(byte),
            State::QuoteEnd if byte == b'"' => {
                self.keep(byte);
                self.state = State::Quoted;
            }
            _ => {
                self.state = State::Field;
                if byte == self.separator {
                    self.end_cell();
                } else if byte == b'\n' || byte == b'\r' {
                    // The LF of a CRLF lands here too, as an empty line.
                    if self.started() {
                        self.end_cell();
                        return true;
                    }
                } else if byte == b'"' && !self.cell_seen {
                    self.cell_seen = true;
                    self.state = State::Quoted;
                } else {
                    self.keep(byte);
                }
            }
        }
        false
    }
    fn started(&self) -> bool {
        self.cell_seen || self.row.width > 0
    }
    fn take_row(&mut self) -> Row {
        self.row_bytes = 0;
        std::mem::take(&mut self.row)
    }
    /// A row with no ending: the last of the file, or one cut off by the scan limit.
    fn finish_row(&mut self, clipped: bool) -> Row {
        self.cell_clipped |= clipped;
        self.end_cell();
        self.take_row()
    }
}

struct Page {
    start: usize,
    /// The next row is the header: only the first page has one.
    header: bool,
    columns: Vec<String>,
    rows: Vec<Vec<Option<String>>>,
    clipped: Vec<(Option<usize>, usize)>,
    widest: usize,
    approximate: bool,
}
impl Page {
    fn full(&self) -> bool {
        self.rows.len() >= PREVIEW_ROWS
    }
    fn accept(&mut self, row: Row) {
        let index = (!self.header).then_some(self.start + self.rows.len());
        self.clipped
            .extend(row.clipped.into_iter().map(|column| (index, column)));
        self.widest = self.widest.max(row.width);
        self.approximate |= row.approximate;
        if self.header {
            self.columns = row.cells;
            self.header = false;
        } else {
            self.rows.push(row.cells.into_iter().map(Some).collect());
        }
    }
}

enum Stop {
    PageFull,
    EndOfFile,
    ScanLimit,
}

/// How much of a file is read to find its separator.
const HEADER_BYTES: u64 = 64 * 1024;

/// What separates the columns of a file that starts with `start`: tabs in a
/// `.tsv`, and otherwise commas, unless the header has none and has semicolons
/// or tabs. Excel saves a CSV with semicolons where the comma marks decimals.
pub(super) fn separator(extension: &str, start: &[u8]) -> u8 {
    if extension == "tsv" {
        return b'\t';
    }
    let mut quoted = false;
    let mut found = b',';
    let start = start.strip_prefix(BOM).unwrap_or(start);
    for &byte in start {
        match byte {
            b'"' => quoted = !quoted,
            b'\n' | b'\r' if !quoted => break,
            b',' if !quoted => return b',',
            b';' | b'\t' if !quoted && found == b',' => found = byte,
            _ => {}
        }
    }
    found
}

/// The first page, or the page that `resume` points to, with `start` numbering
/// its rows. Only a resumed page has no `columns`: the first page has them.
pub fn delimited_table(
    mut reader: impl Read + Seek,
    extension: &str,
    resume: Option<&TableResume>,
    start: usize,
    stamp: String,
) -> WorkbenchResult<FileTable> {
    if resume.is_some_and(|resume| resume.stamp != stamp) {
        let mut error = WorkbenchError::invalid("This file changed on disk");
        error.code = "file_changed".into();
        return Err(error);
    }
    let offset = resume.map_or(0, |resume| resume.offset);
    let mut header = Vec::new();
    reader.seek(SeekFrom::Start(0)).map_err(super::err)?;
    reader
        .by_ref()
        .take(HEADER_BYTES)
        .read_to_end(&mut header)
        .map_err(super::err)?;
    reader.seek(SeekFrom::Start(offset)).map_err(super::err)?;
    let mut scanner = Scanner {
        separator: separator(extension, &header),
        ..Scanner::default()
    };
    let mut page = Page {
        start: if resume.is_some() { start } else { 0 },
        header: resume.is_none(),
        columns: Vec::new(),
        rows: Vec::new(),
        clipped: Vec::new(),
        widest: 0,
        approximate: false,
    };
    let (mut position, mut row_end, mut scanned) = (offset, offset, 0u64);
    let mut chunk = Vec::with_capacity(CHUNK_BYTES as usize);
    let stop = 'scan: loop {
        let want = CHUNK_BYTES.min(MAX_SCAN_BYTES - scanned);
        if want == 0 {
            break Stop::ScanLimit;
        }
        chunk.clear();
        let read = reader
            .by_ref()
            .take(want)
            .read_to_end(&mut chunk)
            .map_err(super::err)? as u64;
        let bytes = match chunk.strip_prefix(BOM) {
            Some(rest) if position == 0 => rest,
            _ => &chunk[..],
        };
        position += (chunk.len() - bytes.len()) as u64;
        scanned += read;
        for &byte in bytes {
            if page.full() {
                // Look past the last row's line ending: more rows may not exist.
                if byte != b'\n' && byte != b'\r' {
                    break 'scan Stop::PageFull;
                }
                position += 1;
                continue;
            }
            position += 1;
            if scanner.feed(byte) {
                page.accept(scanner.take_row());
                row_end = position;
            }
        }
        if read < want {
            break Stop::EndOfFile;
        }
    };
    let (next_offset, end_reached) = match stop {
        Stop::PageFull => (Some(position), false),
        Stop::EndOfFile => {
            if scanner.started() {
                page.accept(scanner.finish_row(false));
            }
            (None, true)
        }
        Stop::ScanLimit if !scanner.started() => (Some(position), false),
        // The next request starts at this row, with the whole limit for it.
        Stop::ScanLimit if row_end > offset => (Some(row_end), false),
        // One row outlasted the limit, so show its start and stop here.
        Stop::ScanLimit => {
            page.accept(scanner.finish_row(true));
            (None, false)
        }
    };
    Ok(FileTable {
        columns: page.columns,
        total_rows: page.start + page.rows.len(),
        rows: page.rows,
        start: page.start,
        page_size: PREVIEW_ROWS,
        column_count: None,
        sheet: None,
        sheets: Vec::new(),
        missing_codes: Vec::new(),
        value_labels: Default::default(),
        preview: Some(TablePreview {
            next_offset,
            end_reached,
            column_count: page.widest,
            clipped: page.clipped,
            approximate: page.approximate,
            stamp,
        }),
    })
}

#[cfg(test)]
mod tests;
