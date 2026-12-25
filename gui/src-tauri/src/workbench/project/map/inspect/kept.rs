//! What a project keeps between readings, in one small file: earlier readings of
//! each table, dismissed number notes, and the paper's words by day.
use super::{err, root, valid_id, Grid, Store, WorkbenchError, WorkbenchResult};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs;
use std::path::PathBuf;
use std::time::UNIX_EPOCH;

/// Earlier readings kept for each generated table, besides the newest.
const EARLIER_TABLES: usize = 5;

/// Tables remembered for one project, and dismissals.
pub(super) const MAX_TABLES: usize = 400;

/// How stale the time a table was last shown may grow before a reading that
/// changed nothing else renews it, so an unchanged paper is not rewritten on
/// every reading.
const SEEN_STEP_MS: u64 = 60 * 60 * 1000;

const MAX_DISMISSED: usize = 2_000;

/// What is kept between readings. Everything else is read again each time.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub(in crate::workbench::project::map) struct Kept {
    /// Readings of each generated table, newest first.
    pub(super) tables: BTreeMap<String, Vec<Grid>>,
    /// When a reading last showed each table, in milliseconds since 1970.
    /// A table kept before this was recorded has none and counts as oldest.
    pub(super) seen: BTreeMap<String, u64>,
    /// Number notes the researcher dismissed.
    pub(super) dismissed: Vec<String>,
    /// The paper's words on each day it was read, by local calendar day.
    pub(in crate::workbench::project::map) words: BTreeMap<String, usize>,
    /// The last day a reading looked for the paper, found or not.
    pub(in crate::workbench::project::map) words_checked: Option<String>,
}

pub(super) fn kept_path(store: &Store, workspace_id: &str) -> PathBuf {
    store
        .root_path()
        .join("project-map")
        .join(format!("{workspace_id}.json"))
}

pub(in crate::workbench::project::map) fn kept(store: &Store, workspace_id: &str) -> Kept {
    fs::read(kept_path(store, workspace_id))
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default()
}

/// Each change reads, changes and writes the whole file, so changes take
/// turns: otherwise a dismissal kept while a reading is remembered is lost.
/// One turn serves every project, since each change is one small write.
pub(in crate::workbench::project::map) fn kept_turn() -> std::sync::MutexGuard<'static, ()> {
    static TURN: std::sync::Mutex<()> = std::sync::Mutex::new(());
    TURN.lock().unwrap_or_else(|e| e.into_inner())
}

pub(in crate::workbench::project::map) fn keep(
    store: &Store,
    workspace_id: &str,
    kept: &Kept,
) -> WorkbenchResult<()> {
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

/// Remember each table as a reading saw it, so the next change to it can be
/// seen. What is kept is read again here: a dismissal may have been kept while
/// the folder was read.
pub(super) fn keep_tables(store: &Store, workspace_id: &str, grids: HashMap<String, Grid>) {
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
