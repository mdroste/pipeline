//! The review copy an Edit conversation works in: which one is live, making it,
//! bringing it up to date before each turn, and giving it back.
//!
//! One rule, `live_copy`, decides whether a conversation has a copy. Its files,
//! instructions, tools, commands and automations all follow it. An automatic
//! copy ends when its edit is accepted or discarded, and the conversation then
//! reads the project folder until its next turn gets a new one. A copy the
//! researcher made by hand is never redirected, refreshed or replaced.
//!
//! The turn permit and project lock cover preparation. Acceptance and undo stay
//! in tasks. A settled copy is reclaimed here, when the next turn moves off it,
//! rather than at acceptance: until then the conversation can undo back onto it.
use super::super::runtime::{hold_turns, TurnScope};
use super::super::store::{self, SessionSnapshot};
use super::{
    connections, decode, err, home_record, id, is_settled, lock, lock_waiting, record,
    records_with_values, research, session_task_root, tasks, Checkpoint, FileEntry,
    ProjectHomeSettings, Store, WorkbenchError, WorkbenchResult,
};
use rusqlite::OptionalExtension;
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

const COPY: &str = "projectCheckpointId";
/// Set for a copy Pipeline made, and absent for one the researcher made.
const AUTOMATIC: &str = "automaticWorkingCopy";
/// The conversation whose copy this one works in, as an investigation's planner
/// and reviewer work in its investigator's.
const SHARED: &str = "sharesCopyOf";

fn automatic(overrides: &Value) -> bool {
    overrides[AUTOMATIC].as_bool() == Some(true)
}

/// The copy the conversation works in now. A copy of the researcher's own is
/// always returned, so using one that has ended is refused rather than sent to
/// the project folder.
pub(crate) fn live_copy(
    store: &Store,
    snapshot: &SessionSnapshot,
) -> WorkbenchResult<Option<String>> {
    let (Some(copy), Some(folder)) = (
        snapshot.session.overrides[COPY].as_str(),
        snapshot.working_folder(),
    ) else {
        return Ok(None);
    };
    if !automatic(&snapshot.session.overrides) {
        return Ok(Some(copy.into()));
    }
    let state: Option<String> = store
        .connection()?
        .query_row(
            "SELECT json_extract(body_json,'$.state') FROM project_records WHERE id=?1 AND workspace_id=?2 AND kind='checkpoint'",
            [copy, folder.id.as_str()],
            |row| row.get(0),
        )
        .optional()
        .map_err(err)?;
    let ended = state.as_deref().is_some_and(is_settled);
    Ok((!ended).then(|| copy.into()))
}

/// Whether the conversation works in a copy the researcher made.
pub(crate) fn has_own_copy(snapshot: &SessionSnapshot) -> bool {
    let overrides = &snapshot.session.overrides;
    overrides[COPY].is_string() && !automatic(overrides)
}

/// Whether a conversation with these settings gets a review copy for its turns.
pub(crate) fn gets_copy(snapshot: &SessionSnapshot, mode: &str, file_mode: &str) -> bool {
    mode == "edit"
        && file_mode == "review"
        && !has_own_copy(snapshot)
        && snapshot
            .working_folder()
            .is_some_and(|folder| folder.root.is_some())
}

/// The folder an automation remembers for a conversation: the project's own,
/// whatever review copy the conversation has at the time.
pub(crate) fn home_root(store: &Store, session_id: &str) -> WorkbenchResult<PathBuf> {
    let snapshot = store.session_snapshot(session_id)?;
    match snapshot.working_folder() {
        Some(folder)
            if automatic(&snapshot.session.overrides)
                && !crate::workbench::store::discovery_roles::is_role(store, session_id)? =>
        {
            store.registered_root(folder)
        }
        _ => store.runtime_root(session_id),
    }
}

/// Whether `root` is, or was, a review copy of the conversation's folder.
pub(crate) fn was_copy(store: &Store, session_id: &str, root: &str) -> WorkbenchResult<bool> {
    let snapshot = store.session_snapshot(session_id)?;
    Ok(!has_own_copy(&snapshot)
        && snapshot.working_folder().is_some_and(|folder| {
            Path::new(root).parent()
                == Some(connections::private_copy_parent(store, &folder.id).as_path())
        }))
}

/// The folder that holds `path` for this conversation now: its review copy, or
/// the project folder when there is no copy or the copy leaves the file out.
pub(crate) fn folder_of(store: &Store, session_id: &str, path: &str) -> WorkbenchResult<PathBuf> {
    let snapshot = store.session_snapshot(session_id)?;
    if let (Some(copy), Some(folder)) = (live_copy(store, &snapshot)?, snapshot.working_folder()) {
        let c: Checkpoint = decode(&record(store, &folder.id, &copy, "checkpoint")?)?;
        if c.left_out.iter().any(|out| out.covers(path)) {
            return home_root(store, session_id);
        }
    }
    store.runtime_root(session_id)
}

/// What the assistant must know about its copy: files it can't see there, and
/// files the researcher has since changed. `None` when it holds everything.
pub(crate) fn differences(
    store: &Store,
    folder: &str,
    copy: &str,
) -> WorkbenchResult<Option<String>> {
    const NAMED: usize = 30;
    let c: Checkpoint = decode(&record(store, folder, copy, "checkpoint")?)?;
    let named = |paths: Vec<String>| {
        let more = paths.len().saturating_sub(NAMED);
        let mut text = paths[..paths.len() - more].join("; ");
        if more > 0 {
            text.push_str(&format!("; and {more} more"));
        }
        text
    };
    let mut text = Vec::new();
    if !c.left_out.is_empty() {
        let files = c.left_out.iter().map(|out| {
            let why = match out.reason.as_str() {
                "link" => "a link",
                "large" => "over 32 MB",
                "space" => "over the 256 MB a copy holds",
                "online" => "online only, not downloaded to this computer",
                _ => "could not be read",
            };
            format!("{} ({why})", out.path)
        });
        text.push(format!("The working copy leaves out these project files, so they exist but you cannot see them here: {}. Do not create or replace them. If the task needs one, say so.", named(files.collect())));
    }
    if !c.newer_in_folder.is_empty() {
        text.push(format!("The researcher's folder has a newer version of these files than this working copy, because this edit changed them too: {}. Your copy does not show their latest text. Say so when it matters.", named(c.newer_in_folder)));
    }
    Ok((!text.is_empty()).then(|| text.join("\n")))
}

/// Saves which copy the conversation works in, or that it works in none.
fn bind(store: &Store, session_id: &str, copy: Option<&str>) -> WorkbenchResult<()> {
    let session = store.session_snapshot(session_id)?.session;
    let mut overrides = session.overrides.clone();
    let fields = overrides
        .as_object_mut()
        .ok_or_else(|| WorkbenchError::invalid("Invalid conversation settings"))?;
    fields.remove(COPY);
    fields.remove(AUTOMATIC);
    if let Some(copy) = copy {
        fields.insert(COPY.into(), json!(copy));
        fields.insert(AUTOMATIC.into(), json!(true));
    }
    if overrides == session.overrides {
        return Ok(());
    }
    store.update_session(store::UpdateSessionRequest {
        overrides: Some(overrides),
        ..store::UpdateSessionRequest::at(session.id, session.revision, id("conversation-copy")?)
    })?;
    Ok(())
}

/// Readies the conversation's files for a turn, whoever sends it.
pub(crate) fn prepare(store: &Store, session_id: &str) -> WorkbenchResult<()> {
    if crate::workbench::store::discovery_roles::is_role(store, session_id)? {
        return Ok(());
    }
    release_lost_copy(store, session_id)?;
    let snapshot = store.session_snapshot(session_id)?;
    if let Some(owner) = snapshot.session.overrides[SHARED].as_str() {
        return share(store, &snapshot, owner);
    }
    // Settings are the project's; files are those of the folder it works in.
    let project = snapshot.workspace.as_ref().map(|w| w.id.clone());
    let Some(workspace) = snapshot
        .working_folder()
        .filter(|w| w.root.is_some())
        .cloned()
    else {
        return Ok(());
    };
    if has_own_copy(&snapshot) {
        return Ok(());
    }
    let mut mode = "inspect".to_owned();
    let mut file_mode = "review".to_owned();
    for values in [
        research::load_config(store, None)?.body,
        research::load_config(store, project.as_deref())?.body,
        snapshot.session.overrides.clone(),
    ] {
        if let Some(value) = values["mode"].as_str() {
            mode = value.into();
        }
        if let Some(value) = values["fileMode"].as_str() {
            file_mode = value.into();
        }
    }
    let existing = snapshot.session.overrides[COPY].as_str();
    // With no copy to keep or make there is only housekeeping, so a turn never
    // waits on, or fails over, a background scan holding the project lock.
    let needs_copy = gets_copy(&snapshot, &mode, &file_mode);
    if existing.is_none() && !needs_copy {
        if let Ok(_guard) = lock(store, &workspace.id) {
            close_settled_conversation_tasks(store, &workspace.id);
        }
        return Ok(());
    }
    let _guard = lock_waiting(store, &workspace.id)?;
    close_settled_conversation_tasks(store, &workspace.id);
    let settings: ProjectHomeSettings = decode(&home_record(store, &workspace.id)?)?;
    if let (Some(cp), true) = (existing, live_copy(store, &snapshot)?.is_some()) {
        // An update of the copy that Pipeline stopped during comes first.
        tasks::resume_update(store, &workspace.id, cp)?;
        session_task_root(store, &workspace.id, cp)?;
        // The assistant must not find a file an unfinished save set aside
        // missing from its copy.
        tasks::recover_saves(store, &workspace.id, cp)?;
        if file_mode != "direct" {
            return tasks::refresh_copy(store, &workspace.id, cp, &settings.ignored_paths);
        }
        if !discard_unchanged(store, &workspace.id, cp)? {
            return Err(WorkbenchError::conflict("Accept or discard this conversation's changes in Assistant edits before switching to direct edits."));
        }
    }
    let mut created = None;
    if needs_copy {
        let source = store.registered_root(&workspace)?;
        let contents = tasks::contents(&source, &settings.ignored_paths)?;
        if contents.incomplete {
            return Err(WorkbenchError::invalid("This project has more than 5,000 files, too many for a review copy. Leave out folders the assistant doesn't need in Project settings, or choose Direct edits under File changes in Assistant settings."));
        }
        let task = tasks::create_conversation_task(
            store,
            &workspace.id,
            format!("Conversation: {}", snapshot.session.title),
        )?;
        match tasks::conversation_checkpoint(store, &workspace.id, &task.id, contents) {
            Ok(cp) => created = Some(cp.id),
            Err(error) => {
                // Without a copy the task is empty; a retry makes a new one.
                let _ =
                    tasks::update_task(store, &workspace.id, &task.id, task.revision, "rejected");
                return Err(error);
            }
        }
    }
    if let Err(error) = bind(store, session_id, created.as_deref()) {
        if let Some(cp) = created {
            // No conversation refers to the new copy: reject it, which also
            // closes its task, and take its folder back.
            if tasks::reject(store, &workspace.id, &cp).is_ok() {
                let _ = tasks::reclaim_replaced_copy(store, &workspace.id, &cp);
            }
        }
        return Err(error);
    }
    if let Some(cp) = existing {
        // Only disk space is at stake, so a copy that can't go yet never stops
        // the turn. It stays where the researcher can still find it.
        let _ = tasks::reclaim_replaced_copy(store, &workspace.id, cp);
    }
    Ok(())
}

/// Brings a copy the conversation already has up to date, for a turn that only
/// reads it. It never makes one.
pub(crate) fn refresh(store: &Store, session_id: &str) -> WorkbenchResult<()> {
    match live_copy(store, &store.session_snapshot(session_id)?)? {
        Some(_) => prepare(store, session_id),
        None => Ok(()),
    }
}

/// Works in the copy of the conversation `owner`, readied as its next turn
/// would ready it. While a response runs there, its copy is only read.
fn share(store: &Store, snapshot: &SessionSnapshot, owner: &str) -> WorkbenchResult<()> {
    let owner = store.session_snapshot(owner)?;
    if owner.session.overrides[SHARED].is_string() {
        return Err(WorkbenchError::invalid("Invalid conversation settings"));
    }
    if let Some(_hold) = hold_turns(TurnScope::Conversation(owner.session.id.clone())) {
        prepare(store, &owner.session.id)?;
    }
    let copy = live_copy(store, &store.session_snapshot(&owner.session.id)?)?;
    bind(store, &snapshot.session.id, copy.as_deref())?;
    let previous = snapshot.session.overrides[COPY].as_str();
    if let (Some(previous), Some(folder)) = (previous, snapshot.working_folder()) {
        if copy.as_deref() != Some(previous) {
            let _guard = lock_waiting(store, &folder.id)?;
            let _ = tasks::reclaim_replaced_copy(store, &folder.id, previous);
        }
    }
    Ok(())
}

/// Settings for a new conversation that starts from another's. It gets a review
/// copy of its own, or with `owner`, works in that conversation's.
pub(crate) fn without_copy(overrides: &mut Value, owner: Option<&str>) {
    if !automatic(overrides) && overrides[COPY].is_string() {
        return;
    }
    if let Some(fields) = overrides.as_object_mut() {
        fields.remove(COPY);
        fields.remove(AUTOMATIC);
        fields.remove(SHARED);
        if let Some(owner) = owner {
            fields.insert(SHARED.into(), json!(owner));
        }
    }
}

/// Gives back a conversation's copy when nothing in it changed, as the end of
/// an automation's run does. Anything else keeps it. Best effort: only disk
/// space is at stake.
pub(crate) fn give_back_unchanged(store: &Store, session_id: &str) {
    let _ = (|| -> WorkbenchResult<()> {
        // A response running there still needs the copy.
        let Some(_hold) = hold_turns(TurnScope::Conversation(session_id.into())) else {
            return Ok(());
        };
        let snapshot = store.session_snapshot(session_id)?;
        let (Some(folder), Some(copy)) = (
            snapshot.working_folder(),
            snapshot.session.overrides[COPY].as_str(),
        ) else {
            return Ok(());
        };
        if !automatic(&snapshot.session.overrides) {
            return Ok(());
        }
        let _guard = lock_waiting(store, &folder.id)?;
        if live_copy(store, &snapshot)?.is_none() || discard_unchanged(store, &folder.id, copy)? {
            bind(store, session_id, None)?;
            tasks::reclaim_replaced_copy(store, &folder.id, copy)?;
        }
        Ok(())
    })();
}

/// Frees a conversation from a copy made in a folder it no longer works in,
/// such as one taken out of the project on another computer. The copy stays
/// with that folder and comes back with it.
fn release_lost_copy(store: &Store, session_id: &str) -> WorkbenchResult<()> {
    let snapshot = store.session_snapshot(session_id)?;
    let (Some(folder), Some(copy)) = (
        snapshot.working_folder(),
        snapshot.session.overrides["projectCheckpointId"].as_str(),
    ) else {
        return Ok(());
    };
    let owner: Option<String> = store
        .connection()?
        .query_row(
            "SELECT workspace_id FROM project_records WHERE id=?1 AND kind='checkpoint'",
            [copy],
            |row| row.get(0),
        )
        .optional()
        .map_err(err)?;
    if owner.is_none_or(|owner| owner == folder.id) {
        return Ok(());
    }
    bind(store, session_id, None)
}

/// Moves a conversation to another of its project's folders. `None` is the main
/// one. Unreviewed changes stay with the folder they were made in, so they are
/// settled first; a copy with none is given back.
pub(crate) fn work_in(
    store: &Store,
    session_id: &str,
    folder_id: Option<&str>,
) -> WorkbenchResult<store::SessionSnapshot> {
    release_lost_copy(store, session_id)?;
    let snapshot = store.session_snapshot(session_id)?;
    let project = snapshot
        .workspace
        .as_ref()
        .ok_or_else(|| WorkbenchError::invalid("Move this conversation to a project first"))?;
    let folder = store
        .project_folders(&project.id)?
        .into_iter()
        .find(|folder| folder_id.map_or(folder.main, |id| folder.id == id))
        .ok_or_else(|| WorkbenchError::invalid("This folder is not in the project"))?;
    if folder.root.is_none() {
        return Err(WorkbenchError::invalid(
            "Choose where this folder is on this computer first",
        ));
    }
    let current = snapshot.working_folder().cloned();
    if current.as_ref().is_some_and(|w| w.id == folder.id) {
        return Ok(snapshot);
    }
    let mut session = snapshot.session;
    let copy = session.overrides["projectCheckpointId"]
        .as_str()
        .map(str::to_owned);
    if let (Some(copy), Some(current)) = (&copy, &current) {
        if session.overrides["automaticWorkingCopy"].as_bool() != Some(true) {
            return Err(WorkbenchError::invalid(
                "This conversation works on one edit and stays in its folder. Start a new conversation to work in another folder.",
            ));
        }
        settle_unchanged_copy(store, &current.id, copy)?;
    }
    let overrides = session
        .overrides
        .as_object_mut()
        .ok_or_else(|| WorkbenchError::invalid("Invalid conversation settings"))?;
    for key in [
        "projectCheckpointId",
        "automaticWorkingCopy",
        store::SESSION_FOLDER,
    ] {
        overrides.remove(key);
    }
    if !folder.main {
        overrides.insert(store::SESSION_FOLDER.into(), json!(folder.id));
    }
    store.update_session(store::UpdateSessionRequest {
        overrides: Some(session.overrides.clone()),
        ..store::UpdateSessionRequest::at(
            session.id.clone(),
            session.revision,
            id("conversation-folder")?,
        )
    })?;
    if let (Some(copy), Some(current)) = (copy, current) {
        // Only disk space is at stake now.
        let _ = tasks::reclaim_replaced_copy(store, &current.id, &copy);
    }
    store.session_snapshot(session_id)
}

/// Whether two lists name the same files with the same contents.
pub(super) fn same_files(
    left: &BTreeMap<String, FileEntry>,
    right: &BTreeMap<String, FileEntry>,
) -> bool {
    left.len() == right.len()
        && left
            .iter()
            .all(|(path, file)| right.get(path).is_some_and(|other| other.hash == file.hash))
}

/// Closes an automatic copy nobody has changed, or refuses.
pub(super) fn settle_unchanged_copy(store: &Store, ws: &str, copy: &str) -> WorkbenchResult<()> {
    let saved: Checkpoint = decode(&record(store, ws, copy, "checkpoint")?)?;
    if !["isolated", "review"].contains(&saved.state.as_str()) {
        return Ok(());
    }
    let _guard = lock_waiting(store, ws)?;
    if !discard_unchanged(store, ws, copy)? {
        return Err(WorkbenchError::conflict(
            "Accept or discard this conversation's changes before it works in another folder.",
        ));
    }
    Ok(())
}

/// Closes a copy whose files are all as it started, or says that some aren't.
fn discard_unchanged(store: &Store, ws: &str, copy: &str) -> WorkbenchResult<bool> {
    let captured: Checkpoint = decode(&tasks::capture_changes(store, ws, copy)?)?;
    if !tasks::changed(&captured).is_empty() {
        return Ok(false);
    }
    tasks::reject(store, ws, copy)?;
    Ok(true)
}

/// Close automatic tasks whose edit settled or whose copy failed. Older tasks
/// lack the automatic flag. Only a conversation still bound to its automatic
/// copy proves ownership in that case. A manual task can have any title.
/// Runs under the project lock, so no copy is being created meanwhile.
fn close_settled_conversation_tasks(store: &Store, ws: &str) {
    let _ = (|| -> WorkbenchResult<()> {
        let stale: Vec<String> = {
            let conn = store.connection()?;
            let mut statement = conn.prepare(
                "SELECT t.id FROM project_records t
                 WHERE t.workspace_id=?1 AND t.kind='task' AND json_extract(t.body_json,'$.status')='open'
                   AND (json_extract(t.body_json,'$.automatic')=1 OR (
                       json_type(t.body_json,'$.automatic') IS NULL AND t.id IN (
                           SELECT json_extract(c.body_json,'$.taskId') FROM sessions s
                           JOIN project_records c ON c.workspace_id=?1
                             AND c.id=json_extract(s.overrides_json,'$.projectCheckpointId')
                           WHERE s.workspace_id=(SELECT COALESCE(parent_id,id) FROM workspaces WHERE id=?1) AND c.kind='checkpoint'
                             AND json_extract(s.overrides_json,'$.automaticWorkingCopy')=1
                       )
                   ))
                   AND NOT EXISTS (
                       SELECT 1 FROM project_records c WHERE c.workspace_id=?1 AND c.kind='checkpoint'
                         AND json_extract(c.body_json,'$.taskId')=t.id
                         AND json_extract(c.body_json,'$.state') IN ('isolated','review')
                   )"
            ).map_err(err)?;
            let ids = statement
                .query_map([ws], |row| row.get(0))
                .map_err(err)?
                .collect::<Result<_, _>>()
                .map_err(err)?;
            ids
        };
        for task_id in stale {
            let accepted = records_with_values(store, ws, "checkpoint", "$.taskId", &[&task_id])?
                .iter()
                .any(|c| {
                    ["accepted", "partially_accepted"]
                        .contains(&c.body["state"].as_str().unwrap_or(""))
                });
            let task = record(store, ws, &task_id, "task")?;
            let status = if accepted { "completed" } else { "rejected" };
            let _ = tasks::update_task(store, ws, &task_id, task.revision, status);
        }
        Ok(())
    })();
}

#[cfg(test)]
mod tests;
