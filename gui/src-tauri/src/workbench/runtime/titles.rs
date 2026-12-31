//! Asks the conversation's own provider for a title and saves it. The prompt
//! and the rules for a usable title are in `workbench/titles.rs`.

use super::{ensure_event_bridge, RuntimeCommandError};
use crate::workbench::runtime_kind::{
    chosen_connection, claude_sign_in, API_NAMESPACE, CLAUDE_NAMESPACE,
};
use crate::workbench::store::run_store;
use crate::workbench::{
    api, claude, codex, live_events,
    store::{self, UpdateSessionRequest, WorkbenchResult},
    tasks,
    titles::{self, TitlePreferences},
};
use serde_json::json;
use std::sync::Arc;

pub(crate) async fn get_title_preferences() -> WorkbenchResult<TitlePreferences> {
    run_store(|store| titles::load_preferences(&store)).await
}

pub(crate) async fn save_title_preferences(
    preferences: TitlePreferences,
) -> WorkbenchResult<TitlePreferences> {
    run_store(move |store| titles::save_preferences(&store, preferences)).await
}

/// Explicitly (re)generates a conversation's title, replacing any current one.
pub(crate) async fn request_session_title(
    app: tauri::AppHandle,
    session_id: String,
) -> Result<String, RuntimeCommandError> {
    let selected_session = session_id.clone();
    let overrides =
        run_store(move |store| Ok(store.session_snapshot(&selected_session)?.session.overrides))
            .await?;
    let connection = chosen_connection(&overrides)?;
    let runtime = if let Some(provider) = connection.api() {
        TitleRuntime::Api {
            epoch: api::next_epoch(),
            connection: Box::new(
                api::config::load(provider, overrides["model"].as_str(), None)
                    .await
                    .map_err(api::error)?,
            ),
        }
    } else if let Some(auth_mode) = claude_sign_in(connection) {
        TitleRuntime::Claude {
            epoch: claude::fresh_epoch(),
            auth_mode,
        }
    } else {
        let supervisor = codex::supervisor_manager().connect().await?;
        ensure_event_bridge(app.clone(), supervisor.clone());
        TitleRuntime::Codex(supervisor)
    };
    generate_session_title(&app, &runtime, session_id, true)
        .await?
        .ok_or_else(|| RuntimeCommandError {
            code: "title_unavailable".to_string(),
            message: "The conversation needs one completed exchange before it can be titled"
                .to_string(),
            retryable: true,
            recovery: None,
        })
}

const TITLE_CALL_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(60);
const TITLE_PROJECTION_ATTEMPTS: usize = 10;

/// The provider that writes a conversation's title: the one it talks to.
pub(crate) enum TitleRuntime {
    Codex(Arc<codex::AppServerSupervisor>),
    Claude {
        epoch: u64,
        auth_mode: crate::agent_runtime::claude::AuthMode,
    },
    Api {
        epoch: u64,
        connection: Box<api::Connection>,
    },
}

impl TitleRuntime {
    fn namespace(&self) -> String {
        match self {
            Self::Codex(supervisor) => supervisor.runtime_namespace(),
            Self::Claude { .. } => CLAUDE_NAMESPACE.to_string(),
            Self::Api { .. } => API_NAMESPACE.to_string(),
        }
    }

    fn epoch(&self) -> u64 {
        match self {
            Self::Codex(supervisor) => supervisor.status().epoch,
            Self::Claude { epoch, .. } | Self::Api { epoch, .. } => *epoch,
        }
    }
}

/// The first exchange of a conversation whose newest page doesn't hold all of
/// it, as when the first answer took hundreds of steps.
fn earlier_exchange(
    store: &store::Store,
    session_id: &str,
) -> WorkbenchResult<Option<(String, String)>> {
    let mut answer = None;
    let mut exchange: Option<(String, String)> = None;
    store.visit_messages_newest_first(session_id, None, |kind, payload| {
        let payload = serde_json::from_str(payload).unwrap_or_default();
        let Some(text) = titles::message_text(&payload) else {
            return true;
        };
        if kind.to_ascii_lowercase().contains("user") {
            // The oldest answer that follows this message.
            let answer = answer.take().or(exchange.take().map(|(_, answer)| answer));
            exchange = answer.map(|answer| (text, answer));
        } else {
            answer = Some(text);
        }
        true
    })?;
    Ok(exchange.map(|(user, answer)| titles::excerpts(&user, &answer)))
}

/// One title side call. Returns `Ok(None)` when nothing should change: titles
/// are disabled, the user already named the conversation, or no completed
/// exchange exists yet. `force` skips the first two checks.
async fn generate_session_title(
    app: &tauri::AppHandle,
    runtime: &TitleRuntime,
    session_id: String,
    force: bool,
) -> Result<Option<String>, RuntimeCommandError> {
    let preferences = run_store(|store| titles::load_preferences(&store)).await?;
    if !force && !preferences.enabled {
        return Ok(None);
    }
    if !force {
        let lookup = session_id.clone();
        let session = run_store(move |store| store.session_snapshot(&lookup)).await?;
        if !titles::is_default_title(&session.session.title) {
            return Ok(None);
        }
    }
    let mut exchange = None;
    for attempt in 0..TITLE_PROJECTION_ATTEMPTS {
        let lookup = session_id.clone();
        let (title, found) = run_store(move |store| {
            let snapshot = store.conversation_snapshot(&lookup)?;
            let found = match titles::first_exchange(&snapshot) {
                None => earlier_exchange(&store, &lookup)?,
                found => found,
            };
            Ok((snapshot.session.title, found))
        })
        .await?;
        if !force && !titles::is_default_title(&title) {
            return Ok(None);
        }
        exchange = found;
        if exchange.is_some() {
            break;
        }
        // The final assistant item is projected by a separate task; give it a
        // moment to land before deciding the exchange is incomplete.
        if attempt + 1 < TITLE_PROJECTION_ATTEMPTS {
            tokio::time::sleep(std::time::Duration::from_millis(300)).await;
        }
    }
    let Some((user, assistant)) = exchange else {
        return Ok(None);
    };
    let raw = match runtime {
        TitleRuntime::Api { connection, .. } => {
            api::title(connection, &titles::title_prompt(&user, &assistant))
                .await
                .map_err(api::error)?
        }
        TitleRuntime::Codex(supervisor) => {
            codex_title(supervisor, &preferences, &user, &assistant).await?
        }
        // Title preferences name ChatGPT models; Claude uses its cheapest offered model.
        TitleRuntime::Claude { auth_mode, .. } => claude::title::generate(
            *auth_mode,
            titles::title_prompt(&user, &assistant),
            TITLE_CALL_TIMEOUT,
        )
        .await
        .map_err(|message| RuntimeCommandError {
            code: "title_failed".to_string(),
            message,
            retryable: true,
            recovery: None,
        })?,
    };
    let Some(title) = titles::sanitize_title(&raw) else {
        return Err(RuntimeCommandError {
            code: "title_unusable".to_string(),
            message: "The model did not return a usable title".to_string(),
            retryable: true,
            recovery: None,
        });
    };
    let stored_title = title.clone();
    let apply_session = session_id.clone();
    let applied = run_store(move |store| {
        super::session_state::update_with_retry(&store, &apply_session, |session| {
            if !force && !titles::is_default_title(&session.title) {
                return Ok(None);
            }
            Ok(Some(UpdateSessionRequest {
                title: Some(stored_title.clone()),
                ..UpdateSessionRequest::at(
                    &apply_session,
                    session.revision,
                    format!("auto-title-{}", store::operation_suffix()?),
                )
            }))
        })
    })
    .await?;
    if !applied {
        return Ok(None);
    }
    let _ = live_events::send(
        app,
        &json!({
            "kind": "sessionTitleUpdated",
            "epoch": runtime.epoch(),
            "sessionId": session_id,
            "title": title
        }),
    );
    Ok(Some(title))
}

/// The ChatGPT title side call: an ephemeral read-only App Server thread.
async fn codex_title(
    supervisor: &Arc<codex::AppServerSupervisor>,
    preferences: &TitlePreferences,
    user: &str,
    assistant: &str,
) -> Result<String, RuntimeCommandError> {
    let catalog = supervisor.model_catalog().await?;
    let (model, effort) = match titles::choose_model(&catalog.models, preferences) {
        Some((model, effort)) => (Some(model), effort),
        None => (None, None),
    };
    let scratch = crate::private_temp::scratch("pipeline-workbench-title-").map_err(|error| {
        RuntimeCommandError {
            code: "storage_error".to_string(),
            message: format!("Could not create a scratch directory for the title call: {error}"),
            retryable: true,
            recovery: None,
        }
    })?;
    let raw = supervisor
        .run_side_turn(codex::SideTurnRequest {
            cwd: scratch.path().to_string_lossy().into_owned(),
            permissions: "workbench-inspect".to_string(),
            developer_instructions: titles::TITLE_INSTRUCTIONS.to_string(),
            text: titles::title_prompt(user, assistant),
            model,
            effort,
            timeout: TITLE_CALL_TIMEOUT,
        })
        .await?;
    drop(scratch);
    Ok(raw)
}

/// Background title generation after a conversation turn completes.
pub(crate) fn spawn_title_generation(
    app: tauri::AppHandle,
    runtime: TitleRuntime,
    thread_id: String,
    turn_id: String,
) {
    tokio::spawn(async move {
        let task_thread = thread_id.clone();
        if run_store(move |s| tasks::is_task_turn(&s, &task_thread, &turn_id))
            .await
            .unwrap_or(true)
        {
            return;
        }
        let namespace = runtime.namespace();
        let lookup_thread = thread_id.clone();
        let session = run_store(move |store| store.session_for_thread(&namespace, &lookup_thread))
            .await
            .ok()
            .flatten();
        let Some(session_id) = session else {
            return;
        };
        if let Err(error) = generate_session_title(&app, &runtime, session_id.clone(), false).await
        {
            let _ = live_events::send(
                &app,
                &json!({
                    "kind": "sessionTitleFailed",
                    "epoch": runtime.epoch(),
                    "sessionId": session_id,
                    "error": error.message
                }),
            );
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agent_runtime::events::NormalizedEvent;

    #[test]
    fn a_first_answer_with_hundreds_of_steps_still_gives_a_title() {
        let root = tempfile::tempdir().unwrap();
        let store = store::Store::open_at(root.path()).unwrap();
        let session = store
            .create_session(store::CreateSessionRequest {
                workspace_id: None,
                title: titles::DEFAULT_TITLE.into(),
                operation_id: "title-session".into(),
            })
            .unwrap()
            .record
            .id;
        let binding = store
            .bind_session(&session, "codex-epoch-1", "thread")
            .unwrap();
        let save = |id: String, kind: &str, text: &str| {
            let event = NormalizedEvent::ItemCompleted {
                epoch: 1,
                thread_id: "thread".into(),
                turn_id: "turn".into(),
                item_id: id.clone(),
                item_kind: kind.into(),
                item: json!({"id":id,"type":kind,"text":text}),
            };
            store.project_event(&binding.id, &event).unwrap();
        };
        save("question".into(), "userMessage", "Which table is wrong?");
        assert_eq!(earlier_exchange(&store, &session).unwrap(), None);
        for step in 0..250 {
            save(format!("step-{step}"), "commandExecution", "ls");
        }
        save("answer".into(), "agentMessage", "Table 2 is wrong.");
        let snapshot = store.conversation_snapshot(&session).unwrap();
        assert_eq!(titles::first_exchange(&snapshot), None);
        let first = ("Which table is wrong?".into(), "Table 2 is wrong.".into());
        assert_eq!(
            earlier_exchange(&store, &session).unwrap(),
            Some(first.clone())
        );
        // The first exchange, not the latest.
        save("next".into(), "userMessage", "And Table 3?");
        save("reply".into(), "agentMessage", "It is right.");
        assert_eq!(earlier_exchange(&store, &session).unwrap(), Some(first));
    }
}
