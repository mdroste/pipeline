//! The project map read straight from a folder, with no project behind it.
//!
//! `pipeline-cli project` asks what the Overview knows about a folder, on a
//! machine that may hold no Pipeline data at all, such as a CI runner. This
//! lists and reads the folder as `map/inspect.rs` does for a project: the same
//! exclusions and size limits, the same file times and Git commit times.
//!
//! Nothing is written, to the folder or to the store. When a project in the
//! app has the folder attached, the table readings and dismissals it keeps
//! under `project-map/` are read, so a number in the text whose table cell
//! changed can still be seen. Project settings are not read: the main paper
//! is the one the caller names, or the one the map picks.
//!
//! The folder is read by `map::read_listing`, the reader the app uses for a
//! project, so every paper format, state and time the Overview shows is read
//! here the same way, and a listing cut short at its limits is said so. This module adds only what a bare folder needs: finding
//! a project that has it attached, and saying what could not be compared.

use super::map::{self, checks, GitTimes, Grid, Inputs, ProjectMapView};
use super::{inventory, now, valid_id};
use rusqlite::{Connection, OpenFlags};
use serde::Deserialize;
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

/// What the checks are, and are not, evidence of.
const MEANING: &str = "Read from the files as they are now; nothing was run. A check that passes does not show that a result is right.";

/// A folder's map, and what the reading could use from outside the folder.
#[derive(Debug)]
pub struct FolderReading {
    pub view: ProjectMapView,
    /// Whether a project in the app has this folder attached, so the table
    /// readings it keeps were there to compare with.
    pub remembered: bool,
}

/// The checks Pipeline can make from the folder alone.
#[derive(Debug)]
pub struct FolderChecks {
    pub checks: Vec<checks::Check>,
    pub meaning: String,
    pub checked_at: String,
}

#[derive(Debug)]
pub struct FolderError {
    /// The request named something that is not there, as opposed to a read
    /// that failed.
    pub invalid: bool,
    pub message: String,
}

/// What a project keeps between readings, as `map/inspect.rs` writes it.
#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct Kept {
    tables: BTreeMap<String, Vec<Grid>>,
    dismissed: Vec<String>,
}

/// The store's folder on this computer, when there is one. Looking makes
/// nothing: a computer with no Pipeline data is left that way.
pub fn default_store() -> Option<PathBuf> {
    // A debug build follows the disposable store, as the store itself does.
    #[cfg(debug_assertions)]
    if let Some(path) = std::env::var_os("PIPELINE_WORKBENCH_DEV_ROOT") {
        return Some(PathBuf::from(path)).filter(|path| path.is_absolute());
    }
    // `data_root` makes the default data folder, so ask only when it is there.
    if !crate::storage::local_root().ok()?.is_dir() {
        return None;
    }
    let store = crate::storage::data_root().ok()?.join("workbench");
    store.join("research.sqlite3").is_file().then_some(store)
}

/// The project whose folder has this identity, from the store's database.
fn attached(store: &Path, identity: &str) -> Option<String> {
    let database = store.join("research.sqlite3");
    if !database.is_file() {
        return None;
    }
    // `immutable` reads the file as it lies: no lock is taken, and no journal
    // or shared-memory file is made beside it. A change the app has not yet
    // folded into the file is missed, which costs one comparison at most.
    let mut path = crate::external_path::display_path(&database).replace('\\', "/");
    if !path.starts_with('/') {
        path.insert(0, '/');
    }
    let path = path
        .replace('%', "%25")
        .replace('?', "%3f")
        .replace('#', "%23");
    let connection = Connection::open_with_flags(
        format!("file://{path}?immutable=1"),
        OpenFlags::SQLITE_OPEN_READ_ONLY
            | OpenFlags::SQLITE_OPEN_URI
            | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .ok()?;
    let id: String = connection
        .query_row(
            "SELECT id FROM workspaces WHERE root_identity = ?1
             ORDER BY archived_at IS NOT NULL, updated_at DESC LIMIT 1",
            [identity],
            |row| row.get(0),
        )
        .ok()?;
    valid_id(&id).ok().map(|()| id)
}

/// What the project attached to `root` keeps, or `None` when no project is.
fn kept(store: &Path, root: &Path) -> Option<Kept> {
    let identity = crate::workbench::store::root_identity(root).ok()?;
    let id = attached(store, &identity)?;
    // A project whose Overview was never opened has kept nothing yet.
    Some(
        fs::read(store.join("project-map").join(format!("{id}.json")))
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default(),
    )
}

/// Read the map of the folder at `root` as it is now. `main` names the
/// paper's main file by its path in the folder; `store` is the store's folder,
/// when the computer has one.
pub fn read(
    root: &Path,
    main: Option<&str>,
    store: Option<&Path>,
) -> Result<FolderReading, FolderError> {
    let failed = |error: crate::workbench::store::WorkbenchError| FolderError {
        invalid: false,
        message: error.message,
    };
    let listing = inventory::listing_at(root, &[], true).map_err(failed)?;
    let main = main
        .map(|named| {
            listing
                .files
                .iter()
                .find(|file| file.path.eq_ignore_ascii_case(named))
                .map(|file| file.path.clone())
                .ok_or_else(|| FolderError {
                    invalid: true,
                    message: format!(
                        "{named} is not among the files Pipeline reads in this folder"
                    ),
                })
        })
        .transpose()?;
    if main
        .as_deref()
        .is_some_and(|path| !map::supported_paper_root(path))
    {
        return Err(FolderError {
            invalid: true,
            message: "Choose a TeX, Quarto, R Markdown, or Word manuscript for --root".into(),
        });
    }
    let selected = main.clone();
    let kept = store.and_then(|store| kept(store, root));
    let attached = kept.is_some();
    let kept = kept.unwrap_or_default();
    let histories: Vec<_> = kept
        .tables
        .iter()
        .filter(|(_, grids)| {
            grids
                .iter()
                .any(|g| g.rows.iter().any(|r| !r.cells.is_empty()))
        })
        .map(|(path, _)| path.clone())
        .collect();
    let read = map::read_listing(
        root,
        &listing,
        Inputs {
            main,
            tables: kept.tables,
            dismissed: kept.dismissed,
            ..Inputs::default()
        },
    )
    .map_err(failed)?;
    let remembered = histories.iter().any(|path| read.grids.contains_key(path));
    let mut view = read.view;
    if let Some(selected) = selected {
        if view
            .map
            .paper
            .as_ref()
            .is_none_or(|paper| paper.root != selected || paper.files.is_empty())
        {
            return Err(FolderError {
                invalid: true,
                message: format!("Could not read the selected manuscript {selected}"),
            });
        }
    }
    let mut notes = Vec::new();
    match read.git {
        GitTimes::Unread => notes.push(
            "No Git history was read for this folder, so file times were compared.",
        ),
        GitTimes::Read { shallow: true } => notes.push(
            "This is a shallow clone, so Git cannot date a change older than the commits it fetched. Fetch the full history to compare times.",
        ),
        GitTimes::NotAsked | GitTimes::Read { shallow: false } => {}
    }
    if view.map.paper.is_some() && !remembered {
        notes.push(if attached { "Numbers in the text were not checked against earlier tables. This project has no usable saved table readings." } else {
            "Numbers in the text were not checked. That check compares each table with the earlier versions a project in the app keeps, and no project on this computer was found for this folder."
        });
    }
    view.map
        .coverage
        .notes
        .extend(notes.into_iter().map(str::to_owned));
    Ok(FolderReading { view, remembered })
}

/// The map's checks and the replication package's, for a folder already
/// read. Nothing is run.
pub fn checks(root: &Path, reading: &FolderReading) -> FolderChecks {
    let map = &reading.view.map;
    let mut found = checks::from_map(map);
    if !reading.remembered {
        // With no earlier table to compare, this one could only ever pass.
        found.retain(|check| check.id != "numbers");
    }
    if !map.scripts.is_empty() {
        let options = serde_json::json!({ "main_script": map.roles.main_script });
        match crate::pipeline::analyzers::replication::run(root, &options) {
            Ok(report) => found.extend(checks::from_replication(&report)),
            Err(message) => found.push(checks::unread("replication", message)),
        }
    }
    FolderChecks {
        checks: found,
        meaning: MEANING.into(),
        checked_at: now(),
    }
}

#[cfg(test)]
#[path = "folder_map_tests.rs"]
mod tests;
