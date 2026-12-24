//! Direct saves into an edit's copy: editor and Studio saves, assistant edits,
//! and staged publication files. A save that replaces a file records its claim
//! in `project_operations` before the file moves aside, so a save the app
//! stopped during is put right before the copy is read or written again: by
//! the next save, capture, Studio change, or Edit turn. An update of the copy
//! from the project folder records every file it places until the edit's record
//! says so too; one that stopped before that is taken back, so its files never
//! read as the assistant's. Callers hold the project lock.

use super::{copies::task_root_path, Checkpoint};
use crate::workbench::project::{blob_read, decode, err, files, hash, id, now, record};
use crate::workbench::store::{Store, WorkbenchResult};
use rusqlite::{params, Connection};
use serde::{Deserialize, Serialize};

// Returns from the next failed save at once, as if the app stopped there.
#[cfg(test)]
thread_local! {
    static STOP_AFTER_FAILED_SAVE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// A save in progress. Its row's request hash is the content it replaces.
#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct CopySave {
    workspace_id: String,
    checkpoint_id: String,
    path: String,
    claim: String,
    /// The content the save places; empty when it removes the file.
    hash: String,
    /// For a file an update placed, whether the one it replaced was executable.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    update: Option<bool>,
}

/// The rows of one copy share this prefix, so finding them reads only the
/// primary key. The claim follows it.
fn prefix(ws: &str, cp: &str) -> String {
    format!("copy-save-{}-", hash(format!("{ws}\0{cp}").as_bytes()))
}

/// Writes `bytes` to `path` in the copy, replacing the file whose hash is
/// `expected`, or creating the file when `expected` is `None`. The file keeps
/// its executable bit.
pub(in crate::workbench::project) fn save_to_copy(
    store: &Store,
    ws: &str,
    cp: &str,
    copy: &files::SafeRoot,
    path: &str,
    expected: Option<&str>,
    bytes: &[u8],
) -> WorkbenchResult<()> {
    let executable = copy.executable(path)?;
    let claim = id("editor")?;
    let Some(previous) = expected else {
        // Creating a file sets nothing aside, so there is nothing to record.
        return copy.replace(path, None, executable, Some(bytes), executable, &claim);
    };
    let save = CopySave {
        workspace_id: ws.into(),
        checkpoint_id: cp.into(),
        path: path.into(),
        claim: claim.clone(),
        hash: hash(bytes),
        update: None,
    };
    let key = format!("{}{claim}", prefix(ws, cp));
    journal(store, &key, previous, &save)?;
    let placed = copy.replace(
        path,
        Some(previous),
        executable,
        Some(bytes),
        executable,
        &claim,
    );
    if let Err(error) = placed {
        #[cfg(test)]
        if STOP_AFTER_FAILED_SAVE.with(|stop| stop.replace(false)) {
            return Err(error);
        }
        // Put a set-aside original back now. A recovery error must not hide
        // the cause.
        let _ = settle(store, copy, &key, &save);
        return Err(error);
    }
    // The save has landed. If the original can't be removed yet, the record
    // stays and the next recovery removes it.
    if copy.clear_claim(path, &claim).is_ok() {
        let _ = forget(store, &key);
    }
    Ok(())
}

/// Gives the copy the project folder's version of a file, or with no `content`
/// removes it. `original` is what the copy holds, with its executable bit, and
/// must be the edit's base, whose content is kept. The record stays until
/// `forget_updates`. Returns whether the file was placed; an error means the
/// original could not be put back yet, so the update must stop there.
pub(super) fn update_in_copy(
    store: &Store,
    ws: &str,
    cp: &str,
    copy: &files::SafeRoot,
    path: &str,
    original: Option<&(String, bool)>,
    content: Option<(&[u8], bool)>,
) -> WorkbenchResult<bool> {
    let claim = id("editor")?;
    let previous = original.map(|(hash, _)| hash.as_str());
    let mode = original.is_some_and(|(_, executable)| *executable);
    let (bytes, executable) = content.map_or((None, false), |(b, x)| (Some(b), x));
    let save = CopySave {
        workspace_id: ws.into(),
        checkpoint_id: cp.into(),
        path: path.into(),
        claim: claim.clone(),
        hash: bytes.map(hash).unwrap_or_default(),
        update: Some(mode),
    };
    let key = format!("{}{claim}", prefix(ws, cp));
    let recorded = previous.unwrap_or_default();
    journal(store, &key, recorded, &save)?;
    if copy
        .replace(path, previous, mode, bytes, executable, &claim)
        .is_err()
    {
        take_back(store, copy, &key, recorded, &save, mode)?;
        return Ok(false);
    }
    // The base keeps the original's content. A claim that can't be removed yet
    // stays hidden in the copy.
    let _ = copy.clear_claim(path, &claim);
    Ok(true)
}

/// Ends the records of an update, in the transaction that saves its edit.
pub(super) fn forget_updates(tx: &Connection, ws: &str, cp: &str) -> WorkbenchResult<()> {
    let (start, end) = range(ws, cp);
    tx.execute(
        "DELETE FROM project_operations WHERE operation_id > ?1 AND operation_id < ?2
         AND json_extract(response_json, '$.update') IS NOT NULL",
        params![start, end],
    )
    .map_err(err)?;
    Ok(())
}

/// Puts back what an update replaced, unless the file has changed since. It can
/// stop anywhere and start again: only `claim` ever holds a file set aside.
fn take_back(
    store: &Store,
    copy: &files::SafeRoot,
    key: &str,
    previous: &str,
    save: &CopySave,
    executable: bool,
) -> WorkbenchResult<()> {
    let (path, claim) = (save.path.as_str(), save.claim.as_str());
    // A folder on the path that is no longer a folder holds nothing of this.
    if let Ok(claimed) = copy.claimed(path, claim) {
        if claimed && !copy.recover_claim(path, claim)? {
            copy.clear_claim(path, claim)?;
        }
        let current = copy.optional_read(path)?.as_deref().map(hash);
        let placed = Some(&save.hash).filter(|hash| !hash.is_empty());
        if current.as_ref() == placed {
            let original = Some(previous)
                .filter(|hash| !hash.is_empty())
                .map(|hash| blob_read(store, &save.workspace_id, hash))
                .transpose()?;
            copy.replace(
                path,
                current.as_deref(),
                copy.executable(path)?,
                original.as_deref(),
                executable,
                claim,
            )?;
            copy.clear_claim(path, claim)?;
        }
    }
    forget(store, key)
}

fn journal(store: &Store, key: &str, previous: &str, save: &CopySave) -> WorkbenchResult<()> {
    store
        .connection()?
        .execute(
            "INSERT INTO project_operations VALUES (?1, ?2, ?3, ?4)",
            params![
                key,
                previous,
                serde_json::to_string(save).map_err(err)?,
                now()
            ],
        )
        .map_err(err)?;
    Ok(())
}

fn forget(store: &Store, key: &str) -> WorkbenchResult<()> {
    store
        .connection()?
        .execute(
            "DELETE FROM project_operations WHERE operation_id = ?1",
            [key],
        )
        .map_err(err)?;
    Ok(())
}

/// Every row of a copy sorts after its prefix and before the same text ending
/// in '.', the character after '-'.
fn range(ws: &str, cp: &str) -> (String, String) {
    let prefix = prefix(ws, cp);
    let end = format!("{}.", prefix.trim_end_matches('-'));
    (prefix, end)
}

/// Each pending save's key, the content it replaced, and its record.
fn pending(store: &Store, ws: &str, cp: &str) -> WorkbenchResult<Vec<(String, String, String)>> {
    let (start, end) = range(ws, cp);
    let connection = store.connection()?;
    let mut statement = connection
        .prepare(
            "SELECT operation_id, request_hash, response_json FROM project_operations
             WHERE operation_id > ?1 AND operation_id < ?2 ORDER BY operation_id",
        )
        .map_err(err)?;
    let rows = statement
        .query_map(params![start, end], |row| {
            Ok((row.get(0)?, row.get(1)?, row.get(2)?))
        })
        .map_err(err)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(err)?;
    Ok(rows)
}

/// Settles the saves into this copy that the app stopped during. A file left
/// missing gets its original back, so capture never reads it as deleted.
pub(in crate::workbench::project) fn recover_saves(
    store: &Store,
    ws: &str,
    cp: &str,
) -> WorkbenchResult<()> {
    let pending = pending(store, ws, cp)?;
    if pending.is_empty() {
        return Ok(());
    }
    let c: Checkpoint = decode(&record(store, ws, cp, "checkpoint")?)?;
    let copy = files::SafeRoot::open(&task_root_path(store, ws, cp, &c)?)?;
    for (key, previous, save) in pending {
        let save: CopySave = serde_json::from_str(&save).map_err(err)?;
        let settled = match save.update {
            Some(executable) => take_back(store, &copy, &key, &previous, &save, executable),
            None => settle(store, &copy, &key, &save),
        };
        settled.map_err(|mut error| {
            error.message = format!(
                "Pipeline could not finish an interrupted save to {}: {}",
                save.path, error.message
            );
            error
        })?;
    }
    Ok(())
}

/// A missing file gets its original back. A file holding what the save placed
/// means only removing the original was left. Anything else at the path keeps
/// both versions on disk, and the record with them. A claim already gone
/// leaves nothing to recover.
fn settle(
    store: &Store,
    copy: &files::SafeRoot,
    key: &str,
    save: &CopySave,
) -> WorkbenchResult<()> {
    // A folder on the path that is no longer a folder holds no claim here.
    let Ok(claimed) = copy.claimed(&save.path, &save.claim) else {
        return Ok(());
    };
    if claimed && !copy.recover_claim(&save.path, &save.claim)? {
        let placed = copy
            .optional_read(&save.path)
            .ok()
            .flatten()
            .is_some_and(|current| hash(&current) == save.hash);
        if !placed || copy.clear_claim(&save.path, &save.claim).is_err() {
            return Ok(());
        }
    }
    forget(store, key)
}

#[cfg(test)]
mod tests {
    use super::super::application::changed;
    #[cfg(unix)]
    use super::super::application::stage_file;
    use super::*;
    use crate::workbench::project::test_support::{capture, copy, fixture, Fixture};
    use std::{fs, path::Path};

    fn hidden_claims(folder: &Path) -> Vec<String> {
        fs::read_dir(folder)
            .unwrap()
            .flatten()
            .map(|entry| entry.file_name().to_string_lossy().into_owned())
            .filter(|name| name.starts_with(".pipeline-apply-"))
            .collect()
    }

    fn pending_paths(f: &Fixture, cp: &str) -> Vec<String> {
        pending(&f.store, &f.ws, cp)
            .unwrap()
            .into_iter()
            .map(|(_, _, save)| serde_json::from_str::<CopySave>(&save).unwrap().path)
            .collect()
    }

    /// A save into the copy that fails after its original moved aside, with
    /// the app stopping before it could put the original back.
    #[cfg(unix)]
    fn stopped_save(f: &Fixture, cp: &str) {
        crate::safety::simulate_sync_failure(Some((libc::EIO, true)));
        STOP_AFTER_FAILED_SAVE.with(|stop| stop.set(true));
        let saved = stage_file(
            &f.store,
            &f.ws,
            cp,
            "paper.tex",
            Some(&hash(b"original")),
            b"edited",
        );
        STOP_AFTER_FAILED_SAVE.with(|stop| stop.set(false));
        crate::safety::simulate_sync_failure(None);
        assert!(saved.is_err());
    }

    #[cfg(unix)]
    #[test]
    fn capture_recovers_a_save_stopped_between_the_claim_and_placement() {
        let f = fixture();
        fs::write(f.root.join("paper.tex"), "original").unwrap();
        let c = copy(&f, &["paper.tex"]);
        let body: Checkpoint = decode(&c).unwrap();
        let task_root = Path::new(&body.task_root);
        stopped_save(&f, &c.id);
        // The state a crash leaves: the original under its claim, nothing at
        // the path, and the save's record.
        assert!(!task_root.join("paper.tex").exists());
        assert_eq!(hidden_claims(task_root).len(), 1);
        assert_eq!(pending_paths(&f, &c.id), ["paper.tex"]);
        let captured: Checkpoint = decode(&capture(&f, &c)).unwrap();
        assert!(changed(&captured).is_empty(), "{:?}", changed(&captured));
        assert_eq!(
            fs::read_to_string(task_root.join("paper.tex")).unwrap(),
            "original"
        );
        assert!(hidden_claims(task_root).is_empty());
        assert!(pending_paths(&f, &c.id).is_empty());
    }

    #[cfg(unix)]
    #[test]
    fn the_next_save_recovers_a_stopped_one_first() {
        let f = fixture();
        fs::write(f.root.join("paper.tex"), "original").unwrap();
        let c = copy(&f, &["paper.tex"]);
        let body: Checkpoint = decode(&c).unwrap();
        let task_root = Path::new(&body.task_root);
        stopped_save(&f, &c.id);
        stage_file(
            &f.store,
            &f.ws,
            &c.id,
            "paper.tex",
            Some(&hash(b"original")),
            b"second",
        )
        .unwrap();
        assert_eq!(
            fs::read_to_string(task_root.join("paper.tex")).unwrap(),
            "second"
        );
        assert!(hidden_claims(task_root).is_empty());
        assert!(pending_paths(&f, &c.id).is_empty());
    }

    /// What a save leaves if the app stops after setting `path` aside: its
    /// record, and the original under its claim with nothing at the path.
    fn set_aside(f: &Fixture, cp: &str, task_root: &Path, path: &str) -> String {
        let claim = id("editor").unwrap();
        record_save(f, cp, path, &claim);
        fs::rename(
            task_root.join(path),
            task_root.join(format!(".pipeline-apply-{claim}")),
        )
        .unwrap();
        claim
    }

    fn record_save(f: &Fixture, cp: &str, path: &str, claim: &str) {
        let save = CopySave {
            workspace_id: f.ws.clone(),
            checkpoint_id: cp.into(),
            path: path.into(),
            claim: claim.into(),
            hash: hash(b"edited"),
            update: None,
        };
        let key = format!("{}{claim}", prefix(&f.ws, cp));
        journal(&f.store, &key, &hash(b"original"), &save).unwrap();
    }

    #[test]
    fn recovery_keeps_both_versions_unless_the_save_landed() {
        let f = fixture();
        let paths = ["landed.tex", "external.tex", "missing.tex", "restored.tex"];
        for path in paths {
            fs::write(f.root.join(path), "original").unwrap();
        }
        let c = copy(&f, &paths);
        let body: Checkpoint = decode(&c).unwrap();
        let task_root = Path::new(&body.task_root);
        // What each path holds after the stop.
        for (path, current) in [
            ("landed.tex", Some("edited")),
            ("external.tex", Some("someone else's")),
            ("missing.tex", None),
        ] {
            set_aside(&f, &c.id, task_root, path);
            if let Some(current) = current {
                fs::write(task_root.join(path), current).unwrap();
            }
        }
        // A save whose original is already back in place.
        record_save(&f, &c.id, "restored.tex", "editor_restored");
        // Another copy's record is not this copy's to settle.
        record_save(&f, "checkpoint_other", "landed.tex", "editor_other");
        recover_saves(&f.store, &f.ws, &c.id).unwrap();
        let read = |path: &str| fs::read_to_string(task_root.join(path)).unwrap();
        assert_eq!(read("landed.tex"), "edited");
        assert_eq!(read("external.tex"), "someone else's");
        assert_eq!(read("missing.tex"), "original");
        assert_eq!(read("restored.tex"), "original");
        // Only the original behind the external edit is still set aside, and
        // its record stays with it.
        let kept = hidden_claims(task_root);
        assert_eq!(kept.len(), 1, "{kept:?}");
        assert_eq!(read(&kept[0]), "original");
        assert_eq!(pending_paths(&f, &c.id), ["external.tex"]);
        assert_eq!(pending_paths(&f, "checkpoint_other"), ["landed.tex"]);
        // Capture reads no file as deleted.
        let captured: Checkpoint = decode(&capture(&f, &c)).unwrap();
        assert_eq!(
            changed(&captured).into_iter().collect::<Vec<_>>(),
            ["external.tex", "landed.tex"]
        );
        assert!(captured.proposed.contains_key("missing.tex"));
    }

    #[test]
    fn a_studio_save_recovers_a_stopped_save_before_reading_the_file() {
        use crate::workbench::project::studio::{studio_mutate, StudioAction, StudioMutation};
        let f = fixture();
        fs::write(f.root.join("paper.tex"), "original").unwrap();
        let c = copy(&f, &["paper.tex"]);
        let body: Checkpoint = decode(&c).unwrap();
        let task_root = Path::new(&body.task_root);
        set_aside(&f, &c.id, task_root, "paper.tex");
        studio_mutate(
            &f.store,
            StudioMutation {
                workspace_id: f.ws.clone(),
                operation_id: id("test").unwrap(),
                action: StudioAction::SaveText {
                    checkpoint_id: Some(c.id.clone()),
                    path: "paper.tex".into(),
                    expected_hash: hash(b"original"),
                    content: "revised".into(),
                },
            },
        )
        .unwrap();
        assert_eq!(
            fs::read_to_string(task_root.join("paper.tex")).unwrap(),
            "revised"
        );
        assert!(hidden_claims(task_root).is_empty());
        assert!(pending_paths(&f, &c.id).is_empty());
    }

    #[test]
    fn the_next_edit_turn_finds_the_file_back_in_its_copy() {
        use crate::workbench::project::conversation_copy::prepare;
        use crate::workbench::store::{CreateSessionRequest, UpdateSessionRequest};
        let f = fixture();
        fs::write(f.root.join("paper.md"), "original").unwrap();
        let session = f
            .store
            .create_session(CreateSessionRequest {
                workspace_id: Some(f.ws.clone()),
                title: "Paper chat".into(),
                operation_id: id("session").unwrap(),
            })
            .unwrap()
            .record;
        f.store
            .update_session(UpdateSessionRequest {
                session_id: session.id.clone(),
                expected_revision: session.revision,
                operation_id: id("edit").unwrap(),
                overrides: Some(
                    serde_json::json!({"mode":"edit","runtime":"openai-api","model":"fixture"}),
                ),
                draft: None,
                title: None,
                archived: None,
                preset_id: None,
                paper_id: None,
                clear_paper: None,
            })
            .unwrap();
        prepare(&f.store, &session.id).unwrap();
        let cp = f
            .store
            .session_snapshot(&session.id)
            .unwrap()
            .session
            .overrides["projectCheckpointId"]
            .as_str()
            .unwrap()
            .to_owned();
        let task_root = f.store.runtime_root(&session.id).unwrap();
        set_aside(&f, &cp, &task_root, "paper.md");
        prepare(&f.store, &session.id).unwrap();
        assert_eq!(f.store.runtime_root(&session.id).unwrap(), task_root);
        assert_eq!(
            fs::read_to_string(task_root.join("paper.md")).unwrap(),
            "original"
        );
        assert!(hidden_claims(&task_root).is_empty());
        assert!(pending_paths(&f, &cp).is_empty());
    }
}
