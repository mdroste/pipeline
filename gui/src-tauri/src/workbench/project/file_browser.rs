//! Folder browsing and file operations for a project's working folder. Listings
//! and stats read metadata only, so they ignore the inventory's size limits.
//! Moves and Trash run inside `studio_mutate`, under the project lock, and only
//! on the working folder: task copies and captured revisions stay read-only.
//! That call's `project_operations` row is the record of what moved where.
use super::file_workspace::FileReadRequest;
use super::files::{EntryKind, EntryStat, SafeRoot};
use super::{
    err, files, ignored, lock, research, root, scope, session_task_root, Store, WorkbenchError,
    WorkbenchResult, MAX_FILE,
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::io::Read;
use std::path::{Path, PathBuf};

const MAX_LISTED: usize = 5_000;
const MAX_STATS: usize = 64;

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FileListRequest {
    pub workspace_id: String,
    pub directory: String,
    pub checkpoint_id: Option<String>,
}
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FileListEntry {
    pub name: String,
    pub path: String,
    pub kind: &'static str,
    pub size: u64,
    pub modified_ms: i64,
    pub ignored: bool,
    pub executable: bool,
}
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FileListing {
    /// Only present when the folder was stable throughout enumeration.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stamp: Option<String>,
    pub directory: String,
    pub entries: Vec<FileListEntry>,
    pub truncated: bool,
}
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ConversationFileListing {
    pub scope_root: String,
    /// Shared project folders are represented by transcript links in the UI.
    pub listing: Option<FileListing>,
}
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FileStatRequest {
    pub workspace_id: String,
    pub paths: Vec<String>,
    pub checkpoint_id: Option<String>,
}
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FileStamp {
    pub unavailable: Option<String>,
    pub path: String,
    pub kind: Option<&'static str>,
    /// Opaque; changes when the file does. `None` when the path is gone.
    pub stamp: Option<String>,
    pub size: u64,
    pub modified_ms: i64,
}
impl FileStamp {
    /// The path could not be checked, which says nothing about the file.
    pub(super) fn unavailable(path: String, reason: String) -> Self {
        Self {
            unavailable: Some(reason),
            path,
            kind: None,
            stamp: None,
            size: 0,
            modified_ms: 0,
        }
    }
}

fn kind_label(kind: EntryKind) -> &'static str {
    match kind {
        EntryKind::File => "file",
        EntryKind::Folder => "folder",
        EntryKind::Link => "link",
        EntryKind::Other => "other",
    }
}
pub(super) fn base(
    store: &Store,
    workspace_id: &str,
    checkpoint_id: Option<&str>,
) -> WorkbenchResult<PathBuf> {
    match checkpoint_id {
        Some(checkpoint) => session_task_root(store, workspace_id, checkpoint),
        None => root(store, workspace_id),
    }
}
/// The validated folder and relative path for the off-worker format readers.
pub fn scoped_folder(
    store: &Store,
    workspace_id: &str,
    checkpoint_id: Option<&str>,
    path: &str,
) -> WorkbenchResult<PathBuf> {
    scope(store, workspace_id)?;
    files::relative(path)?;
    base(store, workspace_id, checkpoint_id)
}
pub fn search_folder(
    store: &Store,
    workspace_id: &str,
    checkpoint_id: Option<&str>,
) -> WorkbenchResult<PathBuf> {
    match checkpoint_id {
        // `root` runs `scope`'s checks first, so it needs no separate scope.
        None => root(store, workspace_id),
        Some(_) => {
            scope(store, workspace_id)?;
            base(store, workspace_id, checkpoint_id)
        }
    }
}
/// One folder of the tree. `folder` comes from `search_folder`, so this walk
/// holds no database worker, however slow the volume.
pub fn list_workspace_directory(
    folder: &Path,
    request: FileListRequest,
) -> WorkbenchResult<FileListing> {
    list_directory(folder, request.directory)
}

pub fn list_conversation_directory(
    store: &Store,
    session_id: &str,
    directory: String,
) -> WorkbenchResult<ConversationFileListing> {
    let (folder, owner) = store.runtime_file_scope(session_id)?;
    let listing = if matches!(owner, crate::workbench::store::RuntimeFileOwner::Private) {
        let _guard = lock(store, session_id)?;
        super::conversation_edit::recover_private_edits(store, session_id, &folder)?;
        Some(list_directory(&folder, directory)?)
    } else {
        None
    };
    Ok(ConversationFileListing {
        scope_root: folder.to_string_lossy().into_owned(),
        listing,
    })
}

fn list_directory(folder: &Path, directory: String) -> WorkbenchResult<FileListing> {
    if !directory.is_empty() {
        files::relative(&directory)?;
    }
    let safe = SafeRoot::open(folder)?;
    let stamp = || {
        let stat = if directory.is_empty() {
            safe.root_stat().ok()
        } else {
            safe.stat(&directory).ok().flatten()
        };
        stat.as_ref().map(EntryStat::stamp)
    };
    let before = stamp();
    let mut listing = safe.list(&directory, MAX_LISTED)?;
    let after = stamp();
    let verified = if before == after {
        after
    } else {
        listing = safe.list(&directory, MAX_LISTED)?;
        after.filter(|s| stamp().as_ref() == Some(s))
    };
    let (entries, truncated) = listing;
    Ok(FileListing {
        stamp: verified,
        entries: entries
            .into_iter()
            .map(|(name, stat)| {
                let path = if directory.is_empty() {
                    name.clone()
                } else {
                    format!("{directory}/{name}")
                };
                FileListEntry {
                    ignored: ignored(&path, &[]),
                    kind: kind_label(stat.kind),
                    size: stat.size,
                    modified_ms: stat.modified_ms,
                    executable: stat.executable,
                    name,
                    path,
                }
            })
            .collect(),
        directory,
        truncated,
    })
}
/// Stamps for the change checks. Like a listing, this runs off the database
/// workers on a folder from `search_folder`. Unavailable is distinct from absent:
/// a cloud placeholder or a temporarily replaced folder must not erase a draft.
pub fn stat_workspace_files(
    folder: &Path,
    request: FileStatRequest,
) -> WorkbenchResult<Vec<FileStamp>> {
    if request.paths.len() > MAX_STATS {
        return Err(WorkbenchError::invalid("Too many paths in one check"));
    }
    let safe = SafeRoot::open(folder)?;
    Ok(request
        .paths
        .into_iter()
        .map(|path| {
            let result = if path.is_empty() {
                safe.root_stat().map(Some)
            } else {
                safe.stat(&path)
            };
            let unavailable = result.as_ref().err().map(|error| error.message.clone());
            let stat = result.ok().flatten();
            FileStamp {
                unavailable,
                kind: stat.as_ref().map(|s| kind_label(s.kind)),
                stamp: stat.as_ref().map(EntryStat::stamp),
                size: stat.as_ref().map_or(0, |s| s.size),
                modified_ms: stat.as_ref().map_or(0, |s| s.modified_ms),
                path,
            }
        })
        .collect())
}
fn live_target(store: &Store, request: &FileReadRequest) -> WorkbenchResult<(PathBuf, EntryStat)> {
    scope(store, &request.workspace_id)?;
    if request.revision_id.is_some() {
        return Err(WorkbenchError::invalid(
            "Captured documents have no writable external file",
        ));
    }
    files::relative(&request.path)?;
    let folder = base(
        store,
        &request.workspace_id,
        request.checkpoint_id.as_deref(),
    )?;
    let stat = SafeRoot::open(&folder)?
        .stat(&request.path)?
        .ok_or_else(|| WorkbenchError::invalid(format!("Missing file: {}", request.path)))?;
    Ok((folder.join(&request.path), stat))
}
/// The path Reveal in folder shows. Any listed entry qualifies, so a link is
/// shown beside its siblings, never resolved.
pub fn reveal_target(store: &Store, request: &FileReadRequest) -> WorkbenchResult<PathBuf> {
    live_target(store, request).map(|(path, _)| path)
}
/// The path handed to the system's default application. A program must never be
/// one click away from running, so anything the system would execute is refused.
pub fn external_target(store: &Store, request: &FileReadRequest) -> WorkbenchResult<PathBuf> {
    let (path, stat) = live_target(store, request)?;
    if stat.kind != EntryKind::File {
        return Err(WorkbenchError::invalid("Only regular files can be opened"));
    }
    let folder = base(
        store,
        &request.workspace_id,
        request.checkpoint_id.as_deref(),
    )?;
    if request.checkpoint_id.is_some() {
        // A task copy stays writable by the conversation editing it, so the
        // system opens an immutable snapshot instead of the live file.
        if stat.size > MAX_FILE {
            return Err(WorkbenchError::invalid(
                "This file is too large to open from an edit’s copy. Reveal it in its folder to open it yourself.",
            ));
        }
        let snapshot = super::file_workspace::snapshot_for_opening(store, &folder, &request.path)?;
        return Ok(crate::external_path::system_path(&snapshot));
    }
    let program = SafeRoot::open(&folder)?.marked_as_program(&request.path)?;
    crate::file_viewer::check_openable(&request.path, program).map_err(WorkbenchError::invalid)?;
    Ok(crate::external_path::system_path(&path))
}

pub(super) fn create_folder(store: &Store, ws: &str, path: &str) -> WorkbenchResult<Value> {
    files::relative(path)?;
    SafeRoot::open(&root(store, ws)?)?.create_folder(path)?;
    Ok(json!({ "path": path }))
}
pub(super) fn move_entry(store: &Store, ws: &str, from: &str, to: &str) -> WorkbenchResult<Value> {
    files::relative(from)?;
    files::relative(to)?;
    research::jobs::ensure_paths_free(ws, &root(store, ws)?, [from, to])?;
    // An assistant lock follows the entry it protects.
    super::agent_locks::carry_through_move(store, ws, from, to, || {
        SafeRoot::open(&root(store, ws)?)?.move_entry(from, to)
    })?;
    // The entry has moved, so failing to carry its comments can't undo that.
    if let Ok(conn) = store.connection() {
        let _ = carry_comments(&conn, ws, from, to);
    }
    Ok(json!({ "from": from, "to": to }))
}
/// Takes the comments on a moved file, or on files in a moved folder, along.
/// Their key is what the reader makes in `passageReview.ts`: `source:` and a
/// JSON list of the task copy, null for the project itself, and the path.
fn carry_comments(
    conn: &rusqlite::Connection,
    ws: &str,
    from: &str,
    to: &str,
) -> rusqlite::Result<()> {
    const SOURCE: &str = "source:";
    let keys: Vec<String> = conn
        .prepare("SELECT DISTINCT document_key FROM passage_comments WHERE workspace_id=?1 AND document_key LIKE 'source:%'")?
        .query_map([ws], |row| row.get(0))?
        .collect::<Result<_, _>>()?;
    for key in keys {
        let Ok((None, path)) =
            serde_json::from_str::<(Option<String>, String)>(&key[SOURCE.len()..])
        else {
            continue;
        };
        let moved = match path.strip_prefix(from) {
            Some("") => to.to_string(),
            Some(rest) if rest.starts_with('/') => format!("{to}{rest}"),
            _ => continue,
        };
        conn.execute(
            "UPDATE passage_comments SET document_key=?3 WHERE workspace_id=?1 AND document_key=?2",
            rusqlite::params![ws, key, format!("{SOURCE}{}", json!([null, moved]))],
        )?;
    }
    Ok(())
}
/// Copy one file from elsewhere on this computer into the project, as a
/// reversible edit. The researcher chose `source` in a dialog or by dropping it.
pub(super) fn import_file(
    store: &Store,
    ws: &str,
    directory: &str,
    source: &str,
) -> WorkbenchResult<Value> {
    let source = Path::new(source);
    if !source.is_absolute() {
        return Err(WorkbenchError::invalid("Choose a file on this computer"));
    }
    let name = source
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or_else(|| WorkbenchError::invalid("This file name cannot be used in a project"))?;
    let path = if directory.is_empty() {
        name.to_string()
    } else {
        format!("{directory}/{name}")
    };
    let file = crate::safety::open_regular_file(source).map_err(err)?;
    let mut bytes = Vec::new();
    file.take(MAX_FILE + 1)
        .read_to_end(&mut bytes)
        .map_err(err)?;
    if bytes.len() as u64 > MAX_FILE {
        return Err(WorkbenchError::invalid(
            "Files added here are limited to 32 MB",
        ));
    }
    super::assistant_files::create_file(
        store,
        ws,
        None,
        &path,
        &bytes,
        super::tasks::Author::Researcher,
    )?;
    Ok(json!({ "path": path }))
}
/// Send one entry to the system Trash. Nothing here deletes permanently: when
/// the system offers no Trash for this volume, the action fails.
pub(super) fn trash_entry(store: &Store, ws: &str, path: &str) -> WorkbenchResult<Value> {
    files::relative(path)?;
    let folder = root(store, ws)?;
    research::jobs::ensure_paths_free(ws, &folder, [path])?;
    let stat = SafeRoot::open(&folder)?
        .stat(path)?
        .ok_or_else(|| WorkbenchError::invalid(format!("Missing file: {path}")))?;
    if !matches!(stat.kind, EntryKind::File | EntryKind::Folder) {
        return Err(WorkbenchError::invalid(
            "Only files and folders can be moved to the Trash",
        ));
    }
    // `SafeRoot::stat` walked the parents without following links. The Trash API
    // takes a pathname, so confirm it still resolves inside the project.
    let target = folder.join(path);
    let parent = target
        .parent()
        .ok_or_else(|| WorkbenchError::invalid("Invalid file path"))?
        .canonicalize()
        .map_err(err)?;
    if !parent.starts_with(folder.canonicalize().map_err(err)?) {
        return Err(WorkbenchError::invalid("This file left the project folder"));
    }
    let name = target
        .file_name()
        .ok_or_else(|| WorkbenchError::invalid("Invalid file path"))?;
    system_trash(&parent.join(name))?;
    Ok(json!({ "path": path }))
}
/// The Windows shell deletes outright on a volume with no Recycle Bin, whatever
/// it was asked, so only a fixed local disk is trusted with an item. `drive_type`
/// answers as `GetDriveTypeW` does for the volume holding a path.
#[cfg(any(windows, test))]
fn require_recycle_bin(path: &str, drive_type: impl FnOnce(&str) -> u32) -> WorkbenchResult<()> {
    const DRIVE_FIXED: u32 = 3;
    let path = crate::external_path::windows_system_path(path);
    if path.starts_with(r"\\") || drive_type(&path) != DRIVE_FIXED {
        return Err(WorkbenchError::invalid(
            "This drive has no Recycle Bin, so Pipeline left the item where it is. Nothing was \
             deleted.",
        ));
    }
    Ok(())
}
#[cfg(windows)]
fn drive_type(path: &str) -> u32 {
    use windows_sys::Win32::Storage::FileSystem::{GetDriveTypeW, GetVolumePathNameW};
    let path: Vec<u16> = path.encode_utf16().chain(Some(0)).collect();
    let mut volume = [0u16; 1024];
    // SAFETY: the path is NUL-terminated and the buffer is writable for its
    // stated length. A failed lookup reports an unknown drive.
    unsafe {
        if GetVolumePathNameW(path.as_ptr(), volume.as_mut_ptr(), volume.len() as u32) == 0 {
            return 0;
        }
        GetDriveTypeW(volume.as_ptr())
    }
}
/// Refuses a path whose volume has no Trash, before anything is set aside for
/// it. Only Windows can tell in advance; elsewhere the Trash itself refuses.
pub(super) fn ensure_trash_available(path: &Path) -> WorkbenchResult<()> {
    #[cfg(windows)]
    require_recycle_bin(&path.to_string_lossy(), drive_type)?;
    #[cfg(not(windows))]
    let _ = path;
    Ok(())
}
pub(super) fn system_trash(path: &Path) -> WorkbenchResult<()> {
    ensure_trash_available(path)?;
    #[allow(unused_mut)]
    let mut context = trash::TrashContext::default();
    // The default Finder route needs the Automation permission and a prompt.
    #[cfg(target_os = "macos")]
    {
        use trash::macos::{DeleteMethod, TrashContextExtMacos as _};
        context.set_delete_method(DeleteMethod::NsFileManager);
    }
    context.delete(path).map_err(|error| {
        WorkbenchError::storage(
            "The system Trash refused this item; nothing was deleted",
            error,
        )
    })
}

#[cfg(test)]
mod tests;
