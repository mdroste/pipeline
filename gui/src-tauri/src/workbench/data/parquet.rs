//! The footer of a Parquet file: its columns, their types, the row count, and
//! the program that wrote it. No column data is read.
//!
//! The footer is a `FileMetaData` record in Thrift's compact encoding. It is
//! decoded by hand here, because the Parquet and Arrow libraries would add
//! several megabytes to the app for the sake of four facts. Only the fields
//! those facts need are decoded; everything else is stepped over by its wire
//! type, so a field added to the format later does not break the reader.
//!
//! A file whose footer is encrypted, damaged, or larger than `MAX_FOOTER` is
//! refused, and the viewer shows its size instead.
use super::dictionary::{DataDictionary, DataVariable, LISTED_VARIABLES};
use crate::workbench::store::{WorkbenchError, WorkbenchResult};
use std::io::{Read, Seek, SeekFrom};

const MAGIC: &[u8] = b"PAR1";
/// The magic of a file whose footer is itself encrypted.
const ENCRYPTED_MAGIC: &[u8] = b"PARE";
/// A footer lists every column of every row group, so a wide file split into
/// many groups has a long one. Past this it is not read into memory.
const MAX_FOOTER: u64 = 64 * 1024 * 1024;
/// Nesting of structs and lists that is followed before the footer is refused.
const MAX_DEPTH: u32 = 32;

// Thrift compact wire types.
const TRUE: u8 = 1;
const FALSE: u8 = 2;
const BYTE: u8 = 3;
const I16: u8 = 4;
const I32: u8 = 5;
const I64: u8 = 6;
const DOUBLE: u8 = 7;
const BINARY: u8 = 8;
const LIST: u8 = 9;
const SET: u8 = 10;
const MAP: u8 = 11;
const STRUCT: u8 = 12;
const UUID: u8 = 13;

fn bad(message: &str) -> WorkbenchError {
    WorkbenchError::invalid(format!("Parquet file refused: {message}"))
}
fn malformed() -> WorkbenchError {
    bad("its footer is damaged")
}
pub(super) fn is_parquet(head: &[u8]) -> bool {
    head.starts_with(MAGIC) || head.starts_with(ENCRYPTED_MAGIC)
}

/// A cursor over the footer. Every read is checked against its end, and every
/// loop consumes at least a byte per step, so a damaged footer ends in an error.
struct Thrift<'a> {
    bytes: &'a [u8],
    at: usize,
}
impl<'a> Thrift<'a> {
    fn take(&mut self, count: usize) -> WorkbenchResult<&'a [u8]> {
        let end = self
            .at
            .checked_add(count)
            .filter(|end| *end <= self.bytes.len())
            .ok_or_else(malformed)?;
        let taken = &self.bytes[self.at..end];
        self.at = end;
        Ok(taken)
    }
    fn byte(&mut self) -> WorkbenchResult<u8> {
        Ok(self.take(1)?[0])
    }
    fn varint(&mut self) -> WorkbenchResult<u64> {
        let mut value = 0u64;
        for shift in (0..64).step_by(7) {
            let byte = self.byte()?;
            value |= u64::from(byte & 0x7f) << shift;
            if byte & 0x80 == 0 {
                return Ok(value);
            }
        }
        Err(malformed())
    }
    /// Integers of every width are zigzag varints.
    fn int(&mut self) -> WorkbenchResult<i64> {
        let value = self.varint()?;
        Ok((value >> 1) as i64 ^ -((value & 1) as i64))
    }
    fn binary(&mut self) -> WorkbenchResult<&'a [u8]> {
        let length = usize::try_from(self.varint()?).map_err(|_| malformed())?;
        self.take(length)
    }
    /// The next field of a struct as (id, wire type), or `None` at its end.
    /// `last` is the previous field's id: most ids are written as a difference.
    fn field(&mut self, last: &mut i64) -> WorkbenchResult<Option<(i64, u8)>> {
        let header = self.byte()?;
        if header == 0 {
            return Ok(None);
        }
        let id = match header >> 4 {
            0 => self.int()?,
            delta => *last + i64::from(delta),
        };
        *last = id;
        Ok(Some((id, header & 0x0f)))
    }
    /// A list or set header as (element type, count).
    fn list(&mut self) -> WorkbenchResult<(u8, usize)> {
        let header = self.byte()?;
        let count = match header >> 4 {
            15 => usize::try_from(self.varint()?).map_err(|_| malformed())?,
            short => usize::from(short),
        };
        // Every element takes at least a byte.
        if count > self.bytes.len() - self.at {
            return Err(malformed());
        }
        Ok((header & 0x0f, count))
    }
    /// Step over one value. A boolean field keeps its value in the field
    /// header; inside a list or map it is a byte of its own.
    fn skip(&mut self, kind: u8, element: bool, depth: u32) -> WorkbenchResult<()> {
        if depth > MAX_DEPTH {
            return Err(malformed());
        }
        match kind {
            TRUE | FALSE if element => drop(self.byte()?),
            TRUE | FALSE => {}
            BYTE => drop(self.byte()?),
            I16 | I32 | I64 => drop(self.varint()?),
            DOUBLE => drop(self.take(8)?),
            BINARY => drop(self.binary()?),
            UUID => drop(self.take(16)?),
            LIST | SET => {
                let (kind, count) = self.list()?;
                for _ in 0..count {
                    self.skip(kind, true, depth + 1)?;
                }
            }
            MAP => {
                let count = usize::try_from(self.varint()?).map_err(|_| malformed())?;
                if count > self.bytes.len() - self.at {
                    return Err(malformed());
                }
                if count > 0 {
                    let kinds = self.byte()?;
                    for _ in 0..count {
                        self.skip(kinds >> 4, true, depth + 1)?;
                        self.skip(kinds & 0x0f, true, depth + 1)?;
                    }
                }
            }
            STRUCT => {
                let mut last = 0;
                while let Some((_, kind)) = self.field(&mut last)? {
                    self.skip(kind, false, depth + 1)?;
                }
            }
            _ => return Err(malformed()),
        }
        Ok(())
    }
    /// An integer field, or an error when the writer used another wire type.
    fn int_field(&mut self, kind: u8) -> WorkbenchResult<i64> {
        match kind {
            I16 | I32 | I64 => self.int(),
            BYTE => Ok(i64::from(self.byte()? as i8)),
            _ => Err(malformed()),
        }
    }
}

/// The annotation that says what a physical type holds. Newer files carry a
/// `LogicalType`; older ones only the `ConvertedType` it replaced.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
enum Logical {
    #[default]
    None,
    String,
    Enum,
    Json,
    Bson,
    Uuid,
    Float16,
    Date,
    Decimal,
    /// (unit, adjusted to UTC)
    Time(&'static str, bool),
    Timestamp(&'static str, bool),
    /// (bits, signed)
    Integer(i64, bool),
    Interval,
    /// Groups that hold a list or a map per row.
    List,
    Map,
    /// A type this reader does not name.
    Other,
}

#[derive(Debug, Default)]
struct Element {
    /// The physical type; a group has none.
    kind: Option<i64>,
    length: i64,
    repeated: bool,
    name: String,
    children: usize,
    logical: Logical,
    scale: i64,
    precision: i64,
}

fn time_unit(thrift: &mut Thrift, depth: u32) -> WorkbenchResult<&'static str> {
    let (mut last, mut unit) = (0, "");
    while let Some((id, kind)) = thrift.field(&mut last)? {
        unit = match id {
            1 => "milliseconds",
            2 => "microseconds",
            3 => "nanoseconds",
            _ => unit,
        };
        thrift.skip(kind, false, depth + 1)?;
    }
    Ok(unit)
}
/// A `LogicalType` union: one field, whose id says which type it is.
fn logical(thrift: &mut Thrift, element: &mut Element, depth: u32) -> WorkbenchResult<()> {
    let mut last = 0;
    while let Some((id, kind)) = thrift.field(&mut last)? {
        if kind != STRUCT {
            thrift.skip(kind, false, depth + 1)?;
            continue;
        }
        let mut inner = 0;
        element.logical = match id {
            5 => {
                while let Some((id, kind)) = thrift.field(&mut inner)? {
                    match id {
                        1 => element.scale = thrift.int_field(kind)?,
                        2 => element.precision = thrift.int_field(kind)?,
                        _ => thrift.skip(kind, false, depth + 2)?,
                    }
                }
                Logical::Decimal
            }
            7 | 8 => {
                let (mut utc, mut unit) = (false, "");
                while let Some((field, kind)) = thrift.field(&mut inner)? {
                    match (field, kind) {
                        (1, TRUE) => utc = true,
                        (2, STRUCT) => unit = time_unit(thrift, depth + 2)?,
                        _ => thrift.skip(kind, false, depth + 2)?,
                    }
                }
                if id == 7 {
                    Logical::Time(unit, utc)
                } else {
                    Logical::Timestamp(unit, utc)
                }
            }
            10 => {
                let (mut bits, mut signed) = (0, false);
                while let Some((field, kind)) = thrift.field(&mut inner)? {
                    match (field, kind) {
                        (1, _) => bits = thrift.int_field(kind)?,
                        (2, TRUE) => signed = true,
                        _ => thrift.skip(kind, false, depth + 2)?,
                    }
                }
                Logical::Integer(bits, signed)
            }
            other => {
                thrift.skip(STRUCT, false, depth + 1)?;
                match other {
                    1 => Logical::String,
                    2 => Logical::Map,
                    3 => Logical::List,
                    4 => Logical::Enum,
                    6 => Logical::Date,
                    12 => Logical::Json,
                    13 => Logical::Bson,
                    14 => Logical::Uuid,
                    15 => Logical::Float16,
                    _ => Logical::Other,
                }
            }
        };
    }
    Ok(())
}
/// The older annotation, used only when the file has no `LogicalType`.
fn converted(code: i64) -> Logical {
    match code {
        0 => Logical::String,
        1 | 2 => Logical::Map,
        3 => Logical::List,
        4 => Logical::Enum,
        5 => Logical::Decimal,
        6 => Logical::Date,
        7 => Logical::Time("milliseconds", true),
        8 => Logical::Time("microseconds", true),
        9 => Logical::Timestamp("milliseconds", true),
        10 => Logical::Timestamp("microseconds", true),
        11..=14 => Logical::Integer(8 << (code - 11), false),
        15..=18 => Logical::Integer(8 << (code - 15), true),
        19 => Logical::Json,
        20 => Logical::Bson,
        21 => Logical::Interval,
        _ => Logical::Other,
    }
}
fn element(thrift: &mut Thrift) -> WorkbenchResult<Element> {
    let mut element = Element::default();
    let mut older = None;
    let mut last = 0;
    while let Some((id, kind)) = thrift.field(&mut last)? {
        match (id, kind) {
            (1, _) => element.kind = Some(thrift.int_field(kind)?),
            (2, _) => element.length = thrift.int_field(kind)?,
            (3, _) => element.repeated = thrift.int_field(kind)? == 2,
            (4, BINARY) => element.name = String::from_utf8_lossy(thrift.binary()?).into_owned(),
            (5, _) => {
                element.children =
                    usize::try_from(thrift.int_field(kind)?).map_err(|_| malformed())?
            }
            (6, _) => older = Some(thrift.int_field(kind)?),
            (7, _) => element.scale = thrift.int_field(kind)?,
            (8, _) => element.precision = thrift.int_field(kind)?,
            (10, STRUCT) => logical(thrift, &mut element, 2)?,
            _ => thrift.skip(kind, false, 2)?,
        }
    }
    if element.logical == Logical::None {
        element.logical = older.map(converted).unwrap_or_default();
    }
    Ok(element)
}

fn type_name(element: &Element) -> String {
    let physical = match element.kind {
        Some(0) => "boolean".to_string(),
        Some(1) => "int32".into(),
        Some(2) => "int64".into(),
        Some(3) => "int96".into(),
        Some(4) => "float".into(),
        Some(5) => "double".into(),
        Some(6) => "binary".into(),
        Some(7) => format!("fixed binary({})", element.length),
        _ => "unknown".into(),
    };
    let zone = |utc: bool| if utc { ", UTC" } else { "" };
    let named = match &element.logical {
        Logical::String => "string".into(),
        Logical::Enum => "enum".into(),
        Logical::Json => "json".into(),
        Logical::Bson => "bson".into(),
        Logical::Uuid => "uuid".into(),
        Logical::Float16 => "float16".into(),
        Logical::Date => "date".into(),
        Logical::Interval => "interval".into(),
        Logical::Decimal => format!("decimal({}, {})", element.precision, element.scale),
        Logical::Time(unit, utc) => format!("time ({unit}{})", zone(*utc)),
        Logical::Timestamp(unit, utc) => format!("timestamp ({unit}{})", zone(*utc)),
        Logical::Integer(bits, signed) => {
            format!("{}int{bits}", if *signed { "" } else { "u" })
        }
        // Impala and older Spark keep timestamps in the 12-byte integer.
        Logical::None if element.kind == Some(3) => "timestamp (int96)".into(),
        Logical::None | Logical::List | Logical::Map | Logical::Other => physical,
    };
    named
}

/// How a group's children are named. Writers spell a list as three levels,
/// `tags` (LIST) > `list` (repeated) > `element`; the column is called `tags`.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Nest {
    Plain,
    /// A LIST or MAP group: its repeated child is the wrapper.
    Container,
    /// A list's wrapper with a single child: that child is the element.
    Items,
}

/// The schema is a tree written depth first: each group says how many of the
/// elements after it are its children. A column is a leaf, named by its path
/// without the wrappers that lists and maps add. A leaf that repeats, or sits
/// inside a group that does, holds a list per row.
fn columns(elements: &[Element]) -> WorkbenchResult<(Vec<DataVariable>, usize)> {
    struct Group {
        path: String,
        /// Children still to come.
        left: usize,
        repeated: bool,
        nest: Nest,
    }
    let root = elements.first().ok_or_else(malformed)?;
    let mut listed = Vec::new();
    let mut count = 0;
    let mut open = vec![Group {
        path: String::new(),
        left: root.children,
        repeated: false,
        nest: Nest::Plain,
    }];
    for element in &elements[1..] {
        while open.last().is_some_and(|group| group.left == 0) {
            open.pop();
        }
        let parent = open.last_mut().ok_or_else(malformed)?;
        parent.left -= 1;
        // The wrapper of a list or map, and a list's one element, add no name.
        let wrapper = parent.nest == Nest::Container && element.repeated;
        let path = if wrapper || parent.nest == Nest::Items {
            parent.path.clone()
        } else if parent.path.is_empty() {
            element.name.clone()
        } else {
            format!("{}.{}", parent.path, element.name)
        };
        let repeated = parent.repeated || element.repeated;
        if element.kind.is_none() {
            if open.len() as u32 > MAX_DEPTH {
                return Err(malformed());
            }
            // A map's wrapper holds a key and a value, which keep their names.
            let nest = if wrapper && element.children == 1 {
                Nest::Items
            } else if !wrapper && matches!(element.logical, Logical::List | Logical::Map) {
                Nest::Container
            } else {
                Nest::Plain
            };
            open.push(Group {
                path,
                left: element.children,
                repeated,
                nest,
            });
            continue;
        }
        count += 1;
        if listed.len() < LISTED_VARIABLES {
            let named = type_name(element);
            listed.push(DataVariable {
                name: path,
                label: None,
                storage_type: if repeated {
                    format!("list of {named}")
                } else {
                    named
                },
                display_format: None,
                value_labels: None,
            });
        }
    }
    if open.iter().any(|group| group.left > 0) {
        return Err(malformed());
    }
    Ok((listed, count))
}

/// The footer's bytes: the last eight bytes of the file give its length.
fn footer(mut reader: impl Read + Seek, size: u64) -> WorkbenchResult<Vec<u8>> {
    let unreadable = |_| bad("it could not be read");
    if size < 12 {
        return Err(bad("it is too short to be a Parquet file"));
    }
    let mut head = [0u8; 4];
    reader.seek(SeekFrom::Start(0)).map_err(unreadable)?;
    reader.read_exact(&mut head).map_err(unreadable)?;
    let mut tail = [0u8; 8];
    reader.seek(SeekFrom::Start(size - 8)).map_err(unreadable)?;
    reader.read_exact(&mut tail).map_err(unreadable)?;
    if head == ENCRYPTED_MAGIC || &tail[4..] == ENCRYPTED_MAGIC {
        return Err(bad("its footer is encrypted"));
    }
    if head != MAGIC || &tail[4..] != MAGIC {
        return Err(bad("it is not a Parquet file, or it is incomplete"));
    }
    let length = u64::from(u32::from_le_bytes([tail[0], tail[1], tail[2], tail[3]]));
    if length == 0 || length > size - 12 {
        return Err(malformed());
    }
    if length > MAX_FOOTER {
        return Err(bad("its footer is larger than 64 MB"));
    }
    let mut bytes = vec![0; length as usize];
    reader
        .seek(SeekFrom::Start(size - 8 - length))
        .map_err(unreadable)?;
    reader.read_exact(&mut bytes).map_err(unreadable)?;
    Ok(bytes)
}

pub(super) fn dictionary(reader: impl Read + Seek, size: u64) -> WorkbenchResult<DataDictionary> {
    let bytes = footer(reader, size)?;
    let mut thrift = Thrift {
        bytes: &bytes,
        at: 0,
    };
    let (mut elements, mut rows, mut written_by) = (None, None, None);
    let mut last = 0;
    while let Some((id, kind)) = thrift.field(&mut last)? {
        match (id, kind) {
            (2, LIST) => {
                let (kind, count) = thrift.list()?;
                if kind != STRUCT {
                    return Err(malformed());
                }
                elements = Some(
                    (0..count)
                        .map(|_| element(&mut thrift))
                        .collect::<WorkbenchResult<Vec<_>>>()?,
                );
            }
            (3, _) => rows = Some(thrift.int_field(kind)?),
            (6, BINARY) => {
                let text = String::from_utf8_lossy(thrift.binary()?);
                let text = crate::workbench::search::prefix(text.trim(), 200);
                written_by = (!text.is_empty()).then(|| text.to_string());
            }
            _ => thrift.skip(kind, false, 1)?,
        }
    }
    let (variables, variable_count) = columns(&elements.ok_or_else(malformed)?)?;
    let rows = rows
        .and_then(|rows| u64::try_from(rows).ok())
        .ok_or_else(malformed)?;
    Ok(DataDictionary {
        format: "parquet",
        release: None,
        written_by,
        rows,
        variable_count,
        label: None,
        timestamp: None,
        variables,
        value_labels: Vec::new(),
        notes: Vec::new(),
        rows_readable: false,
    })
}
