//! What a project's folders hold that a list of them should say.
use super::super::store::ProjectFolder;
use super::{
    conversation_copy, decode, err, hash, records, records_with_values, tasks, valid_id, Author,
    Checkpoint, Store, WorkbenchError, WorkbenchResult,
};
use rusqlite::OptionalExtension;
use serde::Serialize;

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
    let mut edits = Vec::new();
    for edit in records_with_values(store, folder, "checkpoint", "$.state", &["review"])? {
        let c: Checkpoint = decode(&edit)?;
        // Earlier versions also left an edit that changed nothing in review.
        if c.origin.unwrap_or(Author::Assistant) == Author::Assistant
            && !tasks::changed(&c).is_empty()
        {
            edits.push(edit.id);
        }
    }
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
/// of the further folders; any other path is in the folder `ws` itself. Two
/// computers that each added a folder give a project two of one name: the one
/// set up here is meant.
pub fn locate(store: &Store, ws: &str, path: &str) -> WorkbenchResult<(String, String)> {
    if path.starts_with('@') {
        let mut folders: Vec<_> = store
            .project_folders(ws)?
            .into_iter()
            .filter(|folder| !folder.main)
            .collect();
        folders.sort_by_key(|folder| folder.root.is_none());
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

const OPEN_COPIES: &str = "SELECT id,body_json FROM project_records WHERE workspace_id=?1 AND kind='checkpoint' AND COALESCE(json_extract(body_json,'$.state'),'isolated') IN ('isolated','review')";
const UNFINISHED_EDITS: &str = "SELECT EXISTS(SELECT 1 FROM project_records WHERE workspace_id=?1 AND kind='application' AND json_extract(body_json,'$.state') IN ('applying','recovery_required'))";

/// Gives back the folder's copies that hold no change, before another
/// computer's removal of the folder is applied here. The caller holds every
/// conversation.
pub(crate) fn give_back_unchanged(store: &Store, folder: &str) -> WorkbenchResult<()> {
    let copies = {
        let connection = store.connection()?;
        let mut statement = connection.prepare(OPEN_COPIES).map_err(err)?;
        let rows = statement
            .query_map([folder], |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
            })
            .map_err(err)?
            .collect::<Result<Vec<_>, _>>()
            .map_err(err)?;
        rows
    };
    for (id, body) in copies {
        let copy: Checkpoint = serde_json::from_str(&body).map_err(err)?;
        // One already known to hold changes waits for the researcher. One not
        // checked yet is checked now.
        if copy.state == "isolated" || conversation_copy::same_files(&copy.base, &copy.proposed) {
            // The copy can change in the meantime: then it stays.
            let _ = conversation_copy::settle_unchanged_copy(store, folder, &id);
        }
    }
    Ok(())
}

/// Whether assistant edits in the folder still wait for the researcher.
pub(crate) fn holds_unfinished_work(
    connection: &rusqlite::Connection,
    folder: &str,
) -> WorkbenchResult<bool> {
    connection
        .query_row(
            &format!("SELECT EXISTS({OPEN_COPIES}) OR ({UNFINISHED_EDITS})"),
            [folder],
            |row| row.get(0),
        )
        .map_err(err)
}

/// Refuses while a copy of the folder may hold work nobody has reviewed. A
/// conversation's own copy that nobody changed is given back.
pub fn ensure_settled(store: &Store, folder: &str) -> WorkbenchResult<()> {
    // Page limits on history must never decide whether the folder is safe
    // to detach. Release the read connection before settling a copy.
    let ids = {
        let connection = store.connection()?;
        let mut statement = connection.prepare(OPEN_COPIES).map_err(err)?;
        let rows = statement
            .query_map([folder], |row| row.get::<_, String>(0))
            .map_err(err)?;
        rows.collect::<Result<Vec<_>, _>>().map_err(err)?
    };
    for id in ids {
        conversation_copy::settle_unchanged_copy(store, folder, &id).map_err(|error| {
            if error.code == "storage_conflict" {
                WorkbenchError::conflict(
                    "Accept or discard the assistant's edits in this folder before removing it.",
                )
            } else {
                error
            }
        })?;
    }
    let unfinished: bool = store
        .connection()?
        .query_row(UNFINISHED_EDITS, [folder], |row| row.get(0))
        .map_err(err)?;
    if unfinished {
        return Err(WorkbenchError::conflict(
            "An interrupted edit in this folder needs recovery first. Open it under Changes.",
        ));
    }
    Ok(())
}
