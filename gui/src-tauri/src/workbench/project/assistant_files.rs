//! All conversation providers use the Studio's scoped handles and edit journal.
//! `project_read` answers a Stata or Parquet file with its dictionary, so no
//! provider receives a data file's rows through this tool.
use super::super::store;
use super::*;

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

/// `turn` is the harness of the turn that calls, when there is one. Writes
/// follow its access, not the conversation's: a second model's turn is
/// read-only even where the conversation allows edits.
pub(crate) fn call_as(
    store: &Store,
    session_id: &str,
    turn: Option<&research::EffectiveHarness>,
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
    let checkpoint = snapshot
        .session
        .overrides
        .get("projectCheckpointId")
        .and_then(Value::as_str);
    let root = store.runtime_root(session_id)?;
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
            if let Some(named) = input["folder"].as_str().filter(|name| !name.is_empty()) {
                let named = format!("@{}/", named.trim_start_matches('@').trim_end_matches('/'));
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
            let edit = match turn {
                Some(turn) => turn.mode == "edit",
                None => research::resolve_harness(store, session_id)?.mode == "edit",
            };
            if !edit {
                return Err(WorkbenchError::invalid(
                    "File editing needs Allow edits, under Assistants in Project settings or Access mode in Assistant settings",
                ));
            }
            if let Some(((other, _), _)) =
                store::split_folder_path(argument("path")?, &others, named_folder)
            {
                return Err(WorkbenchError::invalid(format!(
                    "This conversation can read @{} but not change it. Ask the researcher to choose that folder under Works in, below the message box, or to start a conversation there.",
                    other.name
                )));
            }
            let _write_lease = super::agent_locks::admit(store, ws, &root, argument("path")?)?;
            if super::super::discovery::role_policy(store, session_id)?.is_some() {
                return super::discovery_files::mutate(
                    store,
                    session_id,
                    tool,
                    input,
                    operation_id,
                );
            }
            let editor_root = match checkpoint {
                Some(id) => session_task_root(store, ws, id)?,
                None => super::root(store, ws)?,
            };
            if root != editor_root {
                return Err(WorkbenchError::invalid(
                    "This scoped conversation cannot edit the project's main working folder",
                ));
            }
            // Only a job that declares this file holds it back. An idle Files
            // interpreter session claims nothing, and none reaches a copy.
            research::jobs::ensure_paths_free(ws, &root, [argument("path")?])?;
            studio::studio_mutate(
                store,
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
            .map_err(|mut error| {
                if error.message.starts_with(EXISTS) {
                    error.message = "This file already exists; read it and use project_edit".into();
                }
                error
            })
        }
        _ => Err(WorkbenchError::invalid("Unknown project file tool")),
    }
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
) -> WorkbenchResult<Value> {
    files::relative(path)?;
    if bytes.len() as u64 > MAX_FILE || ignored(path, &[]) {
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
    let (cp, application) = tasks::save_editor_file(store, ws, checkpoint, path, None, bytes)?;
    Ok(
        json!({"created":true,"path":path,"hash":hash(bytes),"bytes":bytes.len(),"checkpointId":cp,"application":application}),
    )
}

pub(crate) fn capture_session(store: &Store, session: &str) -> WorkbenchResult<()> {
    let snapshot = store.session_snapshot(session)?;
    if let (Some(ws), Some(cp)) = (
        snapshot.working_folder().map(|folder| folder.id.as_str()),
        snapshot.session.overrides["projectCheckpointId"].as_str(),
    ) {
        // A background scan holds the lock only briefly; wait for it rather
        // than lose the turn's capture.
        let _guard = lock_waiting(store, ws)?;
        tasks::capture_changes(store, ws, cp)?;
    }
    Ok(())
}
