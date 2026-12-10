//! Local-first Dropbox folder synchronization. No shared live database or last-writer wins.
use crate::workbench::store::{Store, WorkbenchError, WorkbenchResult};
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::path::Path;

mod blobs;
mod engine;
mod history;
mod protocol;
mod records;
#[cfg(test)]
mod reliability_tests;
#[cfg(test)]
mod tests;
mod transcripts;
mod transport;
pub use engine::{cycle, ResolveRequest};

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
    pub pending: Vec<String>,
    pub unpublished: usize,
    pub received: usize,
    pub published: usize,
}
pub fn config(connection: &Connection) -> WorkbenchResult<Option<Config>> {
    connection.query_row("SELECT folder,device_id,device_name,enabled,last_sync_at FROM sync_config WHERE singleton=1",[],|r|Ok(Config{folder:r.get(0)?,device_id:r.get(1)?,device_name:r.get(2)?,enabled:r.get(3)?,last_sync_at:r.get(4)?})).optional().map_err(err)
}
pub fn configure(store: &Store, request: ConfigureRequest) -> WorkbenchResult<Status> {
    let name = request.device_name.trim();
    if name.is_empty() || name.len() > 120 {
        return Err(WorkbenchError::invalid(
            "Enter a device name up to 120 bytes.",
        ));
    }
    let connection = store.connection()?;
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
    let device = previous
        .as_ref()
        .map(|c| c.device_id.clone())
        .unwrap_or(crate::workbench::store::operation_suffix()?);
    if previous.as_ref().is_some_and(|c| c.folder != folder) {
        // Reconnecting a moved or renamed Dropbox folder is allowed when it
        // holds this library's revisions; switching to another library is not.
        let mut statement = connection
            .prepare("SELECT id FROM sync_versions WHERE published=1")
            .map_err(err)?;
        let published = statement
            .query_map([], |r| r.get::<_, String>(0))
            .map_err(err)?
            .collect::<Result<Vec<_>, _>>()
            .map_err(err)?;
        let history: i64 = connection
            .query_row("SELECT COUNT(*) FROM sync_versions", [], |r| r.get(0))
            .map_err(err)?;
        if history > 0 && !transport::same_library(Path::new(&folder), &published) {
            return Err(WorkbenchError::invalid("This folder doesn't hold this computer's sync library. Choose the Dropbox folder you synced with before, or the folder it was moved to; changing sync libraries is not supported."));
        }
    }
    // Sync knows computers, not people: joining a library merges this whole
    // library into it, every project and conversation. A coauthor's shared
    // folder would do the same, so joining one is a choice, never a default.
    if choosing && !request.join_existing && transport::holds_revisions(Path::new(&folder)) {
        let history: i64 = connection
            .query_row("SELECT COUNT(*) FROM sync_versions", [], |r| r.get(0))
            .map_err(err)?;
        if history == 0 {
            return Err(WorkbenchError {
                code: EXISTING_LIBRARY.into(),
                message: "This folder already holds a Pipeline sync library. Join it only if it is your own, from another of your computers: this computer's projects and conversations will merge with everything in it. To share a project with a coauthor, use Git or Share project instead.".into(),
                retryable: false,
                recovery: None,
                transient: false,
            });
        }
    }
    connection.execute("INSERT INTO sync_config(singleton,folder,device_id,device_name,enabled) VALUES(1,?1,?2,?3,?4) ON CONFLICT(singleton) DO UPDATE SET folder=excluded.folder,device_name=excluded.device_name,enabled=excluded.enabled",params![folder,device,name,request.enabled]).map_err(err)?;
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
/// the pass, which holds the database and every turn, finds them copied.
/// Each is remembered as it lands. Paused or unset sync copies nothing.
pub fn export_files(store: &Store) -> WorkbenchResult<()> {
    let connection = store.connection()?;
    let Some(config) = config(&connection)?.filter(|c| c.enabled) else {
        return Ok(());
    };
    // Checked as the pass checks it. Saving the folder's current spelling is
    // left to the pass.
    let root = transport::available(Path::new(&config.folder))?;
    let mut exporter = blobs::Exporter::new(store, &root)?;
    records::export_files(&mut exporter, &connection)
}
