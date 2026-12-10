//! A Word document's parts, read from its bytes: the body as one paragraph
//! after another, its styles, comments, relationships and properties. Only
//! what the map uses is kept; `word.rs` makes a paper of it.
//!
//! Every part is read through a size limit, and nothing is written. Deleted
//! and moved-away text is kept apart from the text a reader sees, and an
//! `mc:AlternateContent` block is read once, from its first branch.

use quick_xml::events::{BytesStart, Event};
use quick_xml::Reader;
use std::collections::{HashMap, HashSet};
use std::io::{Cursor, Read};

const MAX_ENTRIES: usize = 20_000;
/// The largest XML part read, and the largest stored picture compared.
const MAX_PART: u64 = 64 * 1024 * 1024;
const MAX_DEPTH: usize = 512;
/// The most paragraphs kept from one document.
const MAX_PARAGRAPHS: usize = 50_000;
/// Text kept from one paragraph, and from one field's instruction or result.
const MAX_TEXT: usize = 20_000;

type Zip<'a> = zip::ZipArchive<Cursor<&'a [u8]>>;

pub(super) struct Archive<'a> {
    zip: Zip<'a>,
}

/// Refuses to yield more than `left` bytes.
struct Limited<R> {
    inner: R,
    left: u64,
}

impl<R: Read> Read for Limited<R> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        if self.left == 0 {
            return Err(std::io::Error::other("part exceeds its limit"));
        }
        let most = buf.len().min(self.left.min(usize::MAX as u64) as usize);
        let read = self.inner.read(&mut buf[..most])?;
        self.left -= read as u64;
        Ok(read)
    }
}

impl<'a> Archive<'a> {
    pub(super) fn open(bytes: &'a [u8]) -> Option<Self> {
        let zip = zip::ZipArchive::new(Cursor::new(bytes)).ok()?;
        (zip.len() <= MAX_ENTRIES).then_some(Self { zip })
    }

    /// One part, whole; `None` when it is missing, encrypted or too large.
    pub(super) fn part(&mut self, name: &str) -> Option<Vec<u8>> {
        let entry = self.zip.by_name(name).ok()?;
        if entry.size() > MAX_PART {
            return None;
        }
        let mut data = Vec::with_capacity(entry.size() as usize);
        Limited {
            inner: entry,
            left: MAX_PART + 1,
        }
        .read_to_end(&mut data)
        .ok()?;
        Some(data)
    }

    /// A part's size as the archive states it, before it is read.
    pub(super) fn size(&mut self, name: &str) -> Option<u64> {
        self.zip.by_name(name).ok().map(|entry| entry.size())
    }
}

/// A relationship of the document: where a picture or a link points.
#[derive(Debug, Clone)]
pub(super) struct Relation {
    /// For an internal one, the part's name in the archive; otherwise the
    /// target as written, such as `file:///C:\out\fig.png` or `../fig.png`.
    pub target: String,
    pub external: bool,
}

/// A picture in the body: stored in the document, linked to a file, or both.
#[derive(Debug, Clone, Default)]
pub(super) struct Picture {
    /// Relationship ids of the stored copies: the picture, and any other
    /// form Word keeps of it, such as an SVG beside its PNG.
    pub embeds: Vec<String>,
    /// The relationship id of a linked file, or a field's own target.
    pub link: Option<String>,
    /// A path written in an `INCLUDEPICTURE` field.
    pub included: Option<String>,
    /// Names and descriptions Word kept, which often hold the file's name.
    pub names: Vec<String>,
    /// A chart drawn by Word itself, which has no file.
    pub chart: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub(super) enum Change {
    Insertion,
    Deletion,
}

/// A tracked change within one paragraph.
#[derive(Debug, Clone)]
pub(super) struct Revision {
    pub kind: Change,
    pub author: Option<String>,
    pub date: Option<String>,
    pub text: String,
}

/// A field: its instruction, such as `REF _Ref12 \h`, and the text Word last
/// showed for it.
#[derive(Debug, Clone, Default)]
pub(super) struct Field {
    pub instruction: String,
    pub result: String,
    /// The paragraph it starts in.
    pub paragraph: usize,
}

#[derive(Debug, Clone, Default)]
pub(super) struct Paragraph {
    pub style: Option<String>,
    /// An outline level set on the paragraph itself, from 0.
    pub outline: Option<u8>,
    /// The paragraph is numbered as a list item is.
    pub numbered: bool,
    /// The text a reader sees, on one line.
    pub text: String,
    pub bookmarks: Vec<String>,
    pub pictures: Vec<Picture>,
    pub comments: Vec<String>,
    pub revisions: Vec<Revision>,
    /// The table, row and column it sits in, counted from the outermost table.
    pub cell: Option<(usize, usize, usize)>,
}

#[derive(Debug, Default)]
pub(super) struct Body {
    pub paragraphs: Vec<Paragraph>,
    pub fields: Vec<Field>,
    /// More paragraphs than are kept.
    pub cut: bool,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Frame {
    Other,
    /// A branch already read, or formatting a tracked change replaced.
    Hidden,
    Text,
    Instruction,
    Paragraph,
    Table,
    Row,
    Cell,
    Drawing,
    Alternate {
        read: bool,
    },
    Branch,
    Change,
    Simple,
}

#[derive(Default)]
struct Walk {
    stack: Vec<Frame>,
    hidden: usize,
    /// Inside `w:delText`.
    deleted_text: bool,
    open: Vec<Paragraph>,
    body: Body,
    /// The outermost table: its number, row and column.
    table: Option<(usize, usize, usize)>,
    /// How many columns the cell open now spans.
    span: usize,
    depth: usize,
    tables: usize,
    /// Tracked changes open now, innermost last.
    changes: Vec<Revision>,
    /// Complex fields open now: their instruction, result, and whether the
    /// result has started.
    fields: Vec<(Field, bool)>,
    /// Drawings open now; a text box in one may hold another.
    drawings: Vec<Picture>,
    /// Bookmarks and comments met between paragraphs.
    pending: Paragraph,
}

/// An attribute's value, by its qualified name.
pub(super) fn attribute(element: &BytesStart<'_>, name: &str) -> Option<String> {
    let found = element.try_get_attribute(name).ok().flatten()?;
    found
        .normalized_value(quick_xml::XmlVersion::Implicit1_0)
        .ok()
        .map(|value| value.into_owned())
}

/// The characters a text event holds.
fn characters(event: &Event<'_>) -> Option<String> {
    match event {
        Event::Text(text) => text.decode().ok().map(|value| value.into_owned()),
        Event::CData(text) => text.decode().ok().map(|value| value.into_owned()),
        Event::GeneralRef(reference) => {
            if let Ok(Some(c)) = reference.resolve_char_ref() {
                return Some(c.to_string());
            }
            let name = reference.decode().ok()?;
            quick_xml::escape::resolve_predefined_entity(&name).map(str::to_owned)
        }
        _ => None,
    }
}

fn push_limited(out: &mut String, text: &str) {
    if out.len() < MAX_TEXT {
        out.push_str(text);
    }
}

impl Walk {
    fn paragraph(&mut self) -> Option<&mut Paragraph> {
        self.open.last_mut()
    }

    /// Text a reader sees, or text a tracked change took out.
    fn characters(&mut self, text: &str) {
        let deleted = self.deleted_text
            || self
                .changes
                .iter()
                .any(|change| change.kind == Change::Deletion);
        if deleted {
            let deletion = self
                .changes
                .iter_mut()
                .rev()
                .find(|change| change.kind == Change::Deletion);
            if let Some(change) = deletion {
                push_limited(&mut change.text, text);
            }
            return;
        }
        if let Some((field, started)) = self.fields.last_mut() {
            if !*started {
                return;
            }
            push_limited(&mut field.result, text);
        }
        if let Some(change) = self.changes.last_mut() {
            push_limited(&mut change.text, text);
        }
        if let Some(paragraph) = self.open.last_mut() {
            push_limited(&mut paragraph.text, text);
        }
    }

    fn instruction(&mut self, text: &str) {
        if let Some((field, false)) = self.fields.last_mut() {
            push_limited(&mut field.instruction, text);
        }
    }

    fn field_char(&mut self, element: &BytesStart<'_>) {
        match attribute(element, "w:fldCharType").as_deref() {
            Some("begin") => self.fields.push((
                Field {
                    paragraph: self.body.paragraphs.len(),
                    ..Field::default()
                },
                false,
            )),
            Some("separate") => {
                if let Some((_, started)) = self.fields.last_mut() {
                    *started = true;
                }
            }
            Some("end") => {
                if let Some((field, _)) = self.fields.pop() {
                    self.finish(field);
                }
            }
            _ => {}
        }
    }

    fn finish(&mut self, field: Field) {
        // A field's result belongs to the field around it too.
        if let Some((outer, true)) = self.fields.last_mut() {
            push_limited(&mut outer.result, &field.result);
        }
        let instruction = field.instruction.trim().to_owned();
        if let Some(target) = included_picture(&instruction) {
            let at = self
                .open
                .last_mut()
                .map(|paragraph| &mut paragraph.pictures);
            if let Some(pictures) = at {
                pictures.push(Picture {
                    included: Some(target),
                    ..Picture::default()
                });
            }
        }
        if self.body.fields.len() < 20_000 {
            self.body.fields.push(Field {
                instruction,
                ..field
            });
        }
    }

    fn revision(&mut self, element: &BytesStart<'_>, kind: Change) {
        self.changes.push(Revision {
            kind,
            author: attribute(element, "w:author").filter(|author| !author.trim().is_empty()),
            date: attribute(element, "w:date"),
            text: String::new(),
        });
    }

    fn close_revision(&mut self) {
        let Some(change) = self.changes.pop() else {
            return;
        };
        if change.text.trim().is_empty() {
            return;
        }
        if let Some(paragraph) = self.open.last_mut() {
            // One editing session leaves many small changes side by side.
            match paragraph.revisions.last_mut() {
                Some(last) if last.kind == change.kind && last.author == change.author => {
                    push_limited(&mut last.text, &change.text);
                    if change.date > last.date {
                        last.date = change.date;
                    }
                }
                _ => paragraph.revisions.push(change),
            }
        }
    }

    fn open_paragraph(&mut self) {
        let pending = std::mem::take(&mut self.pending);
        self.open.push(Paragraph {
            cell: self.table,
            bookmarks: pending.bookmarks,
            comments: pending.comments,
            ..Paragraph::default()
        });
    }

    fn close_paragraph(&mut self) {
        let Some(mut done) = self.open.pop() else {
            return;
        };
        done.text = done.text.split_whitespace().collect::<Vec<_>>().join(" ");
        match self.open.last_mut() {
            // A text box's paragraph is part of the one it is anchored in.
            Some(outer) => {
                if !done.text.is_empty() {
                    if !outer.text.is_empty() {
                        outer.text.push(' ');
                    }
                    push_limited(&mut outer.text, &done.text);
                }
                outer.bookmarks.append(&mut done.bookmarks);
                outer.pictures.append(&mut done.pictures);
                outer.comments.append(&mut done.comments);
                outer.revisions.append(&mut done.revisions);
            }
            None if self.body.paragraphs.len() < MAX_PARAGRAPHS => self.body.paragraphs.push(done),
            None => self.body.cut = true,
        }
    }

    fn drawing_part(&mut self, element: &BytesStart<'_>, name: &[u8]) {
        let Some(drawing) = self.drawings.last_mut() else {
            return;
        };
        match name {
            b"wp:docPr" | b"pic:cNvPr" => {
                for key in ["name", "descr", "title"] {
                    if let Some(value) =
                        attribute(element, key).filter(|value| !value.trim().is_empty())
                    {
                        if !drawing.names.contains(&value) {
                            drawing.names.push(value);
                        }
                    }
                }
            }
            b"a:blip" | b"asvg:svgBlip" => {
                if let Some(id) = attribute(element, "r:embed") {
                    drawing.embeds.push(id);
                }
                if let Some(id) = attribute(element, "r:link") {
                    drawing.link.get_or_insert(id);
                }
            }
            b"c:chart" => drawing.chart = true,
            _ => {}
        }
    }

    /// A picture in the older VML form, within `w:pict` or `w:object`.
    fn vml(&mut self, element: &BytesStart<'_>, name: &[u8]) {
        match name {
            b"v:imagedata" => {
                let mut picture = Picture::default();
                if let Some(id) = attribute(element, "r:id") {
                    picture.embeds.push(id);
                }
                picture.link = attribute(element, "r:href");
                picture
                    .names
                    .extend(attribute(element, "o:title").filter(|title| !title.is_empty()));
                if let Some(paragraph) = self.paragraph() {
                    paragraph.pictures.push(picture);
                }
            }
            b"v:shape" => {
                if let (Some(alt), Some(paragraph)) =
                    (attribute(element, "alt"), self.open.last_mut())
                {
                    if let Some(picture) = paragraph.pictures.last_mut() {
                        picture.names.push(alt);
                    }
                }
            }
            _ => {}
        }
    }

    fn start(&mut self, element: &BytesStart<'_>, empty: bool) -> bool {
        if !empty && self.stack.len() >= MAX_DEPTH {
            return false;
        }
        if self.hidden > 0 {
            if !empty {
                self.stack.push(Frame::Other);
            }
            return true;
        }
        let qualified = element.name();
        let name = qualified.as_ref();
        if !self.drawings.is_empty() {
            self.drawing_part(element, name);
        }
        match name {
            b"w:tab" | b"w:ptab" | b"w:br" | b"w:cr" => self.characters(" "),
            b"w:noBreakHyphen" => self.characters("-"),
            b"w:fldChar" => self.field_char(element),
            b"w:pStyle" => {
                let style = attribute(element, "w:val");
                if let Some(paragraph) = self.paragraph() {
                    paragraph
                        .style
                        .get_or_insert_with(|| style.unwrap_or_default());
                }
            }
            b"w:outlineLvl" => {
                let level = attribute(element, "w:val").and_then(|level| level.parse::<u8>().ok());
                if let Some(paragraph) = self.paragraph() {
                    paragraph.outline = paragraph.outline.or(level);
                }
            }
            b"w:numPr" => {
                if let Some(paragraph) = self.paragraph() {
                    paragraph.numbered = true;
                }
            }
            // Between paragraphs, these belong to the next one.
            b"w:bookmarkStart" => {
                if let Some(bookmark) = attribute(element, "w:name") {
                    match self.open.last_mut() {
                        Some(paragraph) => paragraph.bookmarks.push(bookmark),
                        None => self.pending.bookmarks.push(bookmark),
                    }
                }
            }
            b"w:commentRangeStart" | b"w:commentReference" => {
                if let Some(id) = attribute(element, "w:id") {
                    let paragraph = self.open.last_mut().unwrap_or(&mut self.pending);
                    if !paragraph.comments.contains(&id) {
                        paragraph.comments.push(id);
                    }
                }
            }
            b"w:gridSpan" if self.depth == 1 => {
                // A cell that spans columns moves the next one along.
                self.span = attribute(element, "w:val")
                    .and_then(|span| span.parse::<usize>().ok())
                    .unwrap_or(1)
                    .clamp(1, 40);
            }
            b"v:imagedata" | b"v:shape" => self.vml(element, name),
            _ => {}
        }
        if empty {
            match name {
                b"w:p" => {
                    self.open_paragraph();
                    self.close_paragraph();
                }
                b"w:tc" if self.depth == 1 => {
                    if let Some((_, _, column)) = self.table.as_mut() {
                        *column += 1;
                    }
                }
                b"w:fldSimple" => self.finish(Field {
                    instruction: attribute(element, "w:instr").unwrap_or_default(),
                    paragraph: self.body.paragraphs.len(),
                    ..Field::default()
                }),
                _ => {}
            }
            return true;
        }
        let frame = match name {
            b"w:p" => {
                self.open_paragraph();
                Frame::Paragraph
            }
            b"w:t" => Frame::Text,
            b"w:delText" => {
                self.deleted_text = true;
                Frame::Text
            }
            b"w:instrText" => Frame::Instruction,
            // What a tracked change replaced is not the document as it is.
            b"w:pPrChange" | b"w:rPrChange" | b"w:sectPrChange" | b"w:tblPrChange"
            | b"w:trPrChange" | b"w:tcPrChange" | b"w:numberingChange" => {
                self.hidden += 1;
                Frame::Hidden
            }
            b"w:ins" | b"w:moveTo" => {
                self.revision(element, Change::Insertion);
                Frame::Change
            }
            b"w:del" | b"w:moveFrom" => {
                self.revision(element, Change::Deletion);
                Frame::Change
            }
            b"w:fldSimple" => {
                self.fields.push((
                    Field {
                        instruction: attribute(element, "w:instr").unwrap_or_default(),
                        paragraph: self.body.paragraphs.len(),
                        ..Field::default()
                    },
                    true,
                ));
                Frame::Simple
            }
            b"w:drawing" => {
                self.drawings.push(Picture::default());
                Frame::Drawing
            }
            b"w:tbl" => {
                self.depth += 1;
                if self.depth == 1 {
                    self.table = Some((self.tables, 0, 0));
                    self.tables += 1;
                }
                Frame::Table
            }
            b"w:tr" => Frame::Row,
            b"w:tc" => Frame::Cell,
            b"mc:AlternateContent" => Frame::Alternate { read: false },
            b"mc:Choice" | b"mc:Fallback" => match self.stack.last() {
                Some(Frame::Alternate { read: true }) => {
                    self.hidden += 1;
                    Frame::Hidden
                }
                _ => Frame::Branch,
            },
            _ => Frame::Other,
        };
        self.stack.push(frame);
        true
    }

    fn end(&mut self) {
        let Some(frame) = self.stack.pop() else {
            return;
        };
        match frame {
            Frame::Hidden => self.hidden = self.hidden.saturating_sub(1),
            Frame::Text => self.deleted_text = false,
            Frame::Paragraph => self.close_paragraph(),
            Frame::Change => self.close_revision(),
            Frame::Simple => {
                if let Some((field, _)) = self.fields.pop() {
                    self.finish(field);
                }
            }
            Frame::Drawing => {
                if let Some(picture) = self.drawings.pop() {
                    let kept =
                        !picture.embeds.is_empty() || picture.link.is_some() || picture.chart;
                    if let (true, Some(paragraph)) = (kept, self.open.last_mut()) {
                        paragraph.pictures.push(picture);
                    }
                }
            }
            Frame::Table => {
                if self.depth == 1 {
                    self.table = None;
                }
                self.depth = self.depth.saturating_sub(1);
            }
            Frame::Row => {
                if let (Some((_, row, column)), 1) = (self.table.as_mut(), self.depth) {
                    *row += 1;
                    *column = 0;
                }
            }
            Frame::Cell => {
                if let (Some((_, _, column)), 1) = (self.table.as_mut(), self.depth) {
                    *column += std::mem::take(&mut self.span).max(1);
                }
            }
            Frame::Branch => {
                if let Some(Frame::Alternate { read }) = self.stack.last_mut() {
                    *read = true;
                }
            }
            Frame::Instruction | Frame::Alternate { .. } | Frame::Other => {}
        }
    }

    fn text(&mut self, event: &Event<'_>) {
        if self.hidden > 0 {
            return;
        }
        let Some(text) = characters(event) else {
            return;
        };
        match self.stack.last() {
            Some(Frame::Instruction) => self.instruction(&text),
            Some(Frame::Text) => self.characters(&text),
            _ => {}
        }
    }
}

/// The path an `INCLUDEPICTURE "path" \d` field names.
fn included_picture(instruction: &str) -> Option<String> {
    let rest = instruction.trim().strip_prefix("INCLUDEPICTURE")?;
    let rest = rest.trim();
    let path = match rest.strip_prefix('"') {
        Some(quoted) => quoted.split('"').next()?,
        None => rest.split_whitespace().next()?,
    };
    // Word doubles each backslash in a field.
    Some(path.replace("\\\\", "\\")).filter(|path| !path.is_empty())
}

/// Visit every element of a small part, with whether it is empty.
fn elements(xml: &[u8], mut visit: impl FnMut(&BytesStart<'_>, bool)) {
    let mut reader = Reader::from_reader(xml);
    let mut buf = Vec::new();
    loop {
        match reader.read_event_into(&mut buf) {
            Ok(Event::Start(element)) => visit(&element, false),
            Ok(Event::Empty(element)) => visit(&element, true),
            Ok(Event::Eof) | Err(_) | Ok(Event::DocType(_)) => return,
            _ => {}
        }
        buf.clear();
    }
}

/// The document's body. `None` when it is not well-formed XML.
pub(super) fn body(xml: &[u8]) -> Option<Body> {
    let mut reader = Reader::from_reader(xml);
    let mut buf = Vec::new();
    let mut walk = Walk::default();
    loop {
        let event = reader.read_event_into(&mut buf).ok()?;
        match &event {
            Event::Start(element) => {
                if !walk.start(element, false) {
                    return None;
                }
            }
            Event::Empty(element) => {
                walk.start(element, true);
            }
            Event::End(_) => walk.end(),
            Event::Text(_) | Event::CData(_) | Event::GeneralRef(_) => walk.text(&event),
            Event::DocType(_) => return None,
            Event::Eof => break,
            _ => {}
        }
        buf.clear();
    }
    Some(walk.body)
}

/// The document's relationships, by id. An internal target is named as its
/// part in the archive.
pub(super) fn relations(xml: &[u8]) -> HashMap<String, Relation> {
    let mut found = HashMap::new();
    elements(xml, |element, _| {
        if element.local_name().as_ref() != b"Relationship" {
            return;
        }
        let (Some(id), Some(target)) = (attribute(element, "Id"), attribute(element, "Target"))
        else {
            return;
        };
        let external = attribute(element, "TargetMode").as_deref() == Some("External");
        let target = if external {
            target
        } else {
            match target.strip_prefix('/') {
                Some(absolute) => absolute.to_owned(),
                None => super::paths::join("word", &target).unwrap_or(target),
            }
        };
        found.insert(id, Relation { target, external });
    });
    found
}

/// A paragraph style: its name, the style it builds on, and its outline level.
#[derive(Debug, Default, Clone)]
pub(super) struct Style {
    pub name: String,
    pub based_on: Option<String>,
    pub outline: Option<u8>,
    pub numbered: bool,
}

pub(super) fn styles(xml: &[u8]) -> HashMap<String, Style> {
    let mut found: HashMap<String, Style> = HashMap::new();
    let mut current: Option<String> = None;
    elements(xml, |element, empty| match element.name().as_ref() {
        b"w:style" => {
            current = attribute(element, "w:styleId");
            if let (Some(id), false) = (&current, empty) {
                found.insert(id.clone(), Style::default());
            }
        }
        b"w:name" | b"w:basedOn" | b"w:outlineLvl" | b"w:numPr" => {
            let Some(style) = current.as_ref().and_then(|id| found.get_mut(id)) else {
                return;
            };
            let value = attribute(element, "w:val");
            match element.name().as_ref() {
                b"w:name" => style.name = value.unwrap_or_default(),
                b"w:basedOn" => style.based_on = value,
                b"w:outlineLvl" => style.outline = value.and_then(|level| level.parse().ok()),
                _ => style.numbered = true,
            }
        }
        _ => {}
    });
    found
}

/// A comment: who wrote it, when, and what it says.
#[derive(Debug, Clone, Default)]
pub(super) struct Comment {
    pub author: Option<String>,
    pub date: Option<String>,
    pub text: String,
    /// The id Word gives the comment's last paragraph, which marks it done
    /// or a reply in `commentsExtended.xml`.
    pub paragraph: Option<String>,
}

pub(super) fn comments(xml: &[u8]) -> HashMap<String, Comment> {
    let mut found: HashMap<String, Comment> = HashMap::new();
    let mut reader = Reader::from_reader(xml);
    let mut buf = Vec::new();
    let mut current: Option<String> = None;
    let mut in_text = false;
    loop {
        match reader.read_event_into(&mut buf) {
            Ok(Event::Start(element)) | Ok(Event::Empty(element)) => {
                match element.name().as_ref() {
                    b"w:comment" => {
                        current = attribute(&element, "w:id");
                        if let Some(id) = &current {
                            found.insert(
                                id.clone(),
                                Comment {
                                    author: attribute(&element, "w:author"),
                                    date: attribute(&element, "w:date"),
                                    ..Comment::default()
                                },
                            );
                        }
                    }
                    b"w:p" => {
                        if let Some(comment) = current.as_ref().and_then(|id| found.get_mut(id)) {
                            if !comment.text.is_empty() {
                                comment.text.push(' ');
                            }
                            comment.paragraph =
                                attribute(&element, "w14:paraId").or(comment.paragraph.take());
                        }
                    }
                    b"w:t" => in_text = true,
                    _ => {}
                }
            }
            Ok(Event::End(element)) => match element.name().as_ref() {
                b"w:t" => in_text = false,
                b"w:comment" => current = None,
                _ => {}
            },
            Ok(event @ (Event::Text(_) | Event::GeneralRef(_) | Event::CData(_))) if in_text => {
                if let (Some(text), Some(comment)) = (
                    characters(&event),
                    current.as_ref().and_then(|id| found.get_mut(id)),
                ) {
                    push_limited(&mut comment.text, &text);
                }
            }
            Ok(Event::Eof) | Err(_) | Ok(Event::DocType(_)) => break,
            _ => {}
        }
        buf.clear();
    }
    found
}

/// The paragraph ids of comments marked done, and of replies to others.
pub(super) fn settled_comments(xml: &[u8]) -> HashSet<String> {
    let mut found = HashSet::new();
    elements(xml, |element, _| {
        if element.local_name().as_ref() != b"commentEx" {
            return;
        }
        let done = attribute(element, "w15:done").as_deref() == Some("1");
        let reply = attribute(element, "w15:paraIdParent").is_some();
        if let (true, Some(id)) = (done || reply, attribute(element, "w15:paraId")) {
            found.insert(id);
        }
    });
    found
}

/// The text of each simple element of a properties part, by local name.
pub(super) fn properties(xml: &[u8]) -> HashMap<String, String> {
    let mut found = HashMap::new();
    let mut reader = Reader::from_reader(xml);
    let mut buf = Vec::new();
    let mut open: Option<String> = None;
    let mut text = String::new();
    loop {
        match reader.read_event_into(&mut buf) {
            Ok(Event::Start(element)) => {
                open = Some(String::from_utf8_lossy(element.local_name().as_ref()).into_owned());
                text.clear();
            }
            Ok(event @ (Event::Text(_) | Event::GeneralRef(_) | Event::CData(_))) => {
                if let (Some(_), Some(more)) = (&open, characters(&event)) {
                    push_limited(&mut text, &more);
                }
            }
            Ok(Event::End(_)) => {
                if let Some(name) = open.take() {
                    let value = text.trim();
                    if !value.is_empty() {
                        found.entry(name).or_insert_with(|| value.to_owned());
                    }
                }
            }
            Ok(Event::Eof) | Err(_) | Ok(Event::DocType(_)) => break,
            _ => {}
        }
        buf.clear();
    }
    found
}
