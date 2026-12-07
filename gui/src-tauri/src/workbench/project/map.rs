//! The project map: the paper's outline, its tables and figures, and the code
//! that writes them, read from the folder as it is now.
//!
//! Everything under `map/` is a pure function of a file list and a reader, so
//! it never touches the store or the disk. `inspect.rs` binds it to a project.
//! Nothing here is authoritative: each link says how it was matched, and what
//! could not be followed is listed in `coverage`.

use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};

pub mod checks;
mod code;
mod expr;
mod flat;
mod fresh;
mod inspect;
mod join;
mod numbers;
mod paper;
mod paths;
mod slides;
mod tables;
mod tex;
mod theory;

#[cfg(test)]
mod tests;

pub use inspect::{dismiss, earlier_tables, inspect, inspect_checks, Built, ProjectChecksView, ProjectMapView};
pub use tables::Grid;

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
    pub read: &'a dyn Fn(&str) -> Option<String>,
}

/// What a caller knows from outside the folder's text.
#[derive(Default)]
pub struct Context {
    /// The main TeX file, when a build configuration names one.
    pub root: Option<String>,
    /// Folders where LaTeX may have left its `.aux`, besides the root's own.
    pub aux_folders: Vec<String>,
    /// When each file last changed. Only the files `timed_paths` names are
    /// ever asked for.
    pub changed: HashMap<String, Changed>,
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
    /// resets modified times, so between two committed files this is the
    /// better evidence.
    pub commit_ms: Option<u64>,
}

impl Changed {
    /// When the content last changed: a committed file is no newer than its
    /// commit, and no newer than the file itself.
    pub fn content_ms(&self) -> u64 {
        self.commit_ms
            .map_or(self.file_ms, |commit| commit.min(self.file_ms))
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ProjectMap {
    /// `ready`, `no_paper` (no LaTeX document found) or `empty` (no files).
    pub state: String,
    pub paper: Option<Paper>,
    pub sections: Vec<Section>,
    /// Which lines of which TeX file each top-level section holds, so a
    /// changed line can be named by its section.
    pub extents: Vec<Extent>,
    pub exhibits: Vec<Exhibit>,
    pub scripts: Vec<Script>,
    pub references: Vec<BrokenReference>,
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
    /// The main TeX file.
    pub root: String,
    pub title: Option<String>,
    pub authors: Option<String>,
    pub summary: Option<String>,
    /// Words of prose, without floats, mathematics or the bibliography.
    pub words: usize,
    /// Every TeX file the main file includes, itself first.
    pub files: Vec<String>,
    /// Other documents in the folder that could be the paper.
    pub others: Vec<String>,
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
    /// From LaTeX's last run when there is one, else from order of appearance.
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
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Producer {
    pub script: String,
    pub line: usize,
    pub statement: String,
    /// `path`, `file_name` or `pattern`: how the script's target was matched.
    #[serde(rename = "match")]
    pub matched: String,
}

/// Whether an exhibit still reflects its code and data.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Freshness {
    /// `current`, `behind_script`, `behind_data`, `not_in_code`, `missing` or
    /// `unknown`.
    pub state: String,
    /// The file that changed after the exhibit was written.
    pub because: Option<String>,
    pub because_ms: Option<u64>,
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
    /// `TODO`, `FIXME` or `XXX`.
    pub kind: String,
    pub text: String,
    pub path: String,
    pub line: usize,
    pub section: Option<String>,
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
    /// `aux` or `order`.
    pub source: String,
    pub path: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Coverage {
    pub tex_files: usize,
    pub code_files: usize,
    /// False when a limit stopped the reading early.
    pub complete: bool,
    pub skipped: Vec<Skipped>,
    /// Plain statements of what this reading does not follow.
    pub notes: Vec<String>,
}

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

/// Read the map. `tables` receives the grid of every generated table that was
/// parsed, by path, so the caller can keep it for the next reading.
pub fn read(folder: &Folder<'_>, context: &Context) -> (ProjectMap, HashMap<String, Grid>) {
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
    let scan = code::scan(folder, &mut map.coverage);
    let document = paper::read(folder, &index, context, &mut map.coverage);
    let mut grids = HashMap::new();
    match document {
        Some(document) => {
            map.state = "ready".into();
            map.numbering = document.numbering.clone();
            map.sections = document.sections.clone();
            map.extents = document.extents();
            map.references = document.references.clone();
            map.markers = document.markers.clone();
            map.exhibits = join::exhibits(&document, &scan);
            grids = tables::read_all(folder, &map.exhibits);
            map.numbers = numbers::notes(&document, &map.exhibits, &grids, context);
            map.paper = Some(document.paper.clone());
            map.roles.slides = document.slides.clone();
            map.roles.bibliographies = document.bibliographies.clone();
            map.statements = document.statements.clone();
            map.decks = slides::decks(folder, &index, &document.slides);
        }
        None => map.state = "no_paper".into(),
    }
    map.markers.extend(scan.markers.iter().cloned());
    map.scripts = join::scripts(&scan, &index);
    fresh::assess(&mut map, context);
    join::roles(&mut map, folder.files);
    map.unused_outputs = join::unused_outputs(&map, folder);
    map.coverage.notes = notes(&map);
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
    paths.sort_unstable();
    paths.dedup();
    paths.into_iter().map(str::to_owned).collect()
}

/// Set every exhibit's state again from `context.changed`.
pub fn assess(map: &mut ProjectMap, context: &Context) {
    fresh::assess(map, context);
}

fn notes(map: &ProjectMap) -> Vec<String> {
    let mut notes = Vec::new();
    if map.numbering.source == "order" && !map.exhibits.is_empty() {
        notes.push(
            "No LaTeX run was found, so tables and figures are numbered in order of appearance."
                .into(),
        );
    }
    notes.push(
        "Links come from literal paths in the code. Notebooks and paths built at run time are not followed."
            .into(),
    );
    notes
}
