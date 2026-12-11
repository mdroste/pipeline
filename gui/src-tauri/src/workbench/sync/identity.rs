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
    WorkbenchError::invalid("This folder doesn't hold this computer's sync library, or its identity is unavailable. Let Dropbox finish syncing or reconnect the original library.")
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
    let mut tmp = tempfile::NamedTempFile::new_in(root).map_err(err)?;
    tmp.write_all(operation_suffix()?.as_bytes()).map_err(err)?;
    tmp.as_file().sync_all().map_err(err)?;
    match tmp.persist_noclobber(root.join(MARKER)) {
        Ok(_) => (),
        Err(e) if e.error.kind() == std::io::ErrorKind::AlreadyExists => (),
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

pub(super) fn select(
    db: &Connection,
    root: &Path,
    bound: Option<&str>,
    legacy: bool,
    join: bool,
) -> WorkbenchResult<String> {
    let found = marker(root)?;
    if let Some(expected) = bound {
        return found.filter(|id| id == expected).ok_or_else(mismatch);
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
