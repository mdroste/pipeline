//! What a data file declares about itself: its variables, their labels and
//! types, and how many rows it holds. Stata and Parquet files keep this apart
//! from their data, so it is read without a single row. The file viewer shows
//! it, and the assistant's file tool and Ask about this return it as text in
//! place of the file's bytes.
//!
//! Nothing here counts or summarizes values: that would mean reading the data.
use super::dta::live::Live;
use super::file_table::FileTable;
use super::{parquet, TableResume, ValueLabelSet};
use crate::workbench::store::{WorkbenchError, WorkbenchResult};
use serde::Serialize;
use std::io::{Read, Seek, SeekFrom};

/// Variables listed in a dictionary. `variable_count` is always the file's own.
pub(super) const LISTED_VARIABLES: usize = 5_000;
/// The dictionary as text, at most. A source captured for a conversation holds
/// 64 KiB of text, and a longer codebook would crowd out the conversation.
pub const DICTIONARY_TEXT_BYTES: usize = 64 * 1024;
/// Value labels start once the variable list has used this much of the text.
const VARIABLE_TEXT_BYTES: usize = 48 * 1024;
/// Entries written per value-label set in the text.
const TEXT_LABELS: usize = 30;

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct DataVariable {
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    /// As the file declares it: `double`, `str12`, `int64`, `timestamp (microseconds, UTC)`.
    pub storage_type: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub display_format: Option<String>,
    /// Name of the attached set in `DataDictionary::value_labels`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub value_labels: Option<String>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DataDictionary {
    /// `stata` or `parquet`.
    pub format: &'static str,
    /// The Stata release the file was saved in, such as `118`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub release: Option<String>,
    /// The program a Parquet file names as its writer.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub written_by: Option<String>,
    pub rows: u64,
    /// Every variable in the file, including any past `variables`.
    pub variable_count: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub timestamp: Option<String>,
    pub variables: Vec<DataVariable>,
    /// The first entries of each set attached to a listed variable.
    pub value_labels: Vec<ValueLabelSet>,
    /// What a reader should know about how this file was read.
    pub notes: Vec<String>,
    /// Rows can be paged with `data_rows`.
    pub rows_readable: bool,
}

/// Stata and Parquet files, by name. The readers check the bytes.
pub fn is_data_file(path: &str) -> bool {
    std::path::Path::new(path)
        .extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| {
            extension.eq_ignore_ascii_case("dta") || extension.eq_ignore_ascii_case("parquet")
        })
}

/// The dictionary of a Stata or Parquet file. The format comes from the file's
/// first bytes, so a misnamed file still reaches the reader that fits it.
pub fn data_dictionary(mut reader: impl Read + Seek, size: u64) -> WorkbenchResult<DataDictionary> {
    let mut magic = Vec::with_capacity(4);
    reader
        .by_ref()
        .take(4)
        .read_to_end(&mut magic)
        .map_err(super::err)?;
    reader.seek(SeekFrom::Start(0)).map_err(super::err)?;
    // Stata files start with `<stata_dta>` or, before release 117, the release.
    match magic.first() {
        _ if parquet::is_parquet(&magic) => parquet::dictionary(reader, size),
        Some(b'<' | 102..=119) => Live::open(reader, size)?.dictionary(),
        _ => Err(WorkbenchError::invalid(
            "This file is not a Stata or Parquet data file.",
        )),
    }
}

/// One page of a Stata file's rows. `resume` carries the row to start at and
/// the stamp of the version the earlier pages came from.
pub fn data_rows(
    reader: impl Read + Seek,
    size: u64,
    resume: Option<&TableResume>,
    stamp: String,
) -> WorkbenchResult<FileTable> {
    if resume.is_some_and(|resume| resume.stamp != stamp) {
        let mut error = WorkbenchError::invalid("This file changed on disk");
        error.code = "file_changed".into();
        return Err(error);
    }
    Live::open(reader, size)?.rows(resume.map_or(0, |resume| resume.offset), stamp)
}

/// One line of text: labels come from the file and may hold anything.
fn line(text: &str) -> String {
    text.split(|c: char| c.is_control())
        .map(str::trim)
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

/// The dictionary as text for an assistant: every fact the file declares and
/// no rows. `path` and `size` are the file's, as the project names it.
pub fn codebook_text(path: &str, size: u64, dictionary: &DataDictionary) -> String {
    let stata = dictionary.format == "stata";
    let (rows, variables) = if stata {
        ("Observations", "Variables")
    } else {
        ("Rows", "Columns")
    };
    let mut out = format!(
        "{path}: {} file, {size} bytes\n",
        match (&dictionary.release, stata) {
            (Some(release), true) => format!("Stata data (format {release})"),
            (None, true) => "Stata data".into(),
            _ => "Parquet".into(),
        }
    );
    out.push_str(&format!("{rows}: {}\n", dictionary.rows));
    out.push_str(&format!("{variables}: {}\n", dictionary.variable_count));
    for (name, value) in [
        ("Label", &dictionary.label),
        ("Saved", &dictionary.timestamp),
        ("Written by", &dictionary.written_by),
    ] {
        if let Some(value) = value {
            out.push_str(&format!("{name}: {}\n", line(value)));
        }
    }
    out.push_str(
        "This is the file's dictionary, read from the file itself. No rows were read, so it says nothing about values, missing data, or distributions.\n",
    );
    if stata {
        out.push_str(
            "Dates and times are stored as Stata numbers (for example, days since 1 January 1960 under %td); the display format says how each is shown.\n",
        );
    }
    for note in &dictionary.notes {
        out.push_str(&format!("{}\n", line(note)));
    }
    out.push_str(if stata {
        "\nVariables (name | type | display format | value labels | label):\n"
    } else {
        "\nColumns (name | type):\n"
    });
    let mut written = 0;
    for variable in &dictionary.variables {
        let entry = if stata {
            format!(
                "{} | {} | {} | {} | {}\n",
                line(&variable.name),
                variable.storage_type,
                variable
                    .display_format
                    .as_deref()
                    .map(line)
                    .unwrap_or_default(),
                variable
                    .value_labels
                    .as_deref()
                    .map(line)
                    .unwrap_or_default(),
                variable.label.as_deref().map(line).unwrap_or_default(),
            )
        } else {
            format!("{} | {}\n", line(&variable.name), variable.storage_type)
        };
        if out.len() + entry.len() > VARIABLE_TEXT_BYTES {
            break;
        }
        out.push_str(&entry);
        written += 1;
    }
    if written < dictionary.variable_count {
        out.push_str(&format!(
            "{} more {} are not listed here.\n",
            dictionary.variable_count - written,
            variables.to_lowercase()
        ));
    }
    // Only sets whose variable made it into the list above are worth their room.
    let listed: std::collections::HashSet<&str> = dictionary.variables[..written]
        .iter()
        .filter_map(|variable| variable.value_labels.as_deref())
        .collect();
    let mut heading = false;
    let mut left_out = 0;
    for set in &dictionary.value_labels {
        if !listed.contains(set.name.as_str()) {
            continue;
        }
        let shown = set.labels.len().min(TEXT_LABELS);
        let mut entry = format!(
            "{}: {}",
            line(&set.name),
            set.labels[..shown]
                .iter()
                .map(|label| format!("{} = {}", label.value, line(&label.label)))
                .collect::<Vec<_>>()
                .join("; ")
        );
        let more = set.omitted + set.labels.len() - shown;
        if more > 0 {
            entry.push_str(&format!("; and {more} more"));
        }
        entry.push('\n');
        // Leave room for the closing count.
        if out.len() + entry.len() + 80 > DICTIONARY_TEXT_BYTES {
            left_out += 1;
            continue;
        }
        if !heading {
            out.push_str("\nValue labels (value = label):\n");
            heading = true;
        }
        out.push_str(&entry);
    }
    if left_out > 0 {
        out.push_str(&format!(
            "{left_out} more value-label sets are not listed here.\n"
        ));
    }
    out
}
