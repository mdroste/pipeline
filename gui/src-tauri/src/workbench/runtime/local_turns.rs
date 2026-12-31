//! One turn of an API or Claude conversation, from its saved submission to its
//! ending. These two runtimes run their turns inside this process, so this
//! owns what App Server owns for ChatGPT: the thread and turn names, the
//! running turns, Stop, and what a quit or crash left open.
//!
//! The order of an ending is fixed: save the text on screen, capture the
//! working copy, stop host work, save and publish the terminal event, let go of
//! the running turn, then release the conversation's slot for exactly this
//! epoch, thread and turn. A turn is saved before its worker starts and is
//! never sent again.
//!
//! `api` and `claude` keep their own `LocalTurns`, and with it what they need
//! to add a message to a running reply. How a turn talks to its model, what it
//! reports as usage and when it asks for a title stay with them.

use super::local_submission::{record_local_submission, turn_lease, LocalSubmission};
use super::{
    accept_local_turn, announce_active_turn, clear_sent_draft, finish_local_turn, record_ending,
    turn_in_setup, RuntimeCommandError, SendTurnRequest, SendTurnResult,
};
use crate::agent_runtime::events::NormalizedEvent;
use crate::workbench::conversation_tools;
use crate::workbench::error::RequestError;
use crate::workbench::research::{self, PreparedHarness};
use crate::workbench::runtime::lease::{session_lease, SessionLease};
use crate::workbench::runtime_kind::RuntimeKind;
use crate::workbench::store::{run_store, SessionBinding, Store, WorkbenchError, WorkbenchResult};
use crate::workbench::turn_loop::{persist_and_publish, TurnEvents, UnsavedText};
use serde_json::{json, Value};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, MutexGuard};
use std::time::Duration;
use tokio::sync::watch;

impl TurnEvents for tauri::AppHandle {
    fn publish(&self, event: &NormalizedEvent) -> Result<(), String> {
        crate::workbench::tasks::activity::observe(event);
        crate::workbench::live_events::publish(self, event)
    }

    fn publish_request(&self, event: NormalizedEvent) -> Result<(), String> {
        crate::workbench::live_events::send(self, &super::with_session(event))
    }
}

#[cfg(test)]
mod tests;

/// A message for an API or Claude conversation, with what was settled about its
/// turn before the provider is asked.
pub(crate) struct LocalTurnStart {
    pub request: SendTurnRequest,
    pub binding: Option<SessionBinding>,
    pub prepared: PreparedHarness,
    /// Sent by an automation rather than by the researcher.
    pub automated: bool,
    pub control: super::control::Control,
}

/// One running turn, and the shape of what it saves.
#[derive(Clone)]
pub(crate) struct LocalTurn {
    pub kind: RuntimeKind,
    pub epoch: u64,
    pub thread: String,
    pub id: String,
    pub binding: String,
    /// The connection and model its items name.
    pub runtime: &'static str,
    pub model: Option<String>,
    /// Where commands run, when the conversation asks before they do.
    pub asks: Option<String>,
    pub unsaved: UnsavedText,
}

impl LocalTurn {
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

    pub fn item_event(
        &self,
        suffix: &str,
        kind: &str,
        text: &str,
        phase: Option<&str>,
    ) -> NormalizedEvent {
        self.text_event(format!("{}-{suffix}", self.id), kind, text, phase)
    }

    pub fn text_event(
        &self,
        item_id: String,
        kind: &str,
        text: &str,
        phase: Option<&str>,
    ) -> NormalizedEvent {
        let mut item =
            json!({"id":item_id,"type":kind,"text":text,"runtime":self.runtime,"model":self.model});
        // Saved API items name a phase even when there is none.
        if phase.is_some() || self.kind == RuntimeKind::Api {
            item["phase"] = json!(phase);
        }
        NormalizedEvent::ItemCompleted {
            epoch: self.epoch,
            thread_id: self.thread.clone(),
            turn_id: self.id.clone(),
            item_id,
            item_kind: kind.into(),
            item,
        }
    }

    fn started_reply(&self, item_id: String) -> NormalizedEvent {
        let kind = "agentMessage";
        NormalizedEvent::ItemStarted {
            epoch: self.epoch,
            thread_id: self.thread.clone(),
            turn_id: self.id.clone(),
            item: json!({"id":item_id,"type":kind,"text":"","runtime":self.runtime,"model":self.model}),
            item_id,
            item_kind: kind.into(),
        }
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
}

/// What differs between the two runtimes' turns before a model is involved.
#[derive(Clone, Copy)]
pub(crate) struct LocalRuntime {
    pub kind: RuntimeKind,
    pub namespace: &'static str,
    /// What its thread and turn names start with.
    pub prefix: &'static str,
    /// What its saved bindings say their instructions came from.
    pub instructions: &'static str,
    /// Precedes the reason a turn failed.
    pub failed: &'static str,
    /// Refuses to stop a turn that isn't running.
    pub inactive: &'static str,
    /// Why a turn that nothing runs any more is closed.
    pub abandoned: &'static str,
}

struct Running<H> {
    turn: LocalTurn,
    cancel: watch::Sender<bool>,
    /// What a message added to the running reply is given to.
    inbox: H,
}

/// The running turns of one runtime: at most one for each conversation.
pub(crate) struct LocalTurns<H> {
    runtime: LocalRuntime,
    epoch: AtomicU64,
    running: Mutex<Vec<Running<H>>>,
}

/// A turn that is saved and owns its conversation's slot, for its worker.
pub(crate) struct Started {
    pub turn: LocalTurn,
    pub cancel: watch::Receiver<bool>,
    /// Held until the worker ends.
    pub lease: SessionLease,
}

impl<H: Clone> LocalTurns<H> {
    pub const fn new(runtime: LocalRuntime, first_epoch: u64) -> Self {
        Self {
            runtime,
            epoch: AtomicU64::new(first_epoch),
            running: Mutex::new(Vec::new()),
        }
    }

    fn running(&self) -> MutexGuard<'_, Vec<Running<H>>> {
        self.running.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn next_epoch(&self) -> u64 {
        self.epoch.fetch_add(1, Ordering::AcqRel)
    }

    /// Names a new turn. It continues the bound thread unless the conversation
    /// changed runtime or its instructions, tools or permissions did.
    pub fn name(
        &self,
        binding: Option<SessionBinding>,
        prepared: &PreparedHarness,
        runtime: &'static str,
        model: Option<String>,
        asks: Option<String>,
    ) -> WorkbenchResult<LocalTurn> {
        let LocalRuntime {
            namespace, prefix, ..
        } = self.runtime;
        let fingerprint = prepared.effective.fingerprint.as_str();
        let thread = binding
            .filter(|b| {
                b.runtime_namespace == namespace
                    && b.harness_fingerprint.as_deref() == Some(fingerprint)
            })
            .map(|b| b.provider_thread_id);
        Ok(LocalTurn {
            kind: self.runtime.kind,
            epoch: self.next_epoch(),
            thread: match thread {
                Some(thread) => thread,
                None => format!("{prefix}{}", identity()?),
            },
            id: format!("{prefix}turn-{}", identity()?),
            binding: String::new(),
            runtime,
            model,
            asks,
            unsaved: UnsavedText::default(),
        })
    }

    /// Saves the turn with the researcher's message, then makes it the
    /// conversation's running turn. The draft may be cleared as soon as this
    /// is acknowledged, and Stop can end a worker before it writes anything,
    /// so the message is saved before the worker starts.
    pub async fn start(
        &self,
        app: &impl TurnEvents,
        request: &SendTurnRequest,
        prepared: PreparedHarness,
        mut turn: LocalTurn,
        inbox: H,
    ) -> Result<Started, RuntimeCommandError> {
        let user_item = turn.item_event("user", "userMessage", &request.text, None);
        let lease = turn_lease(&request.session_id).await?;
        let submission = LocalSubmission {
            session: request.session_id.clone(),
            namespace: self.runtime.namespace,
            thread: turn.thread.clone(),
            turn: turn.id.clone(),
            client_submission: request.client_submission_id.clone(),
            fingerprint: prepared.effective.fingerprint,
            instruction_source: self.runtime.instructions.into(),
            config_snapshot: prepared.config_snapshot_id,
            context_snapshot: prepared.context_snapshot_id,
            user_item: user_item.clone(),
        };
        turn.binding = run_store(move |store| record_local_submission(&store, &submission))
            .await?
            .id;
        // Saved already; a page that misses this event reloads it from the store.
        let _ = app.publish(&user_item);
        accept_local_turn(&request.session_id, turn.epoch, &turn.thread, &turn.id);
        let cancel = self.own(turn.clone(), inbox);
        Ok(Started {
            turn,
            cancel,
            lease,
        })
    }

    /// Lists the turn as running, until `end` lets go of it.
    pub fn own(&self, turn: LocalTurn, inbox: H) -> watch::Receiver<bool> {
        let (cancel, stopped) = watch::channel(false);
        self.running().push(Running {
            turn,
            cancel,
            inbox,
        });
        stopped
    }

    pub fn release(&self, turn: &LocalTurn) {
        self.running()
            .retain(|r| !(r.turn.thread == turn.thread && r.turn.id == turn.id));
    }

    /// Ends the turn as its worker left it, and says whether it completed.
    pub async fn end(
        &self,
        app: &tauri::AppHandle,
        turn: &LocalTurn,
        result: Result<(), String>,
        usage: Option<Value>,
    ) -> bool {
        let completed = self.settle(app, turn, result, usage).await;
        announce_active_turn(app, None);
        completed
    }

    async fn settle(
        &self,
        app: &impl TurnEvents,
        turn: &LocalTurn,
        result: Result<(), String>,
        usage: Option<Value>,
    ) -> bool {
        if result.is_err() {
            turn.save_unfinished(app).await;
        }
        let capture = conversation_tools::finish(&turn.thread, &turn.id).await;
        conversation_tools::report_capture(app, turn.epoch, capture);
        let (thread, id) = (turn.thread.clone(), turn.id.clone());
        let _ = run_store(move |store| {
            research::cancel_executions_for_provider_turn(&store, &thread, &id)
        })
        .await;
        let (status, detail) = outcome(result);
        if let Some(message) = detail.as_deref() {
            let text = format!("{}: {message}", self.runtime.failed);
            let _ = turn.item(app, "error", "agentMessage", &text).await;
        }
        let event = ended(turn, status, json!(detail), usage);
        if turn.emit(app, event.clone()).await.is_err() {
            // It could not be saved, but the page must still learn of it.
            let _ = app.publish(&event);
        }
        self.release(turn);
        record_ending(&turn.thread, &turn.id, status);
        finish_local_turn(turn.epoch, &turn.thread, &turn.id);
        status == "completed"
    }

    /// The running turn and its inbox, while a message can still join it.
    pub fn find(&self, thread: &str, turn: &str) -> Result<(LocalTurn, H), String> {
        self.running()
            .iter()
            .find(|r| r.turn.thread == thread && r.turn.id == turn)
            .map(|r| (r.turn.clone(), r.inbox.clone()))
            .ok_or_else(|| "The response has already finished.".into())
    }

    pub fn interrupt(&self, thread: &str, turn: &str) -> Result<(), RequestError> {
        let running = self.running();
        let active = running
            .iter()
            .find(|r| r.turn.thread == thread && r.turn.id == turn)
            .ok_or_else(|| RequestError::invalid(self.runtime.inactive))?;
        let _ = active.cancel.send(true);
        Ok(())
    }

    /// Stops every turn, and gives each worker time to stop its process and
    /// tools and to save how it ended.
    pub async fn shutdown(&self) {
        for active in self.running().iter() {
            let _ = active.cancel.send(true);
        }
        for _ in 0..100 {
            if self.running().is_empty() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    }

    /// Closes the open turns nothing runs any more. False when the conversation
    /// is not on this runtime.
    pub fn reconcile(&self, store: &Store, session: &str) -> WorkbenchResult<bool> {
        // Keep the owner stable while reading persisted state. A finishing worker
        // must not clear its ownership between this snapshot and the liveness check.
        let lease = session_lease(store, session)?;
        let running = self.running();
        let snapshot = store.conversation_snapshot(session)?;
        let Some(binding) = snapshot
            .active_binding
            .filter(|b| b.runtime_namespace == self.runtime.namespace)
        else {
            return Ok(false);
        };
        let Some(_lease) = lease else {
            return Ok(true);
        };
        // Submission records the turn before installing its process owner. Check
        // setup after the snapshot so a newly recorded turn cannot look abandoned.
        if turn_in_setup(session) {
            return Ok(true);
        }
        let open = snapshot
            .turns
            .iter()
            .filter(|t| t.binding_id == binding.id && t.terminal_at.is_none())
            .filter_map(|t| t.provider_turn_id.as_ref());
        for id in open {
            let owned =
                |r: &Running<H>| r.turn.thread == binding.provider_thread_id && &r.turn.id == id;
            if running.iter().any(owned) {
                continue;
            }
            let event = NormalizedEvent::TurnCompleted {
                epoch: self.next_epoch(),
                thread_id: binding.provider_thread_id.clone(),
                turn_id: id.clone(),
                status: "interrupted".into(),
                turn: json!({"id":id,"status":"interrupted","error":{"message":self.runtime.abandoned}}),
            };
            store.project_event(&binding.id, &event)?;
        }
        Ok(true)
    }
}

/// Clears the sent draft and acknowledges the turn. A draft that can't be
/// cleared doesn't make a sent message fail.
pub(crate) async fn acknowledge(
    request: SendTurnRequest,
    turn: LocalTurn,
    automated: bool,
) -> SendTurnResult {
    let draft_cleared = if automated || request.keeps_draft() {
        false
    } else {
        run_store(move |store| {
            clear_sent_draft(
                &store,
                &request.session_id,
                &request.text,
                &request.client_submission_id,
            )
        })
        .await
        .unwrap_or(false)
    };
    SendTurnResult {
        epoch: turn.epoch,
        thread_id: turn.thread,
        turn_id: turn.id,
        draft_cleared,
    }
}

/// A message a running reply has taken in, still to be saved.
pub(crate) struct Added {
    pub turn: LocalTurn,
    /// Names the saved item.
    pub suffix: String,
    pub text: String,
}

impl Added {
    /// Saves the message in the conversation, where a later turn's history
    /// also finds it if this one stops before reading it. A failure here is not
    /// a refusal: the model reads the message anyway.
    pub async fn record(self, app: &impl TurnEvents) -> Result<(), String> {
        self.place_reply().await;
        self.turn
            .item(app, &self.suffix, "userMessage", &self.text)
            .await
    }

    /// Gives the reply on screen its place before this message. Its text is
    /// saved only at its end, which would put it after the message.
    async fn place_reply(&self) {
        for item_id in self.turn.unsaved.ids() {
            let started = self.turn.started_reply(item_id);
            let binding = self.turn.binding.clone();
            let _ = run_store(move |store| store.project_event(&binding, &started)).await;
        }
    }
}

/// A random name for a thread, turn or message.
pub(crate) fn identity() -> WorkbenchResult<String> {
    let mut bytes = [0; 16];
    getrandom::fill(&mut bytes).map_err(|e| WorkbenchError::invalid(e.to_string()))?;
    Ok(bytes.iter().map(|b| format!("{b:02x}")).collect())
}

fn ended(turn: &LocalTurn, status: &str, error: Value, usage: Option<Value>) -> NormalizedEvent {
    let mut body = json!({"id":turn.id,"status":status,"error":error});
    if let Some(usage) = usage {
        body["usage"] = usage;
    }
    NormalizedEvent::TurnCompleted {
        epoch: turn.epoch,
        thread_id: turn.thread.clone(),
        turn_id: turn.id.clone(),
        status: status.into(),
        turn: body,
    }
}

fn outcome(result: Result<(), String>) -> (&'static str, Option<String>) {
    match result {
        Ok(()) => ("completed", None),
        Err(message) if message == "interrupted" => ("interrupted", None),
        Err(message) => ("failed", Some(message)),
    }
}
