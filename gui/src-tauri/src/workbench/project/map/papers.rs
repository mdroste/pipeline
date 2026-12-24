//! Which document in the folder is the paper, among the formats the map
//! reads, and the reader that reads it.
//!
//! The order: the main file the project's settings or a build configuration
//! name; then a TeX paper; then a Quarto or R Markdown document written to be
//! a paper; then a Word document; then any other Quarto or R Markdown
//! document. The documents not chosen are listed as others.

use super::paper::{self, Document};
use super::paths::{self, Index};
use super::{quarto, word};
use super::{Bytes, Context, Coverage, Folder};

/// The most other documents listed beside the paper.
const MAX_OTHERS: usize = 20;

/// Words in a file name that say the document is not the paper itself.
const NOT_PAPERS: &[&str] = &[
    "response",
    "responses",
    "reply",
    "rebuttal",
    "letter",
    "referee",
    "referees",
    "review",
    "slides",
    "poster",
    "cv",
    "budget",
    "notes",
    "comments",
];

/// Words that name what goes with a paper, unless the name says it is both.
const APPENDICES: &[&str] = &[
    "appendix",
    "appendices",
    "supplement",
    "supplemental",
    "supplementary",
];

/// Words that end the name of a version set aside, as in `minwage copy.tex`.
const COPIES: &[&str] = &["old", "copy", "backup", "bak"];

/// Whether a file's name says it is something other than the paper as it is.
pub(super) fn says_other(path: &str) -> bool {
    let name = paths::file_name(path).to_ascii_lowercase();
    let stem = name
        .rsplit_once('.')
        .map_or(name.as_str(), |(stem, _)| stem);
    let words: Vec<&str> = stem
        .split(|c: char| !c.is_ascii_alphabetic())
        .filter(|word| !word.is_empty())
        .collect();
    let any = |known: &[&str]| words.iter().any(|word| known.contains(word));
    any(NOT_PAPERS)
        || (any(APPENDICES) && !any(&["with", "and"]))
        || words.last().is_some_and(|word| COPIES.contains(word))
}

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Tex,
    Markdown,
    Word,
}

fn kind(path: &str) -> Option<Kind> {
    match paths::extension(path).as_str() {
        "tex" | "ltx" => Some(Kind::Tex),
        "qmd" | "rmd" => Some(Kind::Markdown),
        "docx" => Some(Kind::Word),
        _ => None,
    }
}

pub(crate) fn supported_paper_root(path: &str) -> bool {
    kind(path).is_some()
}

/// The TeX documents in the folder that could be the paper, likeliest first.
/// `named` is the main file a build names.
pub(in crate::workbench::project) fn tex_papers(
    folder: &Folder<'_>,
    named: Option<&str>,
) -> Vec<String> {
    let context = Context {
        root: named.map(str::to_owned),
        ..Context::default()
    };
    let found = paper::candidates(folder, &mut Coverage::default());
    paper::choose(found, &Index::new(folder.files), &context)
        .map(|(main, others, _)| std::iter::once(main).chain(others).collect())
        .unwrap_or_default()
}

/// The TeX files `root` is made of, itself first.
pub(in crate::workbench::project) fn tex_sources(folder: &Folder<'_>, root: &str) -> Vec<String> {
    let index = Index::new(folder.files);
    super::flat::flatten(folder, &index, root, &mut Coverage::default()).files
}

/// The paper `read` would take from these files, without reading it. A project
/// with several folders asks this of its main one first.
pub(super) fn likeliest(folder: &Folder<'_>, context: &Context) -> Option<String> {
    let index = Index::new(folder.files);
    let mut unused = Coverage::default();
    let tex = paper::candidates(folder, &mut unused);
    if let Some((root, ..)) = paper::choose(tex, &index, context) {
        return Some(root);
    }
    let markdown = quarto::candidates(folder, &index, &mut unused);
    markdown
        .iter()
        .find(|candidate| candidate.paperlike)
        .map(|candidate| candidate.path.clone())
        .or_else(|| word::candidates(folder, &index, context).into_iter().next())
        .or_else(|| markdown.into_iter().next().map(|candidate| candidate.path))
}

pub(super) fn read(
    folder: &Folder<'_>,
    bytes: Option<Bytes<'_>>,
    index: &Index<'_>,
    context: &Context,
    coverage: &mut Coverage,
) -> Option<Document> {
    let tex = paper::candidates(folder, coverage);
    let tex_papers: Vec<String> = tex
        .iter()
        .filter(|candidate| candidate.is_paper())
        .map(|candidate| candidate.path.clone())
        .collect();
    let decks: Vec<String> = tex
        .iter()
        .filter(|candidate| candidate.class == "beamer")
        .map(|candidate| candidate.path.clone())
        .collect();
    let named = context
        .root
        .as_deref()
        .and_then(paths::normalize)
        .and_then(|root| index.exact(&root))
        .map(str::to_owned);
    // A Word paper is read only with a byte reader.
    let named_kind = named
        .as_deref()
        .and_then(kind)
        .filter(|kind| *kind != Kind::Word || bytes.is_some());
    let named = named.filter(|_| named_kind.is_some());
    if named_kind == Some(Kind::Tex) || (named_kind.is_none() && !tex_papers.is_empty()) {
        let mut document = paper::read(folder, index, context, coverage, tex)?;
        let markdown = quarto::candidates(folder, index, coverage);
        let words = word::candidates(folder, index, context);
        let mut others = std::mem::take(&mut document.paper.others);
        others.extend(markdown.into_iter().map(|candidate| candidate.path));
        others.extend(words);
        document.paper.others = listed(others, &document.paper.root);
        return Some(document);
    }

    let markdown = quarto::candidates(folder, index, coverage);
    let words = word::candidates(folder, index, context);
    let (paperlike, notebooks): (Vec<_>, Vec<_>) = markdown
        .into_iter()
        .partition(|candidate| candidate.paperlike);
    let paperlike: Vec<String> = paperlike
        .into_iter()
        .map(|candidate| candidate.path)
        .collect();
    let notebooks: Vec<String> = notebooks
        .into_iter()
        .map(|candidate| candidate.path)
        .collect();
    let readable = words.first().filter(|_| bytes.is_some());
    let chosen = match (named, named_kind) {
        (Some(root), Some(kind)) => Some((root, kind)),
        _ => paperlike
            .first()
            .map(|root| (root.clone(), Kind::Markdown))
            .or_else(|| readable.map(|root| (root.clone(), Kind::Word)))
            .or_else(|| notebooks.first().map(|root| (root.clone(), Kind::Markdown))),
    };
    let (root, kind) = chosen?;
    let mut others = tex_papers;
    others.extend(paperlike);
    others.extend(words);
    others.extend(notebooks);
    let others = listed(others, &root);
    let mut document = match kind {
        Kind::Markdown => quarto::read(folder, index, &root, others, coverage)?,
        Kind::Word => word::read(folder, bytes?, index, &root, others, coverage)?,
        Kind::Tex => return None,
    };
    // A TeX deck may stand beside a paper written in another format.
    document.slides = decks;
    Some(document)
}

/// `others` without `root` or repeats, at most `MAX_OTHERS`.
fn listed(others: Vec<String>, root: &str) -> Vec<String> {
    let mut kept: Vec<String> = Vec::new();
    for other in others {
        if other != root && !kept.contains(&other) && kept.len() < MAX_OTHERS {
            kept.push(other);
        }
    }
    kept
}
