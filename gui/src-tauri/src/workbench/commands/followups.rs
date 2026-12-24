//! The one command behind a conversation's message queue. `workbench::followups`
//! owns the queue; this adds what needs the app: sending, steering and the
//! announcements the message box and Activity listen for.
use crate::workbench::{
    desk::{self, err},
    followups, runtime as host,
    store::WorkbenchResult,
};
use serde::Deserialize;
use serde_json::Value;

#[derive(Debug, Deserialize)]
#[serde(
    tag = "action",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum QueueAction {
    List {
        #[serde(default)]
        history_offset: u32,
    },
    ReviewContext {
        id: String,
        revision: i64,
    },
    RefreshContext {
        id: String,
        revision: i64,
        fingerprint: String,
    },
    Enqueue {
        text: String,
        model: Option<String>,
        effort: Option<String>,
        operation_id: String,
        /// Send it by itself when the response running now completes.
        #[serde(default)]
        when_done: bool,
    },
    Control {
        id: String,
        revision: i64,
        control: String,
    },
    Run {
        id: String,
        fingerprint: String,
    },
    /// Adds a queued message to the response already running.
    Steer {
        id: String,
        fingerprint: String,
    },
    Reconcile {
        id: String,
    },
    Branch {
        title: String,
        items: Vec<desk::ContextItem>,
        operation_id: String,
    },
}
#[tauri::command]
pub async fn workbench_followups(
    app: tauri::AppHandle,
    session_id: String,
    action: QueueAction,
) -> WorkbenchResult<Value> {
    if let QueueAction::Run { id, fingerprint } = action {
        host::queued::dispatch(Some(app), &session_id, &id, &fingerprint).await?;
        // What a stopped response held follows the message chosen now.
        host::queued::resume(&session_id);
        return host::run_store(move |s| followups::list(&s, &session_id)).await;
    }
    if let QueueAction::Steer { id, fingerprint } = action {
        let (session, key) = (session_id.clone(), id.clone());
        let (text, message) =
            host::run_store(move |s| followups::prepare_steer(&s, &session, &key, &fingerprint))
                .await?;
        return match host::steer_turn(&app, &session_id, &text, &message).await {
            Ok(turn) => {
                host::queued::forget(&session_id, &id);
                host::run_store(move |s| followups::finish_steer(&s, &session_id, &id, &turn)).await
            }
            Err(error) => {
                let transport = host::queued::unsent(&session_id, &id, error).await?;
                host::run_store(move |s| {
                    followups::reconcile(&s, &session_id, &id, Some(transport))
                })
                .await
            }
        };
    }
    if let QueueAction::Enqueue {
        text,
        model,
        effort,
        operation_id,
        when_done,
    } = action
    {
        let (session, handle) = (session_id.clone(), app.clone());
        let rows = host::run_store(move |s| {
            let rows = followups::enqueue(&s, &session, &text, model, effort, &operation_id)?;
            if !when_done {
                return Ok(rows);
            }
            let id = followups::row_id(&session, &operation_id);
            host::queued::send_when_done(Some(handle), &session, &id);
            followups::list(&s, &session)
        })
        .await?;
        // The response it waits for may have ended while it was saved.
        host::queued::settle(&session_id);
        if !when_done {
            host::queued::announce(Some(&app), &session_id);
        }
        return Ok(rows);
    }
    let removed = match &action {
        QueueAction::Control { id, control, .. } if control == "cancel" => Some(id.clone()),
        _ => None,
    };
    let reading = matches!(
        action,
        QueueAction::List { .. } | QueueAction::ReviewContext { .. }
    );
    let session = session_id.clone();
    let result = host::run_store(move |s| match action {
        QueueAction::List { history_offset } => {
            followups::list_history(&s, &session_id, history_offset)
        }
        QueueAction::ReviewContext { id, revision } => {
            serde_json::to_value(followups::review_context(&s, &session_id, &id, revision)?)
                .map_err(err)
        }
        QueueAction::RefreshContext {
            id,
            revision,
            fingerprint,
        } => followups::refresh_context(&s, &session_id, &id, revision, &fingerprint),
        QueueAction::Control {
            id,
            revision,
            control,
        } => followups::control(&s, &session_id, &id, revision, &control),
        QueueAction::Reconcile { id } => followups::reconcile(&s, &session_id, &id, None),
        QueueAction::Branch {
            title,
            items,
            operation_id,
        } => followups::branch(&s, &session_id, &title, items, &operation_id),
        QueueAction::Run { .. } | QueueAction::Steer { .. } | QueueAction::Enqueue { .. } => {
            unreachable!()
        }
    })
    .await;
    if result.is_ok() && !reading {
        if let Some(id) = removed {
            host::queued::forget(&session, &id);
        }
        // The message box and the Activity panel list the same queue.
        host::queued::announce(Some(&app), &session);
    }
    result
}
