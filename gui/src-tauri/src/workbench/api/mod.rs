//! Conversations answered by an API or local model. The formats themselves are
//! in `agent_runtime/api/`. `runtime/local_turns.rs`
//! owns a turn's saved submission, Stop, ending and recovery.
//! Device credentials are resolved once per turn. Review run settings and its
//! supervised calls never enter this runtime. Submissions are saved before HTTP;
//! interrupted or ambiguous requests are never automatically replayed.
mod approval;
mod condense;
pub(crate) mod config;
mod drive;
mod fit;
mod guidance;
mod inbox;
mod mentions;
mod result_budget;
#[cfg(test)]
use crate::agent_runtime::api::streaming;
#[cfg(test)]
mod concurrency_tests;
#[cfg(test)]
mod format_tests;
#[cfg(test)]
mod loop_tests;
#[cfg(test)]
mod ollama_tests;
#[cfg(test)]
mod streaming_tests;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod tool_budget_tests;
use super::capabilities::ApprovalMode;
use super::runtime::local_turns::{
    acknowledge, identity, Added, LocalRuntime, LocalTurn, LocalTurnStart, LocalTurns,
};
use super::runtime::{RuntimeCommandError, SendTurnResult};
use super::runtime_kind::{chosen_approval_mode, RuntimeKind, API_NAMESPACE, API_THREAD};
use super::store::{Store, WorkbenchError, WorkbenchResult};
use super::turn_loop::TurnEvents;
use crate::agent_runtime::api::wire;
use crate::agent_runtime::events::NormalizedEvent;
pub(crate) use crate::connections::{ApiConnection as Connection, ApiProvider as Provider};
use crate::workbench::store::run_store;
pub(crate) use drive::{side_call, title};
use serde_json::{json, Value};
use std::sync::{Arc, Mutex};

/// Tool results of earlier answers that a turn may carry.
const RESULTS_BYTES: usize = 32 * 1024;

static TURNS: LocalTurns<inbox::Inbox> = LocalTurns::new(
    LocalRuntime {
        kind: RuntimeKind::Api,
        namespace: API_NAMESPACE,
        prefix: API_THREAD,
        instructions: "API connection and Pipeline conversation profile",
        failed: "The API could not complete this turn",
        inactive: "This API turn is no longer active",
        abandoned: "The API connection ended; this turn was not replayed.",
    },
    1 << 42,
);

pub(crate) fn next_epoch() -> u64 {
    TURNS.next_epoch()
}

pub(crate) fn error(message: impl Into<String>) -> RuntimeCommandError {
    WorkbenchError::invalid(message).into()
}

/// A turn with what only Pipeline's own model loop needs.
#[derive(Clone)]
pub(super) struct Turn {
    pub local: LocalTurn,
    /// The conversation it belongs to, whichever thread it is on.
    pub conversation: String,
    /// The folder of a turn that runs commands without asking because the
    /// conversation is set so, which the researcher may change meanwhile.
    pub unasked: Option<String>,
    pub usage: Arc<Mutex<Vec<Value>>>,
    /// Messages sent while this turn runs.
    pub inbox: inbox::Inbox,
}

impl std::ops::Deref for Turn {
    type Target = LocalTurn;
    fn deref(&self) -> &LocalTurn {
        &self.local
    }
}

impl Turn {
    /// `cut_off` says the turn had to answer here because it reached a limit.
    fn reply_event(&self, round: usize, reply: &wire::Reply, cut_off: bool) -> NormalizedEvent {
        self.item_event(
            &format!("assistant-{round}"),
            "agentMessage",
            &reply.text,
            Some(if reply.truncated || cut_off {
                "incomplete"
            } else if reply.calls.is_empty() {
                "final_answer"
            } else {
                "commentary"
            }),
        )
    }
}

pub(crate) async fn submit(
    app: tauri::AppHandle,
    start: LocalTurnStart,
    asks_first: bool,
    provider: Provider,
) -> Result<SendTurnResult, RuntimeCommandError> {
    let LocalTurnStart {
        request,
        binding,
        prepared,
        automated,
        control,
    } = start;
    if request.text.trim().is_empty()
        || request.text.len() > 1_000_000
        || request.text.contains('\0')
    {
        return Err(error("Messages must contain text and fit within 1 MB"));
    }
    let session = request.session_id.clone();
    let text = request.text.clone();
    let second = request.second.clone();
    // A conversation that can only read has nothing to ask about.
    let edits = prepared.effective.mode == "edit";
    let (history, results, asks, unasked) = run_store(move |store| {
        let root = if edits && (asks_first || !automated) {
            Some(store.runtime_root(&session)?.to_string_lossy().into_owned())
        } else {
            None
        };
        let saved = store.session_snapshot(&session)?.session.overrides;
        // One that is set to ask and still doesn't is kept from asking.
        let free = chosen_approval_mode(&saved)? != ApprovalMode::Ask;
        let (asks, unasked) = if asks_first {
            (root, None)
        } else {
            (None, root.filter(|_| free))
        };
        Ok((
            super::history::long_turn_context(&store, &session, second.as_ref())?,
            // Room for this is decided once the model's window is known.
            super::history::recent_results(&store, &session, RESULTS_BYTES, second.as_ref())?,
            asks,
            unasked,
        ))
    })
    .await?;
    let connection = control
        .preflight(async {
            config::load(
                provider,
                request.model.as_deref(),
                request.effort.as_deref(),
            )
            .await
            .map_err(error)
        })
        .await?;
    let results = if results.len() * 4 > condense::room(&connection) {
        "" // They would crowd out the conversation itself.
    } else {
        &results
    };
    let prompt = format!("{history}{results}\n\nCurrent user message:\n{text}");
    let client = wire::client_for(&connection).map_err(error)?;
    let tool_specs = super::shell::shown(
        guidance::tools(&connection, &prepared.effective.dynamic_tools),
        prepared.effective.command_network,
    );
    let instructions = guidance::instructions(
        &connection,
        prepared.effective.preset.base_instructions.as_deref(),
        &prepared.effective.developer_instructions,
    );
    let turn = TURNS.name(
        binding,
        &prepared,
        provider.runtime(),
        Some(connection.model.clone()),
        asks,
    )?;
    let inbox = inbox::Inbox::default();
    let started = TURNS
        .start(&app, &request, prepared, turn, inbox.clone())
        .await?;
    let sent = started.turn.clone();
    let turn = Turn {
        local: started.turn,
        conversation: request.session_id.clone(),
        unasked,
        usage: Arc::default(),
        inbox,
    };
    let meter = crate::usage_allowance::current();
    tokio::spawn(async move {
        let _lease = started.lease;
        let result = control
            .run(crate::usage_allowance::CURRENT.scope(
                meter,
                drive::run(
                    &client,
                    &connection,
                    &app,
                    &turn,
                    &instructions,
                    &prompt,
                    &tool_specs,
                    drive::turn_clock(),
                    started.cancel,
                ),
            ))
            .await;
        let usage = turn.usage.lock().unwrap_or_else(|e| e.into_inner()).clone();
        let completed = TURNS
            .end(&app, &turn, result, Some(json!({"apiCalls":usage})))
            .await;
        if completed && !automated {
            super::runtime::spawn_title_generation(
                app,
                super::runtime::TitleRuntime::Api {
                    epoch: turn.epoch,
                    connection: Box::new(connection),
                },
                turn.thread.clone(),
                turn.id.clone(),
            );
        }
    });
    Ok(acknowledge(request, sent, automated).await)
}

/// Adds a message to a running reply, or says why it can't take one. The model
/// reads it before its next request.
pub(crate) fn add_message(thread: &str, turn: &str, text: &str) -> Result<Added, String> {
    let (turn, inbox) = TURNS.find(thread, turn)?;
    let suffix = format!("added-{}", identity().map_err(|e| e.message)?);
    inbox.add(text)?;
    Ok(Added {
        turn,
        suffix,
        text: text.to_owned(),
    })
}

pub(crate) fn interrupt(thread: &str, turn: &str) -> Result<(), super::error::RequestError> {
    TURNS.interrupt(thread, turn)
}

pub(crate) async fn shutdown() {
    TURNS.shutdown().await
}

pub(crate) fn reconcile(store: &Store, session: &str) -> WorkbenchResult<bool> {
    TURNS.reconcile(store, session)
}
