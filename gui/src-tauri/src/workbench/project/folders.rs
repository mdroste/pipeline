//! What a project's folders hold that a list of them should say.
use super::super::store::ProjectFolder;
use super::*;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FolderState {
    #[serde(flatten)]
    pub folder: ProjectFolder,
    /// Assistant edits there that wait for the researcher, and the newest.
    pub edits_to_review: usize,
    pub next_edit: Option<String>,
    /// Differs when the folder's file list does, so views that read its files
    /// know to read them again.
    pub files_stamp: Option<String>,
}

fn waiting(store: &Store, folder: &str) -> WorkbenchResult<(usize, Option<String>)> {
    let connection = store.connection()?;
    let mut statement = connection
        .prepare("SELECT id FROM project_records WHERE workspace_id=?1 AND kind='checkpoint' AND json_extract(body_json,'$.state')='review' ORDER BY updated_at DESC,id")
        .map_err(err)?;
    let edits = statement
        .query_map([folder], |row| row.get::<_, String>(0))
        .map_err(err)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(err)?;
    Ok((edits.len(), edits.into_iter().next()))
}

pub fn states(store: &Store, project: &str) -> WorkbenchResult<Vec<FolderState>> {
    store
        .project_folders(project)?
        .into_iter()
        .map(|folder| {
            let (edits_to_review, next_edit) = waiting(store, &folder.id)?;
            // A check writes a new list even of identical files, so the list
            // itself says whether anything changed.
            let files_stamp = records(store, &folder.id, "inventory")?
                .into_iter()
                .next()
                .map(|list| hash(list.body["files"].to_string().as_bytes()));
            Ok(FolderState {
                folder,
                edits_to_review,
                next_edit,
                files_stamp,
            })
        })
        .collect()
}

/// The folder a project's path is in, and the path there. `@Name/path` names one
/// of the further folders; any other path is in the folder `ws` itself.
pub fn locate(store: &Store, ws: &str, path: &str) -> WorkbenchResult<(String, String)> {
    if path.starts_with('@') {
        let folders: Vec<_> = store
            .project_folders(ws)?
            .into_iter()
            .filter(|folder| !folder.main)
            .collect();
        let named = super::super::store::split_folder_path(path, &folders, |f| &f.name);
        if let Some((folder, inside)) = named {
            return Ok((folder.id.clone(), inside.to_owned()));
        }
    }
    Ok((ws.to_owned(), path.to_owned()))
}

/// The folder of the project that holds this edit.
pub fn of_edit(store: &Store, project: &str, edit: &str) -> WorkbenchResult<Option<String>> {
    valid_id(project)?;
    valid_id(edit)?;
    store
        .connection()?
        .query_row(
            "SELECT r.workspace_id FROM project_records r JOIN workspaces w ON w.id=r.workspace_id WHERE r.id=?2 AND r.kind='checkpoint' AND (w.id=?1 OR w.parent_id=?1)",
            [project, edit],
            |row| row.get(0),
        )
        .optional()
        .map_err(err)
}

/// Refuses while a copy of the folder may hold work nobody has reviewed. A
/// conversation's own copy that nobody changed is given back.
pub fn ensure_settled(store: &Store, folder: &str) -> WorkbenchResult<()> {
    for copy in records(store, folder, "checkpoint")? {
        if ["isolated", "review"].contains(&copy.body["state"].as_str().unwrap_or("")) {
            conversation_copy::settle_unchanged_copy(store, folder, &copy.id).map_err(|error| {
                if error.code == "storage_conflict" {
                    WorkbenchError::conflict(
                        "Accept or discard the assistant's edits in this folder before removing it.",
                    )
                } else {
                    error
                }
            })?;
        }
    }
    let unfinished: bool = store
        .connection()?
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM project_records WHERE workspace_id=?1 AND kind='application' AND json_extract(body_json,'$.state') IN ('applying','recovery_required'))",
            [folder],
            |row| row.get(0),
        )
        .map_err(err)?;
    if unfinished {
        return Err(WorkbenchError::conflict(
            "An interrupted edit in this folder needs recovery first. Open it under Changes.",
        ));
    }
    Ok(())
}
