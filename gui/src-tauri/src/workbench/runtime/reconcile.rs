//! Bringing a conversation's saved turns up to date with how they really ended,
//! whichever model ran them. A turn nothing owns any more is closed as
//! interrupted; it is never sent again.
use super::codex::{ensure_event_bridge, reconcile_codex_thread};
use super::{turn_has_live_owner, turn_in_setup, turns, RuntimeCommandError};
use crate::workbench::runtime_kind::{chosen_connection, RuntimeKind};
use crate::workbench::store::{run_store, WorkbenchResult};
use serde_json::json;

/// API and Claude turns are owned in process and need no connection to settle.
/// False leaves the conversation to Codex.
pub(crate) async fn reconcile_local_session(session_id: String) -> WorkbenchResult<bool> {
    run_store(move |store| {
        let snapshot = store.session_snapshot(&session_id)?;
        let chosen = RuntimeKind::of(chosen_connection(&snapshot.session.overrides)?);
        let bound = store
            .active_binding(&session_id)?
            .and_then(|binding| RuntimeKind::of_namespace(&binding.runtime_namespace));
        match bound {
            Some(RuntimeKind::Api) => crate::workbench::api::reconcile(&store, &session_id),
            Some(RuntimeKind::Claude) => crate::workbench::claude::reconcile(&store, &session_id),
            Some(RuntimeKind::Codex) | None => Ok(chosen != RuntimeKind::Codex),
        }
    })
    .await
}

/// Opening a saved conversation needs recovery only for a live server or
/// pending work. Explicit retries, disconnects and Automations always use
/// full reconciliation. Check live owners after the persisted state.
pub(crate) async fn reconcile_on_open(
    app: tauri::AppHandle,
    session_id: String,
) -> Result<bool, RuntimeCommandError> {
    let id = session_id.clone();
    let unfinished = run_store(move |store| {
        Ok(store.has_unfinished_turn(&id)? || crate::workbench::codex::turns_owed(&store, &id)?)
    })
    .await?;
    let owned = turns().get(&session_id).is_some();
    if !unfinished
        && !owned
        && crate::workbench::codex::supervisor_manager()
            .existing_for(&session_id)
            .is_none()
    {
        return Ok(false);
    }
    reconcile_session(app, session_id).await
}

/// True when the conversation's state may have changed, so it is worth
/// reloading. Closing an abandoned turn needs no matching harness or selected
/// connection: how a turn ended doesn't depend on either.
pub(crate) async fn reconcile_session(
    app: tauri::AppHandle,
    session_id: String,
) -> Result<bool, RuntimeCommandError> {
    let reconciled = if reconcile_local_session(session_id.clone()).await? {
        Ok(true)
    } else {
        reconcile_codex_thread(&app, &session_id).await
    };
    // Reconciliation has re-projected each native turn onto the current
    // binding by now, so what still lies open on a retired one is an orphan.
    let retired = reconciled.is_ok() && close_retired_turns(session_id.clone()).await?;
    if settle_abandoned_turns(&app, session_id).await? || retired {
        return Ok(true);
    }
    reconciled
}

/// Marks interrupted the open turns left on this conversation's retired Codex
/// bindings. A new App Server connection binds the thread afresh and leaves
/// the old binding's open turns behind, and nothing else ever closes them.
async fn close_retired_turns(session_id: String) -> Result<bool, RuntimeCommandError> {
    Ok(run_store(move |store| {
        let mut closed = false;
        for (binding, namespace, thread) in store.retired_bindings_with_open_turns(&session_id)? {
            if RuntimeKind::in_process(&namespace) {
                continue;
            }
            closed |= close_unowned_turns(&store, &session_id, &binding, &thread)?;
        }
        Ok(closed)
    })
    .await?)
}

fn project_interrupted(
    store: &crate::workbench::store::Store,
    binding: &str,
    thread: &str,
    turn: String,
) -> WorkbenchResult<()> {
    let event = crate::agent_runtime::events::NormalizedEvent::TurnCompleted {
        epoch: crate::workbench::api::next_epoch(),
        thread_id: thread.to_string(),
        turn: json!({
            "id": turn,
            "status": "interrupted",
            "error": {"message": "The connection ended; this turn was not replayed."}
        }),
        turn_id: turn,
        status: "interrupted".into(),
    };
    store.project_event(binding, &event)?;
    Ok(())
}

/// Closes open turns on the conversation's Codex binding that nothing owns, as
/// a quit or crash leaves them. Each ends as Codex recorded it where the thread
/// can still be read.
async fn settle_abandoned_turns(
    app: &tauri::AppHandle,
    session_id: String,
) -> Result<bool, RuntimeCommandError> {
    let abandoned = run_store(move |store| {
        let Some(binding) = store
            .active_binding(&session_id)?
            .filter(|binding| !RuntimeKind::in_process(&binding.runtime_namespace))
        else {
            return Ok(None);
        };
        let open = store.open_provider_turns(&binding.id)?;
        let thread = binding.provider_thread_id.as_str();
        Ok(open
            .iter()
            .any(|turn| turn_is_abandoned(&session_id, thread, turn))
            .then_some(binding))
    })
    .await?;
    let Some(binding) = abandoned else {
        return Ok(false);
    };
    let native = match crate::workbench::codex::supervisor_manager()
        .connect_for(&binding.session_id)
        .await
    {
        Ok(supervisor) => Some(supervisor),
        // Another instance can still be receiving this turn's answer.
        Err(error) if error.message == crate::agent_runtime::codex::chatgpt::ACCOUNT_IN_USE => {
            return Ok(false);
        }
        Err(_) => None,
    };
    if let Some(supervisor) = &native {
        ensure_event_bridge(app.clone(), supervisor.clone());
    }
    close_abandoned_turns(native.as_deref(), binding).await?;
    Ok(true)
}

/// Read after the turn list: a turn recorded during setup has its owner by now.
/// Only this conversation's own setup counts.
fn turn_is_abandoned(session_id: &str, thread: &str, turn: &str) -> bool {
    !turn_in_setup(session_id) && !turn_has_live_owner(thread, turn)
}

/// A missing process-local owner is not enough to infer a crash. Hold the
/// same lock as submission while checking and closing the remaining rows.
pub(crate) fn close_unowned_turns(
    store: &crate::workbench::store::Store,
    session: &str,
    binding: &str,
    thread: &str,
) -> WorkbenchResult<bool> {
    let Some(_lease) = crate::workbench::runtime::lease::session_lease(store, session)? else {
        return Ok(false);
    };
    let mut closed = false;
    for turn in store.open_provider_turns(binding)? {
        if turn_is_abandoned(session, thread, &turn) {
            project_interrupted(store, binding, thread, turn)?;
            closed = true;
        }
    }
    Ok(closed)
}

/// Projects Codex's own ending for each open turn it still knows, then marks
/// the rest interrupted. Without a live owner, none of them is still running.
pub(crate) async fn close_abandoned_turns(
    native: Option<&crate::workbench::codex::AppServerSupervisor>,
    binding: crate::workbench::store::SessionBinding,
) -> WorkbenchResult<()> {
    let thread = binding.provider_thread_id;
    if let Some(supervisor) = native {
        // An error means the thread is unavailable, which the next step covers.
        let _ = supervisor.reconcile_thread(&binding.id, &thread).await;
    }
    let session = binding.session_id;
    let binding = binding.id;
    run_store(move |store| close_unowned_turns(&store, &session, &binding, &thread).map(|_| ()))
        .await
}

#[cfg(test)]
mod tests;
