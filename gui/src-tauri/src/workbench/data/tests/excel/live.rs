//! Workbooks as the file viewer shows them: whatever the sheet holds, and every
//! sheet the workbook has.
use super::*;

fn open(book: &[u8], sheet: Option<&str>, start: usize) -> WorkbenchResult<FileTable> {
    file_table(book, book.len() as u64, "xlsx", sheet, start)
}
fn text(at: &str, value: &str) -> String {
    format!(r#"<c r="{at}" t="inlineStr"><is><t>{value}</t></is></c>"#)
}
fn row(number: usize, cells: &str) -> String {
    format!(r#"<row r="{number}">{cells}</row>"#)
}
fn cells(table: &FileTable) -> Vec<Vec<&str>> {
    let shown = |cell: &Option<String>| cell.as_deref().map_or("-", |s| s.to_string().leak());
    table
        .rows
        .iter()
        .map(|row| row.iter().map(shown).collect())
        .collect()
}
fn sheet_part(rows: &str) -> String {
    format!(r#"<worksheet {NS}><sheetData>{rows}</sheetData></worksheet>"#)
}

#[test]
fn an_index_without_a_name_keeps_its_column() {
    // As pandas writes a table with its default index: A1 is left out.
    let sheet = [
        row(1, &(text("B1", "state") + &text("C1", "emp"))),
        row(
            2,
            &(r#"<c r="A2"><v>0</v></c>"#.to_string()
                + &text("B2", "Ohio")
                + r#"<c r="C2"><v>5.5</v></c>"#),
        ),
        row(3, r#"<c r="A3"><v>1</v></c>"#),
    ]
    .concat();
    let table = open(&workbook(&sheet, &[]), None, 0).unwrap();
    assert_eq!(table.columns, ["", "state", "emp"]);
    assert_eq!(cells(&table), [["0", "Ohio", "5.5"], ["1", "-", "-"]]);
    assert_eq!((table.total_rows, table.column_count), (2, Some(3)));
}

#[test]
fn titles_notes_and_repeated_or_blank_names_do_not_stop_a_sheet() {
    let sheet = [
        row(1, &text("A1", "Table 1. Wages")),
        row(
            3,
            &(text("A3", "year") + &text("B3", "wage") + &text("D3", "wage")),
        ),
        row(
            4,
            &(r#"<c r="A4"><v>2019</v></c><c r="B4" t="e"><v>#N/A</v></c>"#.to_string()
                + &text("F4", "see notes")),
        ),
    ]
    .concat();
    let book = workbook(&sheet, &[]);
    let table = open(&book, None, 0).unwrap();
    assert_eq!(table.columns, ["Table 1. Wages", "", "", "", "", ""]);
    assert_eq!(
        cells(&table),
        [
            ["-", "-", "-", "-", "-", "-"],
            ["year", "wage", "-", "wage", "-", "-"],
            ["2019", "-", "-", "-", "-", "see notes"],
        ]
    );
    let code = &table.missing_codes[0];
    assert_eq!((code.row, code.column, code.code.as_str()), (2, 1, "#N/A"));
    let later = open(&book, None, 2).unwrap();
    assert_eq!(cells(&later).len(), 1);
    assert_eq!(later.missing_codes[0].row, 0);
    let named = [
        row(1, &(text("A1", "wage") + &text("C1", "wage"))),
        row(2, r#"<c r="C2"><v>1</v></c>"#),
    ]
    .concat();
    let table = open(&workbook(&named, &[]), None, 0).unwrap();
    assert_eq!(table.columns, ["wage", "", "wage"]);
    // A captured dataset still needs one name for every column.
    assert!(xlsx::read(&book, None, None).is_err());
}

#[test]
fn an_empty_or_unreadable_first_sheet_does_not_hide_the_others() {
    let notes = |table: FileTable| {
        assert_eq!(table.sheet.as_deref(), Some("Notes & sources"));
        assert_eq!(table.sheets, ["Data", "Notes & sources"]);
        assert_eq!(cells(&table), [["-", "From the ministry"]]);
    };
    notes(open(&workbook("", &[]), None, 0).unwrap());
    notes(open(&workbook(&row(1, &text("A1", "Contents")), &[]), None, 0).unwrap());
    let damaged = workbook(r#"<row r="1"><c r="A1"><v>abc</v></c></row>"#, &[]);
    notes(open(&damaged, None, 0).unwrap());
    let chart = format!(
        r#"<Relationships><Relationship Id="rId1" Type="{REL}/chartsheet" Target="chartsheets/sheet1.xml"/><Relationship Id="rId2" Type="{REL}/worksheet" Target="worksheets/sheet2.xml"/></Relationships>"#
    );
    let chart = workbook("", &[("xl/_rels/workbook.xml.rels", chart)]);
    notes(open(&chart, None, 0).unwrap());

    // A sheet that is asked for opens, or says why it can't.
    let empty = open(&workbook("", &[]), Some("Data"), 0).unwrap();
    assert_eq!(empty.sheet.as_deref(), Some("Data"));
    assert_eq!((empty.columns.len(), empty.total_rows), (0, 0));
    assert_eq!(empty.sheets.len(), 2);
    let refused = |book: &[u8]| open(book, Some("Data"), 0).unwrap_err().message;
    assert!(refused(&damaged).contains("invalid number"));
    assert!(refused(&chart).contains("not a worksheet"));

    // With nothing to show in any sheet, the list is still there.
    let blank = |first: &str| {
        let book = workbook(first, &[("xl/worksheets/sheet2.xml", sheet_part(""))]);
        open(&book, None, 0)
    };
    assert_eq!(blank("").unwrap().sheets.len(), 2);
    let title = blank(&row(1, &text("A1", "Contents"))).unwrap();
    assert_eq!(title.columns, ["Contents"]);
    let only = workbook(
        r#"<row r="1"><c r="A1"><v>abc</v></c></row>"#,
        &[("xl/worksheets/sheet2.xml", "<worksheet></row>".into())],
    );
    assert!(open(&only, None, 0)
        .unwrap_err()
        .message
        .contains("invalid number"));
}

#[test]
fn a_wide_sheet_reports_every_column_and_shows_the_first() {
    let names: String = (0..150)
        .map(|i| format!(r#"<c t="inlineStr"><is><t>v{i}</t></is></c>"#))
        .collect();
    let values: String = (0..150).map(|i| format!("<c><v>{i}</v></c>")).collect();
    let sheet = row(1, &names) + &row(2, &values);
    let table = open(&workbook(&sheet, &[]), None, 0).unwrap();
    assert_eq!(table.column_count, Some(150));
    assert_eq!((table.columns.len(), table.rows[0].len()), (100, 100));
    assert_eq!(table.rows[0][99].as_deref(), Some("99"));
    let sent = serde_json::to_value(&table).unwrap();
    assert_eq!(sent["columnCount"], 150);
    assert!(sent.get("preview").is_none(), "a workbook is read by page");

    let wide = |column: &str| {
        let far = row(1, &text(&format!("{column}1"), "far"));
        open(&workbook(&far, &[]), Some("Data"), 0)
    };
    assert_eq!(wide("BXX").unwrap().column_count, Some(2000));
    assert!(wide("BXY").unwrap_err().message.contains("2,000 columns"));
    // Cells with no reference count on from the last one, up to Excel's limit.
    let many = row(1, &"<c/>".repeat(16_385));
    let error = open(&workbook(&many, &[]), Some("Data"), 0).unwrap_err();
    assert!(error.message.contains("too many cells"));
}

#[test]
fn rows_that_repeat_inside_each_other_are_refused() {
    let nested = concat!(
        r#"<row r="1"><c><v>1</v></c></row><row r="2"><row r="3"><c><v>1</v></c></row>"#,
        r#"<c><v>1</v></c></row>"#
    );
    let last = format!(
        r#"<row r="{}"><row><c><v>1</v></c></row></row>"#,
        usize::MAX
    );
    for sheet in [nested, &last] {
        let error = open(&workbook(sheet, &[]), Some("Data"), 0).unwrap_err();
        assert!(error.message.contains("out of order"), "{}", error.message);
    }
}

#[test]
fn dates_are_shown_only_where_the_cell_format_says_so() {
    let dated = |system: &str| {
        let sheet = [
            row(
                1,
                &(text("A1", "opened") + r#"<c r="B1" s="1"><v>45291</v></c>"#),
            ),
            row(
                2,
                r#"<c r="A2" s="1"><v>45291</v></c><c r="B2"><v>45291</v></c>"#,
            ),
            row(
                3,
                r#"<c r="A3" s="2"><v>45292</v></c><c r="B3" s="1"><v>45291</v></c>"#,
            ),
            row(
                4,
                r#"<c r="A4"><v>7</v></c><c r="B4" s="1"><v>45300</v></c>"#,
            ),
        ]
        .concat();
        let book = format!(
            r#"<workbook {NS}><workbookPr date1904="{system}"/><sheets><sheet name="Data" sheetId="1" r:id="rId1"/></sheets></workbook>"#
        );
        open(&workbook(&sheet, &[("xl/workbook.xml", book)]), None, 0).unwrap()
    };
    let table = dated("0");
    assert_eq!(table.columns, ["opened", "2023-12-31"]);
    // The rows keep the stored numbers, which Explore sorts and compares.
    assert_eq!(cells(&table)[0], ["45291", "45291"]);
    let shown = |table: &FileTable, column: usize| {
        table.value_labels[&column]
            .iter()
            .map(|(stored, date)| format!("{stored}={date}"))
            .collect::<Vec<_>>()
    };
    assert_eq!(shown(&table, 0), ["45291=2023-12-31", "45292=2024-01-01"]);
    // B2 holds the same number as B3 with no date format, so neither changes.
    assert_eq!(shown(&table, 1), ["45300=2024-01-09"]);
    assert_eq!(
        shown(&dated("1"), 0),
        ["45291=2028-01-01", "45292=2028-01-02"]
    );
}
