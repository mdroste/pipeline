//! Parquet footers written field by field in Thrift's compact encoding, and
//! reader tests. No Parquet library is involved on either side.
use super::*;
use std::io::Cursor;

const I32: u8 = 5;
const I64: u8 = 6;
const BINARY: u8 = 8;
const LIST: u8 = 9;
const STRUCT: u8 = 12;

/// A Thrift compact writer: enough of the encoding for a `FileMetaData`.
#[derive(Default)]
struct Writer {
    out: Vec<u8>,
    /// The last field id written in each open struct.
    last: Vec<i16>,
}
impl Writer {
    fn varint(&mut self, mut value: u64) {
        loop {
            let byte = (value & 0x7f) as u8;
            value >>= 7;
            if value == 0 {
                return self.out.push(byte);
            }
            self.out.push(byte | 0x80);
        }
    }
    fn zigzag(&mut self, value: i64) {
        self.varint(((value << 1) ^ (value >> 63)) as u64);
    }
    fn field(&mut self, id: i16, kind: u8) {
        let last = self.last.last_mut().unwrap();
        let delta = id - *last;
        *last = id;
        if (1..=15).contains(&delta) {
            self.out.push((delta as u8) << 4 | kind);
        } else {
            self.out.push(kind);
            self.zigzag(i64::from(id));
        }
    }
    fn int(&mut self, id: i16, kind: u8, value: i64) {
        self.field(id, kind);
        self.zigzag(value);
    }
    fn text(&mut self, id: i16, value: &str) {
        self.field(id, BINARY);
        self.bytes(value.as_bytes());
    }
    fn bytes(&mut self, value: &[u8]) {
        self.varint(value.len() as u64);
        self.out.extend(value);
    }
    fn flag(&mut self, id: i16, value: bool) {
        self.field(id, if value { 1 } else { 2 });
    }
    fn open(&mut self) {
        self.last.push(0);
    }
    fn open_field(&mut self, id: i16) {
        self.field(id, STRUCT);
        self.open();
    }
    fn close(&mut self) {
        self.out.push(0);
        self.last.pop();
    }
    fn list(&mut self, id: i16, kind: u8, count: usize) {
        self.field(id, LIST);
        self.list_header(kind, count);
    }
    fn list_header(&mut self, kind: u8, count: usize) {
        if count < 15 {
            self.out.push((count as u8) << 4 | kind);
        } else {
            self.out.push(0xf0 | kind);
            self.varint(count as u64);
        }
    }
    /// An empty struct in a union: the field's id is the value.
    fn marker(&mut self, id: i16) {
        self.open_field(id);
        self.close();
    }
}

/// One `SchemaElement`. `annotate` writes its logical type, if any.
struct Column {
    name: &'static str,
    /// The physical type; a group has none.
    kind: Option<i64>,
    length: Option<i64>,
    repetition: i64,
    children: Option<i64>,
    converted: Option<i64>,
    decimal: Option<(i64, i64)>,
    annotate: Option<fn(&mut Writer)>,
}
fn leaf(name: &'static str, kind: i64) -> Column {
    Column {
        name,
        kind: Some(kind),
        length: None,
        repetition: 1,
        children: None,
        converted: None,
        decimal: None,
        annotate: None,
    }
}
fn group(name: &'static str, children: i64, repetition: i64) -> Column {
    Column {
        kind: None,
        children: Some(children),
        repetition,
        ..leaf(name, 0)
    }
}
fn schema() -> Vec<Column> {
    vec![
        group("schema", 12, 0),
        Column {
            repetition: 0,
            ..leaf("id", 2)
        },
        Column {
            converted: Some(0),
            annotate: Some(|w| w.marker(1)),
            ..leaf("name", 6)
        },
        leaf("wage", 5),
        Column {
            converted: Some(6),
            annotate: Some(|w| w.marker(6)),
            ..leaf("hired", 1)
        },
        Column {
            annotate: Some(|w| {
                w.open_field(8);
                w.flag(1, true);
                w.open_field(2);
                w.marker(2);
                w.close();
                w.close();
            }),
            ..leaf("seen", 2)
        },
        Column {
            length: Some(16),
            decimal: Some((2, 38)),
            annotate: Some(|w| {
                w.open_field(5);
                w.int(1, I32, 2);
                w.int(2, I32, 38);
                w.close();
            }),
            ..leaf("price", 7)
        },
        Column {
            annotate: Some(|w| {
                w.open_field(10);
                w.field(1, 3);
                w.out.push(16);
                w.flag(2, false);
                w.close();
            }),
            ..leaf("small", 1)
        },
        Column {
            converted: Some(3),
            annotate: Some(|w| w.marker(3)),
            ..group("tags", 1, 1)
        },
        group("list", 1, 2),
        Column {
            converted: Some(0),
            ..leaf("element", 6)
        },
        leaf("loaded", 3),
        Column {
            converted: Some(10),
            ..leaf("updated", 2)
        },
        leaf("flag", 0),
        Column {
            annotate: Some(|w| {
                w.open_field(7);
                w.flag(1, false);
                w.open_field(2);
                w.marker(1);
                w.close();
                w.close();
            }),
            ..leaf("clock", 1)
        },
    ]
}
fn element(w: &mut Writer, column: &Column) {
    w.open();
    if let Some(kind) = column.kind {
        w.int(1, I32, kind);
    }
    if let Some(length) = column.length {
        w.int(2, I32, length);
    }
    w.int(3, I32, column.repetition);
    w.text(4, column.name);
    if let Some(children) = column.children {
        w.int(5, I32, children);
    }
    if let Some(converted) = column.converted {
        w.int(6, I32, converted);
    }
    if let Some((scale, precision)) = column.decimal {
        w.int(7, I32, scale);
        w.int(8, I32, precision);
    }
    if let Some(annotate) = column.annotate {
        w.open_field(10);
        annotate(w);
        w.close();
    }
    w.close();
}
/// A row group as real writers lay it out, including the statistics that hold
/// a column's smallest and largest values. The reader must step over all of it.
fn row_group(w: &mut Writer) {
    w.open();
    w.list(1, STRUCT, 1);
    w.open();
    w.int(2, I64, 4);
    w.open_field(3);
    w.int(1, I32, 6);
    w.list(2, I32, 2);
    w.zigzag(0);
    w.zigzag(3);
    w.list(3, BINARY, 1);
    w.bytes(b"name");
    w.int(4, I32, 1);
    w.int(5, I64, 3);
    w.int(6, I64, 120);
    w.int(7, I64, 96);
    w.int(9, I64, 4);
    w.open_field(12);
    w.field(1, BINARY);
    w.bytes(b"ZOE-SECRET-MAX");
    w.field(2, BINARY);
    w.bytes(b"ANN-SECRET-MIN");
    w.int(3, I64, 0);
    w.close();
    w.close();
    w.close();
    w.int(2, I64, 96);
    w.int(3, I64, 3);
    w.close();
}
fn footer(rows: i64, columns: &[Column], writer: Option<&str>) -> Vec<u8> {
    let mut w = Writer::default();
    w.open();
    w.int(1, I32, 2);
    w.list(2, STRUCT, columns.len());
    for column in columns {
        element(&mut w, column);
    }
    w.int(3, I64, rows);
    w.list(4, STRUCT, 1);
    row_group(&mut w);
    w.list(5, STRUCT, 1);
    w.open();
    w.text(1, "pandas");
    w.text(2, "{\"columns\": []}");
    w.close();
    if let Some(writer) = writer {
        w.text(6, writer);
    }
    // Fields a later format version might add, in every remaining wire type.
    w.field(40, 11);
    w.varint(2);
    w.out.push(BINARY << 4 | I32);
    w.bytes(b"a");
    w.zigzag(-7);
    w.bytes(b"b");
    w.zigzag(9);
    w.list(41, 2, 3);
    w.out.extend([1, 0, 1]);
    w.field(42, 7);
    w.out.extend(1.5f64.to_le_bytes());
    w.field(300, 3);
    w.out.push(0x7f);
    w.list(301, I64, 20);
    for value in 0..20 {
        w.zigzag(value * 1_000_000_007);
    }
    w.field(302, 11);
    w.varint(0);
    w.close();
    w.out
}
fn file(footer: &[u8]) -> Vec<u8> {
    let mut out = b"PAR1".to_vec();
    out.extend(b"ROW-DATA-SECRET-PAGE");
    out.extend(footer);
    out.extend((footer.len() as u32).to_le_bytes());
    out.extend(b"PAR1");
    out
}
/// A Parquet file with nested and annotated columns, for tests elsewhere.
pub(crate) fn sample() -> Vec<u8> {
    file(&footer(
        3,
        &schema(),
        Some("parquet-cpp-arrow version 14.0.2"),
    ))
}
fn read(bytes: &[u8]) -> WorkbenchResult<DataDictionary> {
    data_dictionary(Cursor::new(bytes), bytes.len() as u64)
}

#[test]
fn parquet_footer_gives_columns_types_rows_and_writer() {
    let bytes = sample();
    let d = read(&bytes).unwrap();
    assert_eq!((d.format, d.rows, d.variable_count), ("parquet", 3, 12));
    assert_eq!(
        d.written_by.as_deref(),
        Some("parquet-cpp-arrow version 14.0.2")
    );
    assert!(!d.rows_readable);
    assert!(d.label.is_none() && d.release.is_none() && d.value_labels.is_empty());
    let columns: Vec<(&str, &str)> = d
        .variables
        .iter()
        .map(|v| (v.name.as_str(), v.storage_type.as_str()))
        .collect();
    assert_eq!(
        columns,
        vec![
            ("id", "int64"),
            ("name", "string"),
            ("wage", "double"),
            ("hired", "date"),
            ("seen", "timestamp (microseconds, UTC)"),
            ("price", "decimal(38, 2)"),
            ("small", "uint16"),
            ("tags", "list of string"),
            ("loaded", "timestamp (int96)"),
            ("updated", "timestamp (microseconds, UTC)"),
            ("flag", "boolean"),
            ("clock", "time (milliseconds)"),
        ]
    );
    // Nothing a column holds comes out: not its pages, and not the smallest
    // and largest values that the footer keeps for each row group.
    let shown = serde_json::to_string(&d).unwrap();
    let text = codebook_text("data/panel.parquet", bytes.len() as u64, &d);
    for output in [&shown, &text] {
        assert!(!output.contains("SECRET"), "{output}");
    }
    assert!(text.starts_with("data/panel.parquet: Parquet file, "));
    assert!(text.contains("Rows: 3\nColumns: 12\nWritten by: parquet-cpp-arrow version 14.0.2\n"));
    assert!(text.contains("No rows were read"));
    assert!(text.contains("\nColumns (name | type):\nid | int64\nname | string\n"));
    assert!(text.contains("\ntags | list of string\n"));
    assert!(!text.contains("Value labels"));
}

#[test]
fn parquet_files_without_a_readable_footer_are_refused() {
    let bytes = sample();
    assert!(read(&bytes[..bytes.len() - 1]).is_err());
    assert!(read(b"PAR1PAR1").is_err());
    assert!(read(b"").is_err());
    let mut encrypted = bytes.clone();
    let end = encrypted.len();
    encrypted[end - 4..].copy_from_slice(b"PARE");
    encrypted[..4].copy_from_slice(b"PARE");
    assert!(read(&encrypted)
        .unwrap_err()
        .message
        .contains("footer is encrypted"));
    // A footer length that points outside the file.
    let mut long = bytes.clone();
    long[end - 8..end - 4].copy_from_slice(&(end as u32).to_le_bytes());
    assert!(read(&long).unwrap_err().message.contains("damaged"));
    let mut huge = bytes.clone();
    huge[end - 8..end - 4].copy_from_slice(&u32::MAX.to_le_bytes());
    assert!(read(&huge).is_err());
    // A schema that promises more children than it lists.
    let mut columns = schema();
    columns[0].children = Some(40);
    assert!(read(&file(&footer(3, &columns, None))).is_err());
    assert!(read(&file(&footer(-1, &schema(), None))).is_err());
    let no_writer = read(&file(&footer(0, &schema(), None))).unwrap();
    assert_eq!((no_writer.rows, no_writer.written_by), (0, None));
}

#[test]
fn damaged_parquet_footers_end_in_an_error_or_a_reading_never_a_panic() {
    let whole = footer(3, &schema(), Some("writer"));
    for cut in 0..whole.len() {
        assert!(read(&file(&whole[..cut])).is_err(), "cut at {cut}");
    }
    for at in 0..whole.len() {
        for value in [0x00, 0x0c, 0x19, 0x7f, 0xff] {
            let mut damaged = whole.clone();
            damaged[at] = value;
            let _ = read(&file(&damaged));
        }
    }
}

#[test]
fn parquet_column_lists_are_bounded_and_counted() {
    let names: Vec<&'static str> = (0..5_003)
        .map(|i| &*Box::leak(format!("c{i}").into_boxed_str()))
        .collect();
    let mut columns = vec![group("schema", names.len() as i64, 0)];
    columns.extend(names.iter().map(|name| leaf(name, 5)));
    let bytes = file(&footer(10, &columns, None));
    let d = read(&bytes).unwrap();
    assert_eq!((d.variable_count, d.variables.len()), (5_003, 5_000));
    let text = codebook_text("wide.parquet", bytes.len() as u64, &d);
    assert!(text.len() <= 64 * 1024);
    assert!(text.contains("Columns: 5003\n"));
    assert!(text.contains(" more columns are not listed here.\n"));
}

#[test]
fn parquet_lists_and_maps_are_named_by_their_column() {
    let list = |name, children| Column {
        converted: Some(3),
        ..group(name, children, 1)
    };
    let columns = vec![
        group("schema", 5, 0),
        // A list of structs: the struct's fields keep their names.
        list("points", 1),
        group("list", 1, 2),
        group("element", 2, 1),
        leaf("x", 5),
        leaf("y", 5),
        // The older two-level list repeats the element itself.
        list("codes", 1),
        Column {
            repetition: 2,
            ..leaf("array", 1)
        },
        // A map's wrapper holds a key and a value.
        Column {
            converted: Some(1),
            annotate: Some(|w| w.marker(2)),
            ..group("prices", 1, 1)
        },
        Column {
            converted: Some(2),
            ..group("key_value", 2, 2)
        },
        Column {
            repetition: 0,
            converted: Some(0),
            ..leaf("key", 6)
        },
        leaf("value", 5),
        // A repeated group outside any list keeps every name.
        group("visits", 1, 2),
        leaf("day", 1),
        leaf("id", 2),
    ];
    let d = read(&file(&footer(2, &columns, None))).unwrap();
    let named: Vec<(&str, &str)> = d
        .variables
        .iter()
        .map(|v| (v.name.as_str(), v.storage_type.as_str()))
        .collect();
    assert_eq!(
        named,
        vec![
            ("points.x", "list of double"),
            ("points.y", "list of double"),
            ("codes", "list of int32"),
            ("prices.key", "list of string"),
            ("prices.value", "list of double"),
            ("visits.day", "list of int32"),
            ("id", "int64"),
        ]
    );
    assert_eq!(d.variable_count, 7);
}
