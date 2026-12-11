//! A paper written in Word: its sections, captions, pictures and tables,
//! cross-references, comments and tracked changes, read from the parts
//! `docx.rs` takes out of the document.
//!
//! A paragraph is one line of the flat text, so a "line" of a Word paper is
//! its paragraph. Numbers come from the captions as Word last saved them.
//! Nothing in the document is changed, and fields are not updated.

use super::code;
use super::docx::{self, Archive, Change, Paragraph, Style};
use super::flat::Flat;
use super::outline::{self, Heading};
use super::paper::{Document, Float, Format, Stored};
use super::paths::{self, Index};
use super::pictures::{Matcher, Shown};
use super::quarto;
use super::tables::{self, Grid};
use super::tex::{self, regex};
use super::{
    BrokenReference, Bytes, Changed, Context, Coverage, Folder, Marker, Numbering, Paper, Saved,
    Skipped, SourceFile,
};
use regex::Regex;
use std::collections::{HashMap, HashSet};
use std::sync::OnceLock;

/// Folders a render writes to; a Word file there is output, not a paper.
const OUTPUT_FOLDERS: &[&str] = &["_book", "_site", "_output", "_manuscript", "_freeze"];
/// Words in a file name that say the document is not the paper itself.
const NOT_PAPERS: &[&str] = &[
    "response", "reply", "rebuttal", "letter", "referee", "review", "slides", "poster", "cv",
    "budget", "notes", "comments",
];
/// What Word shows for a cross-reference whose target is gone, in the
/// languages most often met.
const BROKEN: &[&str] = &[
    "error! reference source not found",
    "error! bookmark not defined",
    "fehler! verweisquelle konnte nicht gefunden werden",
    "fehler! textmarke nicht definiert",
    "erreur ! source du renvoi introuvable",
    "erreur ! signet non défini",
    "¡error! no se encuentra el origen de la referencia",
    "errore. l'origine riferimento non è stata trovata",
];
/// Default names Word gives a document's author, which name no one.
const NO_ONE: &[&str] = &[
    "microsoft office user",
    "user",
    "windows user",
    "author",
    "unknown",
    "admin",
];

/// Where `name` stands as a paper's name: an exact usual name first, then
/// a name holding one, then any other, then one that says it is not a paper.
fn rank(path: &str) -> (u8, usize) {
    let stem = quarto::stem(path).to_ascii_lowercase();
    let exact = quarto::usual(path);
    if exact != usize::MAX {
        return (0, exact);
    }
    let words: Vec<&str> = stem
        .split(|c: char| !c.is_ascii_alphabetic())
        .filter(|word| !word.is_empty())
        .collect();
    if NOT_PAPERS.iter().any(|word| words.contains(word)) {
        return (3, 0);
    }
    match quarto::USUAL.iter().position(|usual| words.contains(usual)) {
        Some(at) => (1, at),
        None => (2, 0),
    }
}

/// The folder's Word documents that could be the paper, likeliest first: by
/// name, then the one changed last. Word's lock files, and documents a Quarto
/// or R Markdown file renders, are left out.
pub(super) fn candidates(
    folder: &Folder<'_>,
    _index: &Index<'_>,
    context: &Context,
) -> Vec<String> {
    let rendered: HashSet<String> = folder
        .files
        .iter()
        .filter(|file| quarto::is_source(&file.path))
        .map(|file| quarto::stem(&file.path).to_ascii_lowercase())
        .collect();
    let mut found: Vec<&SourceFile> = folder
        .files
        .iter()
        .filter(|file| {
            let name = paths::file_name(&file.path);
            paths::extension(&file.path) == "docx"
                && !name.starts_with("~$")
                && !name.starts_with('.')
                && !code::vendored(&file.path)
                && !file
                    .path
                    .split('/')
                    .any(|part| OUTPUT_FOLDERS.contains(&part.to_ascii_lowercase().as_str()))
                && !rendered.contains(&quarto::stem(&file.path).to_ascii_lowercase())
        })
        .collect();
    let changed = |path: &str| context.changed.get(path).map(Changed::content_ms);
    found.sort_by(|a, b| {
        rank(&a.path)
            .cmp(&rank(&b.path))
            .then(changed(&b.path).cmp(&changed(&a.path)))
            .then(
                a.path
                    .matches('/')
                    .count()
                    .cmp(&b.path.matches('/').count()),
            )
            .then(b.size.cmp(&a.size))
            .then(a.path.cmp(&b.path))
    });
    found.truncate(200);
    found.into_iter().map(|file| file.path.clone()).collect()
}

fn caption_start() -> &'static Regex {
    static PATTERN: OnceLock<Regex> = OnceLock::new();
    regex(
        &PATTERN,
        r"^(?i:(table|figure|fig\.?|exhibit|chart|graph|map))\s*([A-Z]{0,2}[-.]?\d+(?:[.-]\d+)*[a-z]?)\s*(?:([.:|\u{2013}\u{2014}-])\s*|$)",
    )
}

fn typed_name() -> &'static Regex {
    static PATTERN: OnceLock<Regex> = OnceLock::new();
    regex(
        &PATTERN,
        r"\b(Table|Figure|Fig)s?\.?\s+([A-Z]{0,2}\.?\d+(?:\.\d+)?)",
    )
}

fn heading_number() -> &'static Regex {
    static PATTERN: OnceLock<Regex> = OnceLock::new();
    regex(
        &PATTERN,
        r"^((?:\d{1,2}|[A-Z](?:[.:]|\.\d))(?:\.\d{1,2})*)\.?\s+(\S.*)$",
    )
}

fn mark() -> &'static Regex {
    static PATTERN: OnceLock<Regex> = OnceLock::new();
    regex(&PATTERN, r"\b(TODO|FIXME|XXX)\b:?[ \t]*(.*)")
}

/// `figure`, `table`, or `None` for a word that could be either.
fn kind_of(word: &str) -> Option<&'static str> {
    let word = word.to_ascii_lowercase();
    if word.starts_with("tab") {
        Some("table")
    } else if word.starts_with("exhibit") {
        None
    } else {
        Some("figure")
    }
}

/// A caption: what it names, its number, and its own words.
struct Caption {
    paragraph: usize,
    kind: Option<&'static str>,
    number: Option<String>,
    text: Option<String>,
}

enum Object {
    /// Paragraphs that hold pictures, with nothing but blank lines between.
    Pictures { first: usize, last: usize },
    /// A table, by number, and the paragraphs it spans.
    Table {
        table: usize,
        first: usize,
        last: usize,
        pictures: bool,
    },
}

impl Object {
    fn span(&self) -> (usize, usize) {
        match self {
            Object::Pictures { first, last } | Object::Table { first, last, .. } => (*first, *last),
        }
    }

    fn kind(&self) -> &'static str {
        match self {
            Object::Table {
                pictures: false, ..
            } => "table",
            _ => "figure",
        }
    }
}

struct Reading<'a> {
    root: &'a str,
    paragraphs: &'a [Paragraph],
    fields: &'a [docx::Field],
    styles: HashMap<String, Style>,
    /// Where each paragraph starts in the flat text.
    starts: Vec<usize>,
}

impl Reading<'_> {
    /// A style's name in lower case, its outline level and whether it is
    /// numbered, following the styles it builds on.
    fn style(&self, id: Option<&str>) -> (String, Option<u8>, bool) {
        let Some(id) = id else {
            return (String::new(), None, false);
        };
        let name = self
            .styles
            .get(id)
            .map_or(id.to_owned(), |style| style.name.clone())
            .to_lowercase();
        let (mut outline, mut numbered) = (None, false);
        let mut next = Some(id.to_owned());
        for _ in 0..10 {
            let Some(style) = next.as_deref().and_then(|id| self.styles.get(id)) else {
                break;
            };
            outline = outline.or(style.outline);
            numbered |= style.numbered;
            next = style.based_on.clone();
        }
        (name, outline, numbered)
    }

    /// A heading's level, 1 for the top: from the paragraph's outline level,
    /// its style's, or a style named `heading 2`.
    fn heading(&self, at: usize) -> Option<u8> {
        let paragraph = &self.paragraphs[at];
        if paragraph.cell.is_some() || paragraph.text.is_empty() {
            return None;
        }
        let (name, outline, _) = self.style(paragraph.style.as_deref());
        if matches!(name.as_str(), "title" | "subtitle") || name.starts_with("toc") {
            return None;
        }
        let level = paragraph
            .outline
            .or(outline)
            .map(|level| level + 1)
            .or_else(|| {
                // `heading 2` by name, or `Heading2` by id without a style part.
                name.strip_prefix("heading")
                    .and_then(|level| level.trim().parse::<u8>().ok())
            })?;
        (1..=9).contains(&level).then_some(level)
    }

    fn fields_in(&self, at: usize) -> impl Iterator<Item = &docx::Field> {
        self.fields
            .iter()
            .filter(move |field| field.paragraph == at)
    }

    fn caption(&self, at: usize) -> Option<Caption> {
        let paragraph = &self.paragraphs[at];
        let text = paragraph.text.as_str();
        // A caption may share its paragraph with the picture, after a break.
        if text.is_empty() || text.len() > 600 {
            return None;
        }
        let (style, _, _) = self.style(paragraph.style.as_deref());
        let sequence = self.fields_in(at).find_map(|field| {
            let mut words = field.instruction.split_whitespace();
            (words.next()? == "SEQ").then(|| {
                (
                    words.next().unwrap_or("").to_owned(),
                    field.result.trim().to_owned(),
                )
            })
        });
        let typed = caption_start().captures(text);
        // `Table 2 shows ...` is a sentence; a caption puts a mark after
        // the number, or is a caption by its style or its numbering field.
        let marked = typed
            .as_ref()
            .is_some_and(|found| found.get(3).is_some() || found[0].len() == text.len());
        if !(style == "caption" || sequence.is_some() || marked) {
            return None;
        }
        let kind = match (&typed, &sequence) {
            (Some(found), _) => kind_of(&found[1]),
            (None, Some((name, _))) if !name.is_empty() => {
                let name = name.to_ascii_lowercase();
                if name.starts_with("tab") {
                    Some("table")
                } else if name.starts_with("fig")
                    || name.starts_with("abb")
                    || name.starts_with("graph")
                    || name.starts_with("chart")
                {
                    Some("figure")
                } else if name.starts_with("eq") {
                    return None;
                } else {
                    None
                }
            }
            _ => None,
        };
        let number = typed
            .as_ref()
            .map(|found| found[2].to_owned())
            .or_else(|| sequence.as_ref().map(|(_, result)| result.clone()))
            .filter(|number| !number.is_empty());
        let rest = typed
            .as_ref()
            .map_or(text, |found| &text[found.get(0).expect("match").end()..]);
        Some(Caption {
            paragraph: at,
            kind,
            number,
            text: Some(tex::clip(rest.trim(), 160)).filter(|rest| !rest.is_empty()),
        })
    }

    fn blank(&self, at: usize) -> bool {
        let paragraph = &self.paragraphs[at];
        paragraph.text.is_empty() && paragraph.pictures.is_empty() && paragraph.cell.is_none()
    }

    /// Pictures and tables in the order they appear.
    fn objects(&self) -> Vec<Object> {
        let mut objects: Vec<Object> = Vec::new();
        for (at, paragraph) in self.paragraphs.iter().enumerate() {
            if let Some((table, _, _)) = paragraph.cell {
                match objects.last_mut() {
                    Some(Object::Table {
                        table: open,
                        last,
                        pictures,
                        ..
                    }) if *open == table => {
                        *last = at;
                        *pictures |= !paragraph.pictures.is_empty();
                    }
                    _ => objects.push(Object::Table {
                        table,
                        first: at,
                        last: at,
                        pictures: !paragraph.pictures.is_empty(),
                    }),
                }
                continue;
            }
            if paragraph.pictures.is_empty() {
                continue;
            }
            match objects.last_mut() {
                Some(Object::Pictures { last, .. })
                    if (*last + 1..at).all(|between| self.blank(between)) =>
                {
                    *last = at
                }
                _ => objects.push(Object::Pictures {
                    first: at,
                    last: at,
                }),
            }
        }
        objects
    }

    /// The rows of a table's cells, each cell's paragraphs on one line.
    fn rows(&self, table: usize, first: usize, last: usize) -> Vec<Vec<String>> {
        let mut rows: Vec<Vec<String>> = Vec::new();
        for paragraph in &self.paragraphs[first..=last] {
            let Some((owner, row, column)) = paragraph.cell else {
                continue;
            };
            if owner != table || row >= 400 || column >= 41 {
                continue;
            }
            if rows.len() <= row {
                rows.resize(row + 1, Vec::new());
            }
            let cells = &mut rows[row];
            if cells.len() <= column {
                cells.resize(column + 1, String::new());
            }
            if !paragraph.text.is_empty() {
                if !cells[column].is_empty() {
                    cells[column].push(' ');
                }
                cells[column].push_str(&paragraph.text);
            }
        }
        rows
    }
}

/// Which object each caption names: a figure's picture is above its caption
/// as a rule and a table below, but either may be on the other side. Only
/// blank lines may stand between.
fn pair(reading: &Reading<'_>, captions: &[Caption], objects: &[Object]) -> Vec<Option<usize>> {
    let mut used = vec![false; objects.len()];
    let mut paired = Vec::with_capacity(captions.len());
    for caption in captions {
        let at = caption.paragraph;
        let fits = |object: &Object| caption.kind.is_none_or(|kind| kind == object.kind());
        let near = |object: &Object| {
            let (first, last) = object.span();
            if last < at {
                (last + 1..at).all(|between| reading.blank(between)) && at - last <= 3
            } else if first > at {
                (at + 1..first).all(|between| reading.blank(between)) && first - at <= 3
            } else {
                // A caption inside a table belongs to that table.
                true
            }
        };
        let before = objects
            .iter()
            .enumerate()
            .rev()
            .find(|(index, object)| {
                !used[*index] && object.span().0 <= at && fits(object) && near(object)
            })
            .map(|(index, _)| index);
        let after = objects
            .iter()
            .enumerate()
            .find(|(index, object)| {
                !used[*index] && object.span().0 > at && fits(object) && near(object)
            })
            .map(|(index, _)| index);
        let chosen = if caption.kind == Some("table") {
            after.or(before)
        } else {
            before.or(after)
        };
        if let Some(index) = chosen {
            used[index] = true;
        }
        paired.push(chosen);
    }
    paired
}

/// Read the Word paper `root`.
pub(super) fn read(
    folder: &Folder<'_>,
    bytes: Bytes<'_>,
    index: &Index<'_>,
    root: &str,
    others: Vec<String>,
    coverage: &mut Coverage,
) -> Option<Document> {
    let mut skip = |reason: &str| {
        coverage.complete = false;
        if coverage.skipped.len() < 50 {
            coverage.skipped.push(Skipped {
                path: root.to_owned(),
                reason: reason.to_owned(),
            });
        }
    };
    let Some(raw) = bytes(root) else {
        if index
            .size(root)
            .is_some_and(|size| size > super::inspect::MAX_WORD_BYTES as u64)
        {
            skip("Word document exceeds the 128 MiB limit");
        } else {
            skip("Could not be read");
        }
        return None;
    };
    let Some(mut archive) = Archive::open(&raw) else {
        skip("Not a Word document, or locked with a password");
        return None;
    };
    let Some(body) = archive
        .part("word/document.xml")
        .and_then(|xml| docx::body(&xml))
    else {
        skip("Its text could not be read");
        return None;
    };
    if body.cut {
        coverage.complete = false;
    }
    let part = |archive: &mut Archive<'_>, name: &str| archive.part(name).unwrap_or_default();
    let styles = docx::styles(&part(&mut archive, "word/styles.xml"));
    let relations = docx::relations(&part(&mut archive, "word/_rels/document.xml.rels"));
    let comments = docx::comments(&part(&mut archive, "word/comments.xml"));
    let settled = docx::settled_comments(&part(&mut archive, "word/commentsExtended.xml"));
    let core = docx::properties(&part(&mut archive, "docProps/core.xml"));
    let app = docx::properties(&part(&mut archive, "docProps/app.xml"));
    coverage.tex_files = 1;

    // The flat text: one paragraph to a line.
    let mut text = String::new();
    let mut starts = Vec::with_capacity(body.paragraphs.len());
    for paragraph in &body.paragraphs {
        starts.push(text.len());
        text.push_str(&paragraph.text);
        text.push('\n');
    }
    let mut flat = Flat::assembled(root);
    flat.append(root, 1, &text);
    let reading = Reading {
        root,
        paragraphs: &body.paragraphs,
        fields: &body.fields,
        styles,
        starts,
    };
    let paragraphs = &body.paragraphs;

    // Headings, captions, and the text that is prose.
    let mut headings: Vec<Heading> = Vec::new();
    let mut captions: Vec<Caption> = Vec::new();
    let mut prose: Vec<(usize, usize)> = Vec::new();
    let mut title: Option<String> = None;
    let mut authors: Vec<String> = Vec::new();
    let mut summary: Option<String> = None;
    let mut abstract_heading = false;
    let mut appendix = false;
    for (at, paragraph) in paragraphs.iter().enumerate() {
        let start = reading.starts[at];
        let (style, _, numbered) = reading.style(paragraph.style.as_deref());
        if let Some(level) = reading.heading(at) {
            abstract_heading = paragraph.text.eq_ignore_ascii_case("abstract");
            if abstract_heading {
                continue;
            }
            let (typed, words) = match heading_number().captures(&paragraph.text) {
                Some(found) => (
                    Some(found[1].trim_end_matches(['.', ':']).to_owned()),
                    found[2].to_owned(),
                ),
                None => (None, paragraph.text.clone()),
            };
            let lower = words.to_ascii_lowercase();
            appendix |= level
                == headings
                    .iter()
                    .map(|heading| heading.level)
                    .min()
                    .unwrap_or(level)
                && (lower.starts_with("appendix")
                    || lower.starts_with("online appendix")
                    || typed
                        .as_deref()
                        .is_some_and(|typed| typed.starts_with(|c: char| c.is_ascii_uppercase())));
            headings.push(Heading {
                at: start,
                level,
                title: tex::clip(&words, 120),
                numbered: typed.is_none() && (numbered || paragraph.numbered),
                typed,
                appendix,
            });
            continue;
        }
        if paragraph.text.is_empty() {
            continue;
        }
        if title.is_none() && style == "title" {
            title = Some(tex::clip(&paragraph.text, 200));
            continue;
        }
        if style.starts_with("author") && authors.len() < 12 {
            authors.push(tex::clip(&paragraph.text, 80));
            continue;
        }
        if let Some(caption) = reading.caption(at) {
            captions.push(caption);
            continue;
        }
        if paragraph.cell.is_some() || style.starts_with("toc") || style == "subtitle" {
            continue;
        }
        if style.contains("abstract") || abstract_heading {
            let more = summary.get_or_insert_with(String::new);
            if !more.is_empty() {
                more.push(' ');
            }
            more.push_str(&paragraph.text);
        }
        prose.push((start, start + paragraph.text.len()));
    }
    let (sections, spans) = outline::sections(&flat, &headings, text.len(), &prose);

    // Each caption with the picture or table it names, then the rest.
    let objects = reading.objects();
    let mut matcher = Matcher::new(folder.files, bytes, index, root);
    let paired = pair(&reading, &captions, &objects);
    // Each float with the paragraphs it covers, its caption's among them.
    let mut placed: Vec<(Float, (usize, usize))> = Vec::new();
    let mut taken = vec![false; objects.len()];
    for (caption, object) in captions.iter().zip(&paired) {
        let object = object.map(|at| {
            taken[at] = true;
            &objects[at]
        });
        let float = build(
            &reading,
            &mut archive,
            &relations,
            &mut matcher,
            object,
            Some(caption),
        );
        let (first, last) = object.map_or((caption.paragraph, caption.paragraph), Object::span);
        placed.push((
            float,
            (first.min(caption.paragraph), last.max(caption.paragraph)),
        ));
    }
    // A picture with no caption is a figure when it shows a file here.
    for (at, object) in objects.iter().enumerate() {
        if taken[at] || !matches!(object, Object::Pictures { .. }) {
            continue;
        }
        let float = build(
            &reading,
            &mut archive,
            &relations,
            &mut matcher,
            Some(object),
            None,
        );
        if !float.files.is_empty() {
            placed.push((float, object.span()));
        }
    }
    placed.sort_by_key(|(float, _)| float.at);
    let (mut floats, covers): (Vec<Float>, Vec<(usize, usize)>) = placed.into_iter().unzip();
    link_tables(&reading, &matcher, &objects, &covers, &mut floats);
    outline::place(&mut floats, &sections, &spans);
    let numbering = if floats.iter().any(|float| float.number.is_some()) {
        "captions"
    } else {
        outline::number_in_order(&mut floats, |_| true, |_| String::new());
        "order"
    };

    let references = references(&reading, &mut floats, &covers, &spans);
    let mut markers = markers(&reading, &spans, &comments, &settled);
    markers.truncate(500);

    let words = prose
        .iter()
        .map(|(from, to)| tex::words(&text[*from..*to]))
        .sum();
    let person = |name: Option<&String>| {
        name.map(|name| name.trim().to_owned())
            .filter(|name| !name.is_empty() && !NO_ONE.contains(&name.to_lowercase().as_str()))
    };
    if authors.is_empty() {
        authors.extend(person(core.get("creator")));
    }
    let paper = Paper {
        root: root.to_owned(),
        title: core
            .get("title")
            .map(|title| tex::clip(title.trim(), 200))
            .filter(|title| !title.is_empty())
            .or(title),
        authors: (!authors.is_empty()).then(|| authors.join(", ")),
        summary: summary.map(|summary| tex::clip(&summary, 700)),
        words,
        files: vec![root.to_owned()],
        others,
        format: "word".into(),
        rendered: None,
        saved: Some(Saved {
            at: core.get("modified").cloned(),
            by: person(core.get("lastModifiedBy")),
            pages: app.get("Pages").and_then(|pages| pages.parse().ok()),
        }),
    };
    Some(Document {
        format: Format::Word,
        paper,
        sections,
        floats,
        references,
        markers,
        numbering: Numbering {
            source: numbering.into(),
            path: None,
        },
        slides: Vec::new(),
        bibliographies: Vec::new(),
        flat,
        prose,
        spans,
        aux: Default::default(),
        statements: Vec::new(),
    })
}

/// A float from a caption, the picture or table it names, or both.
fn build(
    reading: &Reading<'_>,
    archive: &mut Archive<'_>,
    relations: &HashMap<String, docx::Relation>,
    matcher: &mut Matcher<'_>,
    object: Option<&Object>,
    caption: Option<&Caption>,
) -> Float {
    let place = match (object, caption) {
        (Some(object), Some(caption)) => object.span().0.min(caption.paragraph),
        (Some(object), None) => object.span().0,
        (None, Some(caption)) => caption.paragraph,
        (None, None) => 0,
    };
    let mut float = Float {
        kind: caption
            .and_then(|caption| caption.kind)
            .or(object.map(Object::kind))
            .unwrap_or("figure"),
        caption: caption.and_then(|caption| caption.text.clone()),
        number: caption.and_then(|caption| caption.number.clone()),
        path: reading.root.to_owned(),
        line: place + 1,
        at: reading.starts.get(place).copied().unwrap_or(0),
        ..Float::default()
    };
    let Some(object) = object else {
        return float;
    };
    let (first, last) = object.span();
    if let Object::Table {
        table,
        pictures: false,
        ..
    } = object
    {
        let mut rows = reading.rows(*table, first, last);
        // A title typed into the table's first row is its caption, not a row.
        let titled = caption.is_some_and(|caption| (first..=last).contains(&caption.paragraph));
        if titled
            && rows
                .first()
                .is_some_and(|row| row.iter().filter(|cell| !cell.is_empty()).count() == 1)
        {
            rows.remove(0);
        }
        float.grid = Some(tables::from_rows(&rows)).filter(|grid: &Grid| !grid.rows.is_empty());
        return float;
    }
    let mut picture = 0;
    for paragraph in &reading.paragraphs[first..=last] {
        for stored in &paragraph.pictures {
            let mut shown: Vec<Shown> = Vec::new();
            let link = stored
                .link
                .as_ref()
                .and_then(|id| relations.get(id))
                .map(|relation| relation.target.clone())
                .or(stored.included.clone());
            if let Some(target) = link {
                shown.push(matcher.linked(&target));
            } else {
                let parts: Vec<String> = stored
                    .embeds
                    .iter()
                    .filter_map(|id| relations.get(id))
                    .filter(|relation| !relation.external)
                    .map(|relation| relation.target.clone())
                    .collect();
                if !parts.is_empty() {
                    shown = matcher.stored(archive, &parts, &stored.names);
                }
            }
            for found in shown {
                if float.files.iter().any(|(path, _)| *path == found.path) {
                    continue;
                }
                if let Some(kind) = found.copy {
                    float.copies.push(Stored {
                        path: found.path.clone(),
                        kind,
                        picture,
                    });
                }
                float.files.push((found.path, found.exists));
            }
            picture += 1;
        }
    }
    float
}

/// The float whose paragraphs hold paragraph `at`.
fn covering(covers: &[(usize, usize)], at: usize) -> Option<usize> {
    covers
        .iter()
        .position(|(first, last)| (*first..=*last).contains(&at))
}

/// A table linked to a workbook with a `LINK` field shows that workbook.
fn link_tables(
    reading: &Reading<'_>,
    matcher: &Matcher<'_>,
    objects: &[Object],
    covers: &[(usize, usize)],
    floats: &mut [Float],
) {
    for field in reading.fields {
        let mut words = field.instruction.split('"');
        if !words
            .next()
            .is_some_and(|head| head.trim_start().starts_with("LINK"))
        {
            continue;
        }
        let Some(target) = words.next().map(|target| target.replace("\\\\", "\\")) else {
            continue;
        };
        let table = objects.iter().find_map(|object| match object {
            Object::Table {
                first,
                last,
                pictures: false,
                ..
            } if (*first..=*last).contains(&field.paragraph) => Some(*first),
            _ => None,
        });
        let Some(float) = table.and_then(|first| covering(covers, first)) else {
            continue;
        };
        let shown = matcher.linked(&target);
        let float = &mut floats[float];
        if !float.files.iter().any(|(path, _)| *path == shown.path) {
            float.files.push((shown.path, shown.exists));
        }
    }
}

/// Cross-references whose target is gone, and the section whose text refers
/// to each float most.
fn references(
    reading: &Reading<'_>,
    floats: &mut [Float],
    covers: &[(usize, usize)],
    spans: &[(usize, usize, String)],
) -> Vec<BrokenReference> {
    let paragraphs = reading.paragraphs;
    let bookmarks: HashMap<&str, usize> = paragraphs
        .iter()
        .enumerate()
        .flat_map(|(at, paragraph)| {
            paragraph
                .bookmarks
                .iter()
                .map(move |name| (name.as_str(), at))
        })
        .collect();
    let mut broken: Vec<BrokenReference> = Vec::new();
    let mut flagged: HashSet<usize> = HashSet::new();
    let mut referred: Vec<HashMap<String, usize>> = vec![HashMap::new(); floats.len()];
    let mut named: Vec<HashMap<String, usize>> = vec![HashMap::new(); floats.len()];
    let report = |broken: &mut Vec<BrokenReference>, label: String, at: usize| {
        let line = at + 1;
        if broken.len() < 100
            && !broken
                .iter()
                .any(|known| known.label == label && known.line == line)
        {
            broken.push(BrokenReference {
                label,
                path: reading.root.to_owned(),
                line,
                snippet: tex::clip(&paragraphs[at].text, 200),
                ..BrokenReference::default()
            });
        }
    };
    for field in reading.fields {
        let mut words = field.instruction.split_whitespace();
        if !matches!(words.next(), Some("REF" | "PAGEREF" | "NOTEREF")) {
            continue;
        }
        let Some(target) = words.next() else {
            continue;
        };
        let Some(at) = paragraphs
            .len()
            .checked_sub(1)
            .map(|last| field.paragraph.min(last))
        else {
            continue;
        };
        let result = field.result.to_lowercase();
        let shows_error = BROKEN.iter().any(|error| result.contains(error));
        match bookmarks.get(target) {
            Some(place) if !shows_error => {
                let section = outline::section_at(spans, reading.starts[at]);
                if let (Some(float), Some(section)) = (covering(covers, *place), section) {
                    *referred[float].entry(section.to_owned()).or_insert(0) += 1;
                }
            }
            _ => {
                flagged.insert(at);
                report(&mut broken, target.to_owned(), at);
            }
        }
    }
    let covered: HashSet<usize> = covers
        .iter()
        .flat_map(|(first, last)| *first..=*last)
        .collect();
    for (at, paragraph) in paragraphs.iter().enumerate() {
        let start = reading.starts[at];
        let lower = paragraph.text.to_lowercase();
        if let Some(error) = BROKEN.iter().find(|error| lower.contains(*error)) {
            if !flagged.contains(&at) {
                let found = lower.find(error).unwrap_or(0);
                let shown = paragraph
                    .text
                    .get(found..found + error.len())
                    .unwrap_or(error);
                report(&mut broken, shown.to_owned(), at);
            }
        }
        if covered.contains(&at) || paragraph.cell.is_some() {
            continue;
        }
        let Some(section) = outline::section_at(spans, start) else {
            continue;
        };
        for found in typed_name().captures_iter(&paragraph.text) {
            let kind = if &found[1] == "Table" {
                "table"
            } else {
                "figure"
            };
            let float = floats
                .iter()
                .position(|float| float.kind == kind && float.number.as_deref() == Some(&found[2]));
            if let Some(float) = float {
                *named[float].entry(section.to_owned()).or_insert(0) += 1;
            }
        }
    }
    let counts: Vec<HashMap<String, usize>> = referred
        .into_iter()
        .zip(named)
        .map(|(referred, named)| if referred.is_empty() { named } else { referred })
        .collect();
    outline::discuss(floats, &counts, spans);
    broken
}

/// Notes left in the text, open comments, and tracked changes.
fn markers(
    reading: &Reading<'_>,
    spans: &[(usize, usize, String)],
    comments: &HashMap<String, docx::Comment>,
    settled: &HashSet<String>,
) -> Vec<Marker> {
    let mut markers = Vec::new();
    let mut seen: HashSet<&str> = HashSet::new();
    for (at, paragraph) in reading.paragraphs.iter().enumerate() {
        if markers.len() >= 500 {
            break;
        }
        let start = reading.starts[at];
        let marker = |kind: &str, text: &str| Marker {
            kind: kind.to_owned(),
            text: tex::clip(text.trim(), 160),
            path: reading.root.to_owned(),
            line: at + 1,
            section: outline::section_at(spans, start).map(str::to_owned),
            ..Marker::default()
        };
        if let Some(found) = mark().captures(&paragraph.text) {
            markers.push(marker(&found[1], &found[2]));
        }
        for id in &paragraph.comments {
            let Some(comment) = comments.get(id) else {
                continue;
            };
            let done = comment
                .paragraph
                .as_ref()
                .is_some_and(|id| settled.contains(id));
            if done || !seen.insert(id.as_str()) {
                continue;
            }
            markers.push(Marker {
                author: comment.author.clone(),
                date: comment.date.clone(),
                ..marker("COMMENT", &comment.text)
            });
        }
        for change in &paragraph.revisions {
            let kind = match change.kind {
                Change::Insertion => "INSERTION",
                Change::Deletion => "DELETION",
            };
            markers.push(Marker {
                author: change.author.clone(),
                date: change.date.clone(),
                ..marker(kind, &change.text)
            });
        }
    }
    markers
}
