//! The portable identity of a Dropbox library. A path can be reused by a different account.
use super::{err, transport, EXISTING_LIBRARY};
use crate::workbench::store::{operation_suffix, WorkbenchError, WorkbenchResult};
use rusqlite::{Connection, OptionalExtension};
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
};

const MARKER: &str = "library-id";

fn mismatch() -> WorkbenchError {
    WorkbenchError::invalid("This folder doesn't hold this computer's sync library, or its identity is unavailable. Let Dropbox finish syncing, then try again. To use this folder instead, choose Stop syncing on this computer under Manage sync in Settings → Data and storage, then set up sync again.")
}

pub(super) fn bound(db: &Connection) -> WorkbenchResult<Option<String>> {
    db.query_row(
        "SELECT library_id FROM sync_config WHERE singleton=1",
        [],
        |r| r.get(0),
    )
    .optional()
    .map(Option::flatten)
    .map_err(err)
}

fn marker(root: &Path) -> WorkbenchResult<Option<String>> {
    let path = root.join(MARKER);
    match fs::symlink_metadata(&path) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(err(e)),
        Ok(_) => (),
    }
    let bytes = transport::read_bounded(&path, 64)?;
    let id = std::str::from_utf8(&bytes).map_err(|_| mismatch())?;
    if !id
        .strip_prefix("op_")
        .is_some_and(|s| s.len() == 32 && s.bytes().all(|b| b.is_ascii_hexdigit()))
    {
        return Err(mismatch());
    }
    Ok(Some(id.to_owned()))
}

fn initialize(root: &Path) -> WorkbenchResult<String> {
    // The marker is a one-time claim. Exclusive creation works even on
    // volumes without exclusive rename. Never truncate a competing claim.
    let id = operation_suffix()?;
    match fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(root.join(MARKER))
    {
        Ok(mut file) => {
            file.write_all(id.as_bytes()).map_err(err)?;
            crate::safety::sync_file(&file).map_err(err)?;
        }
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => (),
        Err(e) => return Err(err(e)),
    }
    marker(root)?.ok_or_else(mismatch)
}

fn continuity(db: &Connection, root: &Path) -> WorkbenchResult<bool> {
    let mut stmt = db
        .prepare("SELECT id FROM sync_versions WHERE published=1")
        .map_err(err)?;
    let ids = stmt
        .query_map([], |r| r.get(0))
        .map_err(err)?
        .collect::<Result<Vec<String>, _>>()
        .map_err(err)?;
    Ok(transport::same_library(root, &ids))
}

fn shared_revision(db: &Connection, root: &Path) -> WorkbenchResult<bool> {
    let mut stmt = db
        .prepare("SELECT id FROM sync_versions WHERE published=1 AND kind <> 'layout' ORDER BY id")
        .map_err(err)?;
    let mut ids = stmt.query_map([], |r| r.get::<_, String>(0)).map_err(err)?;
    for row in &mut ids {
        let id = row.map_err(err)?;
        if !super::protocol::hash_id(&id) {
            continue;
        }
        let name = format!("{id}.json");
        let path = root.join("revisions").join(&name);
        if path.exists() {
            return Ok(transport::read_version(&path, &name)?.id == id);
        }
    }
    Ok(false)
}

pub(super) fn select(
    db: &Connection,
    root: &Path,
    bound: Option<&str>,
    legacy: bool,
    join: bool,
) -> WorkbenchResult<String> {
    let found = marker(root)?;
    if let Some(expected) = bound {
        let id = found.ok_or_else(mismatch)?;
        if id == expected {
            return Ok(id);
        }
        // Two offline upgrades can each have created a different marker.
        // Never auto-rebind. Require both substantial overlap and a verified
        // shared non-layout revision, not just copied file names.
        if !continuity(db, root)? || !shared_revision(db, root)? {
            return Err(mismatch());
        }
        if !join {
            return Err(WorkbenchError {
                code: EXISTING_LIBRARY.into(),
                message: "This library has a different identity but shares verified revisions with this computer. Reconnect only if your other computer upgraded this same library.".into(),
                retryable:false,recovery:None,transient:false,
            });
        }
        return Ok(id);
    }
    let history: bool = db
        .query_row("SELECT EXISTS(SELECT 1 FROM sync_versions)", [], |r| {
            r.get(0)
        })
        .map_err(err)?;
    if legacy && history {
        if !continuity(db, root)? {
            return Err(mismatch());
        }
    } else if !join && (found.is_some() || transport::holds_material(root)?) {
        return Err(WorkbenchError {
            code: EXISTING_LIBRARY.into(),
            message: "This folder already holds a Pipeline sync library. Joining merges this computer’s projects and conversations with it. To share a project with a coauthor, use Git or Share project instead.".into(),
            retryable: false, recovery: None, transient: false,
        });
    }
    match found {
        Some(id) => Ok(id),
        None => initialize(root),
    }
}

pub(super) fn verified_root(db: &Connection, path: &Path) -> WorkbenchResult<PathBuf> {
    let root = transport::available(path)?;
    if let Some(expected) = bound(db)? {
        if marker(&root)?.as_deref() != Some(&expected) {
            return Err(mismatch());
        }
    } else {
        // An already configured pre-identity installation may migrate automatically
        // only when the remote revisions establish continuity.
        if !continuity(db, &root)? {
            return Err(mismatch());
        }
        let id = match marker(&root)? {
            Some(id) => id,
            None => initialize(&root)?,
        };
        db.execute(
            "UPDATE sync_config SET library_id=?1 WHERE singleton=1 AND library_id IS NULL",
            [&id],
        )
        .map_err(err)?;
        if bound(db)?.as_ref() != Some(&id) {
            return Err(mismatch());
        }
    }
    Ok(root)
}
