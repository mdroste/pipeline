//! All conversation providers use the Studio's scoped handles and edit journal.
//! `project_read` answers a Stata or Parquet file with its dictionary, so no
//! provider receives a data file's rows through this tool.
use super::super::store;
use super::{
    conversation_copy, decode, file_formats, files, hash, home_record, ignored, listing_at,
    lock_waiting, research, scan_limited, session_task_root, studio, tasks, Inventory,
    ProjectHomeSettings, Store, WorkbenchError, WorkbenchResult, MAX_FILE,
};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

/// How a taken path is reported to a person. An assistant is told what to do next.
const EXISTS: &str = "Already exists: ";

pub(crate) fn catalog(edit: bool) -> Vec<Value> {
    let mut tools = vec![
        json!({"name":"project_files","description":"List up to 200 files in this conversation's project or working copy. A project can have several folders: the reply names the others in otherFolders. Pass one as folder, for example @Code, to list it.","inputSchema":{"type":"object","properties":{"folder":{"type":"string"}},"additionalProperties":false}}),
        json!({"name":"project_read","description":"Read a project text file up to 256 KiB and return its hash for a subsequent edit. A file in another folder of the project is named by its folder, as in @Code/analysis/main.do. A Stata (.dta) or Parquet (.parquet) data file of any size returns its dictionary instead: variables, labels, types and the row count, with no rows.","inputSchema":{"type":"object","properties":{"path":{"type":"string"}},"required":["path"],"additionalProperties":false}}),
    ];
    if edit {
        tools.push(json!({"name":"project_edit","description":"Replace an existing text file using its exact previously read hash. Changes are recoverable and never overwrite a concurrent edit.","inputSchema":{"type":"object","properties":{"path":{"type":"string"},"expectedHash":{"type":"string"},"content":{"type":"string"}},"required":["path","expectedHash","content"],"additionalProperties":false}}));
        tools.push(json!({"name":"project_create","description":"Create a new text file, including missing parent directories. Refuses existing paths. Changes in a working copy await acceptance; other changes use the recoverable project editor.","inputSchema":{"type":"object","properties":{"path":{"type":"string"},"content":{"type":"string"}},"required":["path","content"],"additionalProperties":false}}));
    }
    tools
}

/// A call made outside any turn, with the conversation's own access.
#[cfg(test)]
pub(crate) fn call(
    store: &Store,
    session_id: &str,
    tool: &str,
    input: &Value,
    operation_id: &str,
) -> WorkbenchResult<Value> {
    call_as(store, session_id, None, tool, input, operation_id)
}

/// `turn` is the access of the turn that calls, when there is one. Writes
/// follow it, not the conversation's: a second model's turn is
/// read-only even where the conversation allows edits.
pub(crate) fn call_as(
    store: &Store,
    session_id: &str,
    turn: Option<&research::Access>,
    tool: &str,
    input: &Value,
    operation_id: &str,
) -> WorkbenchResult<Value> {
    let snapshot = store.session_snapshot(session_id)?;
    let folder = snapshot
        .working_folder()
        .ok_or_else(|| WorkbenchError::invalid("Select a project first"))?;
    let ws = folder.id.as_str();
    let others = store.readable_folders(&snapshot)?;
    let checkpoint = conversation_copy::live_copy(store, &snapshot)?;
    let checkpoint = checkpoint.as_deref();
    let root = store.runtime_root(session_id)?;
    let discovery = crate::workbench::store::discovery_roles::is_role(store, session_id)?;
    let mut input = std::borrow::Cow::Borrowed(input);
    if let (Some(path), false) = (input["path"].as_str(), discovery) {
        if let Some(own) = own_path(store, folder, &root, path)?.map(str::to_owned) {
            input.to_mut()["path"] = json!(own);
        }
    }
    let mut note = None;
    if let ("project_edit", Some(path), Some(content)) =
        (tool, input["path"].as_str(), input["content"].as_str())
    {
        if let Some((text, kept)) = like_current(&root, path, content) {
            input.to_mut()["content"] = json!(text);
            note = Some(kept);
        }
    }
    let input = input.as_ref();
    let argument = |name: &str| {
        input
            .get(name)
            .and_then(Value::as_str)
            .ok_or_else(|| WorkbenchError::invalid(format!("Missing {name}")))
    };
    match tool {
        "project_files" => {
            // A listing reads no file: project_read gives the hash an edit needs.
            // The project itself leaves out what its settings exclude, as its
            // working copies already do.
            let named = input["folder"].as_str().filter(|name| !name.is_empty());
            let named = named
                .map(|name| format!("@{}/", name.trim_start_matches('@').trim_end_matches('/')));
            let own = match &named {
                Some(named) => own_path(store, folder, &root, named)?.is_some(),
                None => true,
            };
            if let Some(named) = named.filter(|_| !own) {
                let ((folder, root), _) = store::split_folder_path(&named, &others, named_folder)
                    .ok_or_else(|| {
                    WorkbenchError::invalid(format!(
                        "This project has no other folder called {}",
                        named.trim_end_matches('/')
                    ))
                })?;
                let settings: ProjectHomeSettings = decode(&home_record(store, &folder.id)?)?;
                let inventory = listing_at(root, &settings.ignored_paths, true)?;
                return Ok(listed_files(&inventory, &format!("@{}/", folder.name)));
            }
            let (root, owner) = store.runtime_file_scope(session_id)?;
            let inventory = match owner {
                crate::workbench::store::RuntimeFileOwner::Project {
                    workspace_id,
                    checkpoint_id: None,
                } => {
                    let settings: ProjectHomeSettings =
                        decode(&home_record(store, &workspace_id)?)?;
                    listing_at(&root, &settings.ignored_paths, true)?
                }
                _ => listing_at(&root, &[], false)?,
            };
            let mut listed = listed_files(&inventory, "");
            if !others.is_empty() {
                listed["otherFolders"] = others
                    .iter()
                    .map(|(folder, _)| json!(format!("@{}", folder.name)))
                    .collect();
            }
            Ok(listed)
        }
        "project_read" => {
            let requested = argument("path")?;
            let (root, path) = match store::split_folder_path(requested, &others, named_folder) {
                Some(((_, root), path)) => (root, path),
                None => (&root, requested),
            };
            files::relative(path)?;
            let safe = files::SafeRoot::open(root)?;
            // A data file answers with what it declares, never its rows, and
            // is not read whole: it may be far larger than any text limit.
            if crate::workbench::data::is_data_file(path) {
                let codebook = file_formats::codebook(&safe, path).map_err(|mut error| {
                    error.message = format!(
                        "The dictionary of this data file could not be read. {}",
                        error.message
                    );
                    error
                })?;
                return Ok(json!({
                    "path":requested,"kind":"data_dictionary","format":codebook.format,
                    "rows":codebook.rows,"variables":codebook.variables,
                    "sizeBytes":codebook.size,"text":codebook.text,
                    "scope":"Dictionary only: what the file declares about its variables. No rows were read, and this tool cannot return any."
                }));
            }
            let bytes = safe.read(path)?;
            if bytes.len() > 256 * 1024 {
                return Err(WorkbenchError::invalid("Project tool reads are limited to 256 KiB. Attach a selected excerpt for larger files."));
            }
            let digest = hash(&bytes);
            let text = String::from_utf8(bytes).map_err(|_| {
                WorkbenchError::invalid(
                    "Use the paper tools or attach this file for non-text content",
                )
            })?;
            Ok(json!({"path":requested,"hash":digest,"text":text}))
        }
        "project_edit" | "project_create" | "project_artifact" => {
            let own;
            let turn = match turn {
                Some(turn) => turn,
                None => {
                    own = research::resolve_access(store, session_id, None)?.access;
                    &own
                }
            };
            let named = match discovery {
                true => None,
                false => folder_named(store, folder, argument("path")?)?,
            };
            may_write(turn, checkpoint, named.map(|(folder, _)| folder.name))?;
            let _write_lease = super::agent_locks::admit(store, ws, &root, argument("path")?)?;
            if crate::workbench::store::discovery_roles::role_policy(store, session_id)?.is_some() {
                let saved =
                    super::discovery_files::mutate(store, session_id, tool, input, operation_id)?;
                return Ok(noted(saved, note));
            }
            works_in_editor_folder(store, ws, checkpoint, &root)?;
            // Only a job that declares this file holds it back. An idle Files
            // interpreter session claims nothing, and none reaches a copy.
            research::jobs::ensure_paths_free(ws, &root, [argument("path")?])?;
            studio::studio_mutate_as(
                store,
                tasks::Author::Assistant,
                studio::StudioMutation {
                    workspace_id: ws.into(),
                    operation_id: operation_id.into(),
                    action: if tool != "project_edit" {
                        use base64::Engine as _;
                        studio::StudioAction::CreateFile {
                            checkpoint_id: checkpoint.map(str::to_owned),
                            path: argument("path")?.into(),
                            base64: if tool == "project_artifact" {
                                argument("base64")?.to_string()
                            } else {
                                base64::engine::general_purpose::STANDARD
                                    .encode(argument("content")?)
                            },
                        }
                    } else {
                        studio::StudioAction::SaveText {
                            checkpoint_id: checkpoint.map(str::to_owned),
                            path: argument("path")?.into(),
                            expected_hash: argument("expectedHash")?.into(),
                            content: argument("content")?.into(),
                        }
                    },
                },
            )
            .map(|saved| noted(saved, note))
            .map_err(taken)
        }
        _ => Err(WorkbenchError::invalid("Unknown project file tool")),
    }
}

/// A write as the researcher is asked about it.
pub(crate) struct Preview {
    /// The folder `path` is in.
    pub folder: PathBuf,
    pub path: String,
    /// The file's text now, or none when the write creates it.
    pub before: Option<String>,
    /// Its text afterwards, or none when that is not text.
    pub after: Option<String>,
}

/// Checks a write to the project's own files as the write itself will be
/// checked, and changes nothing. None when the file already holds `bytes`.
/// `expected` is the hash an edit was read at; without one the file is new.
pub(crate) fn preview(
    store: &Store,
    session_id: &str,
    turn: &research::Access,
    path: &str,
    expected: Option<&str>,
    bytes: &[u8],
) -> WorkbenchResult<Option<Preview>> {
    let snapshot = store.session_snapshot(session_id)?;
    let folder = snapshot
        .working_folder()
        .ok_or_else(|| WorkbenchError::invalid("Select a project first"))?;
    let ws = folder.id.as_str();
    let root = store.runtime_root(session_id)?;
    let own = own_path(store, folder, &root, path)?;
    let path = own.unwrap_or(path);
    let kept = expected
        .and_then(|_| std::str::from_utf8(bytes).ok())
        .and_then(|text| like_current(&root, path, text));
    let bytes = kept.as_ref().map_or(bytes, |(text, _)| text.as_bytes());
    let named = folder_named(store, folder, path)?;
    may_write(turn, None, named.map(|(folder, _)| folder.name))?;
    let _write_lease = super::agent_locks::admit(store, ws, &root, path)?;
    works_in_editor_folder(store, ws, None, &root)?;
    let before = match expected {
        Some(expected) => {
            let current = studio::text_to_replace(store, ws, None, path, expected, bytes.len())?;
            if current.content.as_bytes() == bytes {
                return Ok(None);
            }
            Some(current.content)
        }
        None => {
            free_for_file(store, ws, None, path, bytes.len()).map_err(taken)?;
            None
        }
    };
    let after = std::str::from_utf8(bytes)
        .ok()
        .filter(|text| !text.contains('\0'))
        .map(str::to_owned);
    Ok(Some(Preview {
        folder: root,
        path: path.into(),
        before,
        after,
    }))
}

/// `path` without the `@Name/` of the folder the conversation works in, which
/// its history can hold from when it worked in another. `None` for any other
/// path, and for one that names a file as it is written.
fn own_path<'a>(
    store: &Store,
    working: &store::Workspace,
    root: &Path,
    path: &'a str,
) -> WorkbenchResult<Option<&'a str>> {
    if !path.starts_with('@') || root.join(path).is_file() {
        return Ok(None);
    }
    Ok(folder_named(store, working, path)?
        .filter(|(folder, _)| folder.id == working.id)
        .map(|(_, inside)| inside))
}

/// The project folder that `@Name/path` names, whether or not it is on this
/// computer, and the path inside it.
fn folder_named<'a>(
    store: &Store,
    working: &store::Workspace,
    path: &'a str,
) -> WorkbenchResult<Option<(store::ProjectFolder, &'a str)>> {
    if !path.starts_with('@') {
        return Ok(None);
    }
    let folders = store.project_folders(working.parent_id.as_deref().unwrap_or(&working.id))?;
    let named = store::split_folder_path(path, &folders, |folder| &folder.name);
    Ok(named.map(|(folder, inside)| (folder.clone(), inside)))
}

/// `text` with the line endings and byte-order mark the file at `path` has now,
/// and what was kept, when they differ. Models usually answer with plain line
/// feeds, and every line of a Windows file would then read as changed. A file
/// that already mixes endings is left to the text.
fn like_current(root: &Path, path: &str, text: &str) -> Option<(String, &'static str)> {
    const MARK: char = '\u{feff}';
    let current = files::SafeRoot::open(root)
        .ok()?
        .optional_read(path)
        .ok()??;
    let current = std::str::from_utf8(&current).ok()?;
    let mut kept = text.to_owned();
    let lines = current.matches('\n').count();
    match current.matches("\r\n").count() {
        _ if lines == 0 => (),
        0 => kept = kept.replace("\r\n", "\n"),
        windows if windows == lines => kept = kept.replace("\r\n", "\n").replace('\n', "\r\n"),
        _ => (),
    }
    if current.starts_with(MARK) && !kept.starts_with(MARK) {
        kept.insert(0, MARK);
    }
    (kept != text).then_some((
        kept,
        "The file's own line endings and byte-order mark were kept.",
    ))
}

fn noted(mut saved: Value, note: Option<&str>) -> Value {
    if let (Some(note), Some(fields)) = (note, saved.as_object_mut()) {
        fields.insert("note".into(), json!(note));
    }
    saved
}

/// `elsewhere` is the project folder the path names, when it names one.
fn may_write(
    turn: &research::Access,
    copy: Option<&str>,
    elsewhere: Option<String>,
) -> WorkbenchResult<()> {
    if turn.mode != "edit" {
        return Err(WorkbenchError::invalid(
            "To edit files, set File changes allowed to Yes under Assistants in Project settings or in Assistant settings",
        ));
    }
    if let Some(other) = elsewhere {
        return Err(WorkbenchError::invalid(format!(
            "This conversation can read @{other} but not change it. Ask the researcher to choose that folder under Works in, below the message box, or to start a conversation there."
        )));
    }
    // A discovery role has a folder of its own and no project copy.
    if copy.is_none()
        && turn.file_mode == "review"
        && !turn.permission_profile.starts_with("discovery-")
    {
        return Err(WorkbenchError::conflict(
            "This conversation keeps file changes in a review copy, and it has none now. Its next message makes one. Nothing was changed.",
        ));
    }
    Ok(())
}

fn works_in_editor_folder(
    store: &Store,
    ws: &str,
    checkpoint: Option<&str>,
    root: &Path,
) -> WorkbenchResult<()> {
    let editor_root = match checkpoint {
        Some(id) => session_task_root(store, ws, id)?,
        None => super::root(store, ws)?,
    };
    if root != editor_root {
        return Err(WorkbenchError::invalid(
            "This scoped conversation cannot edit the project's main working folder",
        ));
    }
    Ok(())
}

/// Tells an assistant what to do about a path that is taken.
fn taken(mut error: WorkbenchError) -> WorkbenchError {
    if error.message.starts_with(EXISTS) {
        error.message = "This file already exists; read it and use project_edit".into();
    }
    error
}

fn named_folder(folder: &(store::ProjectFolder, PathBuf)) -> &str {
    &folder.0.name
}

/// Up to 200 files as the assistant names them.
fn listed_files(inventory: &Inventory, prefix: &str) -> Value {
    let files: Vec<Value> = inventory
        .files
        .iter()
        .take(200)
        .map(|f| json!({"path":format!("{prefix}{}", f.path),"size":f.size,"status":f.status}))
        .collect();
    json!({
        "files":files,
        "truncated":scan_limited(inventory) || inventory.files.len() > 200,
        "warnings":inventory.warnings
    })
}

/// Called only inside studio_mutate's durable operation and project lock.
pub(super) fn create_file(
    store: &Store,
    ws: &str,
    checkpoint: Option<&str>,
    path: &str,
    bytes: &[u8],
    author: tasks::Author,
) -> WorkbenchResult<Value> {
    free_for_file(store, ws, checkpoint, path, bytes.len())?;
    let (cp, application) =
        tasks::save_editor_file(store, ws, checkpoint, path, None, bytes, author)?;
    Ok(
        json!({"created":true,"path":path,"hash":hash(bytes),"bytes":bytes.len(),"checkpointId":cp,"application":application}),
    )
}

/// Whether a new file of this size may be created at `path`.
fn free_for_file(
    store: &Store,
    ws: &str,
    checkpoint: Option<&str>,
    path: &str,
    size: usize,
) -> WorkbenchResult<()> {
    files::relative(path)?;
    if size as u64 > MAX_FILE || ignored(path, &[]) {
        return Err(WorkbenchError::invalid(
            "Choose a file outside build/cache folders, no larger than 32 MiB",
        ));
    }
    let root = match checkpoint {
        Some(cp) => session_task_root(store, ws, cp)?,
        None => super::root(store, ws)?,
    };
    research::jobs::ensure_paths_free(ws, &root, [path])?;
    if files::SafeRoot::open(&root)?.optional_read(path)?.is_some() {
        return Err(WorkbenchError::conflict(format!("{EXISTS}{path}")));
    }
    Ok(())
}

pub(crate) fn capture_session(store: &Store, session: &str) -> WorkbenchResult<()> {
    let snapshot = store.session_snapshot(session)?;
    if let (Some(ws), Some(cp)) = (
        snapshot.working_folder().map(|folder| folder.id.as_str()),
        conversation_copy::live_copy(store, &snapshot)?,
    ) {
        // A background scan holds the lock only briefly; wait for it rather
        // than lose the turn's capture.
        let _guard = lock_waiting(store, ws)?;
        tasks::capture_changes(store, ws, &cp)?;
    }
    Ok(())
}
