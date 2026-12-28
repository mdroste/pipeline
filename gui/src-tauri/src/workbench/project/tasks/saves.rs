//! Direct saves into an edit's copy: editor and Studio saves, assistant edits,
//! and staged publication files. A save that replaces a file records its claim
//! in `project_operations` before the file moves aside, so a save the app
//! stopped during is put right before the copy is read or written again: by
//! the next save, capture, Studio change, or Edit turn. An update of the copy
//! from the project folder records every file it places until the edit's record
//! says so too; one that stopped before that is taken back, so its files never
//! read as the assistant's. Callers hold the project lock.

use super::{copies::task_root_path, Checkpoint};
use crate::workbench::project::{blob_read, decode, err, files, hash, id, now, record};
use crate::workbench::store::{Store, WorkbenchError, WorkbenchResult};
use rusqlite::{params, Connection};
use serde::{Deserialize, Serialize};

// Returns from the next failed save at once, as if the app stopped there.
#[cfg(test)]
thread_local! {
    static STOP_AFTER_FAILED_SAVE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// A save in progress. Its row's request hash is the content it replaces.
#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct CopySave {
    workspace_id: String,
    checkpoint_id: String,
    path: String,
    claim: String,
    /// The content the save places; empty when it removes the file.
    hash: String,
    /// For a file an update placed, whether the one it replaced was executable.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    update: Option<bool>,
}

/// The rows of one copy share this prefix, so finding them reads only the
/// primary key. The claim follows it.
fn prefix(ws: &str, cp: &str) -> String {
    format!("copy-save-{}-", hash(format!("{ws}\0{cp}").as_bytes()))
}

/// Writes `bytes` to `path` in the copy, replacing the file whose hash is
/// `expected`, or creating the file when `expected` is `None`. The file keeps
/// its executable bit.
pub(in crate::workbench::project) fn save_to_copy(
    store: &Store,
    ws: &str,
    cp: &str,
    copy: &files::SafeRoot,
    path: &str,
    expected: Option<&str>,
    bytes: &[u8],
) -> WorkbenchResult<()> {
    let executable = copy.executable(path)?;
    let claim = id("editor")?;
    let Some(previous) = expected else {
        // Creating a file sets nothing aside, so there is nothing to record.
        return copy.replace(path, None, executable, Some(bytes), executable, &claim);
    };
    let save = CopySave {
        workspace_id: ws.into(),
        checkpoint_id: cp.into(),
        path: path.into(),
        claim: claim.clone(),
        hash: hash(bytes),
        update: None,
    };
    let key = format!("{}{claim}", prefix(ws, cp));
    journal(store, &key, previous, &save)?;
    let placed = copy.replace(
        path,
        Some(previous),
        executable,
        Some(bytes),
        executable,
        &claim,
    );
    if let Err(error) = placed {
        #[cfg(test)]
        if STOP_AFTER_FAILED_SAVE.with(|stop| stop.replace(false)) {
            return Err(error);
        }
        // Put a set-aside original back now. A recovery error must not hide
        // the cause.
        let _ = settle(store, copy, &key, &save);
        return Err(error);
    }
    // The save has landed. If the original can't be removed yet, the record
    // stays and the next recovery removes it.
    if copy.clear_claim(path, &claim).is_ok() {
        let _ = forget(store, &key);
    }
    Ok(())
}

/// Gives the copy the project folder's version of a file, or with no `content`
/// removes it. `original` is what the copy holds, with its executable bit, and
/// must be the edit's base, whose content is kept. The record stays until
/// `forget_updates`. Returns whether the file was placed; an error means the
/// original could not be put back yet, so the update must stop there.
pub(super) fn update_in_copy(
    store: &Store,
    ws: &str,
    cp: &str,
    copy: &files::SafeRoot,
    path: &str,
    original: Option<&(String, bool)>,
    content: Option<(&[u8], bool)>,
) -> WorkbenchResult<bool> {
    let claim = id("editor")?;
    let previous = original.map(|(hash, _)| hash.as_str());
    let mode = original.is_some_and(|(_, executable)| *executable);
    let (bytes, executable) = content.map_or((None, false), |(b, x)| (Some(b), x));
    let save = CopySave {
        workspace_id: ws.into(),
        checkpoint_id: cp.into(),
        path: path.into(),
        claim: claim.clone(),
        hash: bytes.map(hash).unwrap_or_default(),
        update: Some(mode),
    };
    let key = format!("{}{claim}", prefix(ws, cp));
    let recorded = previous.unwrap_or_default();
    journal(store, &key, recorded, &save)?;
    if copy
        .replace(path, previous, mode, bytes, executable, &claim)
        .is_err()
    {
        take_back(store, copy, &key, recorded, &save, mode)?;
        return Ok(false);
    }
    // The base keeps the original's content. A claim that can't be removed yet
    // stays hidden in the copy.
    let _ = copy.clear_claim(path, &claim);
    Ok(true)
}

/// Ends the records of an update, in the transaction that saves its edit.
pub(super) fn forget_updates(tx: &Connection, ws: &str, cp: &str) -> WorkbenchResult<()> {
    let (start, end) = range(ws, cp);
    tx.execute(
        "DELETE FROM project_operations WHERE operation_id > ?1 AND operation_id < ?2
         AND json_extract(response_json, '$.update') IS NOT NULL",
        params![start, end],
    )
    .map_err(err)?;
    Ok(())
}

/// Puts back what an update replaced, unless the file has changed since. It can
/// stop anywhere and start again: only `claim` ever holds a file set aside.
fn take_back(
    store: &Store,
    copy: &files::SafeRoot,
    key: &str,
    previous: &str,
    save: &CopySave,
    executable: bool,
) -> WorkbenchResult<()> {
    let (path, claim) = (save.path.as_str(), save.claim.as_str());
    // A folder on the path that is no longer a folder holds nothing of this.
    if let Ok(claimed) = copy.claimed(path, claim) {
        if claimed && !copy.recover_claim(path, claim)? {
            copy.clear_claim(path, claim)?;
        }
        let current = copy.optional_read(path)?.as_deref().map(hash);
        let placed = Some(&save.hash).filter(|hash| !hash.is_empty());
        if current.as_ref() == placed {
            let original = Some(previous)
                .filter(|hash| !hash.is_empty())
                .map(|hash| blob_read(store, &save.workspace_id, hash))
                .transpose()?;
            copy.replace(
                path,
                current.as_deref(),
                copy.executable(path)?,
                original.as_deref(),
                executable,
                claim,
            )?;
            copy.clear_claim(path, claim)?;
        }
    }
    forget(store, key)
}

fn journal(store: &Store, key: &str, previous: &str, save: &CopySave) -> WorkbenchResult<()> {
    store
        .connection()?
        .execute(
            "INSERT INTO project_operations VALUES (?1, ?2, ?3, ?4)",
            params![
                key,
                previous,
                serde_json::to_string(save).map_err(err)?,
                now()
            ],
        )
        .map_err(err)?;
    Ok(())
}

fn forget(store: &Store, key: &str) -> WorkbenchResult<()> {
    store
        .connection()?
        .execute(
            "DELETE FROM project_operations WHERE operation_id = ?1",
            [key],
        )
        .map_err(err)?;
    Ok(())
}

/// Every row of a copy sorts after its prefix and before the same text ending
/// in '.', the character after '-'.
fn range(ws: &str, cp: &str) -> (String, String) {
    let prefix = prefix(ws, cp);
    let end = format!("{}.", prefix.trim_end_matches('-'));
    (prefix, end)
}

/// Each pending save's key, the content it replaced, and its record.
fn pending(store: &Store, ws: &str, cp: &str) -> WorkbenchResult<Vec<(String, String, String)>> {
    let (start, end) = range(ws, cp);
    let connection = store.connection()?;
    let mut statement = connection
        .prepare(
            "SELECT operation_id, request_hash, response_json FROM project_operations
             WHERE operation_id > ?1 AND operation_id < ?2 ORDER BY operation_id",
        )
        .map_err(err)?;
    let rows = statement
        .query_map(params![start, end], |row| {
            Ok((row.get(0)?, row.get(1)?, row.get(2)?))
        })
        .map_err(err)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(err)?;
    Ok(rows)
}

/// The archive retires operation records at restore. Before either snapshot
/// is made, bring the copies to the same state a local capture would see.
/// Called under the store maintenance gate. Drop the read connection before
/// entering recovery, which writes back through the store.
pub(in crate::workbench) fn prepare_backup(store: &Store) -> WorkbenchResult<()> {
    let interrupted = {
        let connection = store.connection()?;
        let mut query = connection.prepare(
            "SELECT workspace_id,checkpoint_id FROM project_copy_updates
             UNION SELECT json_extract(response_json,'$.workspaceId'),json_extract(response_json,'$.checkpointId')
             FROM project_operations WHERE operation_id GLOB 'copy-save-*-editor_*'"
        ).map_err(err)?;
        let rows = query
            .query_map([], |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
            })
            .map_err(err)?
            .collect::<Result<Vec<_>, _>>()
            .map_err(err)?;
        rows
    };
    for (ws, cp) in interrupted {
        let recover = || -> WorkbenchResult<()> {
            let _lock = crate::workbench::project::lock_waiting(store, &ws)?;
            // An explicit discard of a settled copy can follow a dispute
            // over a save. There is no longer a copy to recover or export.
            let discarded: bool = store
                .connection()?
                .query_row(
                    "SELECT EXISTS(SELECT 1 FROM project_records WHERE workspace_id=?1 AND id=?2
                 AND kind='checkpoint' AND json_extract(body_json,'$.copyDiscarded')=1)",
                    params![ws, cp],
                    |row| row.get(0),
                )
                .map_err(err)?;
            if discarded {
                let (start, end) = range(&ws, &cp);
                let mut db = store.connection()?;
                let tx = db.transaction().map_err(err)?;
                tx.execute(
                    "DELETE FROM project_operations WHERE operation_id > ?1 AND operation_id < ?2",
                    params![start, end],
                )
                .map_err(err)?;
                tx.execute(
                    "DELETE FROM project_copy_updates WHERE workspace_id=?1 AND checkpoint_id=?2",
                    params![ws, cp],
                )
                .map_err(err)?;
                return tx.commit().map_err(err);
            }
            super::resume_update(store, &ws, &cp)?;
            recover_saves(store, &ws, &cp)?;
            if let Some((_, _, json)) = pending(store, &ws, &cp)?.first() {
                let save: CopySave = serde_json::from_str(json).map_err(err)?;
                return Err(WorkbenchError::conflict(format!(
                    "Resolve the interrupted save to {} before backing up. Both versions are still in the edit's copy.", save.path
                )));
            }
            Ok(())
        };
        recover().map_err(|mut error| {
            error.message = format!(
                "Could not back up edit {cp} in project {ws}. {}",
                error.message
            );
            error
        })?;
    }
    Ok(())
}

/// Settles the saves into this copy that the app stopped during. A file left
/// missing gets its original back, so capture never reads it as deleted.
pub(in crate::workbench::project) fn recover_saves(
    store: &Store,
    ws: &str,
    cp: &str,
) -> WorkbenchResult<()> {
    let pending = pending(store, ws, cp)?;
    if pending.is_empty() {
        return Ok(());
    }
    let c: Checkpoint = decode(&record(store, ws, cp, "checkpoint")?)?;
    let copy = files::SafeRoot::open(&task_root_path(store, ws, cp, &c)?)?;
    for (key, previous, save) in pending {
        let save: CopySave = serde_json::from_str(&save).map_err(err)?;
        let settled = match save.update {
            Some(executable) => take_back(store, &copy, &key, &previous, &save, executable),
            None => settle(store, &copy, &key, &save),
        };
        settled.map_err(|mut error| {
            error.message = format!(
                "Pipeline could not finish an interrupted save to {}: {}",
                save.path, error.message
            );
            error
        })?;
    }
    Ok(())
}

/// A missing file gets its original back. A file holding what the save placed
/// means only removing the original was left. Anything else at the path keeps
/// both versions on disk, and the record with them. A claim already gone
/// leaves nothing to recover.
fn settle(
    store: &Store,
    copy: &files::SafeRoot,
    key: &str,
    save: &CopySave,
) -> WorkbenchResult<()> {
    // A folder on the path that is no longer a folder holds no claim here.
    let Ok(claimed) = copy.claimed(&save.path, &save.claim) else {
        return Ok(());
    };
    if claimed && !copy.recover_claim(&save.path, &save.claim)? {
        let placed = copy
            .optional_read(&save.path)
            .ok()
            .flatten()
            .is_some_and(|current| hash(&current) == save.hash);
        if !placed || copy.clear_claim(&save.path, &save.claim).is_err() {
            return Ok(());
        }
    }
    forget(store, key)
}

#[cfg(test)]
mod tests;
