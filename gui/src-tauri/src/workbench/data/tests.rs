//! Format readers and catalog capture. Stata and Excel fixtures are built in
//! the submodules as bytes, so the tests need neither Stata nor Excel.
mod excel;
pub(crate) mod parquet;
pub(crate) mod stata;

use super::*;
use crate::workbench::store::{CreateWorkspaceRequest, Store};
use excel::{workbook, SHEET};
use stata::survey;

fn store() -> (tempfile::TempDir, Store, String) {
    let temp = tempfile::tempdir().unwrap();
    let store = Store::open_at(&temp.path().join("store")).unwrap();
    let ws = store
        .create_legacy_workspace(CreateWorkspaceRequest {
            name: "Data".into(),
            root: None,
            operation_id: "workspace".into(),
        })
        .unwrap()
        .record
        .id;
    (temp, store, ws)
}
fn acquisition() -> DataAcquisition {
    DataAcquisition {
        provider: "local import".into(),
        source: "fixture".into(),
        retrieved_at: crate::workbench::desk::now(),
        requested_vintage: None,
        returned_vintage: None,
        series_ids: vec![],
        units: None,
        frequency: None,
        transformation: None,
    }
}
fn import(store: &Store, ws: &str, bytes: &[u8], ext: &str) -> crate::workbench::desk::DeskRecord {
    import_bytes(store, ws, "Survey", bytes, ext, acquisition(), None, ext).unwrap()
}

#[test]
fn stata_and_excel_captures_feed_dictionary_policy_and_previews() {
    let (_temp, store, ws) = store();
    let record = import(&store, &ws, &survey(118, false).modern(), "dta");
    let version: DatasetVersion = serde_json::from_value(record.body.clone()).unwrap();
    assert!(version.artifact_id.is_some());
    assert_eq!((version.delimiter.as_str(), version.rows), ("dta", 4));
    assert_eq!(version.value_labels[0].name, "sexlbl");
    let body = serde_json::to_string(&record.body).unwrap();
    let hidden = dictionary_text(&body, &DataPolicy::default()).unwrap();
    assert!(hidden.contains("Refused") && hidden.contains("Household income"));
    let columns =
        |text: &str| serde_json::from_str::<serde_json::Value>(text).unwrap()["columns"].clone();
    for c in columns(&hidden).as_array().unwrap() {
        assert!(
            c.get("missing").is_none() && c.get("missingCodes").is_none(),
            "summaries are off"
        );
    }
    let shown = dictionary_text(
        &body,
        &DataPolicy {
            summaries: true,
            ..DataPolicy::default()
        },
    )
    .unwrap();
    assert_eq!(columns(&shown)[1]["missingCodes"][".b"], 1);
    let preview = preview_rows(&store, &ws, &record.id, 0, false).unwrap();
    assert_eq!(preview.total_rows, 4);
    assert!(preview.missing_codes.iter().any(|m| m.code == ".a"));
    assert!(
        preview_rows(&store, &ws, &record.id, 0, true).is_err(),
        "assistant rows stay off"
    );

    let record = import(&store, &ws, &workbook(SHEET, &[]), "xlsx");
    assert_eq!(record.body["delimiter"], "xlsx");
    assert_eq!(record.body["sourceFormat"]["sheet"], "Data");
    let preview = preview_rows(&store, &ws, &record.id, 0, false).unwrap();
    assert_eq!(preview.rows[0][0].as_deref(), Some("France"));
}

#[test]
fn csv_preserves_missing_unicode_and_newlines() {
    let rows = csv::parse("name,x\r\n\"α,β\",\r\n\"two\nlines\",0\r\n", b',').unwrap();
    assert_eq!(rows.len(), 3);
    assert_eq!(rows[1], vec!["α,β", ""]);
    assert_eq!(rows[2], vec!["two\nlines", "0"]);
    assert!(csv::missing(&rows[1][1]));
    assert!(!csv::missing(&rows[2][1]));
    assert!(csv::parse("x,y\n1", b',').is_err());
    assert!(csv::parse("x\n\"bad", b',').is_err());
}

#[test]
fn csv_windows_page_rows_and_keep_missing_cells_missing() {
    let mut text = String::from("name,value\n");
    for row in 0..450 {
        text.push_str(&format!("r{row},{row}\n"));
    }
    let first = super::csv::window(text.as_bytes(), "csv", 0).unwrap();
    assert_eq!(first.columns, ["name", "value"]);
    let last = super::csv::window(text.as_bytes(), "csv", 440).unwrap();
    assert_eq!(last.rows.len(), 10);
    assert_eq!(last.rows[0][0].as_deref(), Some("r440"));
    let duplicate = super::csv::window(b"a,a\n1,NA\n", "csv", 0).unwrap();
    assert_eq!(duplicate.rows[0], [Some("1".to_string()), None]);
}

#[test]
fn csv_within_the_stated_limits_previews_past_two_million_cells() {
    let (_temp, store, ws) = store();
    let names = (0..10).map(|c| format!("c{c}")).collect::<Vec<_>>();
    let mut text = names.join(",") + "\n";
    for row in 0..300_000 {
        text.push_str(&format!("r{row},{row},,3,4,5,6,7,8,{}.5\n", row % 7));
    }
    assert!(text.len() < 32 * 1024 * 1024);
    let record = import(&store, &ws, text.as_bytes(), "csv");
    let page = preview_rows(&store, &ws, &record.id, 250_000, false).unwrap();
    assert_eq!((page.start, page.total_rows), (250_000, 300_000));
    assert_eq!(page.rows.len(), 25);
    let first: Vec<_> = page.rows[0].iter().map(|c| c.as_deref()).collect();
    assert_eq!(
        first,
        [
            Some("r250000"),
            Some("250000"),
            None,
            Some("3"),
            Some("4"),
            Some("5"),
            Some("6"),
            Some("7"),
            Some("8"),
            Some("2.5"),
        ]
    );
    assert_eq!(page.rows[24][0].as_deref(), Some("r250024"));
    let past = preview_rows(&store, &ws, &record.id, 300_000, false).unwrap();
    assert!(past.rows.is_empty());
}

#[test]
fn csv_reading_enforces_the_row_limit_and_rejects_ragged_rows() {
    let exact = "x\n".to_string() + &"1\n".repeat(1_000_000);
    let last = csv::window(exact.as_bytes(), "csv", 999_999).unwrap();
    assert_eq!(last.rows.len(), 1);
    let over = exact + "1\n";
    assert!(csv::window(over.as_bytes(), "csv", 0)
        .unwrap_err()
        .message
        .contains("one million rows"));
    assert!(csv::window(b"a,b\n1,2\n3\n", "csv", 0)
        .unwrap_err()
        .message
        .contains("row 3"));
    assert!(csv::window(b"", "csv", 0).is_err());
    let tsv = csv::window(b"a\tb\n1\t\n", "tsv", 0).unwrap();
    assert_eq!(tsv.rows, [[Some("1".to_string()), None]]);
}

#[test]
fn csv_ending_in_blank_lines_keeps_its_rows() {
    for text in ["a,b\n1,2\n\n", "a,b\r\n1,2\r\n\r\n\r\n", "a,b\n1,2\n\n\n\n"] {
        assert_eq!(csv::parse(text, b',').unwrap().len(), 2, "{text:?}");
    }
    assert_eq!(
        csv::window(b"a,b\n1,2\n\n", "csv", 0).unwrap().rows.len(),
        1
    );
    // In one column an empty line is a value, unless nothing follows it.
    assert_eq!(csv::parse("a\n1\n\n2\n\n", b',').unwrap().len(), 4);
    assert_eq!(csv::parse("a\n1\n\n2", b',').unwrap().len(), 4);
    // Quotes make it a cell, not a blank line.
    assert_eq!(csv::parse("a\n\"\"\n", b',').unwrap().len(), 2);
    assert!(csv::parse("\n\n", b',').is_err());
}

#[test]
fn csv_errors_name_the_row_and_the_encoding() {
    let ragged = csv::window(b"a,b\n1,2\n3\n4,5\n", "csv", 0).unwrap_err();
    assert_eq!(
        ragged.message,
        "CSV row 3 has 1 column, but the header has 2"
    );
    let gap = csv::window(b"a,b\n1,2\n\n4,5\n", "csv", 0).unwrap_err();
    assert!(gap.message.contains("row 3"), "{}", gap.message);
    let excel = csv::window(b"name\ncaf\xe9\n", "csv", 0).unwrap_err();
    assert!(excel.message.contains("Windows-1252"), "{}", excel.message);
    assert!(!excel.message.contains("utf-8 sequence"));
    let wide = csv::window(b"\xff\xfea\0", "csv", 0).unwrap_err();
    assert!(wide.message.contains("UTF-16"), "{}", wide.message);
}

#[test]
fn saved_connector_provenance_survives_dataset_round_trip() {
    let mut acquisition = acquisition();
    acquisition.provider = "world_bank".into();
    acquisition.retrieved_at = "2026-10-28T00:00:00Z".into();
    let mut saved = serde_json::json!({
        "schemaVersion": 1,
        "artifactId": "data_fixture",
        "contentHash": "ab".repeat(32),
        "externalReference": null,
        "rows": 2,
        "columns": [],
        "acquisition": acquisition,
        "diagnosticsCoverage": "exhaustive captured rows",
        "delimiter": "csv",
        "limitations": [],
        "connector": {
            "connector": "world_bank",
            "query": {"indicator": "fixture"},
            "requestUrls": ["https://api.worldbank.org/v2/fixture"],
            "lastUpdated": null,
            "licence": "CC BY 4.0",
            "notice": "Fixture notice",
            "citation": "Fixture citation",
            "termsUrl": "https://www.worldbank.org/terms",
            "termsReviewed": "2026-10-28"
        }
    });
    let dataset: DatasetVersion = serde_json::from_value(saved.clone()).unwrap();
    assert_eq!(serde_json::to_value(dataset).unwrap(), saved);
    saved.as_object_mut().unwrap().remove("connector");
    let dataset: DatasetVersion = serde_json::from_value(saved.clone()).unwrap();
    assert_eq!(serde_json::to_value(dataset).unwrap(), saved);
}
