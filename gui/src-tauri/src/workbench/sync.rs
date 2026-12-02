//! Local-first Dropbox folder synchronization. No shared live database or last-writer wins.
use crate::workbench::store::{Store, WorkbenchError, WorkbenchResult};
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::path::Path;

mod engine;
mod protocol;
mod records;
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
}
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
    if previous.as_ref().is_some_and(|c| c.folder != folder)
        && connection
            .query_row("SELECT COUNT(*) FROM sync_versions", [], |r| {
                r.get::<_, i64>(0)
            })
            .map_err(err)?
            > 0
    {
        return Err(WorkbenchError::invalid("This library already has sync history. Reconnect its original Dropbox folder; changing sync libraries is not supported."));
    }
    connection.execute("INSERT INTO sync_config(singleton,folder,device_id,device_name,enabled) VALUES(1,?1,?2,?3,?4) ON CONFLICT(singleton) DO UPDATE SET folder=excluded.folder,device_name=excluded.device_name,enabled=excluded.enabled",params![folder,device,name,request.enabled]).map_err(err)?;
    status(store)
}
pub(super) fn versions(connection: &Connection) -> WorkbenchResult<Vec<protocol::Version>> {
    let mut statement = connection
        .prepare("SELECT body_json FROM sync_versions ORDER BY id")
        .map_err(err)?;
    let rows = statement
        .query_map([], |r| r.get::<_, String>(0))
        .map_err(err)?;
    let mut result = Vec::new();
    let mut bytes = 0;
    for row in rows {
        let text = row.map_err(err)?;
        bytes += text.len();
        if bytes > 256 * 1024 * 1024 {
            return Err(WorkbenchError::invalid(
                "Sync history exceeds its 256 MiB processing limit.",
            ));
        }
        result.push(serde_json::from_str(&text).map_err(err)?);
        if result.len() > protocol::MAX_VERSIONS {
            return Err(WorkbenchError::invalid(
                "Sync history exceeds its supported limit.",
            ));
        }
    }
    Ok(result)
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
    let versions = versions(&connection)?;
    let all = versions.iter().map(|v| (v.id.clone(), v.clone())).collect();
    let mut conflicts = Vec::new();
    let mut devices = Vec::new();
    let mut pending = Vec::new();
    let mut conflict_count = 0;
    for ((kind, id), heads) in protocol::heads(&versions)? {
        if heads.iter().any(|v| !protocol::complete(v, &all)) {
            if pending.len() < 100 {
                pending.push(format!("Waiting for Dropbox history: {kind} · {id}"));
            }
            continue;
        }
        if kind == "layout" {
            for head in &heads {
                devices.push(DeviceLayout {
                    device_id: head.device_id.clone(),
                    device_name: head.device_name.clone(),
                    created_at: head.created_at.clone(),
                    version_id: head.id.clone(),
                });
            }
            continue;
        }
        let baseline: Option<String> = connection
            .query_row(
                "SELECT value_json FROM sync_applied WHERE kind=?1 AND entity_id=?2",
                params![kind, id],
                |r| r.get(0),
            )
            .optional()
            .map_err(err)?;
        let local = baseline
            .map(|text| serde_json::from_str::<Value>(&text))
            .transpose()
            .map_err(err)?
            .unwrap_or(Value::Null);
        let deletion = heads.len() == 1 && heads[0].value.is_null() && !local.is_null();
        if heads.len() > 1 || deletion {
            conflict_count += 1;
            if conflicts.len() < 100 {
                conflicts.push(Conflict {
                    title: records::title(
                        &kind,
                        if local.is_null() {
                            &heads[0].value
                        } else {
                            &local
                        },
                        &id,
                    ),
                    kind,
                    entity_id: id,
                    heads: heads.iter().map(|v| v.id.clone()).collect(),
                    versions: heads.iter().map(VersionSummary::from).collect(),
                });
            }
        } else if !heads[0].value.is_null() && heads[0].value != local && pending.len() < 100 {
            pending.push(format!(
                "Waiting for document contents or linked records: {}",
                records::title(&kind, &heads[0].value, &id)
            ));
        }
    }
    let unpublished = connection
        .query_row(
            "SELECT COUNT(*) FROM sync_versions WHERE published=0",
            [],
            |r| r.get::<_, i64>(0),
        )
        .map_err(err)? as usize;
    Ok(Status {
        config,
        conflicts,
        conflict_count,
        devices,
        pending,
        unpublished,
        received: 0,
        published: 0,
    })
}
