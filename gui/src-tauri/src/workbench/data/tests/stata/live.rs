//! Stata files read where they sit: the dictionary from the header and the
//! value labels behind the data, and rows by offset, never the whole file.
use super::*;
use std::io::{Cursor, Read, Seek, SeekFrom};

fn dictionary(bytes: &[u8]) -> WorkbenchResult<DataDictionary> {
    data_dictionary(Cursor::new(bytes), bytes.len() as u64)
}
fn rows(bytes: &[u8], offset: Option<u64>) -> WorkbenchResult<FileTable> {
    let resume = offset.map(|offset| TableResume {
        offset,
        stamp: "v1".into(),
    });
    data_rows(
        Cursor::new(bytes),
        bytes.len() as u64,
        resume.as_ref(),
        "v1".into(),
    )
}
/// A file that counts the bytes it hands out.
struct Counted<'a> {
    inner: Cursor<&'a [u8]>,
    read: u64,
}
impl Read for Counted<'_> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        let n = self.inner.read(buf)?;
        self.read += n as u64;
        Ok(n)
    }
}
impl Seek for Counted<'_> {
    fn seek(&mut self, to: SeekFrom) -> std::io::Result<u64> {
        self.inner.seek(to)
    }
}

#[test]
fn stata_dictionaries_give_the_header_variables_and_attached_labels() {
    let mut files: Vec<(String, Vec<u8>)> = [(118, false), (119, true), (117, true), (118, true)]
        .into_iter()
        .map(|(release, big)| (release.to_string(), survey(release, big).modern()))
        .collect();
    let mut legacy = survey(115, false);
    legacy.vars.pop(); // releases before 117 have no strL
    for row in &mut legacy.rows {
        row.pop();
    }
    files.push(("115".into(), legacy.legacy()));
    legacy.release = 114;
    files.push(("114".into(), legacy.legacy()));
    legacy.release = 113;
    files.push(("113".into(), legacy_113(&legacy)));
    for (release, bytes) in files {
        let d = dictionary(&bytes).unwrap_or_else(|e| panic!("{release}: {}", e.message));
        assert_eq!(
            (d.format, d.release.as_deref(), d.rows),
            ("stata", Some(release.as_str()), 4),
            "{release}"
        );
        assert!(d.rows_readable && d.written_by.is_none());
        let legacy = release.as_str() < "117";
        assert_eq!(d.variable_count, if legacy { 6 } else { 7 });
        assert_eq!(d.variables.len(), d.variable_count);
        let label = if legacy {
            "Legacy survey"
        } else {
            "Household survey"
        };
        assert_eq!(d.label.as_deref(), Some(label));
        assert_eq!(d.timestamp.as_deref(), Some("28 Oct 2026 09:30"));
        let sex = d.variables.iter().find(|v| v.name == "sex").unwrap();
        assert_eq!(
            sex,
            &DataVariable {
                name: "sex".into(),
                label: Some("Sex of respondent".into()),
                storage_type: "byte".into(),
                display_format: Some("%8.0g".into()),
                value_labels: Some("sexlbl".into()),
            }
        );
        assert_eq!(d.variables[3].storage_type, "str8");
        assert_eq!(d.variables[4].display_format.as_deref(), Some("%td"));
        // Only the set a variable uses is read, and its missing code stays a code.
        assert_eq!(d.value_labels.len(), 1, "{release}");
        let labels: Vec<_> = d.value_labels[0]
            .labels
            .iter()
            .map(|l| (l.value.as_str(), l.label.as_str()))
            .collect();
        assert_eq!(
            labels,
            vec![("1", "Male"), ("2", "Female"), (".a", "Refused")]
        );
        assert_eq!(
            d.notes.iter().any(|n| n.contains("Latin-1")),
            release.as_str() < "118"
        );
    }
}

#[test]
fn a_stata_codebook_names_every_variable_and_no_value() {
    let bytes = survey(118, false).modern();
    let d = dictionary(&bytes).unwrap();
    let text = codebook_text("data/survey.dta", bytes.len() as u64, &d);
    assert!(text.starts_with(&format!(
        "data/survey.dta: Stata data (format 118) file, {} bytes\n",
        bytes.len()
    )));
    assert!(text.contains(
        "Observations: 4\nVariables: 7\nLabel: Household survey\nSaved: 28 Oct 2026 09:30\n"
    ));
    assert!(text.contains("No rows were read"));
    assert!(text.contains("sex | byte | %8.0g | sexlbl | Sex of respondent\n"));
    assert!(text.contains("income | double | %10.2f |  | Household income (USD)\n"));
    assert!(text.contains("note | strL | %9s |  | \n"));
    assert!(text
        .contains("\nValue labels (value = label):\nsexlbl: 1 = Male; 2 = Female; .a = Refused\n"));
    // Neither the rows nor a set no variable uses.
    for value in [
        "1234.5",
        "Ann",
        "Zoë",
        "A long answer",
        "Never attached",
        "21915",
    ] {
        assert!(!text.contains(value), "{value} in {text}");
        assert!(!serde_json::to_string(&d).unwrap().contains(value));
    }
}

#[test]
fn stata_rows_carry_their_labels_missing_codes_and_strl_markers() {
    let bytes = survey(118, true).modern();
    let page = rows(&bytes, None).unwrap();
    assert_eq!(
        page.columns,
        ["id", "income", "sex", "name", "interview", "score", "note"]
    );
    let row = |i: usize| {
        page.rows[i]
            .iter()
            .map(|c| c.as_deref())
            .collect::<Vec<_>>()
    };
    assert_eq!(
        row(0),
        vec![
            Some("1"),
            Some("1234.5"),
            Some("1"),
            Some("Ann"),
            Some("21915"),
            Some("1.5"),
            Some("")
        ]
    );
    assert_eq!(
        row(1),
        vec![Some("2"), None, Some("2"), None, None, None, None]
    );
    assert_eq!(row(2)[3], Some("Zoë"));
    let codes: Vec<(usize, usize, &str)> = page
        .missing_codes
        .iter()
        .map(|m| (m.row, m.column, m.code.as_str()))
        .collect();
    assert_eq!(
        codes,
        vec![
            (1, 1, "."),
            (1, 4, ".a"),
            (1, 5, ".a"),
            (2, 0, "."),
            (2, 1, ".b"),
            (2, 2, ".z"),
            (2, 5, "."),
            (3, 2, "."),
            (3, 4, "."),
        ]
    );
    // Labels for the values this page shows; a long string is marked, not read.
    assert_eq!(page.value_labels.len(), 2);
    // A date shows as one, and the row keeps the number Stata stores.
    assert_eq!(page.value_labels[&4]["21915"], "01jan2020");
    assert_eq!(
        page.value_labels[&2],
        [("1", "Male"), ("2", "Female")]
            .into_iter()
            .map(|(v, l)| (v.to_string(), l.to_string()))
            .collect::<std::collections::BTreeMap<String, String>>()
    );
    let preview = page.preview.as_ref().unwrap();
    assert_eq!(
        preview.clipped,
        vec![(Some(0), 6), (Some(2), 6), (Some(3), 6)]
    );
    assert_eq!(
        (
            preview.next_offset,
            preview.end_reached,
            preview.column_count
        ),
        (None, true, 7)
    );
    assert_eq!((page.total_rows, page.start), (4, 0));
    let json = serde_json::to_value(&page).unwrap();
    assert_eq!(json["valueLabels"]["2"]["1"], "Male");
    assert_eq!(json["missingCodes"][0]["code"], ".");
}

#[test]
fn stata_rows_page_by_offset_and_refuse_a_changed_file() {
    let bytes = repeat_rows(&survey(118, false).modern(), 60);
    let first = rows(&bytes, None).unwrap();
    assert_eq!(first.rows.len(), 100);
    let preview = first.preview.as_ref().unwrap();
    assert_eq!(
        (preview.next_offset, preview.end_reached),
        (Some(100), false)
    );
    assert_eq!(first.total_rows, 100);
    let second = rows(&bytes, Some(100)).unwrap();
    assert_eq!((second.start, second.rows.len()), (100, 100));
    assert_eq!(second.rows[1][0].as_deref(), Some("2"));
    // Codes count rows from the start of their page.
    assert!(second
        .missing_codes
        .iter()
        .any(|m| (m.row, m.code.as_str()) == (2, ".b")));
    let last = rows(&bytes, Some(200)).unwrap();
    assert_eq!((last.rows.len(), last.total_rows), (40, 240));
    assert!(last.preview.as_ref().unwrap().end_reached);
    assert!(rows(&bytes, Some(500)).unwrap().rows.is_empty());
    let resume = TableResume {
        offset: 100,
        stamp: "v1".into(),
    };
    let changed = data_rows(
        Cursor::new(&bytes),
        bytes.len() as u64,
        Some(&resume),
        "v2".into(),
    )
    .unwrap_err();
    assert_eq!(changed.code, "file_changed");
}

#[test]
fn a_large_stata_file_opens_without_reading_its_data() {
    let bytes = repeat_rows(&survey(118, false).modern(), 100_000);
    assert!(bytes.len() > 10_000_000);
    let mut file = Counted {
        inner: Cursor::new(&bytes),
        read: 0,
    };
    let d = data_dictionary(&mut file, bytes.len() as u64).unwrap();
    assert_eq!((d.rows, d.value_labels.len()), (400_000, 1));
    assert!(file.read < 300_000, "read {} bytes", file.read);
    let mut file = Counted {
        inner: Cursor::new(&bytes),
        read: 0,
    };
    let resume = TableResume {
        offset: 399_950,
        stamp: "v1".into(),
    };
    let page = data_rows(&mut file, bytes.len() as u64, Some(&resume), "v1".into()).unwrap();
    assert_eq!(page.rows.len(), 50);
    assert!(file.read < 300_000, "read {} bytes", file.read);
}

#[test]
fn damaged_stata_files_are_refused_and_unreadable_labels_are_noted() {
    let bytes = survey(118, false).modern();
    for cut in (0..bytes.len()).step_by(41) {
        assert!(dictionary(&bytes[..cut]).is_err(), "cut at {cut}");
    }
    // The data must end where the section map says.
    let mut short = bytes.clone();
    let at = find(&short, b"<N>") + 3;
    short[at..at + 8].copy_from_slice(&3u64.to_le_bytes());
    assert!(dictionary(&short).is_err());
    assert!(dictionary(b"PK\x03\x04 not data")
        .unwrap_err()
        .message
        .contains("not a Stata or Parquet"));
    // Labels behind the data that cannot be read leave the variables readable.
    let mut labels = bytes.clone();
    let at = find(&labels, b"<lbl>");
    labels[at..at + 5].copy_from_slice(b"<bad>");
    let d = dictionary(&labels).unwrap();
    assert_eq!(d.variables.len(), 7);
    assert!(d.value_labels.is_empty());
    assert!(d
        .notes
        .iter()
        .any(|n| n.starts_with("The value labels could not be read")));
    let page = rows(&labels, None).unwrap();
    assert_eq!(page.rows.len(), 4);
    // The dates need no labels.
    assert_eq!(page.value_labels.keys().collect::<Vec<_>>(), [&4]);
}
