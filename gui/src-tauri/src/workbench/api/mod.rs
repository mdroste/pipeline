//! Conversation-owned API lifecycle, persistence, cancellation and recovery.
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
use crate::agent_runtime::api::wire;
pub(crate) use crate::connections::{ApiConnection as Connection, ApiProvider as Provider};
pub(crate) use config::selected;
pub(crate) use drive::{side_call, title};
use std::sync::atomic::{AtomicU64, Ordering};
static EPOCH: AtomicU64 = AtomicU64::new(1 << 42);
pub(crate) fn next_epoch() -> u64 {
    EPOCH.fetch_add(1, Ordering::AcqRel)
}
fn identity() -> WorkbenchResult<String> {
    let mut bytes = [0; 16];
    getrandom::fill(&mut bytes).map_err(|e| WorkbenchError::invalid(e.to_string()))?;
    Ok(bytes.iter().map(|b| format!("{b:02x}")).collect())
}
use super::research::PreparedHarness;
use super::runtime::{RuntimeCommandError, SendTurnRequest, SendTurnResult};
use super::store::{SessionBinding, Store, WorkbenchError, WorkbenchResult};
use super::turn_loop::{persist_and_publish, TurnEvents, UnsavedText};
use crate::agent_runtime::events::NormalizedEvent;
use crate::workbench::store::run_store;
use serde_json::{json, Value};
use std::sync::{Arc, Mutex, OnceLock};
use tokio::sync::watch;

pub(crate) const NAMESPACE: &str = "api-local-v1";
/// Tool results of earlier answers that a turn may carry.
const RESULTS_BYTES: usize = 32 * 1024;
struct Running {
    thread: String,
    turn: String,
    cancel: watch::Sender<bool>,
    owner: Turn,
}
/// The running API turns: at most one for each conversation.
static RUNNING: OnceLock<Mutex<Vec<Running>>> = OnceLock::new();
fn running() -> &'static Mutex<Vec<Running>> {
    RUNNING.get_or_init(Default::default)
}

pub(crate) fn error(message: impl Into<String>) -> RuntimeCommandError {
    WorkbenchError::invalid(message).into()
}

#[derive(Clone)]
pub(super) struct Turn {
    pub epoch: u64,
    pub thread: String,
    pub id: String,
    pub binding: String,
    pub model: Option<String>,
    pub runtime: String,
    pub usage: Arc<Mutex<Vec<Value>>>,
    pub unsaved: UnsavedText,
    /// Messages sent while this turn runs.
    pub inbox: inbox::Inbox,
    /// Where commands run, when the conversation asks before changes.
    pub asks: Option<String>,
}

impl Turn {
    pub async fn emit(&self, app: &impl TurnEvents, event: NormalizedEvent) -> Result<(), String> {
        persist_and_publish(&self.binding, app, event).await
    }

    pub async fn item(
        &self,
        app: &impl TurnEvents,
        suffix: &str,
        kind: &str,
        text: &str,
    ) -> Result<(), String> {
        self.emit(app, self.item_event(suffix, kind, text, None))
            .await
    }

    /// Keeps reply text a stopped or failed turn had streamed: on screen, and
    /// in the history of the next message.
    pub async fn save_unfinished(&self, app: &impl TurnEvents) {
        for (item_id, text) in self.unsaved.take() {
            if !text.trim().is_empty() {
                let event = self.text_event(item_id, "agentMessage", &text, Some("incomplete"));
                let _ = self.emit(app, event).await;
            }
        }
    }

    fn item_event(
        &self,
        suffix: &str,
        kind: &str,
        text: &str,
        phase: Option<&str>,
    ) -> NormalizedEvent {
        self.text_event(format!("{}-{suffix}", self.id), kind, text, phase)
    }

    fn text_event(
        &self,
        item_id: String,
        kind: &str,
        text: &str,
        phase: Option<&str>,
    ) -> NormalizedEvent {
        NormalizedEvent::ItemCompleted {
            epoch: self.epoch,
            thread_id: self.thread.clone(),
            turn_id: self.id.clone(),
            item_id: item_id.clone(),
            item_kind: kind.into(),
            item: json!({"id":item_id,"type":kind,"text":text,"runtime":self.runtime,"model":self.model,"phase":phase}),
        }
    }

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

#[allow(clippy::too_many_arguments)]
pub(crate) async fn submit(
    app: tauri::AppHandle,
    request: SendTurnRequest,
    binding: Option<SessionBinding>,
    prepared: PreparedHarness,
    automated: bool,
    asks_first: bool,
    provider: Provider,
    control: super::submission::Control,
) -> Result<SendTurnResult, RuntimeCommandError> {
    if request.text.trim().is_empty()
        || request.text.len() > 1_000_000
        || request.text.contains('\0')
    {
        return Err(error("Messages must contain text and fit within 1 MB"));
    }
    let session = request.session_id.clone();
    let text = request.text.clone();
    let keeps_draft = request.keeps_draft();
    let second = request.second.clone();
    // A conversation that can only read has nothing to ask about.
    let asks_first = asks_first && prepared.effective.mode == "edit";
    let (history, results, asks) = run_store(move |store| {
        let asks = if asks_first {
            Some(store.runtime_root(&session)?.to_string_lossy().into_owned())
        } else {
            None
        };
        Ok((
            super::history::long_turn_context(&store, &session, second.as_ref())?,
            // Room for this is decided once the model's window is known.
            super::history::recent_results(&store, &session, RESULTS_BYTES)?,
            asks,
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
    let tool_specs = guidance::tools(&connection, &prepared.effective.dynamic_tools);
    let instructions = guidance::instructions(
        &connection,
        prepared.effective.preset.base_instructions.as_deref(),
        &prepared.effective.developer_instructions,
    );
    let epoch = next_epoch();
    let session = request.session_id.clone();
    let fingerprint = prepared.effective.fingerprint.clone();
    let thread = binding
        .filter(|b| {
            b.runtime_namespace == NAMESPACE
                && b.harness_fingerprint.as_deref() == Some(&fingerprint)
        })
        .map(|b| b.provider_thread_id)
        .unwrap_or(format!("api-{}", identity()?));
    let id = format!("api-turn-{}", identity()?);
    let mut turn = Turn {
        epoch,
        thread: thread.clone(),
        id: id.clone(),
        binding: String::new(),
        model: Some(connection.model.clone()),
        runtime: provider.runtime().into(),
        usage: Arc::new(Mutex::new(Vec::new())),
        unsaved: UnsavedText::default(),
        inbox: inbox::Inbox::default(),
        asks,
    };
    // The draft may be cleared immediately after acknowledgement, so the
    // message is saved with the turn's bookkeeping, before the worker starts.
    let user_item = turn.item_event("user", "userMessage", &request.text, None);
    let lease = super::runtime::local_submission::turn_lease(&session).await?;
    let submission = super::runtime::local_submission::LocalSubmission {
        session,
        namespace: NAMESPACE,
        thread: thread.clone(),
        turn: id.clone(),
        client_submission: request.client_submission_id.clone(),
        fingerprint,
        instruction_source: "API connection and Pipeline conversation profile".into(),
        config_snapshot: prepared.config_snapshot_id,
        context_snapshot: prepared.context_snapshot_id,
        user_item: user_item.clone(),
    };
    let bound = run_store(move |store| {
        super::runtime::local_submission::record_local_submission(&store, &submission)
    })
    .await?;
    turn.binding = bound.id;
    // Saved already; a page that misses this event reloads it from the store.
    let _ = app.publish(&user_item);
    super::runtime::accept_local_turn(&request.session_id, epoch, &thread, &id);
    let (cancel, receiver) = watch::channel(false);
    running()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .push(Running {
            thread: thread.clone(),
            turn: id.clone(),
            cancel,
            owner: turn.clone(),
        });
    let task_turn = turn.clone();
    let meter = crate::usage_allowance::current();
    let original = request.text.clone();
    tokio::spawn(async move {
        let _lease = lease;
        let result = control
            .run(crate::usage_allowance::CURRENT.scope(
                meter,
                drive::run(
                    &client,
                    &connection,
                    &app,
                    &task_turn,
                    &instructions,
                    &prompt,
                    &tool_specs,
                    drive::turn_clock(),
                    receiver,
                ),
            ))
            .await;
        if result.is_err() {
            task_turn.save_unfinished(&app).await;
        }
        let completion = super::runtime::finalization::LocalCompletion {
            epoch,
            thread: &thread,
            turn: &id,
            binding: &task_turn.binding,
        };
        completion.capture(&app).await;
        let (status, detail) = super::runtime::finalization::outcome(result);
        if let Some(message) = detail.as_deref() {
            let _ = task_turn
                .item(
                    &app,
                    "error",
                    "agentMessage",
                    &format!("The API could not complete this turn: {message}"),
                )
                .await;
        }
        let event = NormalizedEvent::TurnCompleted {
            epoch,
            thread_id: thread.clone(),
            turn_id: id.clone(),
            status: status.into(),
            turn: json!({"id":id,"status":status,"error":detail,"usage":{"apiCalls":task_turn.usage.lock().unwrap_or_else(|e|e.into_inner()).clone()}}),
        };
        completion
            .publish(&app, event, || {
                running()
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .retain(|r| !(r.thread == thread && r.turn == id));
            })
            .await;
        if status == "completed" && !automated {
            super::runtime::spawn_title_generation(
                app,
                super::runtime::TitleRuntime::Api {
                    epoch,
                    connection: Box::new(connection),
                },
                thread,
                id,
            );
        }
    });
    let draft_cleared = if automated || keeps_draft {
        false
    } else {
        let session = request.session_id;
        let submission = request.client_submission_id;
        run_store(move |store| {
            super::runtime::clear_sent_draft(&store, &session, &original, &submission)
        })
        .await
        .unwrap_or(false)
    };
    Ok(SendTurnResult {
        epoch,
        thread_id: turn.thread,
        turn_id: turn.id,
        draft_cleared,
    })
}

/// A message a running reply has taken in, still to be saved.
pub(crate) struct Added {
    owner: Turn,
    text: String,
}

impl Added {
    /// A failure here is not a refusal: the model reads the message anyway.
    pub(crate) async fn record(self, app: &impl TurnEvents) -> Result<(), String> {
        let suffix = format!("added-{}", identity().map_err(|e| e.message)?);
        self.owner
            .item(app, &suffix, "userMessage", &self.text)
            .await
    }
}

/// Adds a message to a running reply, or says why it can't take one. The model
/// reads it before its next request.
pub(crate) fn add_message(thread: &str, turn: &str, text: &str) -> Result<Added, String> {
    let owner = running()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .iter()
        .find(|one| one.thread == thread && one.turn == turn)
        .map(|one| one.owner.clone())
        .ok_or("The response has already finished.")?;
    owner.inbox.add(text)?;
    Ok(Added {
        owner,
        text: text.to_owned(),
    })
}

pub(crate) fn interrupt(thread: &str, turn: &str) -> Result<(), super::codex::RequestError> {
    let state = running().lock().unwrap_or_else(|e| e.into_inner());
    let active = state
        .iter()
        .find(|r| r.thread == thread && r.turn == turn)
        .ok_or_else(|| super::codex::RequestError::invalid("This API turn is no longer active"))?;
    let _ = active.cancel.send(true);
    Ok(())
}

pub(crate) async fn shutdown() {
    for active in running().lock().unwrap_or_else(|e| e.into_inner()).iter() {
        let _ = active.cancel.send(true);
    }
    // Give the worker time to cancel tools and persist interruption.
    for _ in 0..100 {
        if running()
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .is_empty()
        {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
}

pub(crate) fn reconcile(store: Store, session: String) -> WorkbenchResult<bool> {
    // Keep the owner stable while reading persisted state. A finishing worker
    // must not clear its ownership between this snapshot and the liveness check.
    let lease = super::submission::session_lease(&store, &session)?;
    let owner = running().lock().unwrap_or_else(|e| e.into_inner());
    let snapshot = store.conversation_snapshot(&session)?;
    let Some(binding) = snapshot
        .active_binding
        .filter(|b| b.runtime_namespace == NAMESPACE)
    else {
        return Ok(false);
    };
    let Some(_lease) = lease else {
        return Ok(true);
    };
    // Submission records the turn before installing its process owner. Check
    // setup after the snapshot so a newly recorded turn cannot look abandoned.
    if super::runtime::turn_in_setup(&session) {
        return Ok(true);
    }
    for turn in snapshot
        .turns
        .iter()
        .filter(|t| t.binding_id == binding.id && t.terminal_at.is_none())
    {
        let Some(id) = &turn.provider_turn_id else {
            continue;
        };
        if owner
            .iter()
            .any(|r| r.thread == binding.provider_thread_id && &r.turn == id)
        {
            continue;
        }
        store.project_codex_event(&binding.id, &NormalizedEvent::TurnCompleted {
            epoch: next_epoch(), thread_id: binding.provider_thread_id.clone(), turn_id: id.clone(), status: "interrupted".into(),
            turn: json!({"id":id,"status":"interrupted","error":{"message":"The API connection ended; this turn was not replayed."}}),
        })?;
    }
    Ok(true)
}
