//! A paper written in Quarto or R Markdown: which file it is, the one text
//! its includes, child documents and book chapters make, and what a render
//! left behind. `markdown.rs` reads that text for sections, tables, figures
//! and references.
//!
//! Nothing is rendered and no chunk is run. The header is read for a few
//! keys only; see `yaml.rs`.

use super::chunks;
use super::code;
use super::flat::Flat;
use super::markdown;
use super::paper::{Document, Format};
use super::paths::{self, Index};
use super::tex::{self, regex};
use super::yaml::{self, Entry};
use super::{Coverage, Folder, Numbering, Paper, Skipped, SourceFile, MAX_SOURCE_BYTES};
use regex::Regex;
use std::sync::OnceLock;

/// The most files one paper is followed through, and the most candidate
/// documents opened to choose among.
const MAX_FILES: usize = 200;
const MAX_CANDIDATES: usize = 200;

pub(super) fn is_source(path: &str) -> bool {
    matches!(paths::extension(path).as_str(), "qmd" | "rmd")
}

/// Text a Quarto document may include in place: Markdown, or nothing after
/// the dot.
fn inlined(path: &str) -> bool {
    matches!(
        paths::extension(path).as_str(),
        "qmd" | "rmd" | "md" | "markdown" | ""
    )
}

/// Names a paper's main file usually has, likeliest first.
pub(super) const USUAL: &[&str] = &["paper", "manuscript", "main", "draft", "article", "ms"];

/// Where `stem` stands among the usual names; `usize::MAX` when it is none.
pub(super) fn usual(path: &str) -> usize {
    let stem = stem(path).to_ascii_lowercase();
    USUAL
        .iter()
        .position(|usual| *usual == stem)
        .unwrap_or(usize::MAX)
}

pub(super) fn stem(path: &str) -> &str {
    let name = paths::file_name(path);
    name.rsplit_once('.').map_or(name, |(stem, _)| stem)
}

/// The header between the `---` lines at the top of `text`, and the text
/// with the header blanked so that every later line keeps its number.
fn split_header(text: &str) -> (String, String) {
    let body = text.strip_prefix('\u{feff}').unwrap_or(text);
    let skipped = text.len() - body.len();
    let mut lines = body.split_inclusive('\n');
    if lines.next().map(str::trim_end) != Some("---") {
        return (String::new(), text.to_owned());
    }
    let mut end = skipped + body.find('\n').map_or(body.len(), |at| at + 1);
    let start = end;
    for line in lines {
        end += line.len();
        if matches!(line.trim_end(), "---" | "...") {
            let header = text[start..end - line.len()].to_owned();
            let mut blanked: Vec<u8> = text.as_bytes()[..end]
                .iter()
                .map(|byte| {
                    if matches!(byte, b'\n' | b'\r') {
                        *byte
                    } else {
                        b' '
                    }
                })
                .collect();
            blanked.extend_from_slice(&text.as_bytes()[end..]);
            // Only whole lines were blanked, each byte to a space.
            return (
                header,
                String::from_utf8(blanked).unwrap_or_else(|_| text.to_owned()),
            );
        }
    }
    (String::new(), text.to_owned())
}

/// A Quarto project file above the paper, and what it says of the paper.
#[derive(Default)]
struct Project {
    /// The folder `_quarto.yml` is in, `""` at the top level.
    folder: String,
    entries: Vec<Entry>,
    /// A book's chapters and appendices, in order, as project files.
    chapters: Vec<String>,
    appendices: Vec<String>,
}

fn project_at(folder: &Folder<'_>, index: &Index<'_>, place: &str) -> Option<Project> {
    let path = ["_quarto.yml", "_quarto.yaml"]
        .iter()
        .find_map(|name| index.exact(&paths::join(place, name)?))?;
    let entries = yaml::read(&(folder.read)(path)?);
    let files = |key: &str| -> Vec<String> {
        yaml::list(&entries, &["book", key], &["part", "file"])
            .iter()
            .filter(|item| is_source(item) || paths::extension(item) == "md")
            .filter_map(|item| paths::join(place, item))
            .filter_map(|item| index.exact(&item).map(str::to_owned))
            .collect()
    };
    Some(Project {
        folder: place.to_owned(),
        chapters: files("chapters"),
        appendices: files("appendices"),
        entries,
    })
}

/// The project a file belongs to: the nearest `_quarto.yml` at or above it.
fn project_of(folder: &Folder<'_>, index: &Index<'_>, path: &str) -> Option<Project> {
    let mut place = paths::folder(path);
    loop {
        if let Some(project) = project_at(folder, index, place) {
            return Some(project);
        }
        if place.is_empty() {
            return None;
        }
        place = paths::folder(place);
    }
}

/// A document in the folder that could be the paper.
pub(super) struct Candidate {
    pub path: String,
    /// Its header or its project says it is written to be a paper.
    pub paperlike: bool,
    size: u64,
}

fn slides(header: &[Entry]) -> bool {
    const DECKS: &[&str] = &[
        "revealjs",
        "beamer",
        "pptx",
        "slidy",
        "ioslides",
        "xaringan",
        "powerpoint",
        "html_notebook",
        "github_document",
    ];
    ["format", "output"].iter().any(|key| {
        yaml::words(header, &[key])
            .iter()
            .any(|word| DECKS.iter().any(|deck| word.contains(deck)))
    })
}

/// Every Quarto or R Markdown document that could be the paper, likeliest
/// first. Slide decks, notebooks, partial files and a book's later chapters
/// are left out.
pub(super) fn candidates(
    folder: &Folder<'_>,
    index: &Index<'_>,
    coverage: &mut Coverage,
) -> Vec<Candidate> {
    let mut sources: Vec<&SourceFile> = folder
        .files
        .iter()
        .filter(|file| is_source(&file.path))
        .filter(|file| {
            let name = paths::file_name(&file.path).to_ascii_lowercase();
            !name.starts_with('_') && !name.starts_with("readme.") && !code::vendored(&file.path)
        })
        .filter(|file| coverage.candidate_fits(file))
        .collect();
    sources.sort_by_key(|file| (file.path.matches('/').count(), file.path.as_str()));
    if sources.len() > MAX_CANDIDATES {
        coverage.skip_candidate(
            &sources[MAX_CANDIDATES].path,
            "The manuscript search reached its file limit",
        );
        sources.truncate(MAX_CANDIDATES);
    }
    let mut found = Vec::new();
    for file in sources {
        let Some(text) = (folder.read)(&file.path) else {
            coverage.skip_candidate(&file.path, "Could not read the manuscript source as text");
            continue;
        };
        let header = yaml::read(&split_header(&text).0);
        if slides(&header) {
            continue;
        }
        let project = project_of(folder, index, &file.path);
        let chapter = |files: &[String]| files.iter().position(|chapter| *chapter == file.path);
        let in_book = project.as_ref().and_then(|project| {
            chapter(&project.chapters).or(chapter(&project.appendices).map(|place| place + 1))
        });
        // A book is one paper, and its first chapter stands for it.
        if in_book.is_some_and(|place| place > 0) {
            continue;
        }
        let article = project.as_ref().is_some_and(|project| {
            yaml::text(&project.entries, &["manuscript", "article"])
                .and_then(|article| paths::join(&project.folder, &article))
                .is_some_and(|article| article.eq_ignore_ascii_case(&file.path))
        });
        let says = ["abstract", "bibliography", "keywords"]
            .iter()
            .any(|key| yaml::find(&header, &[key]).is_some());
        found.push(Candidate {
            paperlike: usual(&file.path) != usize::MAX || says || article || in_book == Some(0),
            path: file.path.clone(),
            size: file.size,
        });
    }
    found.sort_by(|a, b| {
        usual(&a.path)
            .cmp(&usual(&b.path))
            .then(b.paperlike.cmp(&a.paperlike))
            .then(
                a.path
                    .matches('/')
                    .count()
                    .cmp(&b.path.matches('/').count()),
            )
            .then(b.size.cmp(&a.size))
            .then(a.path.cmp(&b.path))
    });
    found
}

fn shortcode() -> &'static Regex {
    static PATTERN: OnceLock<Regex> = OnceLock::new();
    regex(
        &PATTERN,
        r#"^\{\{<\s*include\s+["']?([^"'\s>]+)["']?\s*>\}\}$"#,
    )
}

struct Reader<'a> {
    folder: &'a Folder<'a>,
    index: &'a Index<'a>,
    coverage: &'a mut Coverage,
    flat: Flat,
    /// Files being read now, outermost first, so a file cannot include itself.
    stack: Vec<String>,
    read: usize,
    /// The main file's header.
    header: Option<String>,
    /// Where a leading `/` points: the project's folder.
    top: String,
}

impl Reader<'_> {
    fn skip(&mut self, path: &str, reason: &str) {
        if self.coverage.skipped.len() < 50 {
            self.coverage.skipped.push(Skipped {
                path: path.to_owned(),
                reason: reason.to_owned(),
            });
        }
    }

    /// Read the file `target` names from `from`, in place.
    fn include(&mut self, target: &str, from: &str) {
        let wanted = match target.strip_prefix('/') {
            Some(rest) => paths::join(&self.top, rest),
            None => paths::join(from, target),
        };
        match wanted.as_deref().and_then(|path| self.index.exact(path)) {
            Some(found) => {
                let found = found.to_owned();
                self.expand(&found);
                if !self.flat.text.ends_with('\n') {
                    self.flat.text.push('\n');
                }
            }
            None => {
                self.flat.unresolved += 1;
                self.skip(
                    wanted.as_deref().unwrap_or(target),
                    "Included, but not in the folder",
                );
            }
        }
    }

    fn expand(&mut self, path: &str) {
        if self.stack.len() >= 10 || self.stack.iter().any(|open| open == path) {
            return;
        }
        if self.read >= MAX_FILES {
            self.coverage.complete = false;
            return;
        }
        if self
            .index
            .size(path)
            .is_some_and(|size| size > MAX_SOURCE_BYTES)
        {
            self.skip(path, "Larger than 2 MB");
            return;
        }
        let Some(raw) = (self.folder.read)(path) else {
            self.skip(path, "Could not be read as text");
            return;
        };
        self.read += 1;
        let (header, text) = split_header(&raw);
        self.header.get_or_insert(header);
        self.stack.push(path.to_owned());
        let from = paths::folder(path).to_owned();
        let mut pending = String::new();
        let (mut line, mut pending_line) = (1usize, 1usize);
        let mut fence: Option<(u8, usize)> = None;
        let mut children: Vec<String> = Vec::new();
        for piece in text.split_inclusive('\n') {
            line += 1;
            if let Some((marker, length)) = fence {
                if chunks::closes(piece, marker, length) {
                    fence = None;
                    pending.push_str(piece);
                    if !children.is_empty() {
                        self.flat.append(path, pending_line, &pending);
                        pending.clear();
                        pending_line = line;
                        for child in std::mem::take(&mut children) {
                            self.include(&child, &from);
                        }
                    }
                    continue;
                }
                let mut options = chunks::Options::default();
                if options.line(piece) {
                    children.extend(options.children);
                }
                pending.push_str(piece);
                continue;
            }
            if let Some((marker, length, info)) = chunks::opens(piece) {
                fence = Some((marker, length));
                children = chunks::header(info).map_or(Vec::new(), |options| options.children);
                pending.push_str(piece);
                continue;
            }
            let target = shortcode()
                .captures(piece.trim())
                .map(|found| found[1].to_owned())
                .filter(|target| inlined(target));
            match target {
                Some(target) => {
                    self.flat.append(path, pending_line, &pending);
                    pending.clear();
                    pending_line = line;
                    self.include(&target, &from);
                }
                None => pending.push_str(piece),
            }
        }
        self.flat.append(path, pending_line, &pending);
        self.stack.pop();
    }
}

/// The paper's rendered output among the listed files: beside the main file
/// or in a folder Quarto and R Markdown write to.
fn rendered(
    folder: &Folder<'_>,
    index: &Index<'_>,
    root: &str,
    header: &[Entry],
    project: Option<&Project>,
) -> Option<String> {
    let beside = paths::folder(root);
    let top = project.map_or(beside, |project| project.folder.as_str());
    let mut places: Vec<String> = vec![beside.to_owned()];
    let named =
        project.and_then(|project| yaml::text(&project.entries, &["project", "output-dir"]));
    for place in
        named
            .iter()
            .map(String::as_str)
            .chain(["_output", "_book", "_site", "docs", "_manuscript"])
    {
        let Some(place) = paths::join_folder(top, place) else {
            continue;
        };
        // A project's output keeps each document's folder under its own.
        let inside = beside.strip_prefix(top).unwrap_or("").trim_matches('/');
        places.extend(paths::join_folder(&place, inside).filter(|_| !inside.is_empty()));
        places.push(place);
    }
    // The formats the header names come first, then the usual ones.
    let mut extensions: Vec<&str> = Vec::new();
    let mut said = yaml::words(header, &["format"]);
    said.extend(yaml::words(header, &["output"]));
    said.extend(project.map_or(Vec::new(), |project| {
        yaml::words(&project.entries, &["format"])
    }));
    for word in &said {
        for (name, extension) in [
            ("pdf", "pdf"),
            ("typst", "pdf"),
            ("latex", "pdf"),
            ("docx", "docx"),
            ("word", "docx"),
            ("html", "html"),
        ] {
            if word.contains(name) && !extensions.contains(&extension) {
                extensions.push(extension);
            }
        }
    }
    for extension in ["pdf", "html", "docx"] {
        if !extensions.contains(&extension) {
            extensions.push(extension);
        }
    }
    let stem = stem(root);
    for extension in &extensions {
        for place in &places {
            let named = paths::join(place, &format!("{stem}.{extension}"));
            if let Some(found) = named.and_then(|path| index.exact(&path)) {
                return Some(found.to_owned());
            }
        }
    }
    // A book is written under its title, which this reading does not have.
    let book = project.filter(|project| !project.chapters.is_empty())?;
    let out = paths::join_folder(&book.folder, named.as_deref().unwrap_or("_book"))?;
    let mut written: Vec<&str> = folder
        .files
        .iter()
        .map(|file| file.path.as_str())
        .filter(|path| paths::folder(path).eq_ignore_ascii_case(&out))
        .filter(|path| {
            matches!(paths::extension(path).as_str(), "pdf" | "docx")
                || paths::file_name(path).eq_ignore_ascii_case("index.html")
        })
        .collect();
    written.sort_by_key(|path| (paths::extension(path) != "pdf", *path));
    written.first().map(|path| (*path).to_owned())
}

/// Read the paper whose main file is `root`.
pub(super) fn read(
    folder: &Folder<'_>,
    index: &Index<'_>,
    root: &str,
    others: Vec<String>,
    coverage: &mut Coverage,
) -> Option<Document> {
    let project = project_of(folder, index, root);
    // A book's chapters make one paper when the main file is one of them.
    let book = project.as_ref().filter(|project| {
        project
            .chapters
            .iter()
            .chain(&project.appendices)
            .any(|chapter| chapter == root)
    });
    let mut reader = Reader {
        folder,
        index,
        coverage,
        flat: Flat::assembled(root),
        stack: Vec::new(),
        read: 0,
        header: None,
        top: project
            .as_ref()
            .map_or(paths::folder(root), |project| project.folder.as_str())
            .to_owned(),
    };
    let mut appendix_from = None;
    match book {
        Some(book) => {
            reader.expand(root);
            for chapter in book.chapters.iter().filter(|chapter| *chapter != root) {
                reader.flat.text.push('\n');
                reader.expand(chapter);
            }
            for chapter in book.appendices.iter().filter(|chapter| *chapter != root) {
                reader.flat.text.push('\n');
                appendix_from.get_or_insert(reader.flat.text.len());
                reader.expand(chapter);
            }
        }
        None => reader.expand(root),
    }
    let Reader {
        flat,
        header,
        coverage,
        ..
    } = reader;
    if flat.files.is_empty() {
        return None;
    }
    let header = yaml::read(&header.unwrap_or_default());
    let quarto = paths::extension(root) == "qmd";
    let setting = |keys: &[&str]| {
        keys.iter().any(|key| {
            yaml::truthy(&header, &[key])
                || ["format", "output"].iter().any(|format| {
                    yaml::find(&header, &[format]).is_some_and(|(_, under)| {
                        under.iter().any(|entry| {
                            entry.key == *key
                                && matches!(
                                    entry.value.to_ascii_lowercase().as_str(),
                                    "true" | "yes"
                                )
                        })
                    })
                })
                || project
                    .as_ref()
                    .is_some_and(|project| yaml::truthy(&project.entries, &[key]))
        })
    };
    let read = markdown::read(
        flat,
        folder,
        index,
        markdown::Settings {
            top: project
                .as_ref()
                .map_or(paths::folder(root), |project| project.folder.as_str()),
            quarto,
            numbered: book.is_some() || setting(&["number-sections", "number_sections"]),
            by_chapter: book.is_some(),
            appendix_from,
            stem: stem(root),
        },
    );
    let text = |key: &str| {
        yaml::text(&header, &[key])
            .or_else(|| {
                // A book's title is in its project file.
                book.and_then(|book| yaml::text(&book.entries, &["book", key]))
            })
            .map(|text| markdown::plain(&text, 200))
            .filter(|text| !text.is_empty())
    };
    let mut authors = yaml::list(&header, &["author"], &["name"]);
    authors.extend(yaml::list(&header, &["authors"], &["name"]));
    if let (true, Some(book)) = (authors.is_empty(), book) {
        authors = yaml::list(&book.entries, &["book", "author"], &["name"]);
    }
    let authors: Vec<String> = authors
        .iter()
        .map(|author| markdown::plain(author, 80))
        .filter(|author| !author.is_empty())
        .take(12)
        .collect();
    let root_folder = paths::folder(root);
    let mut bibliographies = Vec::new();
    for name in yaml::list(&header, &["bibliography"], &[]) {
        let found = paths::join(root_folder, &name).and_then(|path| index.exact(&path));
        if let Some(found) =
            found.filter(|found| !bibliographies.iter().any(|known| known == found))
        {
            bibliographies.push(found.to_owned());
        }
    }
    let words = read
        .prose
        .iter()
        .map(|(from, to)| tex::words(&read.flat.text[*from..*to]))
        .sum();
    coverage.tex_files = read.flat.files.len();
    Some(Document {
        paper: Paper {
            root: root.to_owned(),
            title: text("title"),
            authors: (!authors.is_empty()).then(|| authors.join(", ")),
            summary: yaml::text(&header, &["abstract"])
                .map(|text| markdown::plain(&text, 700))
                .filter(|text| !text.is_empty()),
            words,
            files: read.flat.files.clone(),
            others,
            format: if quarto { "quarto" } else { "rmarkdown" }.into(),
            rendered: rendered(folder, index, root, &header, project.as_ref()),
            saved: None,
        },
        sections: read.sections,
        floats: read.floats,
        references: read.references,
        markers: read.markers,
        numbering: Numbering {
            source: "order".into(),
            path: None,
        },
        slides: Vec::new(),
        bibliographies,
        flat: read.flat,
        prose: read.prose,
        inline_math: read.inline_math,
        spans: read.spans,
        aux: Default::default(),
        statements: Vec::new(),
        format: Format::Markdown,
    })
}
