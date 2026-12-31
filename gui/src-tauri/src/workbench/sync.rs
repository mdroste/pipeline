//! Local-first Dropbox folder synchronization. No shared live database or last-writer wins.
//! A pass reports records that couldn't sync in `Status::pending` and routine
//! catching up during a large sync in `Status::progress`; only the first asks
//! for the researcher's attention.
//!
//! One sync is four steps. `export_files` copies this computer's files into the
//! folder, `Incoming` holds what the others sent once their files are here,
//! `pass` combines the records, and `publish` writes what is new, a batch at a
//! time. Only the pass holds the database and every conversation. The caller,
//! `commands::sync`, runs one sync at a time.
//!
//! `gui/src/hooks/useDropboxSync.ts` decides when a pass runs, and
//! `commands::sync_before_exit` runs the last one. `merge` combines changes to
//! different fields of one record; `devices` tells how current each computer is.
use crate::workbench::store::{Store, WorkbenchError, WorkbenchResult};
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::path::Path;

mod blobs;
mod devices;
#[cfg(test)]
mod devices_tests;
mod engine;
mod history;
mod identity;
mod locks;
mod merge;
#[cfg(test)]
mod merge_tests;
mod outbox;
mod protocol;
mod records;
#[cfg(test)]
mod reliability_tests;
#[cfg(test)]
mod sharing_tests;
#[cfg(test)]
mod tests;
mod transcripts;
mod transport;
pub use engine::{copy_files, pass, receive, Incoming, ResolveRequest};
#[cfg(test)]
pub use engine::{cycle, gather, last_pass};
pub use outbox::{publish, Published};

fn err(error: impl std::fmt::Display) -> WorkbenchError {
    WorkbenchError::storage("Dropbox sync", error)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Config {
    pub folder: String,
    pub device_id: String,
    pub device_name: String,
    pub enabled: bool,
    pub last_sync_at: Option<String>,
}
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ConfigureRequest {
    pub folder: Option<String>,
    pub device_name: String,
    pub enabled: bool,
    /// The researcher confirmed that a folder already holding a library is
    /// their own, from another of their computers.
    #[serde(default)]
    pub join_existing: bool,
}

/// The error code for a folder that already holds a library this computer
/// has never synced with. The settings page asks before joining it.
pub const EXISTING_LIBRARY: &str = "sync_existing_library";
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VersionSummary {
    pub id: String,
    pub device_id: String,
    pub device_name: String,
    pub created_at: String,
    pub deleted: bool,
    pub preview: String,
}
impl From<&protocol::Version> for VersionSummary {
    fn from(v: &protocol::Version) -> Self {
        Self {
            id: v.id.clone(),
            device_id: v.device_id.clone(),
            device_name: v.device_name.clone(),
            created_at: v.created_at.clone(),
            deleted: v.value.is_null(),
            preview: serde_json::to_string_pretty(&v.value)
                .unwrap_or_default()
                .chars()
                .take(2000)
                .collect(),
        }
    }
}
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Conflict {
    pub kind: String,
    pub entity_id: String,
    pub title: String,
    pub heads: Vec<String>,
    pub versions: Vec<VersionSummary>,
}
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DeviceLayout {
    pub device_id: String,
    pub device_name: String,
    pub created_at: String,
    pub version_id: String,
}
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    pub config: Option<Config>,
    pub conflicts: Vec<Conflict>,
    pub conflict_count: usize,
    pub devices: Vec<DeviceLayout>,
    /// How current each other computer is.
    pub computers: Vec<devices::Computer>,
    /// Records that couldn't sync or are waiting on something from Dropbox.
    pub pending: Vec<String>,
    /// Routine catching up after a pass: work left for the next passes of a
    /// large sync. Never a problem by itself.
    pub progress: Vec<String>,
    pub unpublished: usize,
    pub received: usize,
    pub published: usize,
}
pub fn config(connection: &Connection) -> WorkbenchResult<Option<Config>> {
    connection.query_row("SELECT folder,device_id,device_name,enabled,last_sync_at FROM sync_config WHERE singleton=1",[],|r|Ok(Config{folder:r.get(0)?,device_id:r.get(1)?,device_name:r.get(2)?,enabled:r.get(3)?,last_sync_at:r.get(4)?})).optional().map_err(err)
}
/// The settings of a computer that syncs, or why it doesn't.
fn active(connection: &Connection) -> WorkbenchResult<Config> {
    let config =
        config(connection)?.ok_or_else(|| WorkbenchError::invalid("Set up Dropbox sync first."))?;
    if !config.enabled {
        return Err(WorkbenchError::invalid(
            "Dropbox sync is paused. Resume it before syncing.",
        ));
    }
    Ok(config)
}
/// Whether sync is set up on this computer and not paused.
pub fn enabled(store: &Store) -> WorkbenchResult<bool> {
    Ok(config(&store.connection()?)?.is_some_and(|config| config.enabled))
}
pub fn configure(store: &Store, request: ConfigureRequest) -> WorkbenchResult<Status> {
    let name = request.device_name.trim();
    if name.is_empty() || name.len() > 120 {
        return Err(WorkbenchError::invalid(
            "Enter a device name up to 120 bytes.",
        ));
    }
    let mut database = store.connection()?;
    let connection = database
        .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
        .map_err(err)?;
    let previous = config(&connection)?;
    let choosing = request.folder.is_some();
    let folder = if let Some(folder) = request.folder {
        transport::prepare(store, Path::new(&folder))?
            .to_string_lossy()
            .into_owned()
    } else {
        previous
            .as_ref()
            .map(|c| c.folder.clone())
            .ok_or_else(|| WorkbenchError::invalid("Choose a Dropbox sync folder first."))?
    };
    // One that stopped syncing comes back as the same computer: `stop` leaves
    // its own report as the only one.
    let device = match &previous {
        Some(config) => config.device_id.clone(),
        None => connection
            .query_row("SELECT device_id FROM sync_devices LIMIT 1", [], |r| {
                r.get(0)
            })
            .optional()
            .map_err(err)?
            .map_or_else(crate::workbench::store::operation_suffix, Ok)?,
    };
    let bound = identity::bound(&connection)?;
    let library_id = if choosing {
        let root = Path::new(&folder);
        Some(identity::select(
            &connection,
            root,
            bound.as_deref(),
            previous.is_some(),
            request.join_existing,
        )?)
    } else {
        bound
    };
    connection.execute("INSERT INTO sync_config(singleton,folder,device_id,device_name,enabled,library_id) VALUES(1,?1,?2,?3,?4,?5) ON CONFLICT(singleton) DO UPDATE SET folder=excluded.folder,device_name=excluded.device_name,enabled=excluded.enabled,library_id=excluded.library_id",params![folder,device,name,request.enabled,library_id]).map_err(err)?;
    connection.commit().map_err(err)?;
    status(store)
}
/// Forgets the sync library on this computer. Its research and the folder both
/// stay, so setting up sync again is a first connection: records that are still
/// the same as the library's combine, and only the others ask for a review.
pub fn stop(store: &Store) -> WorkbenchResult<Status> {
    let mut connection = store.connection()?;
    let tx = connection.transaction().map_err(err)?;
    tx.execute_batch(
        "DELETE FROM sync_devices WHERE device_id NOT IN (SELECT device_id FROM sync_config);
         DELETE FROM sync_config; DELETE FROM sync_versions; DELETE FROM sync_applied; DELETE FROM sync_pruned;",
    )
    .map_err(err)?;
    tx.commit().map_err(err)?;
    status(store)
}
/// Takes another computer off the list of computers that sync.
pub fn forget_computer(store: &Store, device: &str) -> WorkbenchResult<Status> {
    let connection = store.connection()?;
    let config = active(&connection)?;
    if device == config.device_id {
        return Err(WorkbenchError::invalid(
            "To take this computer off the list, choose Stop syncing on this computer under Manage sync.",
        ));
    }
    let root = identity::verified_root(&connection, Path::new(&config.folder))?;
    devices::forget(&connection, &root, device)?;
    status(store)
}
/// Every stored revision with its value. Tests only: cycles use the index.
#[cfg(test)]
pub(super) fn versions(connection: &Connection) -> WorkbenchResult<Vec<protocol::Version>> {
    let mut statement = connection
        .prepare("SELECT body_json FROM sync_versions ORDER BY id")
        .map_err(err)?;
    let rows = statement
        .query_map([], |r| r.get::<_, String>(0))
        .map_err(err)?;
    rows.map(|row| serde_json::from_str(&row.map_err(err)?).map_err(err))
        .collect()
}
pub fn read_version(store: &Store, id: &str) -> WorkbenchResult<Value> {
    if !protocol::hash_id(id) {
        return Err(WorkbenchError::invalid("Invalid revision identifier."));
    }
    let text: String = store
        .connection()?
        .query_row(
            "SELECT body_json FROM sync_versions WHERE id=?1",
            [id],
            |r| r.get(0),
        )
        .map_err(err)?;
    let version: protocol::Version = serde_json::from_str(&text).map_err(err)?;
    Ok(version.value)
}
pub fn status(store: &Store) -> WorkbenchResult<Status> {
    let connection = store.connection()?;
    let config = config(&connection)?;
    history::summarize(
        &connection,
        config,
        &history::index(&connection, false)?,
        &history::baselines(&connection, false)?,
    )
}
/// Copies the files records refer to into the sync folder before a pass, so
/// the pass, which holds the database and every turn, finds them copied: the
/// pass reads no file itself. Each is remembered as it lands, and a file that
/// can't be copied is reported by the pass. Paused or unset sync copies nothing.
pub fn export_files(store: &Store) -> WorkbenchResult<()> {
    let connection = store.connection()?;
    let Some(config) = config(&connection)?.filter(|c| c.enabled) else {
        return Ok(());
    };
    // Checked as the pass checks it. Saving the folder's current spelling is
    // left to the pass.
    let root = identity::verified_root(&connection, Path::new(&config.folder))?;
    let mut exporter = blobs::Exporter::new(store, &root)?;
    records::export_files(&mut exporter, &connection)
}
