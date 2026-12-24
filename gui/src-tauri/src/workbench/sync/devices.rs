//! How current each computer is. A computer writes one small report to
//! `Pipeline Sync/devices/<id>.json` after a pass: when it synced, how many
//! revisions it has sent, and how many it holds from each other computer.
//! Comparing counts tells whether everything it sent is here and whether it
//! holds everything sent from here. Dropbox's own progress is not visible to
//! Pipeline, so a report says what arrived, never what is still uploading.
//!
//! A report changes no research. One that is missing, damaged or late leaves an
//! older date on the settings page, and sync goes on.
use super::history::LAYOUT;
use super::protocol::{identifier, MERGE_DEVICE};
use super::transport::{read_bounded, replace, safe_directory};
use super::{err, Config, WorkbenchError, WorkbenchResult};
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::Path;

const FOLDER: &str = "devices";
const MAX_REPORT_BYTES: u64 = 64 * 1024;
const MAX_DEVICES: usize = 64;
/// An unchanged report is written again only this often, so an open, idle
/// Pipeline doesn't make Dropbox upload one every pass.
const REPEAT_MINUTES: i64 = 15;

// Unknown fields are ignored, so a later version can add to a report.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Report {
    device_id: String,
    device_name: String,
    synced_at: String,
    sent: u64,
    received: BTreeMap<String, u64>,
}

/// Another computer in this library, as this one last heard from it.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Computer {
    pub device_id: String,
    pub device_name: String,
    pub synced_at: String,
    /// Changes it sent that haven't arrived here.
    pub arriving: u64,
    /// Changes sent from here that it hadn't received when it last synced.
    pub outstanding: u64,
}

/// How many revisions each computer wrote that this one holds or has settled
/// and forgotten. Its own count only once they are in the sync folder. Layouts
/// are preferences that replace each other, so they are left out.
fn counts(connection: &Connection) -> WorkbenchResult<BTreeMap<String, u64>> {
    let mut statement = connection
        .prepare(
            "SELECT device_id,SUM(n) FROM (
               SELECT device_id,COUNT(*) AS n FROM sync_versions WHERE published=1 AND kind<>?1 AND device_id IS NOT NULL GROUP BY device_id
               UNION ALL
               SELECT device_id,COUNT(*) FROM sync_pruned WHERE device_id IS NOT NULL GROUP BY device_id
             ) GROUP BY device_id",
        )
        .map_err(err)?;
    let rows = statement
        .query_map([LAYOUT], |r| Ok((r.get(0)?, r.get::<_, i64>(1)? as u64)))
        .map_err(err)?
        .collect::<Result<_, _>>()
        .map_err(err);
    rows
}

fn saved(connection: &Connection, device: &str) -> WorkbenchResult<Option<Report>> {
    Ok(connection
        .query_row(
            "SELECT report_json FROM sync_devices WHERE device_id=?1",
            [device],
            |r| r.get::<_, String>(0),
        )
        .optional()
        .map_err(err)?
        .and_then(|text| serde_json::from_str(&text).ok()))
}

fn save(connection: &Connection, report: &Report) -> WorkbenchResult<()> {
    let text = serde_json::to_string(report).map_err(err)?;
    connection
        .execute(
            "INSERT INTO sync_devices(device_id,report_json) VALUES(?1,?2) ON CONFLICT(device_id) DO UPDATE SET report_json=excluded.report_json",
            params![report.device_id, text],
        )
        .map_err(err)?;
    Ok(())
}

fn instant(date: &str) -> Option<chrono::DateTime<chrono::FixedOffset>> {
    chrono::DateTime::parse_from_rfc3339(date).ok()
}

/// Reads the other computers' reports. A name Dropbox changed, such as a
/// conflicted copy, is not a device's own file and is skipped.
pub fn receive(connection: &Connection, root: &Path, own: &str) -> WorkbenchResult<()> {
    let folder = root.join(FOLDER);
    if !std::fs::symlink_metadata(&folder).is_ok_and(|metadata| metadata.is_dir()) {
        return Ok(());
    }
    let entries = std::fs::read_dir(folder).map_err(err)?.flatten();
    for path in entries
        .map(|entry| entry.path())
        .filter(|path| path.extension().is_some_and(|e| e == "json"))
        .take(MAX_DEVICES)
    {
        let name = path.file_stem().and_then(|s| s.to_str()).unwrap_or("");
        if name == own || !identifier(name) {
            continue;
        }
        let Some(report) = read_bounded(&path, MAX_REPORT_BYTES)
            .ok()
            .and_then(|bytes| serde_json::from_slice::<Report>(&bytes).ok())
            .filter(|r| r.device_id == name && r.device_name.len() <= 120)
        else {
            continue;
        };
        let Some(at) = instant(&report.synced_at) else {
            continue;
        };
        let newer = saved(connection, name)?
            .and_then(|old| instant(&old.synced_at))
            .is_none_or(|old| at > old);
        if newer {
            save(connection, &report)?;
        }
    }
    Ok(())
}

/// Writes this computer's report when it says something new, when the last one
/// is old, or when `closing`.
pub fn report(
    connection: &Connection,
    root: &Path,
    config: &Config,
    closing: bool,
) -> WorkbenchResult<()> {
    let mut received = counts(connection)?;
    received.remove(MERGE_DEVICE);
    let now = chrono::Utc::now();
    let report = Report {
        device_id: config.device_id.clone(),
        device_name: config.device_name.clone(),
        synced_at: now.to_rfc3339(),
        sent: received.remove(&config.device_id).unwrap_or_default(),
        received,
    };
    let folder = root.join(FOLDER);
    let path = folder.join(format!("{}.json", report.device_id));
    let current = saved(connection, &report.device_id)?.is_some_and(|last| {
        last.device_name == report.device_name
            && last.sent == report.sent
            && last.received == report.received
            && path.exists()
            && instant(&last.synced_at).is_some_and(|at| {
                now.signed_duration_since(at) < chrono::Duration::minutes(REPEAT_MINUTES)
            })
    });
    if current && !closing {
        return Ok(());
    }
    safe_directory(&folder)?;
    replace(&path, &serde_json::to_vec(&report).map_err(err)?)?;
    save(connection, &report)
}

/// Takes a computer that no longer syncs off this one's list: its report, and
/// the window layout it last sent. One that syncs again writes a new report,
/// and is listed again. What it sent stays.
pub fn forget(connection: &Connection, root: &Path, device: &str) -> WorkbenchResult<()> {
    if !identifier(device) {
        return Err(WorkbenchError::invalid("Choose a computer from the list."));
    }
    match std::fs::remove_file(root.join(FOLDER).join(format!("{device}.json"))) {
        Err(error) if error.kind() != std::io::ErrorKind::NotFound => return Err(err(error)),
        _ => {}
    }
    let layouts = connection
        .prepare("SELECT id FROM sync_versions WHERE kind=?1 AND entity_id=?2")
        .map_err(err)?
        .query_map([LAYOUT, device], |r| r.get::<_, String>(0))
        .map_err(err)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(err)?;
    for id in layouts {
        super::history::prune(connection, &id, false)?;
    }
    connection
        .execute("DELETE FROM sync_devices WHERE device_id=?1", [device])
        .map_err(err)?;
    Ok(())
}

/// The other computers in this library, most recently synced first.
pub fn others(connection: &Connection, own: &str) -> WorkbenchResult<Vec<Computer>> {
    let held = counts(connection)?;
    let mut statement = connection
        .prepare("SELECT report_json FROM sync_devices WHERE device_id<>?1")
        .map_err(err)?;
    let mut computers = statement
        .query_map([own], |r| r.get::<_, String>(0))
        .map_err(err)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(err)?
        .iter()
        .filter_map(|text| serde_json::from_str::<Report>(text).ok())
        .map(|report| {
            let count = |counts: &BTreeMap<String, u64>, id: &str| {
                counts.get(id).copied().unwrap_or_default()
            };
            Computer {
                arriving: report.sent.saturating_sub(count(&held, &report.device_id)),
                outstanding: count(&held, own).saturating_sub(count(&report.received, own)),
                device_id: report.device_id,
                device_name: report.device_name,
                synced_at: report.synced_at,
            }
        })
        .collect::<Vec<_>>();
    computers.sort_by_key(|computer| std::cmp::Reverse(instant(&computer.synced_at)));
    Ok(computers)
}
