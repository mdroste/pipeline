//! Host file edits in discovery's isolated writer roots. The project journal
//! records intent before mutation; immutable blobs retain both versions. A
//! replay with an unknown outcome never repeats a write. Main-project editor
//! paths and referee roots never receive discovery writes.
use super::{
    blob, err, files, hash, id, ignored, lock_waiting, now, valid_id, Store, WorkbenchError,
    WorkbenchResult, MAX_FILE,
};
use base64::Engine;
use rusqlite::{params, OptionalExtension};
use serde_json::{json, Value};

pub(super) fn mutate(
    store: &Store,
    session: &str,
    tool: &str,
    input: &Value,
    operation: &str,
) -> WorkbenchResult<Value> {
    valid_id(operation)?;
    let snapshot = store.session_snapshot(session)?;
    let ws = snapshot
        .session
        .workspace_id
        .as_deref()
        .ok_or_else(|| WorkbenchError::invalid("Select a project"))?;
    let _guard = lock_waiting(store, ws)?;
    if !matches!(
        crate::workbench::store::discovery_roles::role_policy(store, session)?,
        Some((true, _))
    ) {
        return Err(WorkbenchError::invalid(
            "This discovery role cannot edit files",
        ));
    }
    let root = crate::workbench::store::discovery_roles::runtime_root(store, session)?
        .ok_or_else(|| WorkbenchError::invalid("Discovery folder is unavailable"))?;
    let safe = files::SafeRoot::open(&root)?;
    recover_interrupted(store, session, &safe)?;
    let digest = hash(
        &serde_json::to_vec(&json!({"session":session,"tool":tool,"input":input})).map_err(err)?,
    );
    let previous: Option<(String, String)> = store
        .connection()?
        .query_row(
            "SELECT request_hash,response_json FROM project_operations WHERE operation_id=?1",
            [operation],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()
        .map_err(err)?;
    if let Some((old, response)) = previous {
        if old != digest {
            return Err(WorkbenchError::conflict(
                "Operation ID reused with different arguments",
            ));
        }
        return serde_json::from_str(&response).map_err(err);
    }
    let path = input["path"]
        .as_str()
        .ok_or_else(|| WorkbenchError::invalid("Missing path"))?;
    files::relative(path)?;
    if ignored(path, &[]) {
        return Err(WorkbenchError::invalid(
            "Choose a file outside build/cache folders",
        ));
    }
    let bytes = if tool == "project_artifact" {
        let encoded = input["base64"]
            .as_str()
            .ok_or_else(|| WorkbenchError::invalid("Missing file content"))?;
        if encoded.len() > (MAX_FILE as usize).div_ceil(3) * 4 {
            return Err(WorkbenchError::invalid("File exceeds 32 MiB"));
        }
        base64::engine::general_purpose::STANDARD
            .decode(encoded)
            .map_err(err)?
    } else {
        let text = input["content"]
            .as_str()
            .ok_or_else(|| WorkbenchError::invalid("Missing content"))?;
        if text.len() > 2 * 1024 * 1024 {
            return Err(WorkbenchError::invalid("Text exceeds 2 MiB"));
        }
        text.as_bytes().to_vec()
    };
    let before = safe.optional_read(path)?;
    let expected = if tool == "project_edit" {
        Some(
            input["expectedHash"]
                .as_str()
                .ok_or_else(|| WorkbenchError::invalid("Read the file before editing"))?,
        )
    } else {
        None
    };
    let before_hash = before.as_deref().map(hash);
    if expected != before_hash.as_deref() {
        return Err(WorkbenchError::conflict(
            "File changed or already exists; read it before editing",
        ));
    }
    if let Some(bytes) = &before {
        blob(store, ws, bytes, "discovery_edit_before")?;
    }
    let after_hash = blob(store, ws, &bytes, "discovery_edit_after")?;
    let claim = id("discovery-edit")?;
    let executable = safe.executable(path)?;
    let mut result = json!({"outcome":"unknown","sessionId":session,"path":path,"previousHash":before_hash,"hash":after_hash,"claim":claim,"recovery":"Inspect the isolated paper folder before retrying; previous content is retained in project snapshots."});
    store
        .connection()?
        .execute(
            "INSERT INTO project_operations VALUES(?1,?2,?3,?4)",
            params![operation, digest, result.to_string(), now()],
        )
        .map_err(err)?;
    if let Err(error) = safe.replace(path, expected, executable, Some(&bytes), executable, &claim) {
        // A failed replacement can leave the original under its claim. Put it
        // back; a recovery error must not hide the cause.
        let _ = safe.recover_claim(path, &claim);
        let restored = safe
            .optional_read(path)
            .is_ok_and(|current| current.as_deref().map(hash) == before_hash);
        let connection = store.connection()?;
        if restored {
            // Nothing changed, so a retry with this operation runs again.
            connection
                .execute(
                    "DELETE FROM project_operations WHERE operation_id=?1",
                    [operation],
                )
                .map_err(err)?;
        } else {
            result["outcome"] = json!("failed");
            result["error"] = json!(error.message);
            connection
                .execute(
                    "UPDATE project_operations SET response_json=?2 WHERE operation_id=?1",
                    params![operation, result.to_string()],
                )
                .map_err(err)?;
        }
        return Err(error);
    }
    safe.clear_claim(path, &claim)?;
    result["outcome"] = json!("completed");
    result["saved"] = json!(true);
    store
        .connection()?
        .execute(
            "UPDATE project_operations SET response_json=?2 WHERE operation_id=?1",
            params![operation, result.to_string()],
        )
        .map_err(err)?;
    Ok(result)
}

/// Settles this role's edits that stopped before their outcome was recorded,
/// for example when the app quit during a write. A file left under its claim
/// goes back in place. A file already replaced keeps the edit. Anything else
/// is left as it is and the edit is marked failed, so nothing is overwritten.
/// Runs under the project lock.
fn recover_interrupted(
    store: &Store,
    session: &str,
    safe: &files::SafeRoot,
) -> WorkbenchResult<()> {
    let pending: Vec<(String, String)> = {
        let connection = store.connection()?;
        let mut statement = connection
            .prepare("SELECT operation_id,response_json FROM project_operations WHERE json_extract(response_json,'$.outcome')='unknown' AND json_extract(response_json,'$.sessionId')=?1 AND json_extract(response_json,'$.claim') LIKE 'discovery-edit%'")
            .map_err(err)?;
        let rows = statement
            .query_map([session], |row| Ok((row.get(0)?, row.get(1)?)))
            .map_err(err)?
            .collect::<Result<_, _>>()
            .map_err(err)?;
        rows
    };
    for (operation, response) in pending {
        // One edit that cannot be settled must not stop the role's next edit;
        // it stays unknown and is tried again then.
        let _ = settle_interrupted(store, safe, &operation, &response);
    }
    Ok(())
}

fn settle_interrupted(
    store: &Store,
    safe: &files::SafeRoot,
    operation: &str,
    response: &str,
) -> WorkbenchResult<()> {
    let mut result: Value = serde_json::from_str(response).map_err(err)?;
    let (Some(path), Some(claim)) = (result["path"].as_str(), result["claim"].as_str()) else {
        return Ok(());
    };
    let (path, claim) = (path.to_owned(), claim.to_owned());
    let mut current = safe.optional_read(&path)?.as_deref().map(hash);
    if current.is_none() && safe.recover_claim(&path, &claim)? {
        current = safe.optional_read(&path)?.as_deref().map(hash);
    }
    if current.is_some() && current.as_deref() == result["hash"].as_str() {
        safe.clear_claim(&path, &claim)?;
        result["outcome"] = json!("completed");
        result["saved"] = json!(true);
    } else {
        result["outcome"] = json!("failed");
        result["error"] = json!(if current.as_deref() == result["previousHash"].as_str() {
            "The edit was interrupted before it was saved; the file is as it was."
        } else {
            "The edit was interrupted. Inspect the file before retrying; both versions are kept in project snapshots."
        });
    }
    store
        .connection()?
        .execute(
            "UPDATE project_operations SET response_json=?2 WHERE operation_id=?1",
            params![operation, result.to_string()],
        )
        .map_err(err)?;
    Ok(())
}
