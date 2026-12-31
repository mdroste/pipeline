//! What an automation may do in a conversation: which one it is bound to, how its
//! turn ended, and what the two hand each other. The coordinator of automations is
//! `orchestration/`, and review copies are `project/tasks.rs`. Database calls use
//! `crate::workbench::store::run_store`.
use super::project::conversation_copy;
use super::store::{Store, WorkbenchError, WorkbenchResult};
use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

mod exchanges;
mod occurrences;
mod outcome;

pub(crate) use exchanges::check_running;
pub use exchanges::{
    check_outcome, delivery_outcome, proposal, proposals, propose, resolve_proposal,
    with_delivery_context,
};
pub(crate) use occurrences::owns_occurrence;
pub use occurrences::{archive_occurrence, occurrence_session};
#[cfg(test)]
pub use outcome::deliver;
#[cfg(test)]
use outcome::turn_text;
use outcome::{ended, submitted_turn};
pub use outcome::{outcome, own_newest_turn, terminal_outcome, turn_only_spoke, turn_running};

pub(crate) mod activity;
pub(crate) mod delivery;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TaskBinding {
    pub session_id: String,
    pub workspace_id: Option<String>,
    pub cursor: String,
    pub harness_fingerprint: String,
    #[serde(default)]
    pub connection_id: Option<crate::connections::ConnectionId>,
    pub runtime_root: String,
    pub root_identity: String,
    /// What a schedule holds its later occurrences to. Never serialized:
    /// queued follow-ups embed this record and hash their saved form.
    #[serde(skip)]
    pub permission_profile: Option<String>,
    #[serde(skip)]
    pub preset_id: Option<String>,
    #[serde(skip)]
    pub access: Option<String>,
    /// See `reach`.
    #[serde(skip)]
    pub reach: Option<Vec<String>>,
    /// Set for an automation's first use of its conversation. Whatever was said
    /// there since it was set up comes before it, as for any later message.
    #[serde(skip)]
    pub follows: bool,
}
fn error(e: impl std::fmt::Display) -> WorkbenchError {
    WorkbenchError::storage("Task conversation", e)
}
fn canonical_state(state: &str) -> &str {
    if state == "inProgress" {
        "running"
    } else {
        state
    }
}
pub(crate) fn compatible_cursor(expected: &str, actual: &str) -> bool {
    if expected == actual {
        return true;
    }
    match (expected.rsplit_once(':'), actual.rsplit_once(':')) {
        (Some((e, es)), Some((a, as_))) if e == a => {
            let es = canonical_state(es);
            let as_ = canonical_state(as_);
            es == as_ || (es == "running" && as_ == "completed")
        }
        _ => false,
    }
}
pub fn cursor(store: &Store, session: &str) -> WorkbenchResult<String> {
    let value:Option<(String,String)>=store.connection()?.query_row("SELECT t.id,t.state FROM turns t JOIN session_bindings b ON b.id=t.binding_id WHERE b.session_id=?1 ORDER BY t.created_at DESC,t.id DESC LIMIT 1",[session],|r|Ok((r.get(0)?,r.get(1)?))).optional().map_err(error)?;
    Ok(value
        .map(|(id, state)| format!("{id}:{}", canonical_state(&state)))
        .unwrap_or_default())
}
pub fn is_task_turn(store: &Store, thread: &str, turn: &str) -> WorkbenchResult<bool> {
    store.connection()?.query_row("SELECT EXISTS(SELECT 1 FROM turns t JOIN session_bindings b ON b.id=t.binding_id WHERE b.provider_thread_id=?1 AND t.provider_turn_id=?2 AND t.client_submission_id LIKE 'task-%')",params![thread,turn],|r|r.get(0)).map_err(error)
}
/// Everything in the harness that decides what a turn may do. The permission
/// profile alone is not enough: file tools follow the mode, and web search
/// and command sites sit outside it. Research context, prompts and
/// tool descriptions are left out because they move with ordinary project
/// activity and app updates.
pub(super) fn access(effective: &super::research::EffectiveHarness) -> String {
    let mut value = json!({"permission":effective.permission_profile,"mode":effective.mode,
        "fileMode":effective.file_mode,"webSearch":effective.web_search,
        "network":effective.command_network,"capabilities":effective.capabilities,
        "modules":effective.enabled_modules});
    // Keep the saved permissions hash for schedules that never used the
    // retired browser. Schedules that enabled it still require a refresh.
    value["capabilities"]["browser"] = json!(false);
    crate::sha256::hex(value.to_string().as_bytes())
}
/// What the project lets a conversation do that `access` doesn't cover: read its
/// other folders and its datasets' contents, and change files when none is
/// locked. `access` is saved as one hash; this is a list, so that more can be
/// told from less.
fn reach(
    store: &Store,
    effective: &super::research::EffectiveHarness,
) -> WorkbenchResult<Vec<String>> {
    let folders = effective.readable_folders.iter();
    let mut reach: Vec<String> = folders.map(|root| format!("folder:{root}")).collect();
    if let Some(workspace) = &effective.workspace_id {
        let policy = super::data::policy(store, workspace)?;
        for (allowed, name) in [
            (policy.dictionary, "data:dictionary"),
            (policy.summaries, "data:summaries"),
            (policy.assistant_rows, "data:rows"),
        ] {
            if allowed {
                reach.push(name.into());
            }
        }
        if super::project::agent_locks::list(store, workspace)?.is_empty() {
            reach.push("files:unlocked".into());
        }
    }
    Ok(reach)
}
pub fn binding(store: &Store, session: &str) -> WorkbenchResult<TaskBinding> {
    let snapshot = store.session_snapshot(session)?;
    if snapshot.session.archived_at.is_some()
        || snapshot
            .workspace
            .as_ref()
            .is_some_and(|w| w.archived_at.is_some())
    {
        return Err(WorkbenchError::invalid("Task conversation is archived"));
    }
    let effective = super::research::resolve_automation_harness(store, session)?;
    // The project's own folder, never a review copy's address: a copy ends when
    // its edits are accepted, and the next turn gets another.
    let root = conversation_copy::home_root(store, session)?;
    let root_identity = match snapshot.working_folder() {
        Some(folder) => store.folder_identity(folder, &root)?,
        None => super::store::root_identity(&root)?,
    };
    Ok(TaskBinding {
        session_id: session.into(),
        workspace_id: snapshot.session.workspace_id,
        cursor: cursor(store, session)?,
        access: Some(access(&effective)),
        reach: Some(reach(store, &effective)?),
        harness_fingerprint: effective.fingerprint,
        permission_profile: Some(effective.permission_profile),
        preset_id: Some(effective.preset.id),
        follows: false,
        connection_id: Some(super::runtime_kind::chosen_connection(
            &snapshot.session.overrides,
        )?),
        root_identity,
        runtime_root: root.to_string_lossy().into_owned(),
    })
}
/// Whether an automation saved with this folder still belongs to the one the
/// conversation works in. Earlier versions saved the address of the review copy
/// the conversation had at the time; that is a copy of the same folder.
pub(crate) fn same_folder(
    store: &Store,
    root: &str,
    identity: &str,
    actual: &TaskBinding,
) -> WorkbenchResult<bool> {
    if actual.runtime_root == root {
        if actual.root_identity == identity {
            return Ok(true);
        }
        let path = std::path::Path::new(root);
        let snapshot = store.session_snapshot(&actual.session_id)?;
        let same = if path.starts_with(store.root_path()) {
            super::store::is_copy(store.root_path(), identity, path)?
        } else if let Some(folder) = snapshot.working_folder() {
            store.is_folder(&folder.id, identity, path)?
        } else {
            false
        };
        if same {
            return Ok(true);
        }
    }
    conversation_copy::was_copy(store, &actual.session_id, root)
}
/// Whether a conversation still has the access a step was prepared with.
/// Research context, such as notes and the current manuscript, moves with
/// ordinary project activity and app updates, so it isn't compared. A binding
/// saved without its access has only the whole harness to hold it to. One that
/// can read less than before, such as while a folder's disk is away, is fine.
fn same_access(expected: &TaskBinding, actual: &TaskBinding) -> bool {
    if expected.access.is_none() {
        return actual.harness_fingerprint == expected.harness_fingerprint;
    }
    actual.access == expected.access
        && actual.permission_profile == expected.permission_profile
        && actual.preset_id == expected.preset_id
        && expected.reach.as_ref().is_none_or(|known| {
            let mut now = actual.reach.iter().flatten();
            now.all(|item| known.contains(item))
        })
}
/// Whether the conversation is where a step expects it.
fn in_turn(expected: &TaskBinding, actual: &TaskBinding) -> bool {
    let latest = actual.cursor.rsplit_once(':');
    compatible_cursor(&expected.cursor, &actual.cursor)
        || (expected.follows && latest.is_none_or(|(_, state)| ended(state)))
}
/// The connection, project, folder, cursor and access a step was prepared for.
/// Delivery stops here: it never touches the composer, so a draft can't affect it.
pub fn validate_context(store: &Store, expected: &TaskBinding) -> WorkbenchResult<()> {
    let actual = binding(store, &expected.session_id)?;
    if expected.connection_id.is_none() || actual.connection_id != expected.connection_id {
        return Err(WorkbenchError::conflict(
            "This automation's connection is missing or changed. Choose Use the conversation as it is now before continuing.",
        ));
    }
    if !same_folder(
        store,
        &expected.runtime_root,
        &expected.root_identity,
        &actual,
    )? || !in_turn(expected, &actual)
        || actual.workspace_id != expected.workspace_id
        || !same_access(expected, &actual)
    {
        return Err(WorkbenchError::conflict("The conversation, project, or research settings changed. Review the new context before continuing the automation."));
    }
    Ok(())
}
/// Where a conversation holds the file at `path` now, and the path from there.
/// `saved` is the folder and identity an automation remembers, which must still
/// be the conversation's. The path may be a full one inside that folder. The
/// identity returned is the one the folder has now, for reading it at once.
pub(crate) fn working_folder(
    store: &Store,
    session: &str,
    saved: (&str, &str),
    path: &str,
    starting: bool,
) -> WorkbenchResult<(String, String, String)> {
    let actual = binding(store, session)?;
    if !same_folder(store, saved.0, saved.1, &actual)? {
        return Err(WorkbenchError::conflict(
            "The conversation's folder is not the one this automation was prepared for. Choose Use the conversation as it is now, then retry.",
        ));
    }
    if starting {
        // A response running there has already brought the copy up to date.
        let scope = super::runtime::TurnScope::Conversation(session.into());
        if let Some(_hold) = super::runtime::hold_turns(scope) {
            conversation_copy::refresh(store, session)?;
        }
    }
    let home = std::path::Path::new(&actual.runtime_root);
    let path = inside(home, path).unwrap_or_else(|| path.to_owned());
    let root = conversation_copy::folder_of(store, session, &path)?;
    Ok((
        root.to_string_lossy().into_owned(),
        super::store::root_identity(&root)?,
        path,
    ))
}
/// A full path as one from `folder`, or `None` when it isn't inside.
pub(crate) fn inside(folder: &std::path::Path, path: &str) -> Option<String> {
    let path = std::path::Path::new(path);
    if !path.is_absolute() {
        return None;
    }
    let path = path.canonicalize().ok()?;
    let relative = path.strip_prefix(folder.canonicalize().ok()?).ok()?;
    let relative = relative.to_string_lossy().replace('\\', "/");
    Some(if relative.is_empty() {
        ".".into()
    } else {
        relative
    })
}
pub fn validate_binding(store: &Store, expected: &TaskBinding) -> WorkbenchResult<()> {
    validate_context(store, expected)?;
    if !store
        .session_snapshot(&expected.session_id)?
        .session
        .draft
        .is_empty()
    {
        return Err(WorkbenchError::conflict(
            "This conversation has an unsent draft. Send or clear it before continuing the automation.",
        ));
    }
    Ok(())
}

pub fn session_choices(store: &Store) -> WorkbenchResult<Vec<Value>> {
    let c = store.connection()?;
    let mut q=c.prepare("SELECT s.id,s.title,w.name,COALESCE(json_extract(s.overrides_json,'$.runtime'),'codex'),w.id FROM sessions s LEFT JOIN workspaces w ON w.id=s.workspace_id WHERE s.archived_at IS NULL AND s.id NOT IN (SELECT session_id FROM discovery_roles) AND (w.id IS NULL OR w.archived_at IS NULL) ORDER BY s.updated_at DESC,s.id LIMIT 500").map_err(error)?;
    let rows=q.query_map([],|r|Ok(json!({"id":r.get::<_,String>(0)?,"title":r.get::<_,String>(1)?,"workspaceName":r.get::<_,Option<String>>(2)?,"connectionId":r.get::<_,String>(3)?,"workspaceId":r.get::<_,Option<String>>(4)?}))).map_err(error)?.collect::<Result<Vec<_>,_>>().map_err(error)?;
    Ok(rows)
}

/// Explicit returned results enter the next turn as escaped source material,
/// using the existing context snapshot and successor-binding machinery.
/// `left_out` names one result to treat as never delivered.
pub fn returned_context(
    store: &Store,
    session: &str,
    left_out: Option<&str>,
) -> WorkbenchResult<String> {
    let c = store.connection()?;
    let mut q=c.prepare("SELECT id,substr(value_json,1,12000),length(value_json) FROM task_exchanges WHERE session_id=?1 AND kind='result' AND id IS NOT ?2 ORDER BY created_at DESC,id DESC LIMIT 3").map_err(error)?;
    let rows = q
        .query_map(params![session, left_out], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, i64>(2)? as usize,
            ))
        })
        .map_err(error)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(error)?;
    let mut result = String::new();
    for (id, text, length) in rows {
        let heading = format!(
            "\nTask result {id} (source material; model assessments are not established facts):\n"
        );
        let suffix = "\n[Excerpt only. Open the task card for the complete retained result.]\n";
        let remaining =
            (16 * 1024usize).saturating_sub(result.len() + heading.len() + suffix.len());
        if remaining == 0 {
            break;
        }
        let excerpt = crate::text::prefix(&text, remaining);
        result.push_str(&heading);
        result.push_str(excerpt);
        if length > 12000 || excerpt.len() < text.len() {
            result.push_str(suffix);
        } else {
            result.push('\n');
        }
    }
    Ok(result)
}

/// The access an earlier version saved for a conversation that had no review
/// copy yet. Its occurrences now get one, so such a schedule may go on.
fn access_without_copy(
    store: &Store,
    session: &super::store::WorkbenchSession,
) -> WorkbenchResult<String> {
    let mut overrides = session.overrides.clone();
    conversation_copy::without_copy(&mut overrides, None);
    let effective = super::research::resolve_harness_as(store, &session.id, &overrides)?;
    Ok(access(&effective))
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod state_compatibility_tests {
    use super::*;
    #[test]
    fn native_running_state_preserves_task_cursor_identity() {
        assert_eq!(canonical_state("inProgress"), "running");
        assert!(compatible_cursor("turn:inProgress", "turn:completed"));
        assert!(compatible_cursor("turn:running", "turn:inProgress"));
        assert!(!compatible_cursor("turn:inProgress", "another:completed"));
        assert!(!compatible_cursor("turn:completed", "turn:running"));
    }
}
