//! Registration and dispatch share the same project-root authority checks.
//!
//! A folder's identity is its device and inode number when it was registered, and
//! every record made in the folder keeps that string: edits, connections, command
//! approvals and automations. A replaced folder has another inode. The device
//! number is the system's name for the volume, handed out again at each mount, so
//! it can change while the folder stays the same. An inode alone doesn't show that
//! it stayed: two drives prepared the same way give their first folders the same
//! numbers. `folder_volumes` therefore holds the volume of each saved identity, and
//! a different device number is accepted only on that volume (`volume.rs`).
use super::{Store, WorkbenchError, WorkbenchResult, Workspace};
use rusqlite::{params, Connection, OptionalExtension as _};
use std::path::{Path, PathBuf};

#[cfg(all(test, unix))]
pub(crate) mod test_drive;
mod volume;

pub(crate) fn canonical_workspace_root(root: &Path, store_root: &Path) -> WorkbenchResult<PathBuf> {
    if !root.is_absolute() {
        return Err(WorkbenchError::invalid("Workspace root must be absolute"));
    }
    let canonical = root.canonicalize().map_err(|error| {
        WorkbenchError::invalid(format!("Workspace root is unavailable: {error}"))
    })?;
    if !canonical.is_dir() {
        return Err(WorkbenchError::invalid(
            "Workspace root must be a directory",
        ));
    }
    if canonical.parent().is_none() {
        return Err(WorkbenchError::invalid(
            "Filesystem root cannot be a workspace",
        ));
    }
    let canonical_store = store_root.canonicalize().map_err(|error| {
        WorkbenchError::storage("Failed to resolve Workbench storage root", error)
    })?;
    if canonical.starts_with(&canonical_store) || canonical_store.starts_with(&canonical) {
        return Err(WorkbenchError::invalid(
            "Workspace root cannot overlap Workbench-owned storage",
        ));
    }
    // A custom research directory no longer encloses the local credential
    // store. Keep that store protected when registering project folders.
    if let Ok(local) =
        crate::storage::local_root().and_then(|p| p.canonicalize().map_err(|e| e.to_string()))
    {
        if canonical.starts_with(&local) || local.starts_with(&canonical) {
            return Err(WorkbenchError::invalid(
                "Workspace root cannot overlap Pipeline's local settings and credentials",
            ));
        }
    }
    if let Some(home) = crate::home::dir().and_then(|path| path.canonicalize().ok()) {
        if canonical == home || home.starts_with(&canonical) {
            return Err(WorkbenchError::invalid(
                "Home directory or one of its ancestors is too broad for a workspace",
            ));
        }
    }
    Ok(canonical)
}

/// The folder's identity as the system gives it now. Compare a saved one with
/// `is_folder` or `is_copy`, not with this string.
pub(crate) fn root_identity(root: &Path) -> WorkbenchResult<String> {
    #[cfg(unix)]
    let metadata = std::fs::metadata(root).map_err(|error| {
        WorkbenchError::invalid(format!("Cannot inspect workspace root: {error}"))
    })?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt as _;
        let device = metadata.dev();
        #[cfg(test)]
        let device = device + test_drive::mounts();
        Ok(format!("unix:{device}:{}", metadata.ino()))
    }
    #[cfg(windows)]
    {
        use std::os::windows::{fs::OpenOptionsExt, io::AsRawHandle};
        use windows_sys::Win32::Storage::FileSystem::{
            GetFileInformationByHandle, BY_HANDLE_FILE_INFORMATION, FILE_FLAG_BACKUP_SEMANTICS,
        };
        let file = std::fs::OpenOptions::new()
            .read(true)
            .custom_flags(FILE_FLAG_BACKUP_SEMANTICS)
            .open(root)
            .map_err(|e| WorkbenchError::storage("Cannot open project directory identity", e))?;
        let mut info: BY_HANDLE_FILE_INFORMATION = unsafe { std::mem::zeroed() };
        if unsafe { GetFileInformationByHandle(file.as_raw_handle(), &mut info) } == 0 {
            return Err(WorkbenchError::storage(
                "Cannot read project directory identity",
                std::io::Error::last_os_error(),
            ));
        }
        Ok(format!(
            "windows:{}:{}:{}",
            info.dwVolumeSerialNumber, info.nFileIndexHigh, info.nFileIndexLow
        ))
    }
    #[cfg(not(any(unix, windows)))]
    {
        Err(WorkbenchError::invalid(
            "Project directory identities are unsupported on this platform",
        ))
    }
}

/// The device and inode of a Unix identity. A Windows one names its volume by a
/// serial number, which stays, so it is only ever compared whole.
fn numbers(identity: &str) -> Option<(&str, &str)> {
    let (device, inode) = identity.strip_prefix("unix:")?.split_once(':')?;
    Some((device, inode.split(':').next()?))
}

fn same_inode(saved: &str, current: &str) -> bool {
    matches!((numbers(saved), numbers(current)), (Some(a), Some(b)) if a.1 == b.1)
}

/// Whether the folder that is `current` on the volume `now` is the one saved as
/// `saved` on the volume `known`.
fn still_same(saved: &str, current: &str, known: Option<&str>, now: Option<&str>) -> bool {
    match (known, now) {
        (Some(known), Some(now)) if known == now => saved == current || same_inode(saved, current),
        // Another drive can be handed the number this one had. A share only goes
        // by its address, and one share can have several.
        (Some(known), Some(now)) => {
            saved == current && (volume::is_share(known) || volume::is_share(now))
        }
        _ => saved == current,
    }
}

fn recorded_volume(
    connection: &Connection,
    workspace: &str,
    identity: &str,
) -> WorkbenchResult<Option<String>> {
    connection
        .query_row(
            "SELECT volume FROM folder_volumes WHERE workspace_id=?1 AND identity=?2",
            [workspace, identity],
            |row| row.get(0),
        )
        .optional()
        .map_err(|error| WorkbenchError::storage("Failed to read the volume of a folder", error))
}

/// Saves the volume of a folder just seen to be exactly the one saved as `identity`.
fn remember_volume(connection: &Connection, workspace: &str, identity: &str, volume: &str) {
    // Whatever else is writing comes first; the next use saves it.
    let _ = connection
        .busy_timeout(std::time::Duration::ZERO)
        .and_then(|()| {
            connection.execute(
                "INSERT OR IGNORE INTO folder_volumes(workspace_id,identity,volume) VALUES(?1,?2,?3)",
                [workspace, identity, volume],
            )
        });
}

/// Whether the folder at `root` is still the one that `workspace`'s records call
/// `saved`, on any mount of its volume.
pub(crate) fn is_folder(
    connection: &Connection,
    workspace: &str,
    saved: &str,
    root: &Path,
) -> WorkbenchResult<bool> {
    let current = root_identity(root)?;
    if saved != current && !same_inode(saved, &current) {
        return Ok(false);
    }
    let known = recorded_volume(connection, workspace, saved)?;
    let now = known.is_some().then(|| volume::of(root)).flatten();
    Ok(still_same(
        saved,
        &current,
        known.as_deref(),
        now.as_deref(),
    ))
}

/// Whether the edit copy, or other folder of Pipeline's, at `path` is still the one
/// saved as `saved`. `holder`, which it is in, is known to be the same as before: it
/// is the project folder, already checked, or the research data folder, where the
/// record itself lies. A new device number that the two share is their volume
/// mounted again.
pub(crate) fn is_copy(holder: &Path, saved: &str, path: &Path) -> WorkbenchResult<bool> {
    let current = root_identity(path)?;
    if saved == current {
        return Ok(true);
    }
    let holder = root_identity(holder)?;
    let device = |identity| numbers(identity).map(|(device, _)| device);
    Ok(same_inode(saved, &current)
        && device(&current) == device(&holder)
        && volume::of(path).is_some())
}

/// The identity that `workspace`'s records hold for the folder that is `current` on
/// `volume`, the one it is registered with first. It has had the folder before.
fn identity_on(
    connection: &Connection,
    workspace: &Workspace,
    current: &str,
    volume: &str,
) -> WorkbenchResult<Option<String>> {
    let failed = |error| WorkbenchError::storage("Failed to read the volume of a folder", error);
    let mut statement = connection
        .prepare(
            "SELECT identity FROM folder_volumes WHERE workspace_id=?1 AND volume=?2 ORDER BY identity IS ?3 DESC,rowid",
        )
        .map_err(failed)?;
    let saved = statement
        .query_map(
            params![workspace.id, volume, workspace.root_identity],
            |row| row.get::<_, String>(0),
        )
        .map_err(failed)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(failed)?;
    Ok(saved.into_iter().find(|saved| same_inode(saved, current)))
}

/// The identity to save for a folder the researcher has just chosen. Choosing a
/// folder the project has now or had before keeps the identity its records hold. An
/// earlier version saved no volume with it; there, the same place and inode and this
/// choice say which volume it was on. A folder on another drive that was handed the
/// same numbers gets `:2` after them, so that the records of the first stay apart.
pub(super) fn choose(
    connection: &Connection,
    workspace: &Workspace,
    root: &Path,
) -> WorkbenchResult<String> {
    let current = root_identity(root)?;
    let now = volume::of(root);
    let mut identity = current.clone();
    if let Some(now) = &now {
        if let Some(saved) = identity_on(connection, workspace, &current, now)? {
            identity = saved;
        } else if let Some(saved) = &workspace.root_identity {
            if workspace.root.as_deref().map(Path::new) == Some(root)
                && same_inode(saved, &current)
                && recorded_volume(connection, &workspace.id, saved)?.is_none()
            {
                identity.clone_from(saved);
            }
        }
        let mut drives = 1;
        while recorded_volume(connection, &workspace.id, &identity)?
            .is_some_and(|known| known != *now)
        {
            drives += 1;
            identity = format!("{current}:{drives}");
        }
    }
    let saved = match &now {
        Some(volume) => connection.execute(
            "INSERT OR REPLACE INTO folder_volumes(workspace_id,identity,volume) VALUES(?1,?2,?3)",
            params![workspace.id, identity, volume],
        ),
        None => connection.execute(
            "DELETE FROM folder_volumes WHERE workspace_id=?1 AND identity=?2",
            [&workspace.id, &identity],
        ),
    };
    saved
        .map_err(|error| WorkbenchError::storage("Failed to save the volume of a folder", error))?;
    Ok(identity)
}

impl Store {
    pub(crate) fn registered_root(&self, workspace: &Workspace) -> WorkbenchResult<PathBuf> {
        let registered = workspace
            .root
            .as_deref()
            .ok_or_else(|| WorkbenchError::invalid("Register a project folder first"))?;
        let canonical = canonical_workspace_root(Path::new(registered), &self.root)?;
        let saved = workspace.root_identity.as_deref().unwrap_or_default();
        let current = root_identity(&canonical)?;
        let now = volume::of(&canonical);
        let connection = self.pooled_connection()?;
        let known = recorded_volume(&connection, &workspace.id, saved)?;
        if !still_same(saved, &current, known.as_deref(), now.as_deref()) {
            return Err(WorkbenchError::invalid(
                "This project's folder has changed: it was replaced, or another disk is in its place. Choose the folder again in Project settings",
            ));
        }
        if let (None, Some(volume)) = (known, now) {
            remember_volume(&connection, &workspace.id, saved, &volume);
        }
        Ok(canonical)
    }

    /// `is_folder`, for a caller without a connection of its own.
    pub(crate) fn is_folder(
        &self,
        workspace: &str,
        saved: &str,
        root: &Path,
    ) -> WorkbenchResult<bool> {
        is_folder(&*self.pooled_connection()?, workspace, saved, root)
    }

    /// The identity to save in a record about `root`: the one `workspace` was
    /// registered with while that is this folder, so records made on different
    /// mounts agree, and otherwise the one it has now.
    pub(crate) fn folder_identity(
        &self,
        workspace: &Workspace,
        root: &Path,
    ) -> WorkbenchResult<String> {
        let Some(saved) = &workspace.root_identity else {
            return root_identity(root);
        };
        let connection = self.pooled_connection()?;
        if !is_folder(&connection, &workspace.id, saved, root)? {
            return root_identity(root);
        }
        if recorded_volume(&connection, &workspace.id, saved)?.is_none() {
            if let Some(volume) = volume::of(root) {
                remember_volume(&connection, &workspace.id, saved, &volume);
            }
        }
        Ok(saved.clone())
    }
}

#[cfg(test)]
mod tests;
