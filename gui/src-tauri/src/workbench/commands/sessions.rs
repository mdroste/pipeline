//! Conversation records, draft acknowledgements, and lifecycle edits.

use super::run_store;
use crate::workbench::{
    chat_approval,
    conversation_tools::file_changes,
    research,
    runtime::{hold_turns, turns, TurnHold, TurnScope},
    store::{
        ConversationSnapshot, CreateSessionRequest, DeleteSessionRequest, MoveSessionRequest,
        Mutation, SessionCursor, SessionList, SessionSnapshot, TranscriptCursor, TranscriptPage,
        UpdateSessionRequest, WorkbenchError, WorkbenchResult, WorkbenchSession,
    },
};
use serde_json::{json, Value};

/// Moving or deleting a conversation, or changing what it reads, waits only for
/// that conversation's own response, so nothing here can race its turn. No
/// turn starts in it until the hold is dropped.
pub(super) fn conversation_turn_hold(session_id: &str) -> WorkbenchResult<TurnHold> {
    if let Some(hold) = hold_turns(TurnScope::Conversation(session_id.to_owned())) {
        return Ok(hold);
    }
    let starting = turns().get(session_id).map(|state| state.setup_in_progress);
    Err(WorkbenchError::conflict(match starting {
        Some(true) => "A response is starting in this conversation. Wait for it to finish or stop it, then try again.",
        Some(false) => "A response is still running. Wait for it to finish or stop it, then try again.",
        None => "Another change is still in progress. Try again in a moment.",
    }))
}

#[tauri::command]
pub async fn workbench_create_session(
    request: CreateSessionRequest,
) -> WorkbenchResult<Mutation<WorkbenchSession>> {
    run_store(move |store| {
        let overrides = default_session_overrides(&crate::settings::load_persisted())?;
        store.create_session_with_overrides(request, overrides.as_ref())
    })
    .await
}

/// New conversations copy the chosen default, so changing it later never moves
/// a conversation that has already started. With no choice made they keep the
/// ChatGPT fallback that conversations without a saved runtime use.
pub(super) fn default_session_overrides(
    settings: &crate::settings::Settings,
) -> WorkbenchResult<Option<Value>> {
    if !settings.default_model_chosen {
        return Ok(None);
    }
    let connection =
        crate::connections::ConnectionId::for_review(&settings.preferred_provider, settings)
            .map_err(WorkbenchError::invalid)?;
    let mut overrides = json!({ "runtime": connection });
    // The conversation picker offers thinking levels only for a chosen model.
    if !settings.default_model.is_empty() {
        overrides["model"] = settings.default_model.as_str().into();
        if !settings.default_effort.is_empty() {
            overrides["effort"] = settings.default_effort.as_str().into();
        }
    }
    Ok(Some(overrides))
}

#[tauri::command]
pub async fn workbench_update_session(
    request: UpdateSessionRequest,
) -> WorkbenchResult<Mutation<WorkbenchSession>> {
    let access = request.overrides.is_some() || request.preset_id.is_some();
    let updated = run_store(move |store| store.update_session(request)).await?;
    if access {
        file_changes::access_saved();
    }
    Ok(updated)
}

#[tauri::command]
pub async fn workbench_clear_chat_approvals(session_id: String) -> WorkbenchResult<()> {
    run_store(move |store| chat_approval::clear(&store, &session_id)).await
}

#[tauri::command]
pub async fn workbench_move_session(
    request: MoveSessionRequest,
) -> WorkbenchResult<Mutation<WorkbenchSession>> {
    let _hold = conversation_turn_hold(&request.session_id)?;
    if research::artifact_runs::session_active(&request.session_id) {
        return Err(WorkbenchError::conflict(
            "Stop or finish this conversation's local script before moving it.",
        ));
    }
    run_store(move |store| store.move_session(request)).await
}

#[tauri::command]
pub async fn workbench_delete_session(request: DeleteSessionRequest) -> WorkbenchResult<i64> {
    let _hold = conversation_turn_hold(&request.session_id)?;
    if research::artifact_runs::session_active(&request.session_id) {
        return Err(WorkbenchError::conflict(
            "Stop or finish this conversation's local script before deleting it.",
        ));
    }
    run_store(move |store| store.delete_session(request)).await
}

#[tauri::command]
pub async fn workbench_list_sessions(
    workspace_id: Option<String>,
    include_archived: bool,
    cursor: Option<SessionCursor>,
    summary: Option<bool>,
) -> WorkbenchResult<SessionList> {
    run_store(move |store| {
        store.session_page(
            workspace_id.as_deref(),
            include_archived,
            cursor.as_ref(),
            summary.unwrap_or(false),
        )
    })
    .await
}

#[tauri::command]
pub async fn workbench_session_snapshot(session_id: String) -> WorkbenchResult<SessionSnapshot> {
    run_store(move |store| store.session_snapshot(&session_id)).await
}

#[tauri::command]
pub async fn workbench_conversation_snapshot(
    session_id: String,
) -> WorkbenchResult<ConversationSnapshot> {
    run_store(move |store| store.conversation_snapshot(&session_id)).await
}

#[tauri::command]
pub async fn workbench_transcript_page(
    session_id: String,
    before: Option<TranscriptCursor>,
    messages: Option<bool>,
    target: Option<String>,
    after: Option<TranscriptCursor>,
) -> WorkbenchResult<TranscriptPage> {
    run_store(move |store| {
        if messages.unwrap_or(false) {
            store.message_window(
                &session_id,
                target.as_deref(),
                before.as_ref(),
                after.as_ref(),
            )
        } else {
            store.transcript_page(&session_id, before.as_ref())
        }
    })
    .await
}

#[tauri::command]
pub async fn workbench_conversation_index(
    archived: bool,
    unfiled: bool,
    query: String,
    palette: bool,
    cursor: Option<crate::workbench::store::IndexCursor>,
    workspace_id: Option<String>,
    limit: Option<usize>,
) -> WorkbenchResult<Value> {
    run_store(move |store| {
        store.scoped_conversation_index(crate::workbench::store::IndexQuery {
            archived,
            unfiled,
            query: &query,
            palette,
            cursor: cursor.as_ref(),
            workspace_id: workspace_id.as_deref(),
            limit,
        })
    })
    .await
}

#[cfg(test)]
mod tests;
