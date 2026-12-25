//! What the store knows about a conversation a research discovery runs: whether
//! it is one, what it may write and until when, and the folder it works in.
use super::{Store, WorkbenchError, WorkbenchResult};
use rusqlite::OptionalExtension as _;
use std::path::PathBuf;

pub(in crate::workbench) fn error(e: impl std::fmt::Display) -> WorkbenchError {
    WorkbenchError::storage("Research discovery", e)
}

pub(in crate::workbench) fn directory(store: &Store, folder: &str) -> WorkbenchResult<PathBuf> {
    if folder.len() != 64 || !folder.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(WorkbenchError::invalid("Invalid discovery folder identity"));
    }
    let mut path = store.root_path().to_path_buf();
    for part in ["discovery", folder] {
        path.push(part);
        match std::fs::create_dir(&path) {
            Ok(()) => (),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => (),
            Err(e) => return Err(error(e)),
        }
        let meta = std::fs::symlink_metadata(&path).map_err(error)?;
        if meta.file_type().is_symlink() || !meta.is_dir() {
            return Err(WorkbenchError::invalid(
                "Discovery folders must be real directories",
            ));
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o700))
                .map_err(error)?;
        }
    }
    Ok(path)
}

pub fn role_policy(store: &Store, session: &str) -> WorkbenchResult<Option<(bool, i64)>> {
    let value: Option<(bool, bool, i64)> = store
        .pooled_connection()?
        .query_row(
            "SELECT writable,enabled,deadline_at FROM discovery_roles WHERE session_id=?1",
            [session],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .optional()
        .map_err(error)?;
    value.map(|(writer,enabled,deadline)|{
        if !enabled || deadline<=chrono::Utc::now().timestamp() { return Err(WorkbenchError::invalid("This automation's execution grant is no longer active. Continue its paper in a new conversation.")); }
        Ok((writer,deadline))
    }).transpose()
}

pub fn runtime_root(store: &Store, session: &str) -> WorkbenchResult<Option<PathBuf>> {
    let row: Option<String> = store
        .pooled_connection()?
        .query_row(
            "SELECT root_key FROM discovery_roles WHERE session_id=?1",
            [session],
            |r| r.get(0),
        )
        .optional()
        .map_err(error)?;
    if let Some(root) = row {
        role_policy(store, session)?;
        return directory(store, &root).map(Some);
    }
    Ok(None)
}

pub fn is_role(store: &Store, session: &str) -> WorkbenchResult<bool> {
    store
        .pooled_connection()?
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM discovery_roles WHERE session_id=?1)",
            [session],
            |r| r.get(0),
        )
        .map_err(error)
}
