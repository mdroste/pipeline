//! A Stata file as it sits in the project folder, for the file viewer and the
//! assistant's codebook. Opening reads the header and the variable lists, which
//! come before the data. Everything after that is a seek: to the value labels
//! behind the data, and to one page of rows at its byte offset. The data
//! section is never read whole, so a file of any size opens at once.
//!
//! `scan`, in the parent module, stays the one pass that hashes a capture and
//! counts its missing values. This reader counts nothing, because a count would
//! mean reading every row.
use super::dates::date_text;
use super::{
    bad, code_name, header, label_table, missing, text, uint, value_text, Input, Kind, Meta, EMPTY,
    MAX_LABEL_TABLE,
};
use crate::workbench::data::delimited_table::{TablePreview, PREVIEW_ROWS};
use crate::workbench::data::dictionary::{DataDictionary, DataVariable, LISTED_VARIABLES};
use crate::workbench::data::file_table::FileTable;
use crate::workbench::data::profile::{cell_text, MissingCell};
use crate::workbench::data::{ValueLabel, ValueLabelSet};
use crate::workbench::store::WorkbenchResult;
use std::collections::{BTreeMap, HashSet};
use std::io::{BufReader, Read, Seek, SeekFrom};

/// Stata/MP's own ceiling, so no file Stata wrote declares more.
const MAX_VARIABLES: usize = 120_000;
/// Entries listed per value-label set, and the text of all of them together.
const LISTED_LABELS: usize = 50;
const LISTED_LABEL_TEXT: usize = 64 * 1024;
/// Columns shown in a page of rows, as for a CSV file.
const PAGE_COLUMNS: usize = 200;
/// Bytes read for one page. Wide string columns make a page shorter, not larger.
const PAGE_BYTES: u64 = 8 * 1024 * 1024;

/// Reads at any offset, each checked against the file's length. A seek that
/// stays inside the buffer costs nothing, which a run of small label tables needs.
struct Seeker<'a, R: Read + Seek> {
    reader: BufReader<&'a mut R>,
    at: u64,
    len: u64,
    big: bool,
}
impl<'a, R: Read + Seek> Seeker<'a, R> {
    fn new(reader: &'a mut R, at: u64, len: u64, big: bool) -> WorkbenchResult<Self> {
        if at > len {
            return Err(bad("the file is truncated"));
        }
        let mut reader = BufReader::with_capacity(64 * 1024, reader);
        reader
            .seek(SeekFrom::Start(at))
            .map_err(|_| bad("the file is unreadable"))?;
        Ok(Self {
            reader,
            at,
            len,
            big,
        })
    }
    fn go(&mut self, to: u64) -> WorkbenchResult<()> {
        if to > self.len {
            return Err(bad("the file is truncated"));
        }
        self.reader
            .seek_relative(to as i64 - self.at as i64)
            .map_err(|_| bad("the file is unreadable"))?;
        self.at = to;
        Ok(())
    }
    fn skip(&mut self, count: u64) -> WorkbenchResult<()> {
        self.go(self.at.saturating_add(count))
    }
    fn take(&mut self, count: u64) -> WorkbenchResult<Vec<u8>> {
        if self.len - self.at < count {
            return Err(bad("the file is truncated"));
        }
        let mut bytes = vec![0; count as usize];
        self.reader
            .read_exact(&mut bytes)
            .map_err(|_| bad("the file is truncated or unreadable"))?;
        self.at += count;
        Ok(bytes)
    }
    fn uint(&mut self, width: u64) -> WorkbenchResult<u64> {
        Ok(uint(&self.take(width)?, self.big))
    }
    fn expect(&mut self, tag: &str) -> WorkbenchResult<()> {
        if self.take(tag.len() as u64)? != tag.as_bytes() {
            return Err(bad(&format!("expected {tag} at byte {}", self.at)));
        }
        Ok(())
    }
}

struct Layout {
    len: u64,
    meta: Meta,
    big: bool,
    /// The first byte of the first observation.
    data_at: u64,
    /// Bytes in one observation.
    width: u64,
}

/// Hand `keep` each value-label table attached to a wanted variable. The tables
/// follow the data. Returns the wanted sets that are too large to read.
fn label_tables<R: Read + Seek>(
    reader: &mut R,
    layout: &Layout,
    wanted: &HashSet<&str>,
    mut keep: impl FnMut(&str, Vec<ValueLabel>),
) -> WorkbenchResult<Vec<String>> {
    let mut oversized = Vec::new();
    if wanted.is_empty() {
        return Ok(oversized);
    }
    let meta = &layout.meta;
    let tagged = meta.map.is_some();
    let start = match meta.map {
        Some(map) => map[11],
        None => layout.data_at + meta.rows * layout.width,
    };
    let mut seeker = Seeker::new(reader, start, layout.len, layout.big)?;
    if tagged {
        seeker.expect("<value_labels>")?;
    }
    loop {
        if tagged {
            match &seeker.take(5)?[..] {
                b"<lbl>" => {}
                b"</val" => break,
                _ => return Err(bad("its value-label section is malformed")),
            }
        } else if seeker.at >= layout.len {
            break;
        }
        let len = seeker.uint(4)?;
        let name = text(&seeker.take(meta.name_width as u64)?, meta.utf8);
        seeker.skip(3)?;
        if !wanted.contains(name.as_str()) {
            seeker.skip(len)?;
        } else if len > MAX_LABEL_TABLE {
            seeker.skip(len)?;
            oversized.push(name);
        } else {
            let raw = seeker.take(len)?;
            keep(&name, label_table(&raw, layout.big, meta.utf8)?);
        }
        if tagged {
            seeker.expect("</lbl>")?;
        }
    }
    Ok(oversized)
}

pub(in crate::workbench::data) struct Live<R> {
    reader: R,
    layout: Layout,
}
impl<R: Read + Seek> Live<R> {
    pub(in crate::workbench::data) fn open(mut reader: R, len: u64) -> WorkbenchResult<Self> {
        reader
            .seek(SeekFrom::Start(0))
            .map_err(|_| bad("the file is unreadable"))?;
        let mut input = Input {
            inner: BufReader::new(&mut reader),
            pos: 0,
            len,
            big: false,
        };
        let meta = header(&mut input, MAX_VARIABLES)?;
        let (big, data_at) = (input.big, input.pos);
        drop(input);
        let width: u64 = meta.vars.iter().map(|v| v.kind.width() as u64).sum();
        let end = meta.map.map_or(len, |map| map[10]);
        let data = meta
            .rows
            .checked_mul(width)
            .filter(|bytes| *bytes <= end.saturating_sub(data_at))
            .ok_or_else(|| bad("its observation count does not fit the file"))?;
        if meta.map.is_some() {
            // Row offsets are only right if the rows end where the file says.
            Seeker::new(&mut reader, data_at + data, len, big)?.expect("</data>")?;
        }
        Ok(Self {
            reader,
            layout: Layout {
                len,
                meta,
                big,
                data_at,
                width,
            },
        })
    }

    /// The header, the first `LISTED_VARIABLES` variables, and the start of
    /// each value-label set attached to one of them.
    pub(in crate::workbench::data) fn dictionary(&mut self) -> WorkbenchResult<DataDictionary> {
        let Self { reader, layout } = self;
        let meta = &layout.meta;
        let some = |s: &str| (!s.trim().is_empty()).then(|| s.trim().to_string());
        let listed = &meta.vars[..meta.vars.len().min(LISTED_VARIABLES)];
        let wanted: HashSet<&str> = listed
            .iter()
            .filter(|v| !v.labels.is_empty())
            .map(|v| v.labels.as_str())
            .collect();
        let mut sets: Vec<ValueLabelSet> = Vec::new();
        let mut kept_text = 0;
        let read = label_tables(reader, layout, &wanted, |name, labels| {
            if sets.iter().any(|set| set.name == name) {
                return;
            }
            let mut set = ValueLabelSet {
                name: name.to_string(),
                labels: Vec::new(),
                omitted: 0,
            };
            for entry in labels {
                let size = entry.label.len() + entry.value.len();
                if set.labels.len() < LISTED_LABELS && kept_text + size <= LISTED_LABEL_TEXT {
                    kept_text += size;
                    set.labels.push(entry);
                } else {
                    set.omitted += 1;
                }
            }
            sets.push(set);
        });
        let mut notes = Vec::new();
        if !meta.utf8 {
            notes.push(
                "Text in Stata releases before 118 is read as UTF-8 when valid and otherwise as Latin-1."
                    .to_string(),
            );
        }
        // The variables are still worth showing when the labels behind the
        // data cannot be read, so say so instead of refusing the file.
        match read {
            Ok(oversized) if oversized.is_empty() => {}
            Ok(oversized) => notes.push(format!(
                "Value-label sets too large to read: {}.",
                oversized.join(", ")
            )),
            Err(error) => {
                sets.clear();
                notes.push(format!(
                    "The value labels could not be read. {}.",
                    error.message.trim_end_matches('.')
                ));
            }
        }
        Ok(DataDictionary {
            format: "stata",
            release: Some(meta.release.to_string()),
            written_by: None,
            rows: meta.rows,
            variable_count: meta.vars.len(),
            label: some(&meta.label),
            timestamp: some(&meta.timestamp),
            variables: listed
                .iter()
                .map(|v| DataVariable {
                    name: v.name.clone(),
                    label: some(&v.label),
                    storage_type: v.kind.name(),
                    display_format: some(&v.format),
                    value_labels: some(&v.labels),
                })
                .collect(),
            value_labels: sets,
            notes,
            rows_readable: true,
        })
    }

    /// Up to a page of rows from row `start`, with the labels of the values on
    /// it. `total_rows` counts the rows read so far, as for a CSV file.
    pub(in crate::workbench::data) fn rows(
        &mut self,
        start: u64,
        stamp: String,
    ) -> WorkbenchResult<FileTable> {
        let Self { reader, layout } = self;
        let meta = &layout.meta;
        let shown = &meta.vars[..meta.vars.len().min(PAGE_COLUMNS)];
        let mut offsets = Vec::with_capacity(shown.len());
        // Only the start of each observation is read: the shown columns.
        let mut prefix = 0;
        for var in shown {
            offsets.push(prefix);
            prefix += var.kind.width();
        }
        let start = start.min(meta.rows);
        let take = (meta.rows - start)
            .min(PREVIEW_ROWS as u64)
            .min((PAGE_BYTES / prefix.max(1) as u64).max(1));
        let mut rows = Vec::with_capacity(take as usize);
        let mut missing_codes = Vec::new();
        let mut clipped = Vec::new();
        // What each labelled column shows on this page, to look up afterwards.
        let mut seen: Vec<HashSet<String>> = vec![HashSet::new(); shown.len()];
        let mut seeker = Seeker::new(reader, layout.data_at, layout.len, layout.big)?;
        for line in 0..take as usize {
            let index = start + line as u64;
            seeker.go(layout.data_at + index * layout.width)?;
            let record = seeker.take(prefix as u64)?;
            let mut cells = Vec::with_capacity(shown.len());
            for (column, var) in shown.iter().enumerate() {
                let cell = &record[offsets[column]..offsets[column] + var.kind.width()];
                let labelled = !var.labels.is_empty();
                cells.push(match missing(var.kind, cell, layout.big) {
                    Some(EMPTY) => None,
                    Some(code) => {
                        let code = code_name(code);
                        if labelled {
                            seen[column].insert(code.clone());
                        }
                        missing_codes.push(MissingCell {
                            row: line,
                            column,
                            code,
                        });
                        None
                    }
                    // A long string lives in a table behind the data, with no
                    // index to find it by, so the cell is marked and left empty.
                    None if var.kind == Kind::StrL => {
                        clipped.push((Some(index as usize), column));
                        Some(String::new())
                    }
                    None => {
                        let full = value_text(var.kind, cell, layout.big, meta.utf8);
                        let short = cell_text(&full);
                        if short.len() < full.len() {
                            clipped.push((Some(index as usize), column));
                        }
                        if labelled {
                            seen[column].insert(short.clone());
                        }
                        Some(short)
                    }
                });
            }
            rows.push(cells);
        }
        drop(seeker);
        let wanted: HashSet<&str> = shown
            .iter()
            .zip(&seen)
            .filter(|(_, values)| !values.is_empty())
            .map(|(var, _)| var.labels.as_str())
            .collect();
        let mut value_labels: BTreeMap<usize, BTreeMap<String, String>> = BTreeMap::new();
        // Labels annotate the rows. If they cannot be read the rows still show
        // what the file stores, and the dictionary says the labels are unreadable.
        let _ = label_tables(reader, layout, &wanted, |name, labels| {
            for (column, var) in shown.iter().enumerate() {
                if var.labels != name || value_labels.contains_key(&column) {
                    continue;
                }
                let found: BTreeMap<String, String> = labels
                    .iter()
                    .filter(|label| seen[column].contains(&label.value))
                    .map(|label| (label.value.clone(), cell_text(&label.label)))
                    .collect();
                if !found.is_empty() {
                    value_labels.insert(column, found);
                }
            }
        });
        // A date is shown the way a label is: the row keeps the stored number.
        for (column, var) in shown.iter().enumerate() {
            if value_labels.contains_key(&column) {
                continue;
            }
            let dates: BTreeMap<String, String> = rows
                .iter()
                .filter_map(|row| row[column].as_ref())
                .filter_map(|stored| Some((stored.clone(), date_text(&var.format, stored)?)))
                .collect();
            if !dates.is_empty() {
                value_labels.insert(column, dates);
            }
        }
        let next = start + rows.len() as u64;
        Ok(FileTable {
            columns: shown.iter().map(|var| var.name.clone()).collect(),
            total_rows: next as usize,
            start: start as usize,
            rows,
            page_size: PREVIEW_ROWS,
            column_count: None,
            sheet: None,
            sheets: Vec::new(),
            missing_codes,
            value_labels,
            preview: Some(TablePreview {
                next_offset: (next < meta.rows).then_some(next),
                end_reached: next >= meta.rows,
                column_count: meta.vars.len(),
                clipped,
                approximate: false,
                stamp,
            }),
        })
    }
}
