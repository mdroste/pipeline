//! File locks travel beside the revisions. Each computer writes every path it
//! knows to `Pipeline Sync/locks/<id>.json`, with its lock and the locks taken
//! off it, and `agent_locks::adopt` combines them. There is nothing to review:
//! an unlock takes off only locks its computer had, so of two changes made
//! apart the lock stays. An earlier Pipeline ignores the folder.
use super::protocol::identifier;
use super::transport::{read_bounded, replace, safe_directory};
use super::{err, WorkbenchResult};
use crate::workbench::project::agent_locks::{self, Rule};
use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use std::path::Path;

const FOLDER: &str = "locks";
const MAX_FILE_BYTES: u64 = 64 * 1024 * 1024;
const MAX_DEVICES: usize = 64;

// Unknown fields are ignored, so a later version can add to the file.
#[derive(Serialize, Deserialize)]
struct File {
    locks: Vec<Rule>,
}

/// The rules every computer has written, this one included: a research data
/// folder copied to another computer keeps this one's name. A file that is
/// missing, unfinished or damaged is read again in the next sync.
pub fn read(root: &Path) -> Vec<Rule> {
    let folder = root.join(FOLDER);
    if !std::fs::symlink_metadata(&folder).is_ok_and(|metadata| metadata.is_dir()) {
        return Vec::new();
    }
    std::fs::read_dir(folder)
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| {
            path.extension().is_some_and(|e| e == "json")
                && path
                    .file_stem()
                    .and_then(|name| name.to_str())
                    .is_some_and(identifier)
        })
        .take(MAX_DEVICES)
        .filter_map(|path| read_bounded(&path, MAX_FILE_BYTES).ok())
        .filter_map(|bytes| serde_json::from_slice::<File>(&bytes).ok())
        .flat_map(|file| file.locks)
        .collect()
}

/// Writes this computer's rules when they differ from what it last wrote.
pub fn publish(connection: &Connection, root: &Path, device: &str) -> WorkbenchResult<()> {
    let locks = agent_locks::rules(connection)?;
    let folder = root.join(FOLDER);
    let path = folder.join(format!("{device}.json"));
    if locks.is_empty() && !path.exists() {
        return Ok(());
    }
    let bytes = serde_json::to_vec(&File { locks }).map_err(err)?;
    if read_bounded(&path, MAX_FILE_BYTES).is_ok_and(|written| written == bytes) {
        return Ok(());
    }
    safe_directory(&folder)?;
    replace(&path, &bytes)
}
