//! Binds the project map to one project: its folder as listed now, its build
//! settings, its Git history, and the little that is kept between readings.

use super::super::version_control::Git;
use super::super::{
    decode, err, files, home_record, inventory, now, records_with_values, root, valid_id,
    ProjectHomeSettings,
};
use super::{checks, paths, Changed, Context, Folder, Grid, ProjectMap, SourceFile};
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
const MAX_DISMISSED: usize = 2_000;
/// Commits read for change times. Older files fall back to file times.
const MAX_COMMITS: &str = "3000";
/// LaTeX logs are text, but a long run writes more than a source file holds.
const MAX_LOG_BYTES: usize = 16 * 1024 * 1024;
/// A PDF this much older than a source is behind it.
const SLACK_MS: u64 = 2_000;
/// Said when the folder's listing stopped at its limits.
const LISTING_CUT: &str =
    "The folder holds more files than one reading lists, so part of it was not read: tables, figures and scripts there may not appear here. Leave large data folders out in Project settings.";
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
struct Kept {
    /// Readings of each generated table, newest first.
    tables: BTreeMap<String, Vec<Grid>>,
    /// Number notes the researcher dismissed.
    dismissed: Vec<String>,
}

fn kept_path(store: &Store, workspace_id: &str) -> PathBuf {
    store
        .root_path()
        .join("project-map")
        .join(format!("{workspace_id}.json"))
}

fn kept(store: &Store, workspace_id: &str) -> Kept {
    fs::read(kept_path(store, workspace_id))
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default()
}

fn keep(store: &Store, workspace_id: &str, kept: &Kept) -> WorkbenchResult<()> {
    let path = kept_path(store, workspace_id);
    let folder = path.parent().expect("a file in a folder");
    fs::create_dir_all(folder).map_err(err)?;
    // Written beside and renamed, so a reader never sees half a file.
    let partial = folder.join(format!("{workspace_id}.{}.partial", std::process::id()));
    fs::write(&partial, serde_json::to_vec(kept).map_err(err)?).map_err(err)?;
    fs::rename(&partial, &path).map_err(|error| {
        let _ = fs::remove_file(&partial);
        err(error)
    })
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

/// The newest commit of each path in `git log --name-only -z` output written
/// with `--format=%x01%ct`. The log is newest first.
fn commits(log: &[u8]) -> HashMap<String, u64> {
    let mut found = HashMap::new();
    let mut time = None;
    for field in log.split(|byte| *byte == 0) {
        let field = String::from_utf8_lossy(field);
        let mut field = field.trim_matches('\n');
        if let Some(header) = field.strip_prefix('\u{1}') {
            let digits = header.bytes().take_while(u8::is_ascii_digit).count();
            time = header[..digits]
                .parse::<u64>()
                .ok()
                .map(|seconds| seconds * 1_000);
            field = header[digits..].trim_matches('\n');
        }
        if let (false, Some(time)) = (field.is_empty(), time) {
            found.entry(field.to_owned()).or_insert(time);
        }
    }
    found
}

/// What Git says of when the folder's files last changed.
struct History {
    /// When each committed and unchanged file was last committed.
    times: HashMap<String, u64>,
    /// The clone holds only its newest commits, so older times are not there.
    shallow: bool,
}

/// `None` when the folder is not in a repository, has no commit, or Git
/// cannot be read. Git is only ever asked to read. Whether the clone is
/// shallow costs one more process, so it is asked only when `ask_shallow`.
fn history(root: &Path, ask_shallow: bool) -> Option<History> {
    let git = Git::open(root)?;
    // Paths come back as the folder names them, whatever part of the
    // repository the folder is. The two reads are independent, so each Git
    // process runs while the other does.
    let (changed, log) = std::thread::scope(|scope| {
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
        let log = git.read_listing(&[
            "log",
            "--name-only",
            "--no-renames",
            "--relative",
            "-z",
            "--format=%x01%ct",
            "-n",
            MAX_COMMITS,
        ]);
        (changed.join().ok().and_then(Result::ok), log.ok())
    });
    let (changed, log) = (changed?, log?);
    let mut times = commits(&log);
    for path in changed.split(|byte| *byte == 0) {
        times.remove(String::from_utf8_lossy(path).as_ref());
    }
    let shallow = ask_shallow
        && git
            .read_text(&["rev-parse", "--is-shallow-repository"])
            .is_ok_and(|answer| answer.trim() == "true");
    Some(History { times, shallow })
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
    /// Ask Git whether the clone is shallow, so the reader can say why
    /// older changes have no commit time.
    pub ask_shallow: bool,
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
    })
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
            let options = serde_json::json!({});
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
/// the paper and its slides show that the listing left out.
fn past_the_cut(map: &mut ProjectMap, on_disk: &dyn Fn(&str) -> bool) {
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
    map.coverage.notes.push(LISTING_CUT.into());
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
        ask_shallow: false,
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
        ask_shallow,
    } = inputs;
    // The listing stops at its limits, and a large data folder can use them up
    // before the listing reaches the code or the outputs.
    let cut = inventory::scan_limited(listing);
    let source: Vec<SourceFile> = listing
        .files
        .iter()
        .map(|file| SourceFile {
            path: file.path.clone(),
            size: file.size,
        })
        .collect();
    let sizes: HashMap<&str, u64> = source
        .iter()
        .map(|file| (file.path.as_str(), file.size))
        .collect();
    let safe = files::SafeRoot::open(root)?;
    // A file a cut listing left out is not missing until the disk says so.
    let on_disk = |path: &str| {
        if !cut || inventory::ignored(path, &ignored) {
            return false;
        }
        let stat = safe.stat(path).ok().flatten();
        stat.is_some_and(|stat| stat.kind != files::EntryKind::Folder)
    };
    let bytes = |path: &str, most: usize| -> Option<Vec<u8>> {
        if sizes.get(path).is_some_and(|size| *size > most as u64) {
            return None;
        }
        let (file, stat) = safe.open_read(path).ok()??;
        if stat.kind != files::EntryKind::File
            || stat.size > most as u64
            || files::ensure_available(&file).is_err()
        {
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
            let file_ms = modified_ms(root, &file.path)?;
            let changed = Changed {
                file_ms,
                commit_ms: None,
            };
            Some((file.path.clone(), changed))
        })
        .collect();
    let mut context = Context {
        root: main,
        separate_paper: None,
        aux_folders: expected_pdf
            .as_deref()
            .map(|pdf| paths::folder(pdf).to_owned())
            .into_iter()
            .collect(),
        changed: word_times,
        earlier_tables: tables.into_iter().collect(),
        dismissed,
    };
    // Git is read while the folder is parsed: nearly every paper's exhibits or
    // scripts need its commit times, and the two take about as long. It is
    // joined below even when no state needs it, so no Git process outlives
    // the reading.
    let git_root = root.to_path_buf();
    let reading_git = std::thread::spawn(move || history(&git_root, ask_shallow));
    let (mut map, grids) = super::read_outputs(&folder, Some(&raw), &context, selected_only);
    let history = reading_git.join().ok().flatten();
    if cut {
        past_the_cut(&mut map, &on_disk);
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
    let timed = super::timed_paths(&map);
    let mut git = GitTimes::NotAsked;
    if !timed.is_empty() {
        git = history
            .as_ref()
            .map_or(GitTimes::Unread, |history| GitTimes::Read {
                shallow: history.shallow,
            });
        for path in timed {
            if let Some(file_ms) = modified_ms(root, &path) {
                let commit_ms = history
                    .as_ref()
                    .and_then(|history| history.times.get(&path).copied());
                context.changed.insert(path, Changed { file_ms, commit_ms });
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
                    .or_else(|| modified_ms(root, &pdf)),
                pdf,
                pages: saved.pages,
                by: saved.by,
                ..Built::default()
            };
        }
        let built_ms = modified_ms(root, &pdf);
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
        let newest = built_ms.and_then(|built| {
            sources
                .filter_map(|path| Some((modified_ms(root, path)?, path)))
                .filter(|(changed, _)| *changed > built.saturating_add(SLACK_MS))
                .max()
        });
        Built {
            pdf,
            pages,
            built_ms,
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
    let mut kept = kept(store, workspace_id);
    let mut changed = false;
    for (path, grid) in grids {
        let readings = kept.tables.entry(path).or_default();
        if readings.first() != Some(&grid) {
            changed = true;
            readings.insert(0, grid);
            readings.truncate(EARLIER_TABLES + 1);
        }
    }
    // A table the paper no longer shows is forgotten with the oldest first.
    while kept.tables.len() > MAX_TABLES {
        changed = true;
        kept.tables.pop_first();
    }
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
pub fn inspect(store: &Store, workspace_id: &str) -> WorkbenchResult<ProjectMapView> {
    let found = prepare(store, workspace_id)?.read_map(Instant::now())?;
    Ok(found.remember(store))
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
pub fn inspect_checks(store: &Store, workspace_id: &str) -> WorkbenchResult<ProjectChecksView> {
    let found = prepare(store, workspace_id)?.read_checks(Instant::now())?;
    Ok(found.remember(store))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_newest_commit_of_each_path() {
        let log = b"\x011700000200\0\npaper/main.tex\0code/a.do\0\0\x011700000100\0\ncode/a.do\0out/t1.tex\0";
        let times = commits(log);
        assert_eq!(times["paper/main.tex"], 1_700_000_200_000);
        assert_eq!(times["code/a.do"], 1_700_000_200_000);
        assert_eq!(times["out/t1.tex"], 1_700_000_100_000);
        assert_eq!(times.len(), 3);
        assert!(commits(b"").is_empty());
        assert!(commits(b"stray\0").is_empty());
    }

    #[test]
    fn reads_the_page_count_from_a_wrapped_log_line() {
        let log = "This is pdfTeX\n(./main.aux)\nOutput written on build/a-rather-long-name-for-a-paper-that-wraps.pdf (4\n2 pages, 512345 bytes).\nTranscript written on main.log.\n";
        assert_eq!(pages(log), Some(42));
        assert_eq!(
            pages("Output written on main.pdf (1 page, 9 bytes)."),
            Some(1)
        );
        assert_eq!(pages("No pages of output."), None);
    }

    fn write(root: &Path, path: &str, text: &str) {
        let file = root.join(path);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file, text).unwrap();
    }

    const PAPER: &str = r"\documentclass{article}
\begin{document}
\section{Results}
The effect is 0.250, as Table~\ref{tab:main} shows.
\begin{table}\caption{Main result}\label{tab:main}
\input{../output/t1}
\end{table}
\end{document}
";

    fn table(effect: &str) -> String {
        let rows = [
            r"\begin{tabular}{lc}",
            r" & (1) \\",
            "Effect & EFFECT \\\\",
            r"\end{tabular}",
            "",
        ];
        rows.join("\n").replace("EFFECT", effect)
    }

    #[test]
    fn reads_a_project_and_remembers_its_tables() {
        let f = super::super::super::test_support::fixture();
        write(
            &f.root,
            "code/make.do",
            "esttab using \"output/t1.tex\", replace\n",
        );
        write(&f.root, "paper/main.tex", PAPER);
        write(&f.root, "output/t1.tex", &table("0.250"));
        write(&f.root, "paper/main.pdf", "%PDF");
        write(
            &f.root,
            "paper/main.log",
            "Output written on main.pdf (12 pages, 99 bytes).\n",
        );

        let first = inspect(&f.store, &f.ws).unwrap();
        assert_eq!(first.map.state, "ready");
        assert_eq!(first.map.paper.as_ref().unwrap().root, "paper/main.tex");
        let exhibit = &first.map.exhibits[0];
        assert_eq!(exhibit.files[0].path, "output/t1.tex");
        assert_eq!(exhibit.files[0].producers[0].script, "code/make.do");
        assert!(exhibit.files[0].changed_ms.is_some());
        assert_eq!(exhibit.state.state, "current");
        assert_eq!(first.map.numbers[0].status, "matches");
        let built = first.built.as_ref().unwrap();
        assert_eq!(
            (built.pdf.as_str(), built.pages),
            ("paper/main.pdf", Some(12))
        );
        // The view is one object: the map's fields beside the project's.
        let json = serde_json::to_value(&first).unwrap();
        assert_eq!(json["state"], "ready");
        assert_eq!(json["built"]["pages"], 12);
        assert_eq!(
            json["exhibits"][0]["files"][0]["producers"][0]["match"],
            "path"
        );

        // The table is written again with another estimate; the text is not.
        write(&f.root, "output/t1.tex", &table("0.310"));
        let second = inspect(&f.store, &f.ws).unwrap();
        let changed: Vec<_> = second
            .map
            .numbers
            .iter()
            .filter(|note| note.status == "changed")
            .collect();
        assert_eq!(changed.len(), 1);
        assert_eq!(
            (changed[0].value.as_str(), changed[0].now.as_deref()),
            ("0.250", Some("0.310"))
        );
        let found = inspect_checks(&f.store, &f.ws).unwrap();
        let numbers = found
            .checks
            .iter()
            .find(|check| check.id == "numbers")
            .unwrap();
        assert_eq!(numbers.status, "attention");
        assert!(found
            .checks
            .iter()
            .any(|check| check.group == "replication"));

        let key = changed[0].key.clone();
        dismiss(&f.store, &f.ws, &key, true).unwrap();
        let third = inspect(&f.store, &f.ws).unwrap();
        assert!(third
            .map
            .numbers
            .iter()
            .all(|note| note.status != "changed"));
        dismiss(&f.store, &f.ws, &key, false).unwrap();
        let fourth = inspect(&f.store, &f.ws).unwrap();
        assert!(fourth
            .map
            .numbers
            .iter()
            .any(|note| note.status == "changed"));
        assert!(dismiss(&f.store, &f.ws, "../x", true).is_err());
    }

    #[test]
    fn a_quarto_paper_was_built_when_it_was_rendered() {
        let f = super::super::super::test_support::fixture();
        write(
            &f.root,
            "paper.qmd",
            "---\ntitle: A\n---\n\n# Results\n\nText.\n",
        );
        write(&f.root, "paper.pdf", "%PDF");
        let view = inspect(&f.store, &f.ws).unwrap();
        assert_eq!(view.map.paper.as_ref().unwrap().format, "quarto");
        let built = view.built.unwrap();
        assert_eq!(built.pdf, "paper.pdf");
        assert!(built.built_ms.is_some());
        assert_eq!(built.by, None);
    }

    #[test]
    fn a_word_paper_was_built_when_it_was_saved() {
        use std::io::Write as _;
        let f = super::super::super::test_support::fixture();
        let parts = [
            (
                "word/document.xml",
                r#"<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:body><w:p><w:pPr><w:pStyle w:val="Heading1"/></w:pPr><w:r><w:t>Results</w:t></w:r></w:p></w:body></w:document>"#,
            ),
            (
                "docProps/core.xml",
                r#"<cp:coreProperties xmlns:cp="c" xmlns:dcterms="t"><cp:lastModifiedBy>J. Okafor</cp:lastModifiedBy><dcterms:modified>2026-12-03T16:45:00Z</dcterms:modified></cp:coreProperties>"#,
            ),
            (
                "docProps/app.xml",
                "<Properties><Pages>14</Pages></Properties>",
            ),
        ];
        let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        for (name, text) in parts {
            zip.start_file(name, zip::write::SimpleFileOptions::default())
                .unwrap();
            zip.write_all(text.as_bytes()).unwrap();
        }
        let docx = zip.finish().unwrap().into_inner();
        fs::write(f.root.join("draft.docx"), docx).unwrap();
        write(&f.root, "~$draft.docx", "locked");

        let view = inspect(&f.store, &f.ws).unwrap();
        let paper = view.map.paper.as_ref().unwrap();
        assert_eq!(
            (paper.root.as_str(), paper.format.as_str()),
            ("draft.docx", "word")
        );
        assert_eq!(view.map.sections[0].title, "Results");
        let built = view.built.unwrap();
        assert_eq!(built.pdf, "draft.docx");
        assert_eq!(built.pages, Some(14));
        assert_eq!(built.by.as_deref(), Some("J. Okafor"));
        assert_eq!(built.built_ms, iso_ms("2026-12-03T16:45:00Z"));
        assert_eq!(built.built_ms, Some(1_796_316_300_000));
    }

    #[test]
    fn an_empty_project_has_an_empty_map() {
        let f = super::super::super::test_support::fixture();
        let view = inspect(&f.store, &f.ws).unwrap();
        assert_eq!(view.map.state, "empty");
        assert!(view.built.is_none());
        assert!(inspect_checks(&f.store, &f.ws).unwrap().checks.is_empty());
    }

    #[test]
    fn one_reading_serves_the_requests_made_before_it_began() {
        let f = super::super::super::test_support::fixture();
        write(&f.root, "paper/main.tex", PAPER);
        write(&f.root, "output/t1.tex", &table("0.250"));
        let asked = Instant::now();
        let prepared = prepare(&f.store, &f.ws).unwrap();
        // The map and the checks, asked for together, take one reading.
        let first = board(prepared.clone(), asked);
        let second = board(prepare(&f.store, &f.ws).unwrap(), asked);
        assert!(Arc::ptr_eq(&first, &second));
        let one = first.result.get_or_init(|| read_folder(&first.prepared));
        let two = second
            .result
            .get_or_init(|| panic!("the folder was read twice"));
        assert_eq!(
            one.as_ref().unwrap().view.read_at,
            two.as_ref().unwrap().view.read_at
        );

        // A request made after the reading began reads again: the reading may
        // have missed the change the request was made for.
        std::thread::sleep(std::time::Duration::from_millis(5));
        let late = board(prepared.clone(), Instant::now());
        assert!(!Arc::ptr_eq(&first, &late));
        // So does a request with other settings.
        let mut other = prepared.clone();
        other.kept.dismissed.push("0123456789abcdef".into());
        assert!(!Arc::ptr_eq(&late, &board(other, asked)));

        // A reading that has ended is no longer under way.
        let ended = prepared.shared(Instant::now()).unwrap();
        assert_eq!(ended.view.map.state, "ready");
        let flights = under_way().lock().unwrap();
        assert!(!flights.contains_key(&f.ws));
    }

    #[test]
    fn keeping_tables_keeps_a_dismissal_made_while_the_folder_was_read() {
        let f = super::super::super::test_support::fixture();
        write(&f.root, "paper/main.tex", PAPER);
        write(&f.root, "output/t1.tex", &table("0.250"));
        let found = prepare(&f.store, &f.ws)
            .unwrap()
            .read_map(Instant::now())
            .unwrap();
        dismiss(&f.store, &f.ws, "0123456789abcdef", true).unwrap();
        let view = found.remember(&f.store);
        assert_eq!(view.map.state, "ready");
        let kept = kept(&f.store, &f.ws);
        assert_eq!(kept.dismissed, ["0123456789abcdef"]);
        assert_eq!(kept.tables["output/t1.tex"].len(), 1);
    }

    #[test]
    fn a_file_past_the_listing_limit_is_not_called_missing() {
        let f = super::super::super::test_support::fixture();
        let paper = r"\documentclass{article}
\begin{document}
\section{Results}
Tables~\ref{tab:main} and~\ref{tab:more}.
\begin{table}\caption{Main result}\label{tab:main}
\input{../analysis/t1}
\end{table}
\begin{table}\caption{More}\label{tab:more}
\input{../analysis/t2}
\end{table}
\end{document}
";
        write(&f.root, "paper/main.tex", paper);
        write(&f.root, "analysis/t1.tex", &table("0.250"));
        // Folders are listed from the end of the alphabet, so a data folder
        // this large fills the listing before `analysis` is reached.
        fs::create_dir(f.root.join("data")).unwrap();
        for at in 0..super::super::super::MAX_FILES {
            fs::write(f.root.join(format!("data/{at}.csv")), "").unwrap();
        }

        let view = inspect(&f.store, &f.ws).unwrap();
        assert!(!view.map.coverage.complete);
        assert!(view
            .map
            .coverage
            .notes
            .iter()
            .any(|note| note == LISTING_CUT));
        let shown: Vec<(&str, bool)> = view
            .map
            .exhibits
            .iter()
            .flat_map(|exhibit| exhibit.files.iter())
            .map(|file| (file.path.as_str(), file.exists))
            .collect();
        // The first is on disk past the cut; the second is not on disk at all.
        assert_eq!(
            shown,
            [("analysis/t1.tex", true), ("analysis/t2.tex", false)]
        );
        let states: Vec<&str> = view
            .map
            .exhibits
            .iter()
            .map(|exhibit| exhibit.state.state.as_str())
            .collect();
        assert_eq!(states, ["not_in_code", "missing"]);
        let found = checks::from_map(&view.map);
        let missing = found
            .iter()
            .find(|check| check.id == "exhibit_files")
            .unwrap();
        assert_eq!(missing.evidence.len(), 1);
        assert_eq!(missing.evidence[0].exhibit.as_deref(), Some("e2"));
    }
}
