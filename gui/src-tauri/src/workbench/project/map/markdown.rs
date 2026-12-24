//! The text of a Quarto or R Markdown paper, read line by line: its
//! headings, the tables and figures it computes in a chunk, shows from a file
//! or types out, its cross-references, and the notes left in it.
//!
//! `quarto.rs` assembles the text and reads the header. Raw LaTeX in the text
//! is read for floats, `\includegraphics` and `\input`, as pandoc passes it on.

use super::chunks::{self, Options};
use super::expr::{self, Vars, WILD};
use super::flat::Flat;
use super::floats;
use super::outline::{self, Heading};
use super::paper::{self, Chunk, Float};
use super::paths::{self, Index};
use super::tables::{self, Grid};
use super::tex::{self, regex};
use super::{BrokenReference, Folder, Marker, Section};
use regex::Regex;
use std::collections::HashMap;
use std::sync::OnceLock;

pub(super) struct Settings<'a> {
    /// The project's folder, where a path with a leading `/` starts.
    pub top: &'a str,
    /// Quarto numbers what has a `fig-` or `tbl-` label; R Markdown numbers
    /// what has a caption.
    pub quarto: bool,
    /// Whether the paper numbers its sections.
    pub numbered: bool,
    /// A book numbers tables and figures within each chapter.
    pub by_chapter: bool,
    /// Where a book's appendices start in the text.
    pub appendix_from: Option<usize>,
    /// The main file's name without its extension.
    pub stem: &'a str,
}

pub(super) struct Read {
    pub flat: Flat,
    pub sections: Vec<Section>,
    pub spans: Vec<(usize, usize, String)>,
    pub floats: Vec<Float>,
    pub references: Vec<BrokenReference>,
    pub markers: Vec<Marker>,
    pub prose: Vec<(usize, usize)>,
    pub inline_math: Vec<(usize, usize)>,
}

/// Markdown as a reader would see it, on one line: for titles and captions.
pub(super) fn plain(text: &str, limit: usize) -> String {
    static NOTE: OnceLock<Regex> = OnceLock::new();
    static ATTRIBUTES: OnceLock<Regex> = OnceLock::new();
    static LINK: OnceLock<Regex> = OnceLock::new();
    let text = regex(&NOTE, r"\^\[[^\]]*\]").replace_all(text, "");
    let text = regex(&ATTRIBUTES, r"\{[#.][^}]*\}|\{-\}").replace_all(&text, "");
    let text = regex(&LINK, r"\[([^\]]*)\]\([^)]*\)").replace_all(&text, "$1");
    let text: String = text
        .chars()
        .filter(|c| !matches!(c, '*' | '`' | '[' | ']'))
        .collect();
    tex::plain(&text, limit)
}

/// The identifier in an attribute block such as `{#fig-map width=80%}`.
fn identifier(attributes: &str) -> Option<&str> {
    static PATTERN: OnceLock<Regex> = OnceLock::new();
    regex(&PATTERN, r"#([^\s}]+)")
        .captures(attributes)
        .map(|found| found.get(1).expect("group").as_str())
}

/// One `![caption](target){attributes}` on a line.
struct Image<'a> {
    caption: &'a str,
    target: &'a str,
    attributes: &'a str,
    /// Where it starts and ends in the line.
    span: (usize, usize),
}

fn images(line: &str) -> Vec<Image<'_>> {
    let bytes = line.as_bytes();
    let mut found = Vec::new();
    let mut at = 0;
    while let Some(start) = line[at..].find("![").map(|i| at + i) {
        // A caption may hold brackets of its own, as a citation does.
        let mut depth = 0usize;
        let mut close = None;
        let mut i = start + 1;
        while i < bytes.len() {
            match bytes[i] {
                b'\\' => i += 1,
                b'[' => depth += 1,
                b']' => {
                    depth -= 1;
                    if depth == 0 {
                        close = Some(i);
                        break;
                    }
                }
                _ => {}
            }
            i += 1;
        }
        let Some(close) = close.filter(|close| bytes.get(close + 1) == Some(&b'(')) else {
            at = start + 2;
            continue;
        };
        let Some(end) = line[close + 2..].find(')').map(|i| close + 2 + i) else {
            break;
        };
        let attributes = match (bytes.get(end + 1), line[end + 1..].find('}')) {
            (Some(b'{'), Some(stop)) => &line[end + 1..end + 2 + stop],
            _ => "",
        };
        let target = line[close + 2..end].trim();
        found.push(Image {
            caption: &line[start + 2..close],
            // A title may follow the path: `(fig.png "A title")`.
            target: target.split([' ', '\t']).next().unwrap_or(target),
            attributes,
            span: (start, end + 1 + attributes.len()),
        });
        at = end + 1 + attributes.len();
    }
    found
}

fn heading() -> &'static Regex {
    static PATTERN: OnceLock<Regex> = OnceLock::new();
    regex(&PATTERN, r"^ {0,3}(#{1,6})[ \t]+(.*?)[ \t]*#*[ \t]*$")
}

fn trailing_attributes() -> &'static Regex {
    static PATTERN: OnceLock<Regex> = OnceLock::new();
    regex(&PATTERN, r"\{([^{}]*)\}\s*$")
}

fn table_rule() -> &'static Regex {
    static PATTERN: OnceLock<Regex> = OnceLock::new();
    regex(&PATTERN, r"^\s*\|?\s*:?-+:?\s*(\|\s*:?-+:?\s*)*\|?\s*$")
}

fn table_caption() -> &'static Regex {
    static PATTERN: OnceLock<Regex> = OnceLock::new();
    regex(&PATTERN, r"^(?:[Tt]able)?:[ \t]+(\S.*)$")
}

fn mark() -> &'static Regex {
    static PATTERN: OnceLock<Regex> = OnceLock::new();
    regex(&PATTERN, r"\b(TODO|FIXME|XXX)\b:?[ \t]*([^\n]*)")
}

fn tex_begin() -> &'static Regex {
    static PATTERN: OnceLock<Regex> = OnceLock::new();
    regex(&PATTERN, r"\\begin\{([A-Za-z]+)(\*?)\}")
}

const TEX_FLOATS: &[&str] = &[
    "figure",
    "table",
    "sidewaysfigure",
    "sidewaystable",
    "wrapfigure",
    "wraptable",
    "longtable",
];
/// Raw LaTeX that is not prose and holds no float.
const TEX_BLOCKS: &[&str] = &[
    "equation",
    "align",
    "alignat",
    "gather",
    "multline",
    "eqnarray",
    "displaymath",
    "flalign",
    "tabular",
    "tabularx",
    "tikzpicture",
];

fn cells(line: &str) -> Vec<String> {
    let line = line.trim();
    let line = line.strip_prefix('|').unwrap_or(line);
    let line = line.strip_suffix('|').unwrap_or(line);
    line.replace("\\|", "\u{1}")
        .split('|')
        .map(|cell| {
            let cell: String = cell
                .replace('\u{1}', "|")
                .chars()
                .filter(|c| !matches!(c, '*' | '`'))
                .collect();
            cell.trim().to_owned()
        })
        .collect()
}

/// A pipe table's rows as a grid, without its rule lines.
fn grid(rows: &[&str]) -> Grid {
    let rows: Vec<Vec<String>> = rows
        .iter()
        .filter(|row| !table_rule().is_match(row))
        .map(|row| cells(row))
        .collect();
    tables::from_rows(&rows)
}

/// A float before its section and number are known.
struct Draft {
    kind: &'static str,
    label: Option<String>,
    caption: Option<String>,
    at: usize,
    files: Vec<(String, bool)>,
    chunk: Option<Chunk>,
    grid: Option<Grid>,
    /// See `Float::unread`.
    unread: bool,
}

/// A fenced div that is open. One labelled `fig-` or `tbl-` owns what is
/// inside it, and takes its last paragraph as the caption.
struct Div {
    float: Option<usize>,
    last: Option<String>,
}

struct Scanner<'a> {
    flat: &'a Flat,
    index: &'a Index<'a>,
    settings: &'a Settings<'a>,
    /// Figure files a render left under `<stem>_files/figure-*`.
    left: Vec<&'a str>,
    headings: Vec<Heading>,
    /// Each label, and where it is defined.
    labels: HashMap<String, usize>,
    /// Labels of chunks whose panels have labels of their own.
    panels: Vec<String>,
    drafts: Vec<Draft>,
    marks: Vec<(usize, String, String)>,
    /// The lines that are the paper's own text.
    text_lines: Vec<(usize, usize)>,
    divs: Vec<Div>,
    appendix_next: bool,
}

impl<'a> Scanner<'a> {
    /// The float that owns what is read now, when a labelled div is open.
    fn owner(&self) -> Option<usize> {
        self.divs.iter().rev().find_map(|div| div.float)
    }

    /// The project file `target` names, written at `at`, and whether it is
    /// there. `extensions` are tried when the name alone is no file.
    fn resolve(&self, target: &str, at: usize, extensions: &[&str]) -> Option<(String, bool)> {
        let target = target
            .trim()
            .trim_matches(['<', '>', '"', '\''])
            .replace("%20", " ");
        if target.is_empty()
            || target.contains("://")
            || target.starts_with("data:")
            || target.starts_with('#')
            || target.contains(WILD)
        {
            return None;
        }
        let from = paths::folder(self.flat.locate(at).0);
        let bases: Vec<Option<String>> = match target.strip_prefix('/') {
            Some(rest) => vec![paths::join(self.settings.top, rest)],
            None => vec![
                paths::join(from, &target),
                paths::join(self.flat.root_folder(), &target),
                paths::join(self.settings.top, &target),
            ],
        };
        let mut guess = None;
        for plain in bases.into_iter().flatten() {
            if let Some(found) = self.index.exact(&plain) {
                return Some((found.to_owned(), true));
            }
            for extension in extensions {
                if let Some(found) = self.index.exact(&format!("{plain}.{extension}")) {
                    return Some((found.to_owned(), true));
                }
            }
            guess.get_or_insert(plain);
        }
        guess.map(|path| (path, false))
    }

    fn label(&mut self, label: &str, at: usize) {
        self.labels.entry(label.to_owned()).or_insert(at);
    }

    /// Add a float, or hand its content to the labelled div it sits in.
    fn push(&mut self, draft: Draft) {
        match self.owner() {
            Some(owner) => {
                let owner = &mut self.drafts[owner];
                for file in draft.files {
                    if !owner.files.iter().any(|known| known.0 == file.0) {
                        owner.files.push(file);
                    }
                }
                owner.chunk = owner.chunk.take().or(draft.chunk);
                owner.grid = owner.grid.take().or(draft.grid);
            }
            None => self.drafts.push(draft),
        }
    }

    /// The files a chunk shows with `include_graphics`.
    fn shown(&self, body: &str, at: usize) -> Vec<(String, bool)> {
        static CALL: OnceLock<Regex> = OnceLock::new();
        let mut files = Vec::new();
        for found in regex(&CALL, r"include_graphics\s*\(").find_iter(body) {
            let Some((arguments, _)) = expr::arguments(body, found.end() - 1) else {
                continue;
            };
            let Some(first) = arguments.first() else {
                continue;
            };
            // `c("a.png", "b.png")` shows several.
            let several = first
                .trim()
                .strip_prefix("c(")
                .and_then(|rest| rest.strip_suffix(')'));
            let targets = match several {
                Some(inside) => expr::split_top(inside, b','),
                None => vec![*first],
            };
            for target in targets {
                let path = expr::template(target, &Vars::new())
                    .and_then(|path| self.resolve(&path, at, &[]));
                if let Some(file) = path.filter(|file| !files.contains(file)) {
                    files.push(file);
                }
            }
        }
        files
    }

    fn chunk(
        &mut self,
        mut options: Options,
        lines: &[(usize, &'a str)],
        open: usize,
        close: usize,
    ) {
        let at = lines[open].0;
        let body_from = lines.get(open + 1).map_or(at, |line| line.0);
        let body_to = lines
            .get(close)
            .map_or(self.flat.text.len(), |line| line.0)
            .max(body_from);
        for (_, line) in &lines[(open + 1).min(lines.len())..close.min(lines.len())] {
            if !options.line(line) && !line.trim().is_empty() {
                break;
            }
        }
        let body = &self.flat.text[body_from..body_to];
        let label = options.label.clone().filter(|label| !label.is_empty());
        if let Some(label) = &label {
            self.label(label, at);
            // bookdown's names for the same chunk.
            self.label(&format!("fig:{label}"), at);
            self.label(&format!("tab:{label}"), at);
            if options.panels {
                self.panels.push(label.clone());
            }
        }
        static KABLE: OnceLock<Regex> = OnceLock::new();
        let kable = regex(
            &KABLE,
            r#"(?s)\b(?:kable|kbl)\s*\(.{0,600}?caption\s*=\s*(?:"([^"\n]+)"|'([^'\n]+)')"#,
        )
        .captures(body)
        .and_then(|found| found.get(1).or(found.get(2)))
        .map(|caption| caption.as_str().to_owned());
        let shown = self.shown(body, at);
        let labelled = |prefix: &str| {
            label
                .as_deref()
                .is_some_and(|label| label.starts_with(prefix))
        };
        let kind = if labelled("tbl-") || options.tbl_cap.is_some() {
            Some("table")
        } else if labelled("fig-") || options.fig_cap.is_some() || !shown.is_empty() {
            Some("figure")
        } else if kable.is_some() {
            Some("table")
        } else {
            None
        };
        let Some(kind) = kind.or(self.owner().map(|_| "figure")) else {
            return;
        };
        let (path, line) = self.flat.locate(at);
        let made = shown.is_empty().then(|| Chunk {
            script: path.to_owned(),
            line,
            statement: tex::clip(lines[open].1.trim(), 160),
            output: label
                .as_deref()
                .filter(|_| kind == "figure")
                .and_then(|label| {
                    let prefix = format!("{}-", label.to_ascii_lowercase());
                    self.left
                        .iter()
                        .find(|path| {
                            paths::file_name(path)
                                .to_ascii_lowercase()
                                .starts_with(&prefix)
                        })
                        .map(|path| (*path).to_owned())
                }),
        });
        let caption = match kind {
            "table" => options.tbl_cap.or(kable),
            _ => options.fig_cap,
        };
        self.push(Draft {
            kind,
            label,
            caption: caption
                .map(|caption| plain(&caption, 160))
                .filter(|caption| !caption.is_empty()),
            at,
            files: shown,
            chunk: made,
            grid: None,
            unread: false,
        });
    }

    /// A raw LaTeX float: its caption, label, and the files it shows.
    fn tex_float(&mut self, name: &str, at: usize, end: usize) {
        let inside = &self.flat.text[at..end];
        let (caption, label, _) = floats::caption_and_label(inside);
        let mut files = self.tex_files(inside, at);
        files.dedup();
        let typed = files.is_empty() && inside.contains("\\begin{tabular");
        let unread = files.is_empty() && !floats::typed_out(inside, name);
        self.push(Draft {
            kind: if name.contains("figure") {
                "figure"
            } else {
                "table"
            },
            label,
            caption,
            at,
            files,
            chunk: None,
            grid: typed.then(|| tables::parse("typed.tex", inside)).flatten(),
            unread,
        });
    }

    /// The files `\includegraphics` and `\input` name in a stretch of text.
    fn tex_files(&self, text: &str, at: usize) -> Vec<(String, bool)> {
        static COMMAND: OnceLock<Regex> = OnceLock::new();
        let command = regex(&COMMAND, r"\\(includegraphics\*?|input|include)\b");
        let mut files = Vec::new();
        for found in command.captures_iter(text) {
            let mut next = found.get(0).expect("match").end();
            while let Some((_, after)) = tex::bracketed(text, next) {
                next = after;
            }
            let Some((target, _)) = tex::braced(text, next) else {
                continue;
            };
            let extensions: &[&str] = if found[1].starts_with("includegraphics") {
                &["pdf", "png", "jpg", "jpeg", "eps"]
            } else {
                &["tex"]
            };
            if let Some(file) = self.resolve(target, at, extensions) {
                files.push(match (file.1, paths::extension(&file.0).is_empty()) {
                    // A missing file gets the extension LaTeX would look for.
                    (false, true) => (format!("{}.{}", file.0, extensions[0]), false),
                    _ => file,
                });
            }
        }
        files
    }

    /// A pipe table starting at `lines[start]`: the line after its last row,
    /// when it is one.
    fn table_end(lines: &[(usize, &str)], start: usize) -> Option<usize> {
        let rule = lines.get(start + 1)?.1;
        if !lines[start].1.contains('|') || !rule.contains('-') || !table_rule().is_match(rule) {
            return None;
        }
        let end = (start + 2..lines.len())
            .find(|at| !lines[*at].1.contains('|'))
            .unwrap_or(lines.len());
        Some(end)
    }

    fn table(&mut self, lines: &[(usize, &str)], start: usize, end: usize, caption: Option<&str>) {
        let rows: Vec<&str> = lines[start..end].iter().map(|line| line.1).collect();
        let attributes = caption
            .and_then(|caption| trailing_attributes().find(caption))
            .map_or("", |found| found.as_str());
        let label = identifier(attributes).map(str::to_owned);
        // A table with neither a caption nor a label is layout, not an exhibit.
        if caption.is_none() && self.owner().is_none() {
            return;
        }
        if let Some(label) = &label {
            self.label(label, lines[start].0);
        }
        self.push(Draft {
            kind: "table",
            label,
            caption: caption
                .map(|caption| plain(caption, 160))
                .filter(|caption| !caption.is_empty()),
            at: lines[start].0,
            files: Vec::new(),
            chunk: None,
            grid: Some(grid(&rows)),
            unread: false,
        });
    }

    fn run(&mut self) {
        let text = self.flat.text.as_str();
        let mut lines: Vec<(usize, &'a str)> = Vec::new();
        let mut offset = 0;
        for line in text.split_inclusive('\n') {
            lines.push((offset, line.trim_end_matches(['\n', '\r'])));
            offset += line.len();
        }
        // Lines that end a raw LaTeX block, whose content is read as text.
        let mut raw_ends: Vec<usize> = Vec::new();
        let mut i = 0;
        while i < lines.len() {
            let (at, line) = lines[i];
            let trimmed = line.trim();
            if trimmed.is_empty() || raw_ends.contains(&i) {
                i += 1;
                continue;
            }
            if let Some((marker, length, info)) = chunks::opens(line) {
                let close = (i + 1..lines.len())
                    .find(|j| chunks::closes(lines[*j].1, marker, length))
                    .unwrap_or(lines.len());
                if info.starts_with("{=latex}") || info.starts_with("{=tex}") {
                    raw_ends.push(close);
                    i += 1;
                    continue;
                }
                if let Some(options) = chunks::header(info) {
                    self.chunk(options, &lines, i, close);
                }
                i = close + 1;
                continue;
            }
            if let Some(start) = line.find("<!--") {
                // Text before the comment is text like any other.
                if !line[..start].trim().is_empty() {
                    self.text(at, &line[..start]);
                }
                // The comment may close on a later line.
                let end = text[at + start..]
                    .find("-->")
                    .map_or(text.len(), |stop| at + start + stop);
                if let Some(found) = mark().captures(&text[at + start..end]) {
                    let note = found[2].split('\n').next().unwrap_or("").trim();
                    self.marks.push((
                        at + start + found.get(0).expect("match").start(),
                        found[1].to_owned(),
                        tex::clip(note.trim_end_matches("-->").trim(), 160),
                    ));
                }
                i = lines.partition_point(|(from, _)| *from <= end).max(i + 1);
                continue;
            }
            if let Some(rest) = trimmed.strip_prefix("$$") {
                let closed = rest.contains("$$");
                i = if closed {
                    i + 1
                } else {
                    (i + 1..lines.len())
                        .find(|j| lines[*j].1.contains("$$"))
                        .map_or(lines.len(), |j| j + 1)
                };
                continue;
            }
            if let Some(begin) = tex_begin().captures(line) {
                let name = begin.get(1).expect("group").as_str();
                if TEX_FLOATS.contains(&name) || TEX_BLOCKS.contains(&name) {
                    let close = format!("\\end{{{}{}}}", name, &begin[2]);
                    let from = at + begin.get(0).expect("match").start();
                    let end = text[from..]
                        .find(&close)
                        .map_or(text.len(), |stop| from + stop + close.len());
                    if TEX_FLOATS.contains(&name) {
                        self.tex_float(name, from, end);
                    }
                    i = lines.partition_point(|(start, _)| *start < end).max(i + 1);
                    continue;
                }
            }
            if let Some(found) = heading().captures(line) {
                self.heading(at, found[1].len() as u8, &found[2]);
                i += 1;
                continue;
            }
            if trimmed.starts_with(":::") {
                let rest = trimmed.trim_start_matches(':').trim();
                if rest.is_empty() {
                    if let Some(Div {
                        float: Some(float),
                        last: Some(last),
                    }) = self.divs.pop()
                    {
                        let caption = plain(&last, 160);
                        if self.drafts[float].caption.is_none() && !caption.is_empty() {
                            self.drafts[float].caption = Some(caption);
                        }
                    }
                } else {
                    let id = identifier(rest);
                    let kind = id.and_then(|id| {
                        if id.starts_with("fig-") {
                            Some("figure")
                        } else if id.starts_with("tbl-") {
                            Some("table")
                        } else {
                            None
                        }
                    });
                    // A div inside a labelled one is a panel of it.
                    let float = kind.filter(|_| self.owner().is_none()).map(|kind| {
                        self.drafts.push(Draft {
                            kind,
                            label: id.map(str::to_owned),
                            caption: None,
                            at,
                            files: Vec::new(),
                            chunk: None,
                            grid: None,
                            unread: false,
                        });
                        self.drafts.len() - 1
                    });
                    self.divs.push(Div { float, last: None });
                }
                i += 1;
                continue;
            }
            // A caption above its table, with a blank line between.
            if let (Some(caption), Some(end)) = (
                table_caption()
                    .captures(line)
                    .filter(|_| !trimmed.starts_with("::")),
                (i + 1..lines.len())
                    .find(|j| !lines[*j].1.trim().is_empty())
                    .and_then(|start| Self::table_end(&lines, start).map(|end| (start, end))),
            ) {
                self.table(
                    &lines,
                    end.0,
                    end.1,
                    Some(caption.get(1).expect("group").as_str()),
                );
                i = end.1;
                continue;
            }
            if let Some(end) = Self::table_end(&lines, i) {
                let below = (end..lines.len()).find(|j| !lines[*j].1.trim().is_empty());
                let caption = below.and_then(|j| {
                    table_caption()
                        .captures(lines[j].1)
                        .filter(|_| !lines[j].1.trim().starts_with("::"))
                        .map(|found| (j, found.get(1).expect("group").as_str()))
                });
                self.table(&lines, i, end, caption.map(|(_, caption)| caption));
                i = caption.map_or(end, |(j, _)| j + 1);
                continue;
            }
            let pictures = images(line);
            let alone = pictures.len() == 1
                && pictures[0].span.0 == line.len() - line.trim_start().len()
                && pictures[0].span.1 == line.trim_end().len();
            if !pictures.is_empty() && (alone || self.owner().is_some()) {
                for image in &pictures {
                    let label = identifier(image.attributes).map(str::to_owned);
                    let caption = Some(plain(image.caption, 160)).filter(|text| !text.is_empty());
                    // pandoc makes a figure of an image alone in its paragraph
                    // when it has a caption.
                    if self.owner().is_none() && caption.is_none() && label.is_none() {
                        continue;
                    }
                    if let Some(label) = &label {
                        self.label(label, at);
                    }
                    self.push(Draft {
                        kind: if label
                            .as_deref()
                            .is_some_and(|label| label.starts_with("tbl-"))
                        {
                            "table"
                        } else {
                            "figure"
                        },
                        label,
                        caption,
                        at,
                        files: self.resolve(image.target, at, &[]).into_iter().collect(),
                        chunk: None,
                        grid: None,
                        unread: false,
                    });
                }
                i += 1;
                continue;
            }
            let shown = self.tex_files(line, at);
            let included = quarto_include()
                .captures(trimmed)
                .and_then(|found| self.resolve(&found[1], at, &[]));
            if !shown.is_empty() || included.is_some() {
                for file in shown.into_iter().chain(included) {
                    let table = paths::extension(&file.0) == "tex";
                    self.push(Draft {
                        kind: if table { "table" } else { "figure" },
                        label: None,
                        caption: None,
                        at,
                        files: vec![file],
                        chunk: None,
                        grid: None,
                        unread: false,
                    });
                }
                i += 1;
                continue;
            }
            self.text(at, line);
            i += 1;
        }
    }

    /// A line of the paper's own text, at `at` in the flat text.
    fn text(&mut self, at: usize, line: &str) {
        if let Some(found) = mark().captures(line) {
            self.marks.push((
                at + found.get(0).expect("match").start(),
                found[1].to_owned(),
                tex::clip(found[2].trim(), 160),
            ));
        }
        if let Some(div) = self.divs.iter_mut().rev().find(|div| div.float.is_some()) {
            div.last = Some(line.trim().to_owned());
        } else {
            self.text_lines.push((at, line.len()));
        }
    }

    fn heading(&mut self, at: usize, level: u8, written: &str) {
        let attributes = trailing_attributes()
            .captures(written)
            .map_or("", |found| found.get(1).expect("group").as_str());
        let title = plain(written, 120);
        // bookdown's marker lines are not sections of their own.
        if written.starts_with("(APPENDIX)") {
            self.appendix_next = true;
            return;
        }
        if written.starts_with("(PART") || title.is_empty() {
            return;
        }
        if let Some(id) = identifier(attributes) {
            self.label(id, at);
        }
        // pandoc gives every heading an identifier made from its words.
        let auto: String = title
            .to_lowercase()
            .chars()
            .filter(|c| c.is_alphanumeric() || matches!(c, ' ' | '-' | '_' | '.'))
            .collect::<String>()
            .split_whitespace()
            .collect::<Vec<_>>()
            .join("-");
        self.label(auto.trim_start_matches(|c: char| !c.is_alphabetic()), at);
        let unnumbered = attributes
            .split_whitespace()
            .any(|word| matches!(word, "-" | ".unnumbered"));
        let appendix = std::mem::take(&mut self.appendix_next)
            || attributes
                .split_whitespace()
                .any(|word| word == ".appendix")
            || self.settings.appendix_from.is_some_and(|from| at >= from);
        self.headings.push(Heading {
            at,
            level,
            title,
            typed: None,
            numbered: self.settings.numbered && !unnumbered,
            appendix,
        });
    }
}

fn quarto_include() -> &'static Regex {
    static PATTERN: OnceLock<Regex> = OnceLock::new();
    regex(
        &PATTERN,
        r#"^\{\{<\s*include\s+["']?([^"'\s>]+\.tex)["']?\s*>\}\}$"#,
    )
}

/// The stretches of one line of text that are words a reader sees: outside
/// inline code, inline mathematics and attribute blocks. The mathematics goes
/// into `math`.
fn inline_prose(
    line: &str,
    at: usize,
    prose: &mut Vec<(usize, usize)>,
    math: &mut Vec<(usize, usize)>,
) {
    let bytes = line.as_bytes();
    let mut start = 0;
    let mut i = 0;
    let close = |from: usize, to: usize, prose: &mut Vec<(usize, usize)>| {
        if to > from {
            prose.push((at + from, at + to));
        }
    };
    while i < bytes.len() {
        let stop = match bytes[i] {
            b'\\' => {
                i += 2;
                continue;
            }
            b'`' => line[i + 1..].find('`').map(|end| i + 1 + end + 1),
            // A dollar sign with no partner close by is a currency sign.
            b'$' if bytes
                .get(i + 1)
                .is_some_and(|next| !next.is_ascii_whitespace()) =>
            {
                line[i + 1..]
                    .find('$')
                    .filter(|end| *end > 0 && *end < 400 && !bytes[i + *end].is_ascii_whitespace())
                    .map(|end| i + 1 + end + 1)
            }
            _ => None,
        };
        match stop {
            Some(stop) => {
                close(start, i, prose);
                if bytes[i] == b'$' {
                    math.push((at + i, at + stop));
                }
                i = stop;
                start = stop;
            }
            None => i += 1,
        }
    }
    close(start, line.len(), prose);
}

pub(super) fn quarto_reference() -> &'static Regex {
    static PATTERN: OnceLock<Regex> = OnceLock::new();
    regex(
        &PATTERN,
        r"(?:^|[^\w@/.\\])-?@((?:fig|tbl|sec|eq)-[\w.:-]*\w)|\\@ref\(([^)\s]+)\)",
    )
}

/// Labels written anywhere in the text: attribute identifiers, LaTeX labels
/// and bookdown's `(\#eq:name)`.
fn written_labels(text: &str, labels: &mut HashMap<String, usize>) {
    static ATTRIBUTE: OnceLock<Regex> = OnceLock::new();
    static BOOKDOWN: OnceLock<Regex> = OnceLock::new();
    let patterns = [
        regex(&ATTRIBUTE, r"\{#([^\s{}]+)[^{}]*\}"),
        regex(&BOOKDOWN, r"\(\\#([a-z]+:[^)\s]+)\)"),
        paper::label(),
    ];
    for pattern in patterns {
        for found in pattern.captures_iter(text) {
            let name = found.get(1).expect("group");
            labels
                .entry(name.as_str().trim().to_owned())
                .or_insert(name.start());
        }
    }
}

pub(super) fn read(
    flat: Flat,
    folder: &Folder<'_>,
    index: &Index<'_>,
    settings: Settings<'_>,
) -> Read {
    let marker = format!("{}_files/figure-", settings.stem.to_ascii_lowercase());
    let mut left: Vec<&str> = folder
        .files
        .iter()
        .map(|file| file.path.as_str())
        .filter(|path| path.to_ascii_lowercase().contains(&marker))
        .collect();
    left.sort_unstable();
    let mut scanner = Scanner {
        flat: &flat,
        index,
        settings: &settings,
        left,
        headings: Vec::new(),
        labels: HashMap::new(),
        panels: Vec::new(),
        drafts: Vec::new(),
        marks: Vec::new(),
        text_lines: Vec::new(),
        divs: Vec::new(),
        appendix_next: false,
    };
    scanner.run();
    let Scanner {
        headings,
        mut labels,
        panels,
        drafts,
        marks,
        text_lines,
        ..
    } = scanner;
    let text = flat.text.as_str();
    written_labels(text, &mut labels);
    let (mut prose, mut inline_math) = (Vec::new(), Vec::new());
    for (at, length) in &text_lines {
        inline_prose(&text[*at..at + length], *at, &mut prose, &mut inline_math);
    }
    let (sections, spans) = outline::sections(&flat, &headings, text.len(), &prose);

    let mut floats: Vec<Float> = drafts
        .into_iter()
        .map(|draft| {
            let (path, line) = flat.locate(draft.at);
            Float {
                kind: draft.kind,
                label: draft.label,
                caption: draft.caption,
                path: path.to_owned(),
                line,
                at: draft.at,
                files: draft.files,
                chunk: draft.chunk,
                grid: draft.grid,
                unread: draft.unread,
                ..Float::default()
            }
        })
        .collect();
    outline::place(&mut floats, &sections, &spans);
    let crossref = |float: &Float| {
        float
            .label
            .as_deref()
            .is_some_and(|label| label.starts_with("fig-") || label.starts_with("tbl-"))
    };
    outline::number_in_order(
        &mut floats,
        |float| crossref(float) || (!settings.quarto && float.caption.is_some()),
        |float| {
            let chapter = float
                .section
                .as_ref()
                .and_then(|id| sections.iter().find(|section| &section.id == id))
                .map_or("", |section| section.number.as_str());
            if settings.by_chapter && !chapter.is_empty() {
                format!("{chapter}.")
            } else {
                String::new()
            }
        },
    );

    // The float each label names. bookdown writes `fig:` and `tab:` before a
    // chunk's label.
    let mut owner: HashMap<String, usize> = HashMap::new();
    for (at, float) in floats.iter().enumerate() {
        if let Some(label) = &float.label {
            owner.entry(label.clone()).or_insert(at);
            owner.entry(format!("fig:{label}")).or_insert(at);
            owner.entry(format!("tab:{label}")).or_insert(at);
        }
    }
    let mut referred: Vec<HashMap<String, usize>> = vec![HashMap::new(); floats.len()];
    let mut references: Vec<BrokenReference> = Vec::new();
    let mut note = |name: &str, at: usize, check: bool, references: &mut Vec<BrokenReference>| {
        if let (Some(float), Some(section)) = (owner.get(name), outline::section_at(&spans, at)) {
            *referred[*float].entry(section.to_owned()).or_insert(0) += 1;
        }
        // Labels in a file this reading could not open would all look undefined.
        if !check
            || flat.unresolved > 0
            || labels.contains_key(name)
            || references.len() >= 100
            || references.iter().any(|known| known.label == name)
        {
            return;
        }
        let (path, line) = flat.locate(at);
        let closest = outline::closest(labels.keys().map(String::as_str), name);
        let place = closest.map(|label| flat.locate(labels[label]));
        references.push(BrokenReference {
            label: name.to_owned(),
            path: path.to_owned(),
            line,
            snippet: tex::clip(tex::line_at(text, at), 200),
            closest: closest.map(str::to_owned),
            closest_path: place.map(|(path, _)| path.to_owned()),
            closest_line: place.map(|(_, line)| line),
        });
    };
    for (at, length) in &text_lines {
        let line = &text[*at..at + length];
        for found in quarto_reference().captures_iter(line) {
            let name = found.get(1).or(found.get(2)).expect("group");
            let label = name.as_str().trim_end_matches(['.', ':', '-']);
            // `fig-plots-2` is the second panel of `fig-plots`.
            let label = label
                .rsplit_once('-')
                .filter(|(whole, panel)| {
                    panel.bytes().all(|byte| byte.is_ascii_digit())
                        && !labels.contains_key(label)
                        && panels.iter().any(|known| known == whole)
                })
                .map_or(label, |(whole, _)| whole);
            note(label, at + name.start(), true, &mut references);
        }
        for found in paper::reference().captures_iter(line) {
            let names = found.get(2).or(found.get(3)).expect("group");
            for name in names.as_str().split(',').map(str::trim) {
                let known = !name.is_empty() && !name.contains(['\\', '#']);
                note(name, at + names.start(), known, &mut references);
            }
        }
    }
    outline::discuss(&mut floats, &referred, &spans);

    let markers = marks
        .into_iter()
        .take(500)
        .map(|(at, kind, text)| {
            let (path, line) = flat.locate(at);
            Marker {
                kind,
                text,
                path: path.to_owned(),
                line,
                section: outline::section_at(&spans, at).map(str::to_owned),
                ..Marker::default()
            }
        })
        .collect();
    Read {
        sections,
        spans,
        floats,
        references,
        markers,
        prose,
        inline_math,
        flat,
    }
}
