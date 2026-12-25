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
        session_id: session.id,
        expected_revision: session.revision,
        operation_id: id("conversation-copy")?,
        overrides: Some(overrides),
        title: None,
        draft: None,
        archived: None,
        preset_id: None,
        paper_id: None,
        clear_paper: None,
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
        session_id: session.id.clone(),
        expected_revision: session.revision,
        operation_id: id("conversation-folder")?,
        overrides: Some(session.overrides.clone()),
        title: None,
        draft: None,
        archived: None,
        preset_id: None,
        paper_id: None,
        clear_paper: None,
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
mod tests {
    use super::super::test_support::*;
    use super::super::{
        assistant_files, preview_conversation_file, put, save_conversation_file,
        ConversationFileSave, MAX_FILES,
    };
    use super::super::{record, records};
    use super::*;
    use std::fs;
    fn session(f: &Fixture, mode: &str) -> String {
        let session = f
            .store
            .create_session(crate::workbench::store::CreateSessionRequest {
                workspace_id: Some(f.ws.clone()),
                title: "Paper chat".into(),
                operation_id: id("session").unwrap(),
            })
            .unwrap()
            .record;
        f.store
            .update_session(crate::workbench::store::UpdateSessionRequest {
                session_id: session.id.clone(),
                expected_revision: session.revision,
                operation_id: id("edit").unwrap(),
                overrides: Some(json!({"mode":mode,"runtime":"openai-api","model":"fixture"})),
                draft: Some("Keep my draft".into()),
                title: None,
                archived: None,
                preset_id: None,
                paper_id: None,
                clear_paper: None,
            })
            .unwrap();
        session.id
    }
    #[test]
    fn ordinary_chat_reuses_copy_and_acceptance_and_undo_preserve_originals() {
        let f = fixture();
        fs::write(f.root.join("paper.md"), "original").unwrap();
        let session = session(&f, "edit");
        prepare(&f.store, &session).unwrap();
        let snapshot = f.store.session_snapshot(&session).unwrap();
        assert_eq!(snapshot.session.draft, "Keep my draft");
        assert_eq!(snapshot.session.overrides["model"], "fixture");
        let cp = snapshot.session.overrides["projectCheckpointId"]
            .as_str()
            .unwrap();
        let root = f.store.runtime_root(&session).unwrap();
        fs::write(root.join("paper.md"), "revised").unwrap();
        fs::write(root.join("new.md"), "new").unwrap();
        let file = preview_conversation_file(&f.store, &session, "paper.md").unwrap();
        save_conversation_file(
            &f.store,
            ConversationFileSave {
                session_id: session.clone(),
                path: file.path,
                scope_root: file.scope_root.unwrap(),
                expected_hash: file.hash,
                content: "researcher revision".into(),
            },
        )
        .unwrap();
        prepare(&f.store, &session).unwrap();
        assert_eq!(f.store.runtime_root(&session).unwrap(), root);
        assistant_files::capture_session(&f.store, &session).unwrap();
        assert_eq!(
            fs::read_to_string(f.root.join("paper.md")).unwrap(),
            "original"
        );
        let captured = record(&f.store, &f.ws, cp, "checkpoint").unwrap();
        let app = tasks::apply(
            &f.store,
            &f.ws,
            cp,
            vec!["paper.md".into(), "new.md".into()],
            captured.revision,
        )
        .unwrap();
        assert_eq!(
            fs::read_to_string(f.root.join("paper.md")).unwrap(),
            "researcher revision"
        );
        tasks::undo(&f.store, &f.ws, &app.id).unwrap();
        assert_eq!(
            fs::read_to_string(f.root.join("paper.md")).unwrap(),
            "original"
        );
        assert!(!f.root.join("new.md").exists());
    }
    #[test]
    fn inspect_stays_in_project_and_accepted_copy_is_replaced_next_turn() {
        let f = fixture();
        fs::write(f.root.join("paper.md"), "original").unwrap();
        let inspect = session(&f, "inspect");
        prepare(&f.store, &inspect).unwrap();
        assert_eq!(
            f.store.runtime_root(&inspect).unwrap(),
            f.root.canonicalize().unwrap()
        );
        let edit = session(&f, "edit");
        prepare(&f.store, &edit).unwrap();
        let root = f.store.runtime_root(&edit).unwrap();
        let cp = f.store.session_snapshot(&edit).unwrap().session.overrides["projectCheckpointId"]
            .as_str()
            .unwrap()
            .to_owned();
        tasks::reject(&f.store, &f.ws, &cp).unwrap();
        prepare(&f.store, &edit).unwrap();
        assert_ne!(f.store.runtime_root(&edit).unwrap(), root);
    }
    fn working_copy(f: &Fixture, session: &str) -> (String, PathBuf) {
        prepare(&f.store, session).unwrap();
        let cp = f.store.session_snapshot(session).unwrap().session.overrides
            ["projectCheckpointId"]
            .as_str()
            .unwrap()
            .to_owned();
        (cp, f.store.runtime_root(session).unwrap())
    }
    #[test]
    fn the_next_turn_removes_a_settled_copy_and_undo_still_works() {
        let f = fixture();
        fs::write(f.root.join("paper.md"), "original").unwrap();
        let session = session(&f, "edit");
        let (cp, root) = working_copy(&f, &session);
        fs::write(root.join("paper.md"), "revised").unwrap();
        assistant_files::capture_session(&f.store, &session).unwrap();
        let captured = record(&f.store, &f.ws, &cp, "checkpoint").unwrap();
        let app = tasks::apply(
            &f.store,
            &f.ws,
            &cp,
            vec!["paper.md".into()],
            captured.revision,
        )
        .unwrap();
        assert!(root.exists(), "kept until the conversation moves on");
        let (next, next_root) = working_copy(&f, &session);
        assert_ne!(next, cp);
        assert!(!root.exists());
        assert!(next_root.exists());
        tasks::undo(&f.store, &f.ws, &app.id).unwrap();
        assert_eq!(
            fs::read_to_string(f.root.join("paper.md")).unwrap(),
            "original"
        );
        // With no folder left, Undo finishes the edit instead of reopening it.
        let undone = record(&f.store, &f.ws, &cp, "checkpoint").unwrap();
        assert_eq!(undone.body["state"], "undone");
        assert!(session_task_root(&f.store, &f.ws, &cp).is_err());
        assert!(tasks::apply(
            &f.store,
            &f.ws,
            &cp,
            vec!["paper.md".into()],
            undone.revision
        )
        .is_err());
        assert_eq!(
            fs::read_to_string(f.root.join("paper.md")).unwrap(),
            "original"
        );
    }
    #[test]
    fn a_reviewable_edit_whose_copy_vanished_says_so_plainly() {
        let f = fixture();
        fs::write(f.root.join("paper.md"), "original").unwrap();
        let session = session(&f, "edit");
        let (cp, root) = working_copy(&f, &session);
        fs::remove_dir_all(&root).unwrap();
        let error = session_task_root(&f.store, &f.ws, &cp).unwrap_err();
        assert!(error.message.contains("Task copy is missing"), "{error:?}");
    }
    #[test]
    fn a_copy_from_an_earlier_build_still_settles_with_a_generated_file_in_it() {
        let f = fixture();
        fs::write(f.root.join("paper.md"), "original").unwrap();
        let session = session(&f, "edit");
        let (cp, root) = working_copy(&f, &session);
        // Earlier builds copied Pipeline's generated inputs with everything else.
        let generated = ".pipeline-workbench/generated/a/plot.py";
        let saved = record(&f.store, &f.ws, &cp, "checkpoint").unwrap();
        let mut body: Checkpoint = decode(&saved).unwrap();
        let entry = body.base["paper.md"].clone();
        body.base.insert(generated.to_string(), entry);
        put(&f.store, &f.ws, &cp, "checkpoint", saved.revision, &body).unwrap();

        fs::write(root.join("paper.md"), "revised").unwrap();
        assistant_files::capture_session(&f.store, &session).unwrap();
        let captured = record(&f.store, &f.ws, &cp, "checkpoint").unwrap();
        // Selecting every change must not reach a file nothing can read.
        tasks::apply(
            &f.store,
            &f.ws,
            &cp,
            vec!["paper.md".into()],
            captured.revision,
        )
        .unwrap();
        let settled: Checkpoint =
            decode(&record(&f.store, &f.ws, &cp, "checkpoint").unwrap()).unwrap();
        assert_eq!(settled.state, "accepted");
        assert_eq!(
            fs::read_to_string(f.root.join("paper.md")).unwrap(),
            "revised"
        );
    }

    #[test]
    fn files_in_build_and_cache_folders_keep_their_copy() {
        for unseen in [
            "output/target/estimates.csv",
            "table1.out",
            ".cache/results.bin",
            "node_modules/x/y.js",
        ] {
            let f = fixture();
            fs::write(f.root.join("paper.md"), "original").unwrap();
            let session = session(&f, "edit");
            let (cp, root) = working_copy(&f, &session);
            let file = root.join(unseen);
            fs::create_dir_all(file.parent().unwrap()).unwrap();
            fs::write(&file, "work the review never showed").unwrap();
            fs::write(root.join("paper.md"), "revised").unwrap();
            assistant_files::capture_session(&f.store, &session).unwrap();
            let captured = record(&f.store, &f.ws, &cp, "checkpoint").unwrap();
            let body: Checkpoint = decode(&captured).unwrap();
            assert!(!body.proposed.contains_key(unseen), "the review skips it");
            tasks::apply(
                &f.store,
                &f.ws,
                &cp,
                vec!["paper.md".into()],
                captured.revision,
            )
            .unwrap();
            let (next, _) = working_copy(&f, &session);
            assert_ne!(next, cp);
            assert_eq!(
                fs::read_to_string(&file).unwrap(),
                "work the review never showed",
                "{unseen}"
            );
        }
    }
    #[test]
    fn a_discarded_copy_goes_but_undo_can_return_before_the_next_turn() {
        let f = fixture();
        fs::write(f.root.join("paper.md"), "original").unwrap();
        let session = session(&f, "edit");
        let (cp, root) = working_copy(&f, &session);
        fs::write(root.join("paper.md"), "revised").unwrap();
        assistant_files::capture_session(&f.store, &session).unwrap();
        let captured = record(&f.store, &f.ws, &cp, "checkpoint").unwrap();
        let app = tasks::apply(
            &f.store,
            &f.ws,
            &cp,
            vec!["paper.md".into()],
            captured.revision,
        )
        .unwrap();
        tasks::undo(&f.store, &f.ws, &app.id).unwrap();
        // Undo reopened the edit, so its copy is still the conversation's.
        assert_eq!(working_copy(&f, &session), (cp.clone(), root.clone()));
        tasks::reject(&f.store, &f.ws, &cp).unwrap();
        working_copy(&f, &session);
        assert!(!root.exists());
    }
    #[test]
    fn unaccepted_edits_keep_their_copy() {
        let f = fixture();
        fs::write(f.root.join("a.md"), "a").unwrap();
        fs::write(f.root.join("b.md"), "b").unwrap();
        // Part of the edit was never accepted, so it stays the conversation's.
        let partial = session(&f, "edit");
        let (cp, root) = working_copy(&f, &partial);
        fs::write(root.join("a.md"), "a2").unwrap();
        fs::write(root.join("b.md"), "b2").unwrap();
        assistant_files::capture_session(&f.store, &partial).unwrap();
        let captured = record(&f.store, &f.ws, &cp, "checkpoint").unwrap();
        tasks::apply(&f.store, &f.ws, &cp, vec!["a.md".into()], captured.revision).unwrap();
        assert_eq!(working_copy(&f, &partial), (cp, root.clone()));
        assert_eq!(fs::read_to_string(root.join("b.md")).unwrap(), "b2");
        // Nobody has reviewed what changed after the last capture.
        let unreviewed = session(&f, "edit");
        let (cp, root) = working_copy(&f, &unreviewed);
        assistant_files::capture_session(&f.store, &unreviewed).unwrap();
        fs::write(root.join("b.md"), "written after review").unwrap();
        tasks::reject(&f.store, &f.ws, &cp).unwrap();
        working_copy(&f, &unreviewed);
        assert_eq!(
            fs::read_to_string(root.join("b.md")).unwrap(),
            "written after review"
        );
        let never_captured = session(&f, "edit");
        let (cp, root) = working_copy(&f, &never_captured);
        fs::write(root.join("new.md"), "never reviewed").unwrap();
        tasks::reject(&f.store, &f.ws, &cp).unwrap();
        working_copy(&f, &never_captured);
        assert!(root.join("new.md").exists());
    }
    #[test]
    fn a_copy_another_conversation_is_bound_to_stays() {
        let f = fixture();
        fs::write(f.root.join("paper.md"), "original").unwrap();
        let first = session(&f, "edit");
        let (cp, root) = working_copy(&f, &first);
        let other = session(&f, "edit");
        let current = f.store.session_snapshot(&other).unwrap().session;
        f.store
            .update_session(crate::workbench::store::UpdateSessionRequest {
                session_id: other,
                expected_revision: current.revision,
                operation_id: id("bind").unwrap(),
                overrides: Some(json!({"mode":"edit","projectCheckpointId":cp})),
                title: None,
                draft: None,
                archived: None,
                preset_id: None,
                paper_id: None,
                clear_paper: None,
            })
            .unwrap();
        tasks::reject(&f.store, &f.ws, &cp).unwrap();
        working_copy(&f, &first);
        assert!(root.exists());
    }
    fn open_tasks(f: &Fixture) -> Vec<String> {
        let mut open: Vec<String> = records(&f.store, &f.ws, "task")
            .unwrap()
            .into_iter()
            .filter(|t| t.body["status"] == "open")
            .map(|t| t.body["objective"].as_str().unwrap().to_owned())
            .collect();
        open.sort();
        open
    }
    fn task_status(f: &Fixture, cp: &str) -> String {
        let checkpoint = record(&f.store, &f.ws, cp, "checkpoint").unwrap();
        let task = checkpoint.body["taskId"].as_str().unwrap();
        record(&f.store, &f.ws, task, "task").unwrap().body["status"]
            .as_str()
            .unwrap()
            .to_owned()
    }
    #[test]
    fn a_conversation_task_follows_its_edit_and_leaves_the_researchers_tasks_alone() {
        let f = fixture();
        fs::write(f.root.join("paper.md"), "original").unwrap();
        let mine = tasks::create_task(&f.store, &f.ws, "Draft intro".into(), None, vec![], vec![])
            .unwrap();
        let manual =
            tasks::checkpoint(&f.store, &f.ws, &mine.id, vec!["paper.md".into()], "copy").unwrap();
        tasks::reject(&f.store, &f.ws, &manual.id).unwrap();
        let session = session(&f, "edit");
        let (cp, root) = working_copy(&f, &session);
        assert_eq!(open_tasks(&f), ["Conversation: Paper chat", "Draft intro"]);
        fs::write(root.join("paper.md"), "revised").unwrap();
        assistant_files::capture_session(&f.store, &session).unwrap();
        let captured = record(&f.store, &f.ws, &cp, "checkpoint").unwrap();
        let app = tasks::apply(
            &f.store,
            &f.ws,
            &cp,
            vec!["paper.md".into()],
            captured.revision,
        )
        .unwrap();
        assert_eq!(task_status(&f, &cp), "completed");
        // Undo while the copy is still there reopens the edit, and its task.
        tasks::undo(&f.store, &f.ws, &app.id).unwrap();
        assert_eq!(task_status(&f, &cp), "open");
        tasks::reject(&f.store, &f.ws, &cp).unwrap();
        assert_eq!(task_status(&f, &cp), "rejected");
        assert_eq!(open_tasks(&f), ["Draft intro"]);
        // The next turn's copy has its own task; the settled one stays closed.
        let (next, _) = working_copy(&f, &session);
        assert_ne!(next, cp);
        assert_eq!(open_tasks(&f), ["Conversation: Paper chat", "Draft intro"]);
    }
    #[test]
    fn only_confirmed_conversation_tasks_are_closed_on_send() {
        let f = fixture();
        fs::write(f.root.join("paper.md"), "original").unwrap();
        // A legacy edit still belongs to the session, but its task predates
        // the automatic flag and won't be settled by reject().
        let (cp, _) = working_copy(&f, &session(&f, "edit"));
        let checkpoint = record(&f.store, &f.ws, &cp, "checkpoint").unwrap();
        let task_id = checkpoint.body["taskId"].as_str().unwrap();
        let mut legacy = record(&f.store, &f.ws, task_id, "task").unwrap();
        legacy.body.as_object_mut().unwrap().remove("automatic");
        put(
            &f.store,
            &f.ws,
            task_id,
            "task",
            legacy.revision,
            &legacy.body,
        )
        .unwrap();
        tasks::reject(&f.store, &f.ws, &cp).unwrap();
        let orphan =
            tasks::create_conversation_task(&f.store, &f.ws, "Conversation: Old chat".into())
                .unwrap();
        let title = "Conversation: discuss robustness with coauthor";
        tasks::create_task(&f.store, &f.ws, title.into(), None, vec![], vec![]).unwrap();
        assert_eq!(open_tasks(&f).len(), 3);
        prepare(&f.store, &session(&f, "inspect")).unwrap();
        assert_eq!(open_tasks(&f), [title]);
        assert_eq!(task_status(&f, &cp), "rejected");
        assert_eq!(
            record(&f.store, &f.ws, &orphan.id, "task").unwrap().body["status"],
            "rejected"
        );
    }
    #[test]
    fn a_turn_waits_briefly_for_a_scan_and_needs_no_lock_without_a_copy() {
        let f = fixture();
        fs::write(f.root.join("paper.md"), "original").unwrap();
        let held = lock(&f.store, &f.ws).unwrap();
        // An inspect turn has no copy to make, so a running scan cannot stop it.
        prepare(&f.store, &session(&f, "inspect")).unwrap();
        // An edit turn waits for the scan to finish instead of failing.
        let edit = session(&f, "edit");
        let release = std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(300));
            drop(held);
        });
        prepare(&f.store, &edit).unwrap();
        release.join().unwrap();
        assert!(
            f.store.session_snapshot(&edit).unwrap().session.overrides["projectCheckpointId"]
                .is_string()
        );
    }
    #[test]
    fn a_copy_that_cannot_be_made_leaves_no_open_task() {
        let f = fixture();
        fs::write(f.root.join("paper.md"), "original").unwrap();
        // The folder for private copies cannot be created, so the copy fails
        // after its task exists.
        fs::write(f.store.root_path().join("project-copies"), "").unwrap();
        let session = session(&f, "edit");
        for _ in 0..2 {
            assert!(prepare(&f.store, &session).is_err());
        }
        assert!(open_tasks(&f).is_empty());
        assert_eq!(records(&f.store, &f.ws, "task").unwrap().len(), 2);
        assert!(records(&f.store, &f.ws, "checkpoint").unwrap().is_empty());
    }
    #[test]
    fn too_many_files_refuse_a_copy_without_binding_one() {
        let f = fixture();
        for n in 0..=MAX_FILES {
            fs::write(f.root.join(format!("{n}.txt")), "").unwrap();
        }
        let session = session(&f, "edit");
        let error = prepare(&f.store, &session).unwrap_err();
        assert!(error.message.contains("more than 5,000 files"), "{error:?}");
        assert!(f
            .store
            .session_snapshot(&session)
            .unwrap()
            .session
            .overrides["projectCheckpointId"]
            .is_null());
        assert!(records(&f.store, &f.ws, "checkpoint").unwrap().is_empty());
    }

    #[test]
    fn concurrent_project_edits_are_never_overwritten() {
        let f = fixture();
        fs::write(f.root.join("paper.md"), "original").unwrap();
        let session = session(&f, "edit");
        prepare(&f.store, &session).unwrap();
        let snapshot = f.store.session_snapshot(&session).unwrap();
        let cp = snapshot.session.overrides["projectCheckpointId"]
            .as_str()
            .unwrap();
        fs::write(
            f.store.runtime_root(&session).unwrap().join("paper.md"),
            "assistant",
        )
        .unwrap();
        assistant_files::capture_session(&f.store, &session).unwrap();
        fs::write(f.root.join("paper.md"), "researcher").unwrap();
        let record = record(&f.store, &f.ws, cp, "checkpoint").unwrap();
        assert!(tasks::apply(
            &f.store,
            &f.ws,
            cp,
            vec!["paper.md".into()],
            record.revision
        )
        .is_err());
        assert_eq!(
            fs::read_to_string(f.root.join("paper.md")).unwrap(),
            "researcher"
        );
    }

    #[test]
    fn direct_edits_and_manually_scoped_copies_are_preserved() {
        let f = fixture();
        fs::write(f.root.join("paper.md"), "original").unwrap();
        let session = session(&f, "edit");
        let set = |overrides| {
            let current = f.store.session_snapshot(&session).unwrap().session;
            f.store
                .update_session(crate::workbench::store::UpdateSessionRequest {
                    session_id: session.clone(),
                    expected_revision: current.revision,
                    operation_id: id("settings").unwrap(),
                    overrides: Some(overrides),
                    title: None,
                    draft: None,
                    archived: None,
                    preset_id: None,
                    paper_id: None,
                    clear_paper: None,
                })
                .unwrap();
        };
        set(json!({"mode":"edit","fileMode":"direct"}));
        prepare(&f.store, &session).unwrap();
        assert_eq!(
            f.store.runtime_root(&session).unwrap(),
            f.root.canonicalize().unwrap()
        );
        let cp = copy(&f, &["paper.md"]);
        set(json!({"mode":"edit","projectCheckpointId":cp.id}));
        prepare(&f.store, &session).unwrap();
        assert_eq!(
            f.store
                .session_snapshot(&session)
                .unwrap()
                .session
                .overrides["projectCheckpointId"],
            cp.id
        );
        assert_eq!(records(&f.store, &f.ws, "checkpoint").unwrap().len(), 1);
    }
}
