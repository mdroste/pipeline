//! A project's folders: its main one, on the project's own row, and any
//! further ones, each a row whose `parent_id` is the project.
//!
//! A conversation belongs to the project and works in one of its folders: the
//! one named by `projectFolderId` in its settings, or the main one. It reads
//! the others. Outside the folder a path starts from, a path is written
//! `@Name/path`, so a folder's name is unique in its project and holds no
//! separator. A folder belongs to one project, since locks, jobs and copies
//! take turns by row.
use super::*;

/// The setting that names the folder a conversation works in.
pub(crate) const SESSION_FOLDER: &str = "projectFolderId";
const MAX_FOLDERS: usize = 8;
const MAX_NAME_CHARS: usize = 60;

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ProjectFolder {
    /// The row file, edit and version control requests name. For the main
    /// folder it is the project's own.
    pub id: String,
    pub name: String,
    pub main: bool,
    /// Absent until a folder is chosen on this computer.
    pub root: Option<String>,
    pub missing_root_at: Option<String>,
    pub revision: i64,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AddFolderRequest {
    pub workspace_id: String,
    pub root: String,
    /// The folder's own name when absent.
    #[serde(default)]
    pub name: Option<String>,
    pub operation_id: String,
}

/// Names one further folder of a project.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FolderRequest {
    pub workspace_id: String,
    pub folder_id: String,
    pub operation_id: String,
}

fn failed(error: rusqlite::Error) -> WorkbenchError {
    WorkbenchError::storage("Failed to read the project's folders", error)
}

fn base_name(root: &str) -> Option<String> {
    let name = root
        .trim_end_matches(['/', '\\'])
        .rsplit(['/', '\\'])
        .next()?;
    let name: String = name
        .chars()
        .map(|c| {
            if c.is_control() || matches!(c, ':' | '@') {
                ' '
            } else {
                c
            }
        })
        .take(MAX_NAME_CHARS)
        .collect();
    let name = name.trim().trim_end_matches('.').trim();
    (!name.is_empty()).then(|| name.to_owned())
}

/// What the main folder is called: the name of the folder on this computer.
fn main_name(project: &Workspace) -> String {
    project
        .root
        .as_deref()
        .and_then(base_name)
        .unwrap_or_else(|| "Main folder".into())
}

fn valid_name(name: &str) -> WorkbenchResult<String> {
    let name = name.trim();
    if name.is_empty()
        || name.chars().count() > MAX_NAME_CHARS
        || name.ends_with('.')
        || name
            .chars()
            .any(|c| c.is_control() || matches!(c, '/' | '\\' | ':' | '@'))
    {
        return Err(WorkbenchError::invalid(
            "Enter a folder name up to 60 characters, without / \\ : or @, and not ending in a period.",
        ));
    }
    Ok(name.to_owned())
}

/// Folders of one project may not hold one another: a file would then have
/// two paths, and a lock on one would not protect it at the other.
pub(super) fn ensure_apart(
    connection: &Connection,
    project: &str,
    except: Option<&str>,
    root: &Path,
) -> WorkbenchResult<()> {
    let mut statement = connection
        .prepare("SELECT root FROM workspaces WHERE (id=?1 OR parent_id=?1) AND id<>?2 AND root IS NOT NULL")
        .map_err(failed)?;
    let others = statement
        .query_map(params![project, except.unwrap_or("")], |row| {
            row.get::<_, String>(0)
        })
        .map_err(failed)?;
    for other in others {
        let other = PathBuf::from(other.map_err(failed)?);
        let other = other.canonicalize().unwrap_or(other);
        if root.starts_with(&other) || other.starts_with(root) {
            return Err(WorkbenchError::invalid(
                "This project already uses that folder, or one inside or around it. Choose a separate folder.",
            ));
        }
    }
    Ok(())
}

/// The project that has a folder attached, when one does.
fn owner_name(
    connection: &Connection,
    root: &str,
    identity: &str,
) -> WorkbenchResult<Option<String>> {
    connection
        .query_row(
            "SELECT COALESCE((SELECT p.name FROM workspaces p WHERE p.id=w.parent_id),w.name) FROM workspaces w WHERE w.root=?1 OR w.root_identity=?2 LIMIT 1",
            [root, identity],
            |row| row.get(0),
        )
        .optional()
        .map_err(failed)
}

fn further(connection: &Connection, project: &str) -> WorkbenchResult<Vec<Workspace>> {
    let mut statement = connection
        .prepare(&format!(
            "SELECT {WORKSPACE_COLUMNS} FROM workspaces WHERE parent_id=?1 AND archived_at IS NULL ORDER BY created_at,id"
        ))
        .map_err(failed)?;
    let rows = statement
        .query_map([project], read_workspace_row)
        .map_err(failed)?
        .collect::<Result<_, _>>()
        .map_err(failed);
    rows
}

fn load_project(connection: &Connection, id: &str) -> WorkbenchResult<Workspace> {
    let project = load_workspace(connection, id)?;
    if project.parent_id.is_some() {
        return Err(WorkbenchError::invalid("Choose a project"));
    }
    if project.archived_at.is_some() {
        return Err(WorkbenchError::invalid("Restore this project first"));
    }
    Ok(project)
}

fn describe(workspace: Workspace, main: bool) -> ProjectFolder {
    ProjectFolder {
        name: if main {
            main_name(&workspace)
        } else {
            workspace.name
        },
        main,
        id: workspace.id,
        root: workspace.root,
        missing_root_at: workspace.missing_root_at,
        revision: workspace.revision,
    }
}

fn free_name(taken: &[String], wanted: &str) -> String {
    let used = |name: &str| taken.iter().any(|t| t.eq_ignore_ascii_case(name));
    if !used(wanted) {
        return wanted.to_owned();
    }
    let stem: String = wanted.chars().take(MAX_NAME_CHARS - 4).collect();
    (2..)
        .map(|n| format!("{} {n}", stem.trim_end()))
        .find(|name| !used(name))
        .expect("a free number")
}

/// The further folder a conversation works in. One since removed, or of a
/// project it has left, leaves the main folder.
pub(super) fn chosen(
    connection: &Connection,
    project: Option<&Workspace>,
    session: &WorkbenchSession,
) -> WorkbenchResult<Option<Workspace>> {
    let (Some(project), Some(chosen)) = (project, session.overrides[SESSION_FOLDER].as_str())
    else {
        return Ok(None);
    };
    connection
        .query_row(
            &format!("SELECT {WORKSPACE_COLUMNS} FROM workspaces WHERE id=?1 AND parent_id=?2 AND archived_at IS NULL"),
            [chosen, project.id.as_str()],
            read_workspace_row,
        )
        .optional()
        .map_err(failed)
}

impl SessionSnapshot {
    /// The row of the folder the conversation works in; `None` outside a project.
    pub(crate) fn working_folder(&self) -> Option<&Workspace> {
        self.folder.as_ref().or(self.workspace.as_ref())
    }
}

impl Store {
    /// Every folder of a project, the main one first.
    pub fn project_folders(&self, project: &str) -> WorkbenchResult<Vec<ProjectFolder>> {
        validate_id("workspace id", project)?;
        let connection = self.pooled_connection()?;
        let project = load_workspace(&connection, project)?;
        let further = further(&connection, &project.id)?;
        Ok(std::iter::once(describe(project, true))
            .chain(further.into_iter().map(|folder| describe(folder, false)))
            .collect())
    }

    pub fn add_project_folder(&self, request: AddFolderRequest) -> WorkbenchResult<ProjectFolder> {
        validate_id("workspace id", &request.workspace_id)?;
        validate_id("operation id", &request.operation_id)?;
        let canonical = roots::canonical_workspace_root(Path::new(&request.root), &self.root)?;
        let root = canonical.to_string_lossy().into_owned();
        let identity = root_identity(&canonical)?;
        let timestamp = now();
        let mut connection = self.pooled_connection()?;
        let transaction = connection
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(failed)?;
        ensure_operation_unused(&transaction, &request.operation_id)?;
        let project = load_project(&transaction, &request.workspace_id)?;
        if project.root.is_none() {
            return Err(WorkbenchError::invalid(
                "Attach the project's main folder first",
            ));
        }
        ensure_apart(&transaction, &project.id, None, &canonical)?;
        if let Some(owner) = owner_name(&transaction, &root, &identity)? {
            return Err(WorkbenchError::invalid(format!(
                "The project “{owner}” already uses this folder. A folder can belong to one project."
            )));
        }
        let folders = further(&transaction, &project.id)?;
        if folders.len() + 1 >= MAX_FOLDERS {
            return Err(WorkbenchError::invalid(format!(
                "A project can have up to {MAX_FOLDERS} folders."
            )));
        }
        let mut taken: Vec<String> = folders.into_iter().map(|folder| folder.name).collect();
        taken.push(main_name(&project));
        let name = match &request.name {
            Some(name) => {
                let name = valid_name(name)?;
                if taken.iter().any(|t| t.eq_ignore_ascii_case(&name)) {
                    return Err(WorkbenchError::invalid(
                        "Another folder of this project has that name.",
                    ));
                }
                name
            }
            None => free_name(&taken, &base_name(&root).unwrap_or_else(|| "Folder".into())),
        };
        // A folder removed earlier comes back as itself, with its history.
        let returning: Option<String> = transaction
            .query_row(
                "SELECT id FROM workspaces WHERE parent_id=?1 AND archived_at IS NOT NULL AND name=?2 COLLATE NOCASE ORDER BY archived_at DESC LIMIT 1",
                params![project.id, name],
                |row| row.get(0),
            )
            .optional()
            .map_err(failed)?;
        let id = match returning {
            Some(id) => {
                transaction
                    .execute(
                        "UPDATE workspaces SET name=?2,root=?3,root_identity=?4,archived_at=NULL,missing_root_at=NULL,revision=revision+1,updated_at=?5 WHERE id=?1",
                        params![id, name, root, identity, timestamp],
                    )
                    .map_err(|error| map_constraint("Failed to add the folder", error))?;
                id
            }
            None => {
                let id = new_id("folder")?;
                transaction
                    .execute(
                        "INSERT INTO workspaces(id,name,root,root_identity,settings_revision,revision,created_at,updated_at,parent_id) VALUES(?1,?2,?3,?4,0,1,?5,?5,?6)",
                        params![id, name, root, identity, timestamp, project.id],
                    )
                    .map_err(|error| map_constraint("Failed to add the folder", error))?;
                id
            }
        };
        record_change(
            &transaction,
            &request.operation_id,
            &project.id,
            &id,
            "project_folder_added",
            &timestamp,
        )?;
        let added = load_workspace(&transaction, &id)?;
        transaction.commit().map_err(failed)?;
        Ok(describe(added, false))
    }

    pub fn rename_project_folder(
        &self,
        request: FolderRequest,
        name: &str,
    ) -> WorkbenchResult<ProjectFolder> {
        let name = valid_name(name)?;
        self.change_folder(
            request,
            "project_folder_renamed",
            |transaction, project, folder| {
                let clash = further(transaction, &project.id)?
                    .into_iter()
                    .filter(|other| other.id != folder.id)
                    .map(|other| other.name)
                    .chain([main_name(project)])
                    .any(|other| other.eq_ignore_ascii_case(&name));
                if clash {
                    return Err(WorkbenchError::invalid(
                        "Another folder of this project has that name.",
                    ));
                }
                transaction
                .execute(
                    "UPDATE workspaces SET name=?2,revision=revision+1,updated_at=?3 WHERE id=?1",
                    params![folder.id, name, now()],
                )
                .map_err(failed)?;
                Ok(())
            },
        )
    }

    /// Takes a folder out of its project. Its files stay on disk, its edit
    /// history stays saved, and its conversations return to the main folder.
    /// The caller has checked that nothing is running or waiting for review.
    pub(crate) fn remove_project_folder(
        &self,
        request: FolderRequest,
    ) -> WorkbenchResult<ProjectFolder> {
        self.change_folder(request, "project_folder_removed", |transaction, _, folder| {
            transaction
                .execute(
                    "UPDATE workspaces SET root=NULL,root_identity=NULL,missing_root_at=NULL,archived_at=?2,revision=revision+1,updated_at=?2 WHERE id=?1",
                    params![folder.id, now()],
                )
                .map_err(failed)?;
            transaction
                .execute(
                    "UPDATE sessions SET overrides_json=json_remove(overrides_json,'$.projectFolderId','$.projectCheckpointId','$.automaticWorkingCopy'),revision=revision+1 WHERE json_extract(overrides_json,'$.projectFolderId')=?1",
                    [&folder.id],
                )
                .map_err(failed)?;
            Ok(())
        })
    }

    fn change_folder(
        &self,
        request: FolderRequest,
        action: &str,
        change: impl FnOnce(&Connection, &Workspace, &Workspace) -> WorkbenchResult<()>,
    ) -> WorkbenchResult<ProjectFolder> {
        validate_id("workspace id", &request.workspace_id)?;
        validate_id("folder id", &request.folder_id)?;
        validate_id("operation id", &request.operation_id)?;
        let mut connection = self.pooled_connection()?;
        let transaction = connection
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(failed)?;
        ensure_operation_unused(&transaction, &request.operation_id)?;
        let project = load_project(&transaction, &request.workspace_id)?;
        let folder = load_workspace(&transaction, &request.folder_id)?;
        if folder.parent_id.as_deref() != Some(&project.id) || folder.archived_at.is_some() {
            return Err(WorkbenchError::invalid("This folder is not in the project"));
        }
        change(&transaction, &project, &folder)?;
        record_change(
            &transaction,
            &request.operation_id,
            &project.id,
            &folder.id,
            action,
            &now(),
        )?;
        let folder = load_workspace(&transaction, &folder.id)?;
        transaction.commit().map_err(failed)?;
        Ok(describe(folder, false))
    }

    /// The project's other folders this conversation may read, each with its
    /// location. One that is missing or was replaced is left out: reading it
    /// needs the researcher to choose it again.
    pub(crate) fn readable_folders(
        &self,
        snapshot: &SessionSnapshot,
    ) -> WorkbenchResult<Vec<(ProjectFolder, PathBuf)>> {
        let Some(working) = snapshot.working_folder() else {
            return Ok(Vec::new());
        };
        // A research automation's role works in a folder of its own and is given
        // what it may read.
        if crate::workbench::discovery::is_role(self, &snapshot.session.id)? {
            return Ok(Vec::new());
        }
        let project = working.parent_id.as_deref().unwrap_or(&working.id);
        let mut readable = Vec::new();
        for folder in self.project_folders(project)? {
            if folder.id == working.id || folder.root.is_none() {
                continue;
            }
            if let Ok(root) = self.registered_root(&self.workspace(&folder.id)?) {
                readable.push((folder, root));
            }
        }
        Ok(readable)
    }
}

fn record_change(
    connection: &Connection,
    operation: &str,
    project: &str,
    folder: &str,
    action: &str,
    at: &str,
) -> WorkbenchResult<()> {
    insert_change(
        connection,
        operation,
        "workspace",
        folder,
        action,
        Some(project),
        None,
        &json!({}),
        at,
    )
    .map(|_| ())
}

/// Splits `@Name/path` when `Name` is one of `folders`, case aside. Any other
/// path is an ordinary one, even one that starts with `@`.
pub(crate) fn split_folder_path<'a, 'b, T>(
    path: &'a str,
    folders: &'b [T],
    name: impl Fn(&T) -> &str,
) -> Option<(&'b T, &'a str)> {
    let (named, rest) = path.strip_prefix('@')?.split_once('/')?;
    folders
        .iter()
        .find(|folder| name(folder).eq_ignore_ascii_case(named))
        .map(|folder| (folder, rest))
}

#[cfg(test)]
#[path = "folders_tests.rs"]
mod tests;
