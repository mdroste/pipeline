//! Binds the project map to one project: its folder as listed now, its build
//! settings, its Git history, and the little that is kept between readings.

use super::super::version_control::Git;
use super::super::{
    decode, err, files, home_record, inventory, now, records_with_values, root, valid_id,
    ProjectHomeSettings,
};
use super::{
    checks, fresh, lineage, paths, Changed, Context, Folder, Grid, ProjectMap, SourceFile,
};
use crate::workbench::store::{Store, WorkbenchError, WorkbenchResult};
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock, PoisonError};
use std::time::{Instant, UNIX_EPOCH};

/// Earlier readings kept for each generated table, besides the newest.
const EARLIER_TABLES: usize = 5;
/// Tables remembered for one project, and dismissals.
const MAX_TABLES: usize = 400;
/// How stale the time a table was last shown may grow before a reading that
/// changed nothing else renews it, so an unchanged paper is not rewritten on
/// every reading.
const SEEN_STEP_MS: u64 = 60 * 60 * 1000;
const MAX_DISMISSED: usize = 2_000;
/// Commits read for change times. Older files fall back to file times.
const MAX_COMMITS: &str = "3000";
/// LaTeX logs are text, but a long run writes more than a source file holds.
const MAX_LOG_BYTES: usize = 16 * 1024 * 1024;
/// Said when the folder's listing stopped at its limits.
const LISTING_CUT: &str =
    "The folder holds more files than one reading lists, so part of it was not read: tables, figures and scripts there may not appear here. Leave large data folders out in Project settings.";
/// Said when the listing had room for the paper and the code, but not for
/// every other file.
const DATA_CUT: &str =
    "The folder holds more files than one reading lists. The paper and the code were read, and some data files and figures were left out. Leave large data folders out in Project settings.";
/// The largest Word paper read, with its pictures, and the most Word files
/// whose times are looked up to choose among them.
pub(super) const MAX_WORD_BYTES: usize = 128 * 1024 * 1024;
const MAX_WORD_TIMES: usize = 200;

/// The map, with what only the project knows.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ProjectMapView {
    #[serde(flatten)]
    pub map: ProjectMap,
    pub built: Option<Built>,
    pub read_at: String,
}

/// The paper as last built: the PDF LaTeX left, what Quarto or R Markdown
/// rendered, or for a Word paper the document as last saved.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Built {
    /// The PDF, the rendered file, or the Word document itself.
    pub pdf: String,
    pub pages: Option<u32>,
    /// When it was built, rendered, or saved.
    pub built_ms: Option<u64>,
    /// A file of the paper that changed after the PDF was written.
    pub behind: Option<String>,
    pub behind_ms: Option<u64>,
    /// Who saved a Word paper last, as its properties say.
    #[serde(default)]
    pub by: Option<String>,
}

/// What is kept between readings. Everything else is read again each time.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub(super) struct Kept {
    /// Readings of each generated table, newest first.
    tables: BTreeMap<String, Vec<Grid>>,
    /// When a reading last showed each table, in milliseconds since 1970.
    /// A table kept before this was recorded has none and counts as oldest.
    seen: BTreeMap<String, u64>,
    /// Number notes the researcher dismissed.
    dismissed: Vec<String>,
    /// The paper's words on each day it was read, by local calendar day.
    pub(super) words: BTreeMap<String, usize>,
    /// The last day a reading looked for the paper, found or not.
    pub(super) words_checked: Option<String>,
}

fn kept_path(store: &Store, workspace_id: &str) -> PathBuf {
    store
        .root_path()
        .join("project-map")
        .join(format!("{workspace_id}.json"))
}

pub(super) fn kept(store: &Store, workspace_id: &str) -> Kept {
    fs::read(kept_path(store, workspace_id))
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default()
}

/// Each change reads, changes and writes the whole file, so changes take
/// turns: otherwise a dismissal kept while a reading is remembered is lost.
/// One turn serves every project, since each change is one small write.
pub(super) fn kept_turn() -> std::sync::MutexGuard<'static, ()> {
    static TURN: std::sync::Mutex<()> = std::sync::Mutex::new(());
    TURN.lock().unwrap_or_else(|e| e.into_inner())
}

pub(super) fn keep(store: &Store, workspace_id: &str, kept: &Kept) -> WorkbenchResult<()> {
    use std::io::Write as _;
    let path = kept_path(store, workspace_id);
    let folder = path.parent().expect("a file in a folder");
    fs::create_dir_all(folder).map_err(err)?;
    // Written under a name of its own and renamed once on disk, so a reader
    // never sees half a file and no other write shares it.
    let mut partial = tempfile::NamedTempFile::new_in(folder).map_err(err)?;
    partial
        .write_all(&serde_json::to_vec(kept).map_err(err)?)
        .map_err(err)?;
    crate::safety::sync_file(partial.as_file()).map_err(err)?;
    crate::safety::persist_file(partial, &path).map_err(|error| err(error.error))?;
    Ok(())
}

/// The build settings of the project's paper: its main TeX file, and the
/// folder its PDF is written to.
fn build(
    store: &Store,
    workspace_id: &str,
    primary: Option<&str>,
) -> (Option<String>, Option<String>) {
    let saved = records_with_values(
        store,
        workspace_id,
        "build",
        "$.recordType",
        &["configuration"],
    )
    .unwrap_or_default();
    let chosen = saved
        .iter()
        .find(|record| primary.is_some() && record.body["config"]["documentId"].as_str() == primary)
        // One saved build is the paper's, whichever document it names.
        .or(match saved.as_slice() {
            [only] => Some(only),
            _ => None,
        });
    let Some(config) = chosen.map(|record| &record.body["config"]) else {
        return (None, None);
    };
    let inside = |name: &str| {
        let file = config[name].as_str()?;
        paths::join(config["directory"].as_str().unwrap_or(""), file)
    };
    (inside("rootDocument"), inside("expectedPdf"))
}

fn modified_ms(root: &Path, path: &str) -> Option<u64> {
    // The link itself, never what it points at.
    let modified = fs::symlink_metadata(root.join(path))
        .ok()?
        .modified()
        .ok()?;
    let since = modified.duration_since(UNIX_EPOCH).ok()?;
    u64::try_from(since.as_millis()).ok()
}

/// What a `git log --name-only -z` written with `--format=%x01%ct %H %P` says.
#[derive(Default)]
struct Commits {
    /// The newest commit of each path: its time, and its place in the log.
    paths: HashMap<String, (u64, usize)>,
    /// The parents of each commit, by their places in the log.
    parents: Vec<Vec<usize>>,
}

/// Read such a log, which is newest first.
fn commits(log: &[u8]) -> Commits {
    let mut found = Commits::default();
    let mut names: HashMap<String, usize> = HashMap::new();
    let mut parents: Vec<Vec<String>> = Vec::new();
    let mut current = None;
    for field in log.split(|byte| *byte == 0) {
        let field = String::from_utf8_lossy(field);
        let mut field = field.trim_matches('\n');
        if let Some(header) = field.strip_prefix('\u{1}') {
            let (header, rest) = header.split_once('\n').unwrap_or((header, ""));
            let mut words = header.split(' ').map(str::to_owned);
            let seconds = words.next().and_then(|time| time.parse::<u64>().ok());
            current = seconds.map(|seconds| (seconds * 1_000, parents.len()));
            names.insert(words.next().unwrap_or_default(), parents.len());
            parents.push(words.collect());
            field = rest.trim_matches('\n');
        }
        if let (false, Some(commit)) = (field.is_empty(), current) {
            found.paths.entry(field.to_owned()).or_insert(commit);
        }
    }
    // A parent past the end of the log is left out.
    found.parents = parents
        .iter()
        .map(|parents| {
            parents
                .iter()
                .filter_map(|parent| names.get(parent).copied())
                .collect()
        })
        .collect();
    found
}

/// What Git says of when the folder's files last changed.
struct History {
    /// The last commit of each committed and unchanged file.
    commits: Commits,
    /// The clone holds only its newest commits, so older times are not there.
    shallow: bool,
    /// In a shallow clone, the oldest commits it holds. Git gives one of them
    /// for every file that has not changed since.
    undated: HashSet<usize>,
    /// Where these commits start in the reading's `Lineage`.
    start: usize,
}

/// `None` when the folder is not in a repository, has no commit, or Git
/// cannot be read. Git is only ever asked to read.
fn history(root: &Path) -> Option<History> {
    let git = Git::open(root)?;
    // Paths come back as the folder names them, whatever part of the
    // repository the folder is. The reads are independent, so each Git
    // process runs while the others do.
    let (changed, shallow, log) = std::thread::scope(|scope| {
        let changed = scope.spawn(|| {
            git.read_listing(&[
                "diff",
                "--name-only",
                "--no-renames",
                "--relative",
                "-z",
                "HEAD",
            ])
        });
        let shallow = scope.spawn(|| {
            git.read_text(&["rev-parse", "--is-shallow-repository"])
                .is_ok_and(|answer| answer.trim() == "true")
        });
        let log = git.read_listing(&[
            "log",
            "--name-only",
            "--no-renames",
            "--relative",
            "-z",
            "--format=%x01%ct %H %P",
            "-n",
            MAX_COMMITS,
        ]);
        (
            changed.join().ok().and_then(Result::ok),
            shallow.join().unwrap_or(false),
            log.ok(),
        )
    });
    let (changed, log) = (changed?, log?);
    let mut commits = commits(&log);
    for path in changed.split(|byte| *byte == 0) {
        commits.paths.remove(String::from_utf8_lossy(path).as_ref());
    }
    let undated = (0..commits.parents.len())
        .filter(|at| shallow && commits.parents[*at].is_empty())
        .collect();
    Some(History {
        commits,
        shallow,
        undated,
        start: 0,
    })
}

fn pages(log: &str) -> Option<u32> {
    static WRITTEN: OnceLock<Regex> = OnceLock::new();
    let written = WRITTEN.get_or_init(|| {
        Regex::new(r"Output written on .{0,600}?\((\d+) pages?").expect("a valid pattern")
    });
    // The line is at the end, and TeX may wrap it anywhere.
    let mut from = log.len().saturating_sub(8_000);
    while !log.is_char_boundary(from) {
        from += 1;
    }
    let tail: String = log[from..]
        .chars()
        .filter(|c| !matches!(c, '\n' | '\r'))
        .collect();
    written
        .captures_iter(&tail)
        .last()?
        .get(1)?
        .as_str()
        .parse()
        .ok()
}

/// The paper's PDF, among the files that are there.
fn pdf(map: &ProjectMap, expected: Option<&str>, there: impl Fn(&str) -> bool) -> Option<String> {
    let paper = map.paper.as_ref()?;
    let folder = paths::folder(&paper.root);
    let stem = paths::file_name(&paper.root).strip_suffix(".tex")?;
    let name = format!("{stem}.pdf");
    let mut candidates: Vec<String> = expected.map(str::to_owned).into_iter().collect();
    candidates.extend(paths::join(folder, &name));
    for usual in ["build", "out", "output", "_build", ".build"] {
        candidates.extend(paths::join(folder, &format!("{usual}/{name}")));
    }
    candidates.into_iter().find(|path| there(path.as_str()))
}

/// A time as Word writes it, such as `2026-12-03T16:45:00Z`, in milliseconds.
fn iso_ms(at: &str) -> Option<u64> {
    let time = chrono::DateTime::parse_from_rfc3339(at.trim()).ok()?;
    u64::try_from(time.timestamp_millis()).ok()
}

/// What a reading of a folder takes from outside the folder.
#[derive(Debug, Default)]
pub(crate) struct Inputs {
    pub selected_only: bool,
    /// The paper's main file, and where its PDF is written, as the build
    /// settings name them.
    pub main: Option<String>,
    pub expected_pdf: Option<String>,
    /// Earlier readings of each generated table, and dismissed number notes.
    pub tables: BTreeMap<String, Vec<Grid>>,
    pub dismissed: Vec<String>,
    /// Paths left out of the listing on purpose. A cut listing does not look
    /// for them on disk.
    pub ignored: Vec<String>,
    /// The project's other folders. Their files are read with the main
    /// folder's, under `@Name/`, so a table kept with the paper is tied to the
    /// script that writes it from the folder of the code.
    pub linked: Vec<Linked>,
}

/// One of the project's other folders.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Linked {
    pub name: String,
    pub root: PathBuf,
    /// Paths left out of its listing.
    pub ignored: Vec<String>,
}

/// A folder whose files are in the reading, and how their paths begin.
struct Place {
    prefix: String,
    root: PathBuf,
    safe: files::SafeRoot,
    ignored: Vec<String>,
    /// Its listing left files out.
    cut: bool,
    /// Its listing stopped before it had seen every folder.
    stopped: bool,
}

/// The place a path of the reading is in, and the path there.
fn place<'a, 'b>(places: &'a [Place], path: &'b str) -> (&'a Place, &'b str) {
    // The main folder comes first and has no prefix.
    places[1..]
        .iter()
        .find_map(|place| Some((place, path.strip_prefix(place.prefix.as_str())?)))
        .unwrap_or((&places[0], path))
}

/// What Git said, when a state needed its commit times.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum GitTimes {
    /// No state needed them.
    NotAsked,
    /// The folder is not in a repository, or Git could not be read, so file
    /// times were compared.
    Unread,
    Read {
        shallow: bool,
    },
}

/// A folder read as the Overview reads it.
#[derive(Debug)]
pub(crate) struct FolderRead {
    pub view: ProjectMapView,
    /// Each table the paper shows, as it reads now.
    pub grids: HashMap<String, Grid>,
    pub git: GitTimes,
}

/// What a reading needs from the store, read in one short step, so that the
/// folder and Git are read outside the database workers and the storage gate.
#[derive(Clone, PartialEq)]
pub struct Prepared {
    selected_only: bool,
    workspace_id: String,
    root: PathBuf,
    ignored: Vec<String>,
    /// The main TeX file and the PDF a saved build names.
    main: Option<String>,
    expected_pdf: Option<String>,
    kept: Kept,
    linked: Vec<Linked>,
}

/// What a reading found, with the tables it read. Keeping those for the next
/// reading is the one step after the folder that needs the store.
pub struct Found<T> {
    workspace_id: String,
    value: T,
    grids: SharedGrids,
}

// The first subscriber to reach the store takes the grids. A second
// subscriber may arrive much later, after the next folder reading.
type SharedGrids = Arc<Mutex<Option<HashMap<String, Grid>>>>;

impl<T> Found<T> {
    /// Keep the tables this reading saw, and hand back what it found.
    pub fn remember(self, store: &Store) -> T {
        let grids = self
            .grids
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take();
        if let Some(grids) = grids.filter(|g| !g.is_empty()) {
            keep_tables(store, &self.workspace_id, grids);
        }
        self.value
    }
}

#[derive(Clone)]
struct Reading {
    view: Arc<ProjectMapView>,
    /// Each generated table as read now.
    grids: SharedGrids,
}

impl Prepared {
    /// The folder, what to leave out of it, and the main file a build names.
    pub(in crate::workbench::project) fn paper(&self) -> (&Path, &[String], Option<&str>) {
        (&self.root, &self.ignored, self.main.as_deref())
    }
}

/// Read what a reading of the project's folder needs from the store.
pub fn prepare(store: &Store, workspace_id: &str) -> WorkbenchResult<Prepared> {
    let root = root(store, workspace_id)?;
    let settings = home_record(store, workspace_id)
        .ok()
        .and_then(|record| decode::<ProjectHomeSettings>(&record).ok());
    let (main, expected_pdf) = build(
        store,
        workspace_id,
        settings
            .as_ref()
            .and_then(|s| s.primary_document_id.as_deref()),
    );
    Ok(Prepared {
        selected_only: false,
        workspace_id: workspace_id.to_owned(),
        root,
        ignored: settings.map(|s| s.ignored_paths).unwrap_or_default(),
        main,
        expected_pdf,
        kept: kept(store, workspace_id),
        linked: linked(store, workspace_id)?,
    })
}

/// The project's other folders that are on this computer. One that is missing
/// is left out, as its files are.
fn linked(store: &Store, workspace_id: &str) -> WorkbenchResult<Vec<Linked>> {
    let mut linked = Vec::new();
    for folder in store.project_folders(workspace_id)? {
        if folder.main || folder.root.is_none() {
            continue;
        }
        if let Ok(root) = root(store, &folder.id) {
            let settings = home_record(store, &folder.id)
                .ok()
                .and_then(|record| decode::<ProjectHomeSettings>(&record).ok());
            linked.push(Linked {
                name: folder.name,
                root,
                ignored: settings.map(|s| s.ignored_paths).unwrap_or_default(),
            });
        }
    }
    Ok(linked)
}

/// One reading of a folder. A request for the same project, with the same
/// settings, made before the reading began can take its result.
struct Flight {
    prepared: Prepared,
    began: Instant,
    result: OnceLock<WorkbenchResult<Reading>>,
}

/// The readings under way, one for each project at most.
fn under_way() -> &'static Mutex<HashMap<String, Arc<Flight>>> {
    static FLIGHTS: OnceLock<Mutex<HashMap<String, Arc<Flight>>>> = OnceLock::new();
    FLIGHTS.get_or_init(|| Mutex::new(HashMap::new()))
}

/// The reading under way for this project, when it began after `asked` and
/// from the same settings; otherwise a new one, which later requests can join.
fn board(prepared: Prepared, asked: Instant) -> Arc<Flight> {
    let mut flights = under_way().lock().unwrap_or_else(PoisonError::into_inner);
    let key = prepared.workspace_id.clone();
    // A reading that began before the request may miss the change it was made for.
    if let Some(flight) = flights
        .get(&key)
        .filter(|flight| flight.began >= asked && flight.prepared == prepared)
    {
        return Arc::clone(flight);
    }
    let flight = Arc::new(Flight {
        prepared,
        began: Instant::now(),
        result: OnceLock::new(),
    });
    flights.insert(key, Arc::clone(&flight));
    flight
}

impl Prepared {
    /// Read the folder, or take the result of a reading of it that began after
    /// `asked`: the Overview and the Checks page ask for the map and the checks
    /// at once, and one reading serves both.
    fn shared(self, asked: Instant) -> WorkbenchResult<Reading> {
        let flight = board(self, asked);
        let result = flight
            .result
            .get_or_init(|| read_folder(&flight.prepared))
            .clone();
        // A request made from now on reads the folder again.
        let mut flights = under_way().lock().unwrap_or_else(PoisonError::into_inner);
        let key = &flight.prepared.workspace_id;
        let ours = flights
            .get(key)
            .is_some_and(|held| Arc::ptr_eq(held, &flight));
        if ours {
            flights.remove(key);
        }
        result
    }

    /// A selected output is a read-only view. Its table history and expected PDF
    /// belong to that output, so never write this view into the default reading.
    pub fn read_output(mut self, path: String) -> WorkbenchResult<ProjectMapView> {
        files::relative(&path)?;
        if !super::papers::supported_paper_root(&path) {
            return Err(WorkbenchError::invalid(
                "Choose a TeX, Quarto, R Markdown or Word source",
            ));
        }
        self.selected_only = true;
        self.main = Some(path.clone());
        self.expected_pdf = None;
        self.kept = Kept::default();
        let view = Arc::unwrap_or_clone(read_folder(&self)?.view);
        if view.map.paper.as_ref().map(|paper| &paper.root) != Some(&path)
            || view
                .map
                .paper
                .as_ref()
                .is_some_and(|paper| paper.files.is_empty())
        {
            return Err(WorkbenchError::invalid(
                "This output could not be read in the project folder",
            ));
        }
        Ok(view)
    }

    /// The map, read from the folder as it is now. `asked` is when it was
    /// asked for.
    pub fn read_map(self, asked: Instant) -> WorkbenchResult<Found<ProjectMapView>> {
        let workspace_id = self.workspace_id.clone();
        let Reading { view, grids } = self.shared(asked)?;
        Ok(Found {
            workspace_id,
            value: Arc::unwrap_or_clone(view),
            grids,
        })
    }

    /// The map's checks and the replication package's, from the same reading
    /// as the map. Nothing is run.
    pub fn read_checks(self, asked: Instant) -> WorkbenchResult<Found<ProjectChecksView>> {
        let (workspace_id, folder) = (self.workspace_id.clone(), self.root.clone());
        let Reading { view, grids } = self.shared(asked)?;
        let mut found = checks::from_map(&view.map);
        if !view.map.scripts.is_empty() {
            let options = serde_json::json!({ "main_script": view.map.roles.main_script });
            match crate::pipeline::analyzers::replication::run(&folder, &options) {
                Ok(report) => found.extend(checks::from_replication(&report)),
                Err(message) => found.push(checks::unread("replication", message)),
            }
        }
        Ok(Found {
            workspace_id,
            value: ProjectChecksView {
                checks: found,
                meaning: "Read from the files as they are now; nothing was run. A check that passes does not show that a result is right."
                    .into(),
                checked_at: now(),
            },
            grids,
        })
    }
}

/// A listing cut short at its limits: say so, and look on disk for the files
/// the paper and its slides show that the listing left out. `stopped` when it
/// did not see every folder.
fn past_the_cut(map: &mut ProjectMap, stopped: bool, on_disk: &dyn Fn(&str) -> bool) {
    for exhibit in &mut map.exhibits {
        for file in &mut exhibit.files {
            file.exists = file.exists || on_disk(&file.path);
        }
    }
    for deck in &mut map.decks {
        for file in &mut deck.files {
            file.exists = file.exists || on_disk(&file.path);
        }
    }
    map.coverage.complete = false;
    map.coverage.files_unlisted = true;
    map.coverage.code_unread |= stopped;
    let note = if stopped { LISTING_CUT } else { DATA_CUT };
    map.coverage.notes.push(note.into());
}

fn read_folder(prepared: &Prepared) -> WorkbenchResult<Reading> {
    let root = prepared.root.as_path();
    let listing = inventory::listing_at(root, &prepared.ignored, true)?;
    let inputs = Inputs {
        selected_only: prepared.selected_only,
        main: prepared.main.clone(),
        expected_pdf: prepared.expected_pdf.clone(),
        tables: prepared.kept.tables.clone(),
        dismissed: prepared.kept.dismissed.clone(),
        ignored: prepared.ignored.clone(),
        linked: prepared.linked.clone(),
    };
    let FolderRead { view, grids, .. } = read_listing(root, &listing, inputs)?;
    Ok(Reading {
        view: Arc::new(view),
        grids: Arc::new(Mutex::new(Some(grids))),
    })
}

/// Read the map of the folder at `root`, whose files are `listing`. The app
/// reads a project this way, and `pipeline-cli project` a bare folder, so
/// the two always agree. Nothing is written.
pub(crate) fn read_listing(
    root: &Path,
    listing: &inventory::Inventory,
    inputs: Inputs,
) -> WorkbenchResult<FolderRead> {
    let Inputs {
        selected_only,
        main,
        expected_pdf,
        tables,
        dismissed,
        ignored,
        linked,
    } = inputs;
    // The listing stops at its limits, and a large data folder can use them up
    // before the listing reaches the code or the outputs.
    let mut places = vec![Place {
        prefix: String::new(),
        root: root.to_path_buf(),
        safe: files::SafeRoot::open(root)?,
        ignored,
        cut: inventory::scan_limited(listing),
        stopped: listing.stopped,
    }];
    let mut source: Vec<SourceFile> = listing
        .files
        .iter()
        .map(|file| SourceFile {
            path: file.path.clone(),
            size: file.size,
        })
        .collect();
    let main_files = source.len();
    for folder in linked {
        // A folder that can't be read now leaves the others as they are.
        let Ok(listed) = inventory::listing_at(&folder.root, &folder.ignored, true) else {
            continue;
        };
        let Ok(safe) = files::SafeRoot::open(&folder.root) else {
            continue;
        };
        let prefix = format!("@{}/", folder.name);
        source.extend(listed.files.iter().map(|file| SourceFile {
            path: format!("{prefix}{}", file.path),
            size: file.size,
        }));
        places.push(Place {
            prefix,
            root: folder.root,
            safe,
            ignored: folder.ignored,
            cut: inventory::scan_limited(&listed),
            stopped: listed.stopped,
        });
    }
    let cut = places.iter().any(|place| place.cut);
    let modified_ms = |path: &str| {
        let (place, path) = place(&places, path);
        modified_ms(&place.root, path)
    };
    let sizes: HashMap<&str, u64> = source
        .iter()
        .map(|file| (file.path.as_str(), file.size))
        .collect();
    // A file a cut listing left out is not missing until the disk says so.
    let on_disk = |path: &str| {
        let (place, path) = place(&places, path);
        if !place.cut || inventory::ignored(path, &place.ignored) {
            return false;
        }
        let stat = place.safe.stat(path).ok().flatten();
        stat.is_some_and(|stat| stat.kind != files::EntryKind::Folder)
    };
    let bytes = |path: &str, most: usize| -> Option<Vec<u8>> {
        if sizes.get(path).is_some_and(|size| *size > most as u64) {
            return None;
        }
        let (place, path) = place(&places, path);
        let safe = &place.safe;
        let (file, stat) = safe.open_read(path).ok()??;
        if stat.kind != files::EntryKind::File || stat.size > most as u64 || stat.online_only {
            return None;
        }
        let mut bytes = Vec::new();
        file.take(most as u64 + 1).read_to_end(&mut bytes).ok()?;
        (bytes.len() as u64 == stat.size && safe.stat(path).ok().flatten()?.stamp() == stat.stamp())
            .then_some(bytes)
    };
    let read = |path: &str| -> Option<String> {
        let bytes = bytes(path, super::MAX_SOURCE_BYTES as usize)?;
        // Stata and older LaTeX files are often not UTF-8; a binary file is not text.
        if bytes.iter().take(8_192).any(|byte| *byte == 0) {
            return None;
        }
        Some(match String::from_utf8(bytes) {
            Ok(text) => text,
            Err(error) => String::from_utf8_lossy(error.as_bytes()).into_owned(),
        })
    };
    let folder = Folder {
        files: &source,
        read: &read,
    };
    // A Word paper, and the pictures it may hold copies of, are read whole.
    let raw = |path: &str| bytes(path, MAX_WORD_BYTES);

    // The Word document changed last is likelier the paper than an old one.
    let word_times: HashMap<String, Changed> = source
        .iter()
        .filter(|file| paths::extension(&file.path) == "docx")
        .take(MAX_WORD_TIMES)
        .filter_map(|file| {
            let file_ms = modified_ms(&file.path)?;
            let changed = Changed {
                file_ms,
                ..Changed::default()
            };
            Some((file.path.clone(), changed))
        })
        .collect();
    let mut context = Context {
        root: main,
        separate_paper: None,
        several_folders: places.len() > 1,
        aux_folders: expected_pdf
            .as_deref()
            .map(|pdf| paths::folder(pdf).to_owned())
            .into_iter()
            .collect(),
        changed: word_times,
        lineage: lineage::Lineage::default(),
        earlier_tables: tables.into_iter().collect(),
        dismissed,
    };
    // The main folder's paper is the project's, wherever a likelier one is.
    if places.len() > 1 && context.root.is_none() {
        let own = Folder {
            files: &source[..main_files],
            read: &read,
        };
        context.root = super::papers::likeliest(&own, &context);
    }
    // Git is read while the folder is parsed: nearly every paper's exhibits or
    // scripts need its commit times, and the two take about as long. It is
    // joined below even when no state needs it, so no Git process outlives
    // the reading.
    let reading_git: Vec<_> = places
        .iter()
        .map(|place| {
            let root = place.root.clone();
            std::thread::spawn(move || history(&root))
        })
        .collect();
    let (mut map, grids) = super::read_outputs(&folder, Some(&raw), &context, selected_only);
    let mut histories: Vec<Option<History>> = reading_git
        .into_iter()
        .map(|reading| reading.join().ok().flatten())
        .collect();
    for history in histories.iter_mut().flatten() {
        let parents = std::mem::take(&mut history.commits.parents);
        history.start = context.lineage.add(parents);
    }
    if cut {
        let stopped = places.iter().any(|place| place.stopped);
        past_the_cut(&mut map, stopped, &on_disk);
    }

    // Only the files that decide a state are looked up, and Git is asked once.
    let listed: HashSet<&str> = sizes.keys().copied().collect();
    let paper = map.paper.as_ref();
    let format = paper.map_or("", |paper| paper.format.as_str());
    let pdf = match format {
        "word" => paper.map(|paper| paper.root.clone()),
        "quarto" | "rmarkdown" => paper.and_then(|paper| paper.rendered.clone()),
        _ => pdf(&map, expected_pdf.as_deref(), |path| {
            listed.contains(path) || on_disk(path)
        }),
    };
    let saved = paper.and_then(|paper| paper.saved.clone());
    let changed = |path: &str| {
        let file_ms = modified_ms(path)?;
        let (place, inside) = place(&places, path);
        let history = places
            .iter()
            .zip(&histories)
            .find(|(other, _)| other.prefix == place.prefix)
            .and_then(|(_, history)| history.as_ref());
        let commit = history.and_then(|git| {
            let (ms, at) = git.commits.paths.get(inside).copied()?;
            Some((ms, git.start + at, git.undated.contains(&at)))
        });
        Some(Changed {
            file_ms,
            commit_ms: commit.map(|(ms, ..)| ms),
            commit: commit.map(|(_, at, _)| at),
            undated: commit.is_some_and(|(.., undated)| undated),
        })
    };
    let timed = super::timed_paths(&map);
    let mut git = GitTimes::NotAsked;
    if !timed.is_empty() {
        git = histories[0]
            .as_ref()
            .map_or(GitTimes::Unread, |history| GitTimes::Read {
                shallow: history.shallow,
            });
        for path in timed {
            if let Some(changed) = changed(&path) {
                context.changed.insert(path, changed);
            }
        }
        super::assess(&mut map, &context);
    }

    let built = pdf.map(|pdf| {
        // A Word paper says when it was saved, and is its own source.
        if let Some(saved) = saved {
            return Built {
                built_ms: saved
                    .at
                    .as_deref()
                    .and_then(iso_ms)
                    .or_else(|| modified_ms(&pdf)),
                pdf,
                pages: saved.pages,
                by: saved.by,
                ..Built::default()
            };
        }
        let built = changed(&pdf);
        let log = pdf.strip_suffix(".pdf").map(|stem| format!("{stem}.log"));
        let pages = log
            .and_then(|log| bytes(&log, MAX_LOG_BYTES))
            .and_then(|log| pages(&String::from_utf8_lossy(&log)));
        // The sources LaTeX reads: the paper's own files and its exhibits'.
        let sources = map.paper.iter().flat_map(|paper| paper.files.iter()).chain(
            map.exhibits
                .iter()
                .flat_map(|exhibit| exhibit.files.iter())
                .filter(|file| file.exists)
                .map(|file| &file.path),
        );
        // Every build writes a PDF with new bytes, so for a PDF a source
        // committed later is one it was not built from.
        let dated = paths::extension(&pdf) == "pdf";
        let newest = built.and_then(|built| {
            sources
                .filter_map(|path| {
                    Some((
                        fresh::compare(changed(path)?, built, &context.lineage),
                        path,
                    ))
                })
                .filter(|(found, _)| match found.order {
                    fresh::Order::Behind => true,
                    fresh::Order::Unknown => dated && found.cause_ms > found.result_ms,
                    fresh::Order::Current => false,
                })
                .map(|(found, path)| (found.cause_ms, path))
                .max()
        });
        Built {
            pdf,
            pages,
            built_ms: built
                .filter(|built| !built.undated)
                .map(|built| built.content_ms()),
            behind: newest.map(|(_, path)| path.clone()),
            behind_ms: newest.map(|(changed, _)| changed),
            by: None,
        }
    });
    Ok(FolderRead {
        view: ProjectMapView {
            map,
            built,
            read_at: now(),
        },
        grids,
        git,
    })
}

/// Remember each table as a reading saw it, so the next change to it can be
/// seen. What is kept is read again here: a dismissal may have been kept while
/// the folder was read.
fn keep_tables(store: &Store, workspace_id: &str, grids: HashMap<String, Grid>) {
    let _turn = kept_turn();
    let mut kept = kept(store, workspace_id);
    let mut changed = false;
    let now = std::time::SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .ok()
        .and_then(|since| u64::try_from(since.as_millis()).ok())
        .unwrap_or(0);
    let shown: HashSet<String> = grids.keys().cloned().collect();
    for (path, grid) in grids {
        let readings = kept.tables.entry(path.clone()).or_default();
        let new = readings.first() != Some(&grid);
        if new {
            readings.insert(0, grid);
            readings.truncate(EARLIER_TABLES + 1);
        }
        let seen = kept.seen.entry(path).or_default();
        if new || now.saturating_sub(*seen) >= SEEN_STEP_MS {
            changed = true;
            *seen = now;
        }
    }
    // Tables the paper no longer shows are forgotten first, the one shown
    // longest ago first.
    let extra = kept.tables.len().saturating_sub(MAX_TABLES);
    if extra > 0 {
        let mut order: Vec<_> = kept
            .tables
            .keys()
            .map(|path| {
                let seen = kept.seen.get(path).copied().unwrap_or(0);
                (shown.contains(path), seen, path.clone())
            })
            .collect();
        order.sort_unstable();
        for (_, _, path) in order.into_iter().take(extra) {
            kept.tables.remove(&path);
        }
        changed = true;
    }
    let times = kept.seen.len();
    kept.seen.retain(|path, _| kept.tables.contains_key(path));
    changed |= kept.seen.len() != times;
    if changed {
        // Nothing is lost if this fails but the memory of one reading.
        let _ = keep(store, workspace_id, &kept);
    }
}

/// The map's readings of one generated table, newest first.
pub fn earlier_tables(store: &Store, workspace_id: &str, path: &str) -> Vec<Grid> {
    kept(store, workspace_id)
        .tables
        .remove(path)
        .unwrap_or_default()
}

/// Read the project's map as its folder is now, in one step with the store
/// held. The command takes the three steps apart.
#[cfg(test)]
pub fn inspect(store: &Store, workspace_id: &str) -> WorkbenchResult<ProjectMapView> {
    let found = prepare(store, workspace_id)?.read_map(Instant::now())?;
    let view = found.remember(store);
    super::writing::record_words(store, workspace_id, &view);
    Ok(view)
}

/// Dismiss one number note, or bring it back.
pub fn dismiss(
    store: &Store,
    workspace_id: &str,
    key: &str,
    dismissed: bool,
) -> WorkbenchResult<()> {
    valid_id(workspace_id)?;
    root(store, workspace_id)?;
    if key.len() != 16 || !key.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return Err(WorkbenchError::invalid("Unknown number note"));
    }
    let _turn = kept_turn();
    let mut kept = kept(store, workspace_id);
    kept.dismissed.retain(|other| other != key);
    if dismissed {
        kept.dismissed.push(key.to_owned());
        let extra = kept.dismissed.len().saturating_sub(MAX_DISMISSED);
        kept.dismissed.drain(..extra);
    }
    keep(store, workspace_id, &kept)
}

/// The checks Pipeline can make from the folder alone.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectChecksView {
    pub checks: Vec<checks::Check>,
    /// What these checks are, and are not, evidence of.
    pub meaning: String,
    pub checked_at: String,
}

/// The map's checks and the replication package's, in one step with the store
/// held. Nothing is run.
#[cfg(test)]
pub fn inspect_checks(store: &Store, workspace_id: &str) -> WorkbenchResult<ProjectChecksView> {
    let found = prepare(store, workspace_id)?.read_checks(Instant::now())?;
    Ok(found.remember(store))
}

#[cfg(test)]
#[path = "inspect_tests.rs"]
mod tests;
