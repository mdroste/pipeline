//! A LaTeX paper's structure: sections, floats, labels and words. The
//! `Document` defined here is what every format's reader fills.

use super::flat::{self, Flat};
use super::paths::{self, Index};
use super::tex::{self, regex};
use super::{
    BrokenReference, Context, Coverage, Extent, Folder, Marker, Numbering, Paper, Section,
    Statement,
};
use regex::Regex;
use std::collections::HashMap;
use std::sync::OnceLock;

/// What a paper is written in. Each format has its own reader, and all of
/// them fill a `Document`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(super) enum Format {
    #[default]
    Tex,
    /// Quarto or R Markdown; see `quarto.rs` and `markdown.rs`.
    Markdown,
    /// See `docx.rs` and `word.rs`.
    Word,
}

/// The code chunk of a Quarto or R Markdown paper that makes a float as the
/// paper is rendered.
#[derive(Debug, Clone)]
pub(super) struct Chunk {
    /// The file of the paper that holds the chunk, and the chunk's line.
    pub script: String,
    pub line: usize,
    pub statement: String,
    /// The figure file the last render left for it, when one is in the folder.
    pub output: Option<String>,
}

/// How a picture stored inside a Word paper relates to a file in the folder.
#[derive(Debug, Clone)]
pub(super) struct Stored {
    pub path: String,
    /// `same`, `older` or `named`; see `ExhibitFile::copy`.
    pub kind: &'static str,
    /// Which picture of the float, so files with one picture's bytes are
    /// known to be alternatives.
    pub picture: usize,
}

/// A figure or table in the flat text: a LaTeX environment, or what another
/// format's reader found.
#[derive(Default)]
pub(super) struct Float {
    pub kind: &'static str,
    pub label: Option<String>,
    pub caption: Option<String>,
    pub path: String,
    pub line: usize,
    /// Where it starts in the flat text.
    pub at: usize,
    /// The top-level section it sits in.
    pub section: Option<String>,
    /// The top-level section whose text refers to it, when one does.
    pub discussed: Option<String>,
    pub appendix: bool,
    /// Files the float shows: graphics, and tables read with `\input`.
    pub files: Vec<(String, bool)>,
    pub number: Option<String>,
    pub page: Option<String>,
    /// The chunk that makes it, for a float a Quarto or R Markdown paper
    /// computes instead of reading from a file.
    pub chunk: Option<Chunk>,
    /// For the files that are copies of pictures stored in a Word paper.
    pub copies: Vec<Stored>,
    /// The cells of a table typed into the paper itself.
    pub grid: Option<super::Grid>,
}

pub(super) struct Document {
    pub format: Format,
    pub paper: Paper,
    pub sections: Vec<Section>,
    pub floats: Vec<Float>,
    pub references: Vec<BrokenReference>,
    pub markers: Vec<Marker>,
    pub numbering: Numbering,
    pub slides: Vec<String>,
    pub bibliographies: Vec<String>,
    pub flat: Flat,
    /// Stretches of the body that are prose, in order.
    pub prose: Vec<(usize, usize)>,
    /// Each top-level section's extent in the flat text, with its id.
    pub spans: Vec<(usize, usize, String)>,
    /// Labels and their numbers and pages from LaTeX's last run.
    pub aux: AuxLabels,
    pub statements: Vec<Statement>,
}

impl Document {
    /// The top-level section holding `at`.
    pub(super) fn section_at(&self, at: usize) -> Option<&str> {
        self.spans
            .iter()
            .find(|(from, to, _)| (*from..*to).contains(&at))
            .map(|(_, _, id)| id.as_str())
    }

    /// Each top-level section as the file lines it was read from. A section
    /// that includes other files has one extent in each.
    /// Only the paper's own TeX files count: a generated table it includes
    /// is an exhibit, not text of the section.
    pub(super) fn extents(&self) -> Vec<Extent> {
        let mut extents: Vec<Extent> = Vec::new();
        for (from, to, id) in &self.spans {
            let mut lines: Vec<(&str, usize, usize)> = self
                .flat
                .lines(*from, *to)
                .into_iter()
                .filter(|(path, _, _)| self.paper.files.iter().any(|file| file == path))
                .collect();
            // A stretch split by an included file joins up again.
            lines.sort_by(|a, b| (a.0, a.1).cmp(&(b.0, b.1)));
            for (path, first, last) in lines {
                match extents.last_mut() {
                    Some(previous)
                        if previous.section == *id
                            && previous.path == path
                            && previous.to + 1 >= first =>
                    {
                        previous.to = previous.to.max(last);
                    }
                    _ => extents.push(Extent {
                        path: path.to_owned(),
                        from: first,
                        to: last,
                        section: id.clone(),
                    }),
                }
            }
        }
        extents
    }
}

const FLOATS: &[&str] = &[
    "figure",
    "table",
    "sidewaysfigure",
    "sidewaystable",
    "wrapfigure",
    "wraptable",
    "longtable",
];

/// Environments whose content is not prose. Floats are in this list too.
fn environment() -> &'static Regex {
    static PATTERN: OnceLock<Regex> = OnceLock::new();
    regex(
        &PATTERN,
        r"\\begin\{(equation|align|alignat|gather|multline|eqnarray|displaymath|math|flalign|tabular|tabularx|tabulary|tikzpicture|verbatim|lstlisting|minted|thebibliography|filecontents|comment|algorithm|algorithmic|figure|table|sidewaysfigure|sidewaystable|wrapfigure|wraptable|longtable)(\*?)\}",
    )
}

fn heading() -> &'static Regex {
    static PATTERN: OnceLock<Regex> = OnceLock::new();
    regex(
        &PATTERN,
        r"\\(chapter|section|subsection|appendix)\b(\*?)|\\begin\{appendi(?:x|ces)\}",
    )
}

pub(super) fn label() -> &'static Regex {
    static PATTERN: OnceLock<Regex> = OnceLock::new();
    regex(&PATTERN, r"\\label\s*\{([^{}]*)\}")
}

pub(super) fn reference() -> &'static Regex {
    static PATTERN: OnceLock<Regex> = OnceLock::new();
    regex(
        &PATTERN,
        r"\\(ref|eqref|autoref|Autoref|cref|Cref|pageref|nameref|vref|Vref|subref|fref|Fref|cpageref|labelcref|namecref)\*?\s*\{([^{}]*)\}|\\hyperref\s*\[([^\]{}]*)\]",
    )
}

fn document_class() -> &'static Regex {
    static PATTERN: OnceLock<Regex> = OnceLock::new();
    regex(
        &PATTERN,
        r"\\documentclass\s*(?:\[[^\]]*\])?\s*\{([^{}]*)\}",
    )
}

/// A document in the folder that could be compiled on its own.
pub(super) struct Candidate {
    pub path: String,
    pub class: String,
    size: u64,
}

impl Candidate {
    /// A document that is the paper, not a deck or a part of another.
    pub(super) fn is_paper(&self) -> bool {
        !matches!(self.class.as_str(), "beamer" | "standalone" | "subfiles")
    }
}

pub(super) fn candidates(folder: &Folder<'_>, coverage: &mut Coverage) -> Vec<Candidate> {
    let mut sources: Vec<_> = folder
        .files
        .iter()
        .filter(|file| matches!(paths::extension(&file.path).as_str(), "tex" | "ltx"))
        .filter(|file| coverage.candidate_fits(file))
        .collect();
    // Shallow files first: the main file is rarely deep in the tree.
    sources.sort_by_key(|file| (file.path.matches('/').count(), file.path.as_str()));
    if sources.len() > 400 {
        coverage.skip_candidate(
            &sources[400].path,
            "The manuscript search reached its file limit",
        );
        sources.truncate(400);
    }
    let mut found = Vec::new();
    for file in sources {
        let Some(text) = (folder.read)(&file.path) else {
            coverage.skip_candidate(&file.path, "Could not read the manuscript source as text");
            continue;
        };
        let text = tex::without_comments(&text);
        let Some(class) = document_class().captures(&text) else {
            continue;
        };
        if !text.contains("\\begin{document}") {
            continue;
        }
        found.push(Candidate {
            path: file.path.clone(),
            class: class[1].trim().to_ascii_lowercase(),
            size: file.size,
        });
    }
    found
}

/// The main file: the one a build names, else the likeliest standalone
/// document. Returns it with the other papers and the slide decks.
pub(super) fn choose(
    candidates: Vec<Candidate>,
    index: &Index<'_>,
    context: &Context,
) -> Option<(String, Vec<String>, Vec<String>)> {
    let slides: Vec<String> = candidates
        .iter()
        .filter(|candidate| candidate.class == "beamer")
        .map(|candidate| candidate.path.clone())
        .collect();
    let mut papers: Vec<&Candidate> = candidates
        .iter()
        .filter(|candidate| candidate.is_paper())
        .collect();
    let named = context
        .root
        .as_deref()
        .and_then(paths::normalize)
        .and_then(|root| index.exact(&root))
        .map(str::to_owned);
    let usual = |path: &str| {
        let name = paths::file_name(path).to_ascii_lowercase();
        [
            "main.tex",
            "paper.tex",
            "manuscript.tex",
            "draft.tex",
            "article.tex",
            "ms.tex",
        ]
        .iter()
        .position(|usual| *usual == name)
        .unwrap_or(usize::MAX)
    };
    papers.sort_by(|a, b| {
        usual(&a.path)
            .cmp(&usual(&b.path))
            .then(
                a.path
                    .matches('/')
                    .count()
                    .cmp(&b.path.matches('/').count()),
            )
            .then(b.size.cmp(&a.size))
            .then(a.path.cmp(&b.path))
    });
    let root = named
        .filter(|path| matches!(paths::extension(path).as_str(), "tex" | "ltx"))
        .or_else(|| papers.first().map(|paper| paper.path.clone()))?;
    let others = papers
        .iter()
        .map(|paper| paper.path.clone())
        .filter(|path| *path != root)
        .take(20)
        .collect();
    Some((root, others, slides))
}

/// Ranges of `text[from..to]` that are environments, in order and not nested:
/// an environment inside another one listed is part of the outer one.
fn environments(text: &str, from: usize, to: usize) -> Vec<(usize, usize, String)> {
    let mut ranges: Vec<(usize, usize, String)> = Vec::new();
    for begin in environment().captures_iter(&text[from..to]) {
        let start = from + begin.get(0).expect("match").start();
        if ranges.last().is_some_and(|last| start < last.1) {
            continue;
        }
        let name = format!("{}{}", &begin[1], &begin[2]);
        let open = format!("\\begin{{{name}}}");
        let close = format!("\\end{{{name}}}");
        let mut depth = 1;
        let mut at = from + begin.get(0).expect("match").end();
        let end = loop {
            let next_close = text[at..to].find(&close).map(|i| at + i);
            let next_open = text[at..to].find(&open).map(|i| at + i);
            match (next_open, next_close) {
                (Some(open_at), Some(close_at)) if open_at < close_at => {
                    depth += 1;
                    at = open_at + open.len();
                }
                (_, Some(close_at)) => {
                    depth -= 1;
                    at = close_at + close.len();
                    if depth == 0 {
                        break at;
                    }
                }
                // Unclosed: the float file is probably cut off. Take it all.
                (_, None) => break to,
            }
        };
        ranges.push((start, end, begin[1].to_owned()));
    }
    ranges
}

/// Mathematics outside the environments already found.
fn mathematics(
    text: &str,
    from: usize,
    to: usize,
    taken: &[(usize, usize, String)],
) -> Vec<(usize, usize)> {
    let bytes = text.as_bytes();
    let mut ranges = Vec::new();
    let mut taken = taken.iter().peekable();
    let mut at = from;
    while at < to {
        while taken.peek().is_some_and(|range| range.1 <= at) {
            taken.next();
        }
        if let Some(range) = taken.peek() {
            if range.0 <= at {
                at = range.1;
                continue;
            }
        }
        match bytes[at] {
            b'\\' => {
                let close = match bytes.get(at + 1) {
                    Some(b'[') => Some("\\]"),
                    Some(b'(') => Some("\\)"),
                    _ => None,
                };
                match close.and_then(|close| text[at + 2..to].find(close).map(|i| (close, i))) {
                    Some((close, i)) => {
                        let end = at + 2 + i + close.len();
                        ranges.push((at, end));
                        at = end;
                    }
                    None => at += 2,
                }
            }
            b'$' => {
                let double = bytes.get(at + 1) == Some(&b'$');
                let open = if double { 2 } else { 1 };
                // A dollar sign with no partner close by is a currency sign.
                let limit = (at + open + 4_000).min(to);
                let mut end = None;
                let mut i = at + open;
                while i < limit {
                    match bytes[i] {
                        b'\\' => i += 2,
                        b'$' if !double || bytes.get(i + 1) == Some(&b'$') => {
                            end = Some(i + open);
                            break;
                        }
                        b'\n' if !double && bytes.get(i + 1) == Some(&b'\n') => break,
                        _ => i += 1,
                    }
                }
                match end {
                    Some(end) => {
                        ranges.push((at, end));
                        at = end;
                    }
                    None => at += open,
                }
            }
            _ => at += 1,
        }
    }
    ranges
}

fn letter(n: usize) -> String {
    let n = n.max(1) - 1;
    char::from_u32('A' as u32 + (n % 26) as u32)
        .map(String::from)
        .unwrap_or_default()
}

/// Each label's number and page.
pub(super) type AuxLabels = HashMap<String, (String, String)>;

/// Labels and their numbers and pages, from LaTeX's last run, with the file
/// they were read from.
fn aux_labels(folder: &Folder<'_>, root: &str, context: &Context) -> Option<(String, AuxLabels)> {
    static NEW_LABEL: OnceLock<Regex> = OnceLock::new();
    static INPUT: OnceLock<Regex> = OnceLock::new();
    let new_label = regex(&NEW_LABEL, r"\\newlabel\{([^{}]+)\}\{");
    let input = regex(&INPUT, r"\\@input\{([^{}]+)\}");
    let root_folder = paths::folder(root);
    let stem = paths::file_name(root)
        .rsplit_once('.')
        .map_or(paths::file_name(root), |(stem, _)| stem);
    let mut folders: Vec<String> = vec![root_folder.to_owned()];
    folders.extend(context.aux_folders.iter().cloned());
    for usual in ["build", "out", "output", "_build", ".build", "aux"] {
        folders.extend(paths::join_folder(root_folder, usual));
        folders.push(usual.to_owned());
    }
    let (path, text) = folders.iter().find_map(|place| {
        let path = paths::join(place, &format!("{stem}.aux"))?;
        (folder.read)(&path).map(|text| (path, text))
    })?;
    let mut texts = vec![text];
    let aux_folder = paths::folder(&path).to_owned();
    for included in input.captures_iter(&texts[0].clone()).take(100) {
        // `\include` files write their own `.aux`, beside the main one or
        // beside the source.
        let beside = paths::join(&aux_folder, &included[1]);
        let from_root = paths::join(root_folder, &included[1]);
        if let Some(text) = [beside, from_root]
            .into_iter()
            .flatten()
            .find_map(|path| (folder.read)(&path))
        {
            texts.push(text);
        }
    }
    let mut labels = HashMap::new();
    for text in &texts {
        for found in new_label.captures_iter(text) {
            let name = &found[1];
            if name.ends_with("@cref") {
                continue;
            }
            let at = found.get(0).expect("match").end();
            let Some((number, next)) = tex::group(text, at, b'{', b'}') else {
                continue;
            };
            let page = tex::group(text, next, b'{', b'}').map_or("", |(page, _)| page);
            labels.insert(
                name.to_owned(),
                (
                    tex::plain(number, 20).replace(' ', ""),
                    tex::plain(page, 12),
                ),
            );
        }
    }
    Some((path, labels))
}

/// Read the TeX paper among `candidates`: the one `context` names, else the
/// likeliest.
pub(super) fn read(
    folder: &Folder<'_>,
    index: &Index<'_>,
    context: &Context,
    coverage: &mut Coverage,
    candidates: Vec<Candidate>,
) -> Option<Document> {
    let (root, others, slides) = choose(candidates, index, context)?;
    let flat = flat::flatten(folder, index, &root, coverage);
    coverage.tex_files = flat.files.len();
    let text = flat.text.as_str();
    let body = text
        .find("\\begin{document}")
        .map_or(0, |at| at + "\\begin{document}".len());
    let end = text[body..]
        .find("\\end{document}")
        .map_or(text.len(), |at| body + at);
    let aux = aux_labels(folder, &root, context);

    let taken = environments(text, body, end);
    let mut skip: Vec<(usize, usize)> = taken.iter().map(|range| (range.0, range.1)).collect();
    skip.extend(mathematics(text, body, end, &taken));
    skip.sort_unstable();
    let prose = tex::prose(text, body, end, &skip);

    let (sections, spans, numbered_within) = sections(&flat, body, end, &skip, &prose);
    let mut document = Document {
        format: Format::Tex,
        paper: front_matter(&flat, &root, others, body, end, &prose),
        sections,
        floats: Vec::new(),
        references: Vec::new(),
        markers: Vec::new(),
        numbering: Numbering {
            source: if aux.is_some() { "aux" } else { "order" }.into(),
            path: aux.as_ref().map(|(path, _)| path.clone()),
        },
        slides,
        bibliographies: bibliographies(&flat, index),
        flat,
        prose,
        spans,
        aux: aux
            .as_ref()
            .map(|(_, labels)| labels.clone())
            .unwrap_or_default(),
        statements: Vec::new(),
    };
    document.floats = floats(&document, folder, index, &taken, &root);
    // A table that code writes is read in place, but it is not the paper's
    // source.
    let generated: Vec<&str> = document
        .floats
        .iter()
        .flat_map(|float| float.files.iter().map(|(path, _)| path.as_str()))
        .collect();
    document
        .paper
        .files
        .retain(|path| !generated.contains(&path.as_str()));
    coverage.tex_files = document.paper.files.len();
    number_floats(
        &mut document,
        aux.as_ref().map(|(_, labels)| labels),
        numbered_within,
    );
    discussed(&mut document, &taken, body, end);
    // Last build output supplies numbering, but cannot establish that
    // a label is still defined in the current source.
    document.references = references(&document, body, end);
    if let Some((_, labels)) = &aux {
        if document
            .references
            .iter()
            .any(|r| labels.contains_key(&r.label))
        {
            coverage.notes.push("Some references appear in the last LaTeX build but have no visible label in the source. Check generated labels and rebuild the paper.".into());
        }
    }
    document.statements = super::theory::statements(&document, body, end);
    document.markers = document
        .flat
        .marks
        .iter()
        .take(500)
        .map(|mark| {
            let (path, line) = document.flat.locate(mark.at);
            Marker {
                kind: mark.kind.clone(),
                text: mark.text.clone(),
                path: path.to_owned(),
                line,
                section: document.section_at(mark.at).map(str::to_owned),
                ..Marker::default()
            }
        })
        .collect();
    Some(document)
}

fn front_matter(
    flat: &Flat,
    root: &str,
    others: Vec<String>,
    body: usize,
    end: usize,
    prose: &[(usize, usize)],
) -> Paper {
    static TITLE: OnceLock<Regex> = OnceLock::new();
    static AUTHOR: OnceLock<Regex> = OnceLock::new();
    let text = flat.text.as_str();
    let argument = |pattern: &Regex| -> Vec<&str> {
        pattern
            .find_iter(text)
            .filter_map(|found| {
                let mut at = found.end();
                while let Some((_, next)) = tex::bracketed(text, at) {
                    at = next;
                }
                tex::braced(text, at).map(|(inside, _)| inside)
            })
            .collect()
    };
    let title = argument(regex(&TITLE, r"\\title\b"))
        .last()
        .map(|title| tex::plain(title, 200))
        .filter(|title| !title.is_empty());
    let authors: Vec<String> = argument(regex(&AUTHOR, r"\\author\b"))
        .iter()
        .flat_map(|authors| authors.split("\\and"))
        // An author's lines after the first are an affiliation or address.
        .map(|author| tex::plain(author.split("\\\\").next().unwrap_or(""), 80))
        .filter(|author| !author.is_empty())
        .take(12)
        .collect();
    let summary = text[body..end].find("\\begin{abstract}").and_then(|at| {
        let from = body + at + "\\begin{abstract}".len();
        let to = from + text[from..end].find("\\end{abstract}")?;
        Some(tex::plain(&text[from..to], 700)).filter(|summary| !summary.is_empty())
    });
    let mut files = Vec::new();
    for file in &flat.files {
        if !files.contains(file) {
            files.push(file.clone());
        }
    }
    Paper {
        root: root.to_owned(),
        title,
        authors: (!authors.is_empty()).then(|| authors.join(", ")),
        summary,
        words: prose
            .iter()
            .map(|(from, to)| tex::words(&text[*from..*to]))
            .sum(),
        files,
        others,
        format: "tex".into(),
        ..Paper::default()
    }
}

/// Sections and subsections, each top-level section's extent, and where the
/// source starts numbering floats within sections, when it does.
#[allow(clippy::type_complexity)]
fn sections(
    flat: &Flat,
    body: usize,
    end: usize,
    skip: &[(usize, usize)],
    prose: &[(usize, usize)],
) -> (Vec<Section>, Vec<(usize, usize, String)>, Option<usize>) {
    let text = flat.text.as_str();
    let inside = |at: usize| skip.iter().any(|(from, to)| (*from..*to).contains(&at));
    let headings: Vec<_> = heading()
        .captures_iter(&text[body..end])
        .filter(|found| !inside(body + found.get(0).expect("match").start()))
        .collect();
    let chapters = headings
        .iter()
        .any(|found| found.get(1).is_some_and(|name| name.as_str() == "chapter"));
    let mut sections: Vec<Section> = Vec::new();
    // Where each listed section starts, and its level.
    let mut starts: Vec<(usize, u8)> = Vec::new();
    let (mut top, mut sub, mut appendix) = (0usize, 0usize, false);
    let mut parent: Option<String> = None;
    for found in &headings {
        let whole = found.get(0).expect("match");
        let name = found.get(1).map_or("appendix", |name| name.as_str());
        if name == "appendix" {
            if !appendix {
                appendix = true;
                top = 0;
            }
            continue;
        }
        let level = match (name, chapters) {
            ("chapter", _) | ("section", false) => 1,
            ("section", true) | ("subsection", false) => 2,
            _ => continue,
        };
        let starred = found.get(2).is_some_and(|star| !star.as_str().is_empty());
        let mut at = body + whole.end();
        while let Some((_, next)) = tex::bracketed(text, at) {
            at = next;
        }
        let Some((title, _)) = tex::braced(text, at) else {
            continue;
        };
        let number = if starred {
            String::new()
        } else if level == 1 {
            top += 1;
            sub = 0;
            if appendix {
                letter(top)
            } else {
                top.to_string()
            }
        } else {
            sub += 1;
            let top = if appendix {
                letter(top)
            } else {
                top.to_string()
            };
            format!("{top}.{sub}")
        };
        let start = body + whole.start();
        let (path, line) = flat.locate(start);
        let id = format!("s{}", sections.len() + 1);
        if level == 1 {
            parent = Some(id.clone());
        }
        sections.push(Section {
            id,
            number,
            title: tex::plain(title, 120),
            level,
            appendix,
            path: path.to_owned(),
            line,
            words: 0,
            parent: if level == 1 { None } else { parent.clone() },
        });
        starts.push((start, level));
    }
    let mut spans = Vec::new();
    for (i, (start, level)) in starts.iter().enumerate() {
        let to = starts[i + 1..]
            .iter()
            .find(|(_, next)| next <= level)
            .map_or(end, |(next, _)| *next);
        sections[i].words = prose
            .iter()
            .filter(|(from, _)| (*start..to).contains(from))
            .map(|(from, to)| tex::words(&text[*from..*to]))
            .sum();
        if *level == 1 {
            spans.push((*start, to, sections[i].id.clone()));
        }
    }
    // Often written after `\appendix`, where it holds for the appendix alone.
    let numbered_within = [
        "\\numberwithin{table}",
        "\\numberwithin{figure}",
        "\\counterwithin{table}",
        "\\counterwithin{figure}",
    ]
    .iter()
    .filter_map(|command| text.find(command))
    .min();
    (sections, spans, numbered_within)
}

fn bibliographies(flat: &Flat, index: &Index<'_>) -> Vec<String> {
    static PATTERN: OnceLock<Regex> = OnceLock::new();
    let pattern = regex(
        &PATTERN,
        r"\\(?:bibliography|addbibresource)\s*(?:\[[^\]]*\])?\s*\{([^{}]*)\}",
    );
    let mut found = Vec::new();
    for names in pattern.captures_iter(&flat.text) {
        for name in names[1].split(',') {
            if let Some((path, true)) =
                flat.resolve(index, name.trim(), flat.root_folder(), &[], &["bib"])
            {
                if !found.contains(&path) {
                    found.push(path);
                }
            }
        }
    }
    found
}

fn floats(
    document: &Document,
    folder: &Folder<'_>,
    index: &Index<'_>,
    taken: &[(usize, usize, String)],
    root: &str,
) -> Vec<Float> {
    static CAPTION: OnceLock<Regex> = OnceLock::new();
    static GRAPHICS: OnceLock<Regex> = OnceLock::new();
    let caption = regex(&CAPTION, r"\\caption\*?");
    let graphics = regex(&GRAPHICS, r"\\includegraphics\*?");
    let flat = &document.flat;
    let text = flat.text.as_str();
    let graphics_folders = graphics_folders(flat);
    let mut floats = Vec::new();
    for (start, end, name) in taken {
        if !FLOATS.contains(&name.as_str()) {
            continue;
        }
        let inside = &text[*start..*end];
        let kind = if name.contains("figure") {
            "figure"
        } else {
            "table"
        };
        let (path, line) = flat.locate(*start);
        let from = paths::folder(path).to_owned();
        let caption_text = caption.find(inside).and_then(|found| {
            let mut at = found.end();
            let short = tex::bracketed(inside, at).map(|(short, next)| {
                at = next;
                short
            });
            let long = tex::braced(inside, at).map(|(long, _)| long)?;
            let text = tex::plain(
                short
                    .filter(|short| !short.trim().is_empty())
                    .unwrap_or(long),
                160,
            );
            Some(text).filter(|text| !text.is_empty())
        });
        let mut files: Vec<(String, bool)> = Vec::new();
        fn add(files: &mut Vec<(String, bool)>, file: (String, bool)) {
            if !files.iter().any(|known| known.0 == file.0) {
                files.push(file);
            }
        }
        for found in graphics.find_iter(inside) {
            let mut at = found.end();
            while let Some((_, next)) = tex::bracketed(inside, at) {
                at = next;
            }
            let Some((target, _)) = tex::braced(inside, at) else {
                continue;
            };
            if let Some(file) = flat.resolve(
                index,
                target,
                &from,
                &graphics_folders,
                &["pdf", "png", "jpg", "jpeg", "eps"],
            ) {
                add(&mut files, file);
            }
        }
        for include in &flat.includes {
            if (*start..*end).contains(&include.at) {
                add(&mut files, (include.path.clone(), include.exists));
            }
        }
        // A table written whole by code: the file holds the float and nothing
        // else, so the file itself is the exhibit.
        if files.is_empty() && path != root {
            let rest = (folder.read)(path).map_or(usize::MAX, |file| {
                let visible = |text: &str| text.chars().filter(|c| !c.is_whitespace()).count();
                visible(&tex::without_comments(&file)).saturating_sub(visible(inside))
            });
            if rest < 200 {
                add(&mut files, (path.to_owned(), true));
            }
        }
        floats.push(Float {
            kind,
            label: label()
                .captures(inside)
                .map(|found| found[1].trim().to_owned()),
            caption: caption_text,
            path: path.to_owned(),
            line,
            at: *start,
            section: document.section_at(*start).map(str::to_owned),
            discussed: None,
            appendix: document
                .section_at(*start)
                .and_then(|id| document.sections.iter().find(|section| section.id == id))
                .is_some_and(|section| section.appendix),
            files,
            number: None,
            page: None,
            ..Float::default()
        });
    }
    floats
}

/// The folders `\graphicspath` adds, relative to the main file.
pub(super) fn graphics_folders(flat: &Flat) -> Vec<String> {
    static GRAPHICS_PATH: OnceLock<Regex> = OnceLock::new();
    let text = flat.text.as_str();
    regex(&GRAPHICS_PATH, r"\\graphicspath\s*\{")
        .find(text)
        .and_then(|found| tex::group(text, found.end() - 1, b'{', b'}'))
        .map(|(inside, _)| {
            let mut folders = Vec::new();
            let mut at = 0;
            while let Some((folder, next)) = tex::braced(inside, at) {
                if let Some(folder) = flat.written_out(folder) {
                    folders.push(folder.trim_end_matches('/').to_owned());
                }
                at = next;
            }
            folders
        })
        .unwrap_or_default()
}

/// Number each float from LaTeX's last run, or by counting when there is none.
/// `numbered_within` is where the source starts numbering within sections.
fn number_floats(document: &mut Document, aux: Option<&AuxLabels>, numbered_within: Option<usize>) {
    if let Some(labels) = aux {
        for float in &mut document.floats {
            if let Some((number, page)) = float.label.as_ref().and_then(|label| labels.get(label)) {
                float.number = Some(number.clone()).filter(|number| !number.is_empty());
                float.page = Some(page.clone()).filter(|page| !page.is_empty());
            }
        }
        return;
    }
    // Appendix exhibits are usually A1, A2, ...: a paper that resets the
    // counter there says so in its source.
    let text = document.flat.text.as_str();
    let lettered = numbered_within.is_some()
        || [
            "\\thetable",
            "\\thefigure",
            "\\setcounter{table}{0}",
            "\\setcounter{figure}{0}",
        ]
        .iter()
        .any(|command| text.contains(command));
    let mut counts: HashMap<(&'static str, String), usize> = HashMap::new();
    let sections = &document.sections;
    for float in &mut document.floats {
        let section = float
            .section
            .as_ref()
            .and_then(|id| sections.iter().find(|section| &section.id == id));
        let prefix = match section {
            Some(section) if float.appendix && lettered => {
                section.number.chars().take(1).collect::<String>()
            }
            // An unnumbered section has no number to lead with.
            Some(section)
                if numbered_within.is_some_and(|from| float.at >= from)
                    && !section.number.is_empty() =>
            {
                format!("{}.", section.number)
            }
            _ => String::new(),
        };
        let count = counts.entry((float.kind, prefix.clone())).or_insert(0);
        *count += 1;
        float.number = Some(format!("{prefix}{count}"));
    }
}

/// Say which section discusses each float. A float belongs with the text that
/// refers to it: one kept in a "Figures and Tables" section at the end is
/// discussed somewhere else. The section it sits in wins when that section's
/// own text refers to it. Otherwise the section that refers to it most does,
/// the earliest on a tie. A float no text refers to is left without one.
fn discussed(document: &mut Document, taken: &[(usize, usize, String)], body: usize, end: usize) {
    static ARGUMENT: OnceLock<Regex> = OnceLock::new();
    static TYPED: OnceLock<Regex> = OnceLock::new();
    // Any command's argument counts, so `\ref`, `\Cref{a,b}` and a paper's own
    // `\figref` are all read alike.
    let argument = regex(&ARGUMENT, r"\{([^{}]*)\}|\\hyperref\s*\[([^\]{}]*)\]");
    // `Table 3` or `Fig.~A1` typed out, for a float no reference names.
    let typed = regex(
        &TYPED,
        r"\b(Table|Figure|Fig)s?\.?(?:~|\s|\\,|\\ )+([A-Z]{0,2}\.?\d+(?:\.\d+)?)",
    );
    let text = document.flat.text.as_str();
    // In the order of `document.floats`, and never nested.
    let ranges: Vec<(usize, usize)> = taken
        .iter()
        .filter(|(_, _, name)| FLOATS.contains(&name.as_str()))
        .map(|(from, to, _)| (*from, *to))
        .collect();
    debug_assert_eq!(ranges.len(), document.floats.len());
    // A float's own caption and notes are not the paper's text.
    let in_float = |at: usize| {
        let next = ranges.partition_point(|(_, to)| *to <= at);
        ranges.get(next).is_some_and(|(from, _)| *from <= at)
    };
    // A float with subfigures has a label for each.
    let mut owner: HashMap<&str, usize> = HashMap::new();
    for (float, (from, to)) in ranges.iter().enumerate() {
        for found in label().captures_iter(&text[*from..*to]) {
            owner
                .entry(found.get(1).expect("group").as_str().trim())
                .or_insert(float);
        }
    }
    // How often each section's text refers to each float.
    let mut referred: Vec<HashMap<&str, usize>> = vec![HashMap::new(); ranges.len()];
    let mut named: Vec<HashMap<&str, usize>> = vec![HashMap::new(); ranges.len()];
    for found in argument.captures_iter(&text[body..end]) {
        let names = found.get(1).or(found.get(2)).expect("group");
        let at = body + names.start();
        for name in names.as_str().split(',') {
            let Some(float) = owner.get(name.trim()) else {
                continue;
            };
            if in_float(at) {
                break;
            }
            if let Some(section) = document.section_at(at) {
                *referred[*float].entry(section).or_insert(0) += 1;
            }
        }
    }
    for found in typed.captures_iter(&text[body..end]) {
        let at = body + found.get(0).expect("match").start();
        let kind = if &found[1] == "Table" {
            "table"
        } else {
            "figure"
        };
        let float = document
            .floats
            .iter()
            .position(|float| float.kind == kind && float.number.as_deref() == Some(&found[2]));
        if let (Some(float), false, Some(section)) = (float, in_float(at), document.section_at(at))
        {
            *named[float].entry(section).or_insert(0) += 1;
        }
    }
    let chosen: Vec<Option<String>> = document
        .floats
        .iter()
        .enumerate()
        .map(|(float, placed)| {
            let counts = if referred[float].is_empty() {
                &named[float]
            } else {
                &referred[float]
            };
            let own = placed.section.as_deref();
            if own.is_some_and(|own| counts.contains_key(own)) {
                return own.map(str::to_owned);
            }
            // `max_by_key` keeps the last of equals, so the earliest section
            // is offered last.
            document
                .spans
                .iter()
                .rev()
                .map(|(_, _, id)| id.as_str())
                .max_by_key(|id| counts.get(id).copied().unwrap_or(0))
                .filter(|id| counts.contains_key(id))
                .map(str::to_owned)
        })
        .collect();
    for (float, section) in document.floats.iter_mut().zip(chosen) {
        float.discussed = section;
    }
}

/// References to labels that no file in the paper defines.
fn references(document: &Document, body: usize, end: usize) -> Vec<BrokenReference> {
    let flat = &document.flat;
    let text = flat.text.as_str();
    // Labels in a file this reading could not open would all look undefined,
    // and another document's labels are not in this one's source.
    if flat.unresolved > 0 || text.contains("\\externaldocument") {
        return Vec::new();
    }
    let labels: HashMap<&str, usize> = label()
        .captures_iter(text)
        .map(|found| {
            let name = found.get(1).expect("group");
            (name.as_str().trim(), name.start())
        })
        .collect();
    let mut broken: Vec<BrokenReference> = Vec::new();
    for found in reference().captures_iter(&text[body..end]) {
        let names = found.get(2).or(found.get(3)).expect("group");
        for name in names.as_str().split(',').map(str::trim) {
            if name.is_empty()
                || name.contains(['\\', '#'])
                || labels.contains_key(name)
                || broken.iter().any(|known| known.label == name)
            {
                continue;
            }
            let at = body + names.start();
            let (path, line) = flat.locate(at);
            let closest = labels
                .keys()
                .map(|label| {
                    let contained = label.contains(name) || name.contains(label);
                    let far = if contained {
                        label
                            .len()
                            .abs_diff(name.len())
                            .min(paths::distance(label, name, 3))
                    } else {
                        paths::distance(label, name, 3)
                    };
                    (far, contained, *label)
                })
                .filter(|(far, contained, _)| *far <= 3 || (*contained && *far <= 8))
                .min();
            let closest_place = closest.map(|(_, _, label)| flat.locate(labels[label]));
            broken.push(BrokenReference {
                label: name.to_owned(),
                path: path.to_owned(),
                line,
                snippet: tex::clip(tex::line_at(text, at), 200),
                closest: closest.map(|(_, _, label)| label.to_owned()),
                closest_path: closest_place.map(|(path, _)| path.to_owned()),
                closest_line: closest_place.map(|(_, line)| line),
            });
            if broken.len() >= 100 {
                return broken;
            }
        }
    }
    broken
}
