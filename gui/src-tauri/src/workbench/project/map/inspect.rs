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
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock, PoisonError};
use std::time::Instant;

mod git_times;
mod kept;
mod listing;

pub(crate) use git_times::GitTimes;
#[cfg(test)]
use git_times::{commits, Commits};
use kept::keep_tables;
pub use kept::{dismiss, earlier_tables};
pub(super) use kept::{keep, kept, kept_turn, Kept};
#[cfg(test)]
use kept::{kept_path, MAX_TABLES};
pub(super) use listing::MAX_WORD_BYTES;
#[cfg(test)]
use listing::{iso_ms, pages, DATA_CUT, LISTING_CUT};
pub(crate) use listing::{read_listing, FolderRead, Inputs, Linked};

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
        Ok(Found {
            workspace_id,
            value: ProjectChecksView {
                checks: checks::with_replication(&view.map, &folder),
                meaning: checks::MEANING.into(),
                checked_at: now(),
            },
            grids,
        })
    }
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

/// Read the project's map as its folder is now, in one step with the store
/// held. The command takes the three steps apart.
#[cfg(test)]
pub fn inspect(store: &Store, workspace_id: &str) -> WorkbenchResult<ProjectMapView> {
    let found = prepare(store, workspace_id)?.read_map(Instant::now())?;
    let view = found.remember(store);
    super::writing::record_words(store, workspace_id, &view);
    Ok(view)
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
