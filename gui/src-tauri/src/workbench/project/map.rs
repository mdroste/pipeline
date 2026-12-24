//! The project map: the paper's outline, its tables and figures, and the code
//! that writes them, read from the folder as it is now.
//!
//! Everything under `map/` is a pure function of a file list and a reader, so
//! it never touches the store or the disk. `inspect.rs` binds it to a project.
//! Nothing here is authoritative: each link says how it was matched, and what
//! could not be followed is listed in `coverage`.
//!
//! The paper may be LaTeX (`paper.rs`), Quarto or R Markdown (`quarto.rs`,
//! `markdown.rs`) or Word (`word.rs`, `docx.rs`, `pictures.rs`); `papers.rs`
//! chooses which.
//! Each reader fills the same `Document`, so what follows never asks which.

use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};

pub mod checks;
mod chunks;
mod code;
mod docx;
mod expr;
mod flat;
mod floats;
mod fresh;
mod inspect;
mod join;
mod lineage;
mod markdown;
mod numbers;
mod outline;
mod paper;
mod papers;
pub(crate) use papers::supported_paper_root;
pub(super) use papers::{tex_papers, tex_sources};
mod paths;
mod pictures;
mod quarto;
mod slides;
mod tables;
pub(super) mod tex;
mod theory;
mod word;
mod writing;
mod yaml;

#[cfg(test)]
mod tests;

pub use inspect::{
    dismiss, earlier_tables, inspect, inspect_checks, prepare, Built, Found, Prepared,
    ProjectChecksView, ProjectMapView,
};
pub(crate) use inspect::{read_listing, GitTimes, Inputs};
pub use tables::Grid;
pub use writing::{
    record_words, writing_progress, WritingProgress, MAX_PROJECTS as MAX_WRITING_PROJECTS,
};

/// One file of the project, as listed. Nothing is read to make this.
#[derive(Debug, Clone)]
pub struct SourceFile {
    pub path: String,
    pub size: u64,
}

/// What the map is read from. `read` returns a file's text, or `None` when it
/// is missing, too large, or not text. It may be asked for files that are not
/// in `files`, such as LaTeX's `.aux`.
pub struct Folder<'a> {
    pub files: &'a [SourceFile],
    /// `Sync`: the code and the paper are read on two threads.
    pub read: &'a (dyn Fn(&str) -> Option<String> + Sync),
}

/// A file's bytes, or `None` when it is missing or too large. The map asks
/// for a Word paper's own file and for the files that may hold the same
/// bytes as a picture stored in it; see `read_with_bytes`.
pub type Bytes<'a> = &'a dyn Fn(&str) -> Option<Vec<u8>>;

/// What a caller knows from outside the folder's text.
#[derive(Default)]
pub struct Context {
    /// The paper's main file, when the project's settings or a build
    /// configuration name one: a TeX, Quarto, R Markdown or Word file.
    pub root: Option<String>,
    /// Virtual folder for a paper supplied separately to Paper and Code Check.
    pub separate_paper: Option<String>,
    /// The files are those of several folders, each but the main one under
    /// `@Name/`.
    pub several_folders: bool,
    /// Folders where LaTeX may have left its `.aux`, besides the root's own.
    pub aux_folders: Vec<String>,
    /// When each file last changed. Only the files `timed_paths` names are
    /// ever asked for, and Word documents, the likeliest paper among several
    /// being the one changed last.
    pub changed: HashMap<String, Changed>,
    /// The commits `changed` names, and what each was made on top of.
    pub lineage: lineage::Lineage,
    /// Earlier readings of generated tables, newest first.
    pub earlier_tables: HashMap<String, Vec<Grid>>,
    /// Number notes the user dismissed, by `NumberNote::key`.
    pub dismissed: Vec<String>,
}

/// When one file last changed, in milliseconds.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Changed {
    /// The file's modified time.
    pub file_ms: u64,
    /// Its last commit, when it is committed and unchanged since. A checkout
    /// resets modified times, so between two files one checkout wrote this is
    /// the better evidence.
    pub commit_ms: Option<u64>,
    /// That commit, by its place in `Context::lineage`.
    pub commit: Option<usize>,
    /// The commit is only the oldest one a shallow clone holds: the file
    /// changed then or at any time before.
    pub undated: bool,
}

impl Changed {
    /// Its commit, when the file was written after it: by a clone, a pull or
    /// a switch of branches, or here with the same bytes. A file committed
    /// after it was written was written here.
    fn checked_out(&self) -> Option<u64> {
        self.commit_ms.filter(|commit| *commit <= self.file_ms)
    }

    /// When the content last changed: a committed file is no newer than its
    /// commit, and no newer than the file itself.
    pub fn content_ms(&self) -> u64 {
        self.checked_out().unwrap_or(self.file_ms)
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ProjectMap {
    /// `ready`, `no_paper` (no TeX, Quarto, R Markdown or Word paper found)
    /// or `empty` (no files).
    pub state: String,
    pub paper: Option<Paper>,
    pub sections: Vec<Section>,
    /// Which lines of which file of the paper each top-level section holds,
    /// so a changed line can be named by its section. A Word paper's lines
    /// are its paragraphs.
    pub extents: Vec<Extent>,
    pub exhibits: Vec<Exhibit>,
    pub scripts: Vec<Script>,
    pub references: Vec<BrokenReference>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reference_coverage: Option<String>,
    pub markers: Vec<Marker>,
    pub numbers: Vec<NumberNote>,
    pub unused_outputs: Vec<String>,
    pub roles: Roles,
    pub numbering: Numbering,
    pub coverage: Coverage,
    /// Theorems, lemmas, assumptions and the like, each with its proof.
    pub statements: Vec<Statement>,
    /// What each slide deck includes, to hold against the paper.
    pub decks: Vec<Deck>,
}

/// A theorem-like statement. `uses` names the statements its text or its
/// proof cites, by id.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Statement {
    pub id: String,
    /// `Theorem`, `Lemma`, `Assumption` and so on.
    pub kind: String,
    /// From LaTeX's last run, when there was one.
    pub number: Option<String>,
    pub label: Option<String>,
    pub title: Option<String>,
    pub path: String,
    pub line: usize,
    /// The statement's last line in `path`.
    pub to: usize,
    pub section: Option<String>,
    pub proof: Option<ProofSpan>,
    pub uses: Vec<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ProofSpan {
    pub path: String,
    pub line: usize,
    pub to: usize,
}

/// A slide deck and the files it includes.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Deck {
    pub path: String,
    pub files: Vec<DeckFile>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct DeckFile {
    pub path: String,
    pub exists: bool,
    /// `graphics` or `input`.
    pub kind: String,
    /// The deck file and line that include it.
    pub source: String,
    pub line: usize,
}

/// Lines `from` to `to` of `path`, both included, belong to `section`.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Extent {
    pub path: String,
    pub from: usize,
    pub to: usize,
    pub section: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Paper {
    /// The main file: TeX, Quarto, R Markdown or Word.
    pub root: String,
    pub title: Option<String>,
    pub authors: Option<String>,
    pub summary: Option<String>,
    /// Words of prose, without floats, mathematics or the bibliography.
    pub words: usize,
    /// Every file of the paper the main file includes, itself first. A Word
    /// paper is its one file.
    pub files: Vec<String>,
    /// Other documents in the folder that could be the paper.
    pub others: Vec<String>,
    /// `tex`, `quarto`, `rmarkdown` or `word`. Empty in a reading kept from
    /// before the map read other formats, which was TeX.
    #[serde(default)]
    pub format: String,
    /// What the last render of a Quarto or R Markdown paper left: the PDF,
    /// HTML or Word file it wrote, when one is in the folder.
    #[serde(default)]
    pub rendered: Option<String>,
    /// A Word paper's own record of its last save.
    #[serde(default)]
    pub saved: Option<Saved>,
}

/// What a Word document says of its last save, from its document properties.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct Saved {
    /// When, as Word wrote it: an ISO 8601 time such as `2026-12-01T09:30:00Z`.
    pub at: Option<String>,
    /// Who saved it last.
    pub by: Option<String>,
    /// Pages when it was saved, as Word counted them.
    pub pages: Option<u32>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Section {
    pub id: String,
    /// `1`, `2`, or `A` for an appendix; empty when unnumbered.
    pub number: String,
    pub title: String,
    /// 1 for a section, 2 for a subsection.
    pub level: u8,
    pub appendix: bool,
    pub path: String,
    /// In a Word paper, the paragraph.
    pub line: usize,
    pub words: usize,
    /// For a subsection, the section it belongs to.
    pub parent: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Exhibit {
    pub id: String,
    /// `figure` or `table`.
    pub kind: String,
    /// From LaTeX's last run or a Word caption when there is one, else from
    /// order of appearance.
    pub number: Option<String>,
    pub page: Option<String>,
    pub label: Option<String>,
    pub caption: Option<String>,
    pub path: String,
    pub line: usize,
    /// The top-level section it sits in.
    pub section: Option<String>,
    /// The top-level section whose text refers to it, when one does. A paper
    /// that keeps its tables and figures at the end discusses them elsewhere.
    pub discussed_in: Option<String>,
    pub files: Vec<ExhibitFile>,
    pub state: Freshness,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ExhibitFile {
    pub path: String,
    pub exists: bool,
    pub changed_ms: Option<u64>,
    pub producers: Vec<Producer>,
    /// For a picture stored in a Word paper, how this file was matched to it:
    /// `same` when the picture has the file's bytes; `older` when the picture
    /// is named for the file and has its format and size in pixels but other
    /// bytes, so it is an earlier copy; `named` when it is named for the file
    /// but stored in another form, so the two cannot be compared. `None` for
    /// a file the paper names, as LaTeX and Quarto do.
    #[serde(default)]
    pub copy: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Producer {
    pub script: String,
    pub line: usize,
    pub statement: String,
    /// `path`, `file_name` or `pattern`: how the script's target was matched.
    /// `chunk` for a code chunk of a Quarto or R Markdown paper that makes
    /// the table or figure as the paper is rendered.
    #[serde(rename = "match")]
    pub matched: String,
}

/// Whether an exhibit still reflects its code and data.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Freshness {
    /// `current`, `behind_script`, `behind_data`, `not_in_code`, `missing`,
    /// `older_copy` (a Word paper holds an earlier copy of the file),
    /// `in_paper` (typed or pasted into the paper, with no file) or `unknown`.
    pub state: String,
    /// The file that changed after the exhibit was written. With `unknown`,
    /// the file committed after it, when commit dates are all there is.
    pub because: Option<String>,
    pub because_ms: Option<u64>,
    /// Stale intermediate outputs keyed by the script that must rebuild them.
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub upstream: std::collections::BTreeMap<String, String>,
    pub written_ms: Option<u64>,
    /// `git` when a commit time was compared, else `file_times`.
    pub basis: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Script {
    pub path: String,
    /// `stata`, `r`, `python`, `julia` or `matlab`.
    pub language: String,
    /// Project files this script writes, where a target was matched to one.
    pub writes: Vec<Link>,
    /// Project files this script reads.
    pub reads: Vec<Link>,
    /// It names a file to read that is not among those listed.
    #[serde(skip)]
    pub reads_unlisted: bool,
    /// Scripts this one runs.
    pub calls: Vec<String>,
    /// Its place in the main script's run order, from 0.
    pub order: Option<usize>,
    pub changed_ms: Option<u64>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Link {
    pub path: String,
    pub line: usize,
    #[serde(rename = "match")]
    pub matched: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct BrokenReference {
    pub label: String,
    pub path: String,
    pub line: usize,
    pub snippet: String,
    /// The defined label closest in spelling, when one is close.
    pub closest: Option<String>,
    pub closest_path: Option<String>,
    pub closest_line: Option<usize>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Marker {
    /// `TODO`, `FIXME` or `XXX`; in a Word paper also `COMMENT`, and
    /// `INSERTION` or `DELETION` for a tracked change.
    pub kind: String,
    pub text: String,
    pub path: String,
    pub line: usize,
    pub section: Option<String>,
    /// Who wrote a Word comment or made a tracked change.
    #[serde(default)]
    pub author: Option<String>,
    /// When, as Word recorded it: an ISO 8601 time.
    #[serde(default)]
    pub date: Option<String>,
}

/// A number in the prose that equals, or used to equal, a table's cell.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct NumberNote {
    /// Stable for one sentence and value, so a dismissal survives other edits.
    pub key: String,
    /// `matches` or `changed`.
    pub status: String,
    /// As written in the prose.
    pub value: String,
    pub path: String,
    pub line: usize,
    pub snippet: String,
    pub section: Option<String>,
    pub exhibit: String,
    /// The table file the cell is in.
    pub table: String,
    pub row: String,
    pub column: String,
    /// For `changed`: the cell's value now.
    pub now: Option<String>,
}

/// How Pipeline read the folder's layout.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Roles {
    pub slides: Vec<String>,
    pub code: Vec<FolderRole>,
    pub outputs: Vec<FolderRole>,
    pub data: Vec<FolderRole>,
    pub main_script: Option<String>,
    pub bibliographies: Vec<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct FolderRole {
    /// A folder, or `.` for the project's top level.
    pub path: String,
    pub files: usize,
    pub bytes: u64,
    /// For code: files by language.
    pub languages: BTreeMap<String, usize>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Numbering {
    /// `aux` (LaTeX's last run), `captions` (a Word paper's captions as last
    /// saved) or `order` (order of appearance).
    pub source: String,
    pub path: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Coverage {
    /// Files of the paper that were read: TeX, Quarto or R Markdown files,
    /// or the one Word document.
    pub tex_files: usize,
    pub code_files: usize,
    /// False when a limit stopped the reading early.
    pub complete: bool,
    /// Some of the folder's code was not read, so a file no script names may
    /// still be written by one.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub code_unread: bool,
    /// The folder's listing left files out, so what a script reads may be in
    /// the folder though no listed file is it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub files_unlisted: bool,
    pub skipped: Vec<Skipped>,
    /// Plain statements of what this reading does not follow.
    pub notes: Vec<String>,
}

impl Coverage {
    fn skip_candidate(&mut self, path: &str, reason: &str) {
        self.complete = false;
        if self.skipped.len() < MAX_SKIPPED {
            self.skipped.push(Skipped {
                path: path.to_owned(),
                reason: reason.to_owned(),
            });
        }
    }

    fn candidate_fits(&mut self, file: &SourceFile) -> bool {
        if file.size <= MAX_SOURCE_BYTES {
            return true;
        }
        self.skip_candidate(&file.path, "Manuscript source exceeds the 2 MiB limit");
        false
    }

    /// Add what another part of the same reading covered, as if it had been
    /// read after this one. Each part lists at most `MAX_SKIPPED` files, and
    /// so does the whole.
    fn merge(&mut self, other: Coverage) {
        self.tex_files += other.tex_files;
        self.code_files += other.code_files;
        self.complete &= other.complete;
        self.code_unread |= other.code_unread;
        self.skipped.extend(other.skipped);
        self.skipped.truncate(MAX_SKIPPED);
        self.notes.extend(other.notes);
    }
}

/// The most skipped files a reading lists.
const MAX_SKIPPED: usize = 50;

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Skipped {
    pub path: String,
    pub reason: String,
}

/// The most TeX files followed from the main file, and the most code files read.
const MAX_TEX_FILES: usize = 1_000;
const MAX_CODE_FILES: usize = 2_000;
/// Larger text files are generated output or data, not source.
pub(crate) const MAX_SOURCE_BYTES: u64 = 2 * 1024 * 1024;

/// Read the map without a byte reader, so a Word paper is not read. The
/// second value holds the grid of every table that was parsed, by path, so
/// the caller can keep it for the next reading.
pub fn read(folder: &Folder<'_>, context: &Context) -> (ProjectMap, HashMap<String, Grid>) {
    read_with_bytes(folder, None, context)
}

/// Read the map. With `bytes`, a Word paper is read too, and a picture stored
/// in it is matched to the folder's file with the same bytes. The grids
/// returned include the tables typed into the paper, by `path#name`.
pub fn read_with_bytes(
    folder: &Folder<'_>,
    bytes: Option<Bytes<'_>>,
    context: &Context,
) -> (ProjectMap, HashMap<String, Grid>) {
    read_outputs(folder, bytes, context, false)
}

fn read_outputs(
    folder: &Folder<'_>,
    bytes: Option<Bytes<'_>>,
    context: &Context,
    selected_only: bool,
) -> (ProjectMap, HashMap<String, Grid>) {
    let mut map = ProjectMap {
        coverage: Coverage {
            complete: true,
            ..Coverage::default()
        },
        ..ProjectMap::default()
    };
    if folder.files.is_empty() {
        map.state = "empty".into();
        return (map, HashMap::new());
    }
    let index = paths::Index::new(folder.files);
    // The code and the paper are read from the same files but apart from each
    // other, so they are read at once.
    let (scan, document) = std::thread::scope(|scope| {
        let scanning = scope.spawn(|| {
            let mut coverage = Coverage {
                complete: true,
                ..Coverage::default()
            };
            (code::scan(folder, &mut coverage), coverage)
        });
        let mut coverage = Coverage {
            complete: true,
            ..Coverage::default()
        };
        let document = papers::read(folder, bytes, &index, context, &mut coverage);
        let (scan, code) = scanning
            .join()
            .unwrap_or_else(|panic| std::panic::resume_unwind(panic));
        // As if read one after the other, the code first, as before.
        map.coverage.merge(code);
        map.coverage.merge(coverage);
        (scan, document)
    });
    let mut grids = HashMap::new();
    let mut text = flat::Flat::default();
    match document {
        Some(document) => {
            map.state = "ready".into();
            map.numbering = document.numbering.clone();
            map.sections = document.sections.clone();
            map.extents = document.extents();
            map.references = document.references.clone();
            map.reference_coverage = if document.flat.unresolved > 0 {
                Some("missing_source".into())
            } else if document.flat.unfollowed {
                Some("unfollowed_labels".into())
            } else if document.format == paper::Format::Tex
                && document.flat.text.contains("\\externaldocument")
            {
                Some("external_labels".into())
            } else {
                None
            };
            if map.reference_coverage.is_some() {
                map.coverage.complete = false;
            }
            map.markers = document.markers.clone();
            map.exhibits = join::exhibits(&document, &scan, &index, context);
            grids = tables::read_all(folder, &map.exhibits);
            let typed = join::typed_tables(&document, &map.exhibits, &mut grids);
            map.numbers = numbers::notes(&document, &map.exhibits, &grids, &typed, context);
            map.paper = Some(document.paper.clone());
            map.roles.slides = document.slides.clone();
            map.roles.bibliographies = document.bibliographies.clone();
            map.statements = document.statements.clone();
            let mut slides = document.slides.clone();
            if let Some(i) = slides
                .iter()
                .position(|path| Some(path) == context.root.as_ref())
            {
                slides.swap(0, i);
            }
            if selected_only {
                slides.retain(|path| Some(path) == context.root.as_ref());
            }
            map.decks = slides::decks(folder, &index, &slides, &mut map.coverage);
            text = document.flat;
        }
        None => {
            map.state = "no_paper".into();
            // A project may consist entirely of talks. Keep them selectable
            // without treating the first deck as the project's manuscript.
            map.roles.slides = paper::candidates(folder, &mut Coverage::default())
                .into_iter()
                .filter(|item| item.class == "beamer")
                .map(|item| item.path)
                .collect();
        }
    }
    map.markers.extend(scan.markers.iter().cloned());
    map.scripts = join::scripts(&scan, &index);
    assess(&mut map, context);
    join::roles(&mut map, folder.files);
    map.unused_outputs = join::unused_outputs(&map, &text, folder);
    let notes = notes(&map);
    map.coverage.notes.extend(notes);
    (map, grids)
}

/// The files whose change times decide the exhibits' states. A caller can
/// read the map once without times, look these up, and call `assess`.
pub fn timed_paths(map: &ProjectMap) -> Vec<String> {
    let mut paths: Vec<&str> = Vec::new();
    for exhibit in &map.exhibits {
        paths.extend(
            exhibit
                .files
                .iter()
                .filter(|file| file.exists)
                .map(|file| file.path.as_str()),
        );
    }
    for script in &map.scripts {
        paths.push(&script.path);
        paths.extend(script.reads.iter().map(|link| link.path.as_str()));
    }
    // What a chunk makes is as new as the last render.
    paths.extend(
        map.paper
            .iter()
            .filter_map(|paper| paper.rendered.as_deref()),
    );
    paths.sort_unstable();
    paths.dedup();
    paths.into_iter().map(str::to_owned).collect()
}

/// Set every exhibit's state from `context.changed`. One without a file is
/// typed in the paper, unless the paper's reader could not tell what it shows:
/// that one stays `unknown`.
pub fn assess(map: &mut ProjectMap, context: &Context) {
    let unread: Vec<bool> = map
        .exhibits
        .iter()
        .map(|exhibit| exhibit.files.is_empty() && exhibit.state.state == "unknown")
        .collect();
    fresh::assess(map, context);
    for (exhibit, unread) in map.exhibits.iter_mut().zip(unread) {
        if unread {
            exhibit.state.state = "unknown".into();
        }
    }
}

fn notes(map: &ProjectMap) -> Vec<String> {
    let mut notes = Vec::new();
    let format = map.paper.as_ref().map_or("", |paper| paper.format.as_str());
    if map.numbering.source == "order" && !map.exhibits.is_empty() {
        notes.push(match format {
            "quarto" | "rmarkdown" => {
                "Tables and figures are numbered in order of appearance, as a render numbers them."
            }
            "word" => "Tables and figures without a numbered caption are numbered in order of appearance.",
            _ => "No LaTeX run was found, so tables and figures are numbered in order of appearance.",
        }
        .into());
    }
    notes.push(
        "Links come from literal paths in the code. Notebooks and paths built at run time are not followed."
            .into(),
    );
    if format == "word" {
        notes.push(
            "A picture stored in the Word document is tied to the file in the folder with the same bytes, or to the file its name gives."
                .into(),
        );
    }
    notes
}
