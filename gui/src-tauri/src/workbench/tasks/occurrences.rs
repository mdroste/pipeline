//! The conversation a repeated automation makes for each time it runs.
use super::{
    access_without_copy, binding, conversation_copy, error, same_folder, Store, TaskBinding,
    WorkbenchError, WorkbenchResult,
};
use rusqlite::OptionalExtension;

/// Each recurring occurrence has a new conversation. Both mutations have stable
/// operation identities, so a crash between them never creates a second session.
pub fn occurrence_session(
    store: &Store,
    source: &TaskBinding,
    operation: &str,
    title: &str,
) -> WorkbenchResult<TaskBinding> {
    let original = store.session_snapshot(&source.session_id)?;
    let current = binding(store, &source.session_id)?;
    if source.connection_id.is_none() || current.connection_id != source.connection_id {
        return Err(WorkbenchError::conflict(
            "The scheduled task's connection is missing or changed. Prepare a new schedule.",
        ));
    }
    // Research context moves with ordinary project activity and app updates,
    // and each occurrence starts a new conversation, so only stable identity
    // has to match. A schedule saved before this identity was recorded has
    // nothing else to hold its permissions to until it is refreshed.
    let same_authority = if source.access.is_some() {
        current.preset_id == source.preset_id
            && (current.permission_profile == source.permission_profile
                && current.access == source.access
                || source.access == Some(access_without_copy(store, &original.session)?))
    } else {
        current.harness_fingerprint == source.harness_fingerprint
    };
    if !same_folder(store, &source.runtime_root, &source.root_identity, &current)?
        || !same_authority
        || current.workspace_id != source.workspace_id
    {
        return Err(WorkbenchError::conflict(
            "This schedule's project, folder or conversation permissions changed. Choose Use current conversation settings in Schedules, or prepare a new schedule.",
        ));
    }
    let create_op = format!("task-occurrence-{operation}");
    let previous: Option<String> = store
        .connection()?
        .query_row(
            "SELECT entity_id FROM change_log WHERE operation_id=?1 AND entity_type='session'",
            [&create_op],
            |r| r.get(0),
        )
        .optional()
        .map_err(error)?;
    let session = if let Some(id) = previous {
        store.session_snapshot(&id)?.session
    } else {
        store
            .create_session(super::super::store::CreateSessionRequest {
                workspace_id: source.workspace_id.clone(),
                title: title.chars().take(160).collect(),
                operation_id: create_op,
            })?
            .record
    };
    let configure_op = format!("task-occurrence-config-{operation}");
    let configured: bool = store
        .connection()?
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM change_log WHERE operation_id=?1)",
            [&configure_op],
            |r| r.get(0),
        )
        .map_err(error)?;
    if !configured {
        // Each occurrence keeps its edits in a review copy of its own.
        let mut overrides = original.session.overrides;
        conversation_copy::without_copy(&mut overrides, None);
        store.update_session(super::super::store::UpdateSessionRequest {
            overrides: Some(overrides),
            preset_id: original.session.preset_id,
            paper_id: original.session.paper_id,
            ..super::super::store::UpdateSessionRequest::at(
                session.id.clone(),
                session.revision,
                configure_op,
            )
        })?;
    }
    // Selected sources are context the conversation was given, like its settings.
    let selections = super::super::desk::context(store, &source.session_id)?;
    if !selections.items.is_empty()
        && super::super::desk::context(store, &session.id)?.revision == 0
    {
        super::super::desk::save_context(store, &session.id, 0, selections.items)?;
    }
    binding(store, &session.id)
}

pub(crate) fn owns_occurrence(store: &Store, run: &str, session: &str) -> WorkbenchResult<bool> {
    store.connection()?.query_row(
        "SELECT EXISTS(SELECT 1 FROM change_log WHERE operation_id=?1 AND entity_type='session' AND entity_id=?2)",
        rusqlite::params![format!("task-occurrence-{run}"),session], |r|r.get(0),
    ).map_err(error)
}

/// An occurrence's conversation leaves the active lists once its run is cleared
/// from history, unless the researcher went on to use it. Archiving is reversible.
pub fn archive_occurrence(store: &Store, session: &str) -> WorkbenchResult<()> {
    let snapshot = store.session_snapshot(session)?.session;
    let continued: bool = store.connection()?.query_row("SELECT EXISTS(SELECT 1 FROM turns t JOIN session_bindings b ON b.id=t.binding_id WHERE b.session_id=?1 AND COALESCE(t.client_submission_id,'') NOT LIKE 'task-%')",[session],|r|r.get(0)).map_err(error)?;
    if snapshot.archived_at.is_some() || continued {
        return Ok(());
    }
    conversation_copy::give_back_unchanged(store, session);
    let snapshot = store.session_snapshot(session)?.session;
    store.update_session(super::super::store::UpdateSessionRequest {
        archived: Some(true),
        ..super::super::store::UpdateSessionRequest::at(
            session,
            snapshot.revision,
            format!("task-occurrence-archive-{session}"),
        )
    })?;
    Ok(())
}
