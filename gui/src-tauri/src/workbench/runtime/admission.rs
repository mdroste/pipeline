//! The running turns as the renderer sees them, one for each conversation. The
//! host owns this state, so it outlives any page: the renderer reads
//! `workbench_active_turns` when it mounts and again after `activeTurnChanged`,
//! and never polls. These records are app-owned; no App Server shape reaches the
//! renderer through them. The registry itself is in `turns`.

use super::RuntimeCommandError;
use crate::workbench::store::run_store;

/// An Automation's idea team occupying its own conversation. It is reported as
/// that conversation's running turn, so a refused send there names the
/// Automation instead of a response that is nowhere to be seen. No other
/// conversation waits for it.
pub(crate) struct ResearchTeamPermit {
    session_id: String,
    admitted: u64,
    app: Option<tauri::AppHandle>,
}

pub(crate) fn research_team_permit(
    session_id: String,
    workspace_id: Option<String>,
    app: Option<tauri::AppHandle>,
) -> Result<ResearchTeamPermit, String> {
    let admission = admit_turn(&session_id)
        .map_err(|_| "task_busy: The conversation is running another turn".to_string())?;
    // The team reads only its own folder, but its conversation belongs to a
    // project, and a change to that project's files waits for it like any turn.
    bind_turn_project(&session_id, workspace_id.as_deref())
        .map_err(|_| "task_busy: A change to the project's files is in progress".to_string())?;
    let admitted = admission.begin();
    // No native turn runs in this slot, so nothing sets an epoch, thread or
    // setup flag that turn recovery would act on.
    with_turn(&session_id, |state| {
        state.owner = Some(TurnOwner {
            session_id: session_id.clone(),
            origin: TurnOrigin::Automation,
        });
    });
    if let Some(app) = &app {
        announce_active_turn(app, None);
    }
    Ok(ResearchTeamPermit {
        session_id,
        admitted,
        app,
    })
}

impl Drop for ResearchTeamPermit {
    fn drop(&mut self) {
        release_unused(&self.session_id, self.admitted);
        if let Some(app) = &self.app {
            announce_active_turn(app, None);
        }
    }
}

pub(crate) use super::turns::{
    admit_turn, bind_turn_project, release_unused, turns, with_turn, TurnAdmission, TurnProject,
    Turns,
};
#[cfg(test)]
use super::{submit_turn, SendTurnRequest};
use crate::agent_runtime::events::NormalizedEvent;
#[cfg(test)]
use crate::workbench::store::{UpdateSessionRequest, DATABASE_GATE};
use crate::workbench::{conversation_tools, live_events, research};
use serde::Serialize;
use serde_json::{json, Value};

/// Stops the local jobs one turn started. No other turn's jobs are touched.
fn cancel_turn_jobs(thread_id: &str, turn_id: &str) {
    if !research::jobs::has_active() {
        return;
    }
    let thread_id = thread_id.to_owned();
    let turn_id = turn_id.to_owned();
    tokio::spawn(async move {
        let _ = run_store(move |store| {
            research::cancel_executions_for_provider_turn(&store, &thread_id, &turn_id)
        })
        .await;
    });
}

/// Frees a conversation on its own turn's terminal event: the one with the same
/// connection, thread and turn. Every other conversation's slot is left alone.
pub(crate) fn complete_active_turn(epoch: u64, thread_id: &str, turn_id: &str) {
    let released = {
        let mut turns = turns();
        let Some(session) = turns.session_for_thread(thread_id).map(str::to_owned) else {
            return;
        };
        let Some(state) = turns.get_mut(&session) else {
            return;
        };
        if state.epoch != Some(epoch) {
            return;
        }
        if state.setup_in_progress {
            state.completion_during_setup = Some((thread_id.to_string(), turn_id.to_string()));
            None
        } else if state.turn_id.as_deref() == Some(turn_id) {
            turns.end(&session).map(|_| session)
        } else {
            None
        }
    };
    if let Some(session) = released {
        cancel_turn_jobs(thread_id, turn_id);
        super::queued::settle(&session);
    }
}

/// Records that a turn's runtime reported it completed, before its conversation
/// is freed. A turn that ends any other way sends nothing that waits for it.
pub(crate) fn record_ending(thread_id: &str, turn_id: &str, status: &str) {
    let mut turns = turns();
    let Some(session) = turns.session_for_thread(thread_id).map(str::to_owned) else {
        return;
    };
    if let Some(state) = turns.get_mut(&session).filter(|state| {
        state
            .turn_id
            .as_deref()
            .is_none_or(|running| running == turn_id)
    }) {
        state.ending.completed = status == "completed" && !state.stopping;
    }
}

/// Records that the researcher chose Stop. The runtime can still report the
/// turn completed, and nothing that waits for it may go out by itself then.
pub(crate) fn record_stop(thread_id: &str, turn_id: &str) {
    let mut turns = turns();
    let Some(session) = turns.session_for_thread(thread_id).map(str::to_owned) else {
        return;
    };
    if let Some(state) = turns
        .get_mut(&session)
        .filter(|state| state.turn_id.as_deref() == Some(turn_id))
    {
        state.stopping = true;
        state.ending.completed = false;
    }
}

pub(crate) fn accept_local_turn(session_id: &str, epoch: u64, thread: &str, turn: &str) {
    with_turn(session_id, |state| {
        state.epoch = Some(epoch);
        state.thread_id = Some(thread.into());
        state.turn_id = Some(turn.into());
    });
}

pub(crate) fn finish_local_turn(epoch: u64, thread: &str, turn: &str) {
    complete_active_turn(epoch, thread, turn);
}

/// Ends a submission's setup. The conversation is freed when the send failed
/// before a turn was acknowledged, its connection closed, or the turn already
/// completed; otherwise the turn keeps the slot until its terminal event.
pub(crate) fn finish_turn_setup(session_id: &str, failed: bool) {
    let freed = turns().finish_setup(session_id, failed);
    if freed {
        super::queued::settle(session_id);
    }
}

/// Whether this native turn still holds its conversation's slot. Nothing does
/// after a restart, so a turn a crash left open has no live owner.
pub(crate) fn turn_has_live_owner(thread: &str, turn: &str) -> bool {
    let turns = turns();
    turns
        .session_for_thread(thread)
        .and_then(|session| turns.get(session))
        .is_some_and(|state| state.turn_id.as_deref() == Some(turn))
}

/// The running turn's origin, when this thread and turn hold a slot.
pub(crate) fn turn_origin(thread: &str, turn: &str) -> Option<TurnOrigin> {
    let turns = turns();
    let state = turns.get(turns.session_for_thread(thread)?)?;
    (state.turn_id.as_deref() == Some(turn))
        .then(|| state.owner.as_ref().map(|owner| owner.origin))
        .flatten()
}

/// The thread and turn each conversation is running on this connection.
pub(crate) fn turns_on_connection(epoch: u64) -> Vec<(String, String)> {
    let turns = turns();
    turns
        .sessions_on(epoch)
        .iter()
        .filter_map(|session| {
            let state = turns.get(session)?;
            state.thread_id.clone().zip(state.turn_id.clone())
        })
        .collect()
}

/// Stops the tools a closed App Server connection leaves behind: its own turns'
/// and any left from a turn that already ended. A turn running on any other
/// connection or runtime, in any conversation, keeps its tools.
pub(crate) async fn stop_connection_tools(epoch: u64) {
    let turns = turns();
    let spared = turns
        .running()
        .into_iter()
        .filter(|(_, state)| state.epoch != Some(epoch))
        .filter_map(|(_, state)| state.thread_id.clone())
        .collect();
    // Still holding the registry, so no turn can start between the two reads.
    conversation_tools::cancel_except(&spared);
}

/// Ends the turns on a closed connection and stops their local jobs. A turn
/// still being set up is marked, and its setup frees the conversation. Turns
/// on other connections are left alone.
pub(crate) fn close_active_connection(epoch: u64) {
    let mut ended = Vec::new();
    let mut freed = Vec::new();
    {
        let mut turns = turns();
        for session in turns.sessions_on(epoch) {
            let Some(state) = turns.get_mut(&session) else {
                continue;
            };
            if let (Some(thread), Some(turn)) = (&state.thread_id, &state.turn_id) {
                ended.push((thread.clone(), turn.clone()));
            }
            if state.setup_in_progress {
                state.connection_closed_during_setup = true;
            } else {
                turns.end(&session);
                freed.push(session);
            }
        }
    }
    for (thread, turn) in ended {
        cancel_turn_jobs(&thread, &turn);
    }
    for session in freed {
        super::queued::settle(&session);
    }
}

/// What put a turn in its conversation's slot, which decides who owns its text
/// and Stop.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum TurnOrigin {
    /// The composer: its text stays the session draft until acknowledged.
    Composer,
    /// A queued message, or a request Pipeline wrote for the researcher: no
    /// draft, and its conversation stops it.
    FollowUp,
    /// An Automation: no draft, and the Automations page stops it.
    Automation,
}

impl TurnOrigin {
    /// `keeps_draft` says the turn's text never was the composer's draft.
    pub(crate) fn of(automated: bool, keeps_draft: bool) -> Self {
        match (automated, keeps_draft) {
            (true, _) => Self::Automation,
            (false, true) => Self::FollowUp,
            (false, false) => Self::Composer,
        }
    }
}

#[derive(Clone, Debug)]
pub(crate) struct TurnOwner {
    pub session_id: String,
    pub origin: TurnOrigin,
}

/// Starts setup in the slot a submission was just admitted to.
pub(crate) fn begin_turn_setup(session_id: String, origin: TurnOrigin, permit: TurnAdmission) {
    let _ = permit.begin();
    with_turn(&session_id, |state| {
        state.setup_in_progress = true;
        state.owner = Some(TurnOwner {
            session_id: session_id.clone(),
            origin,
        });
    });
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ActiveTurn {
    session_id: String,
    /// The conversation's project, which scopes what waits for this turn.
    workspace_id: Option<String>,
    title: Option<String>,
    thread_id: Option<String>,
    turn_id: Option<String>,
    epoch: Option<u64>,
    /// Still being prepared. With no `turn_id`, the runtime has not acknowledged it.
    setup: bool,
    runtime: String,
    /// Belongs to an Automation, which owns stopping it.
    automated: bool,
    /// Sent from the composer, so its text is the session draft until acknowledged.
    composer: bool,
}

fn current_turns() -> Vec<ActiveTurn> {
    turns()
        .running()
        .into_iter()
        .filter_map(|(_, state)| {
            let owner = state.owner.as_ref()?;
            Some(ActiveTurn {
                session_id: owner.session_id.clone(),
                workspace_id: match &state.project {
                    TurnProject::Known(project) => project.clone(),
                    TurnProject::Unresolved => None,
                },
                title: None,
                thread_id: state.thread_id.clone(),
                turn_id: state.turn_id.clone(),
                epoch: state.epoch,
                setup: state.setup_in_progress,
                runtime: "codex".into(),
                automated: owner.origin == TurnOrigin::Automation,
                composer: owner.origin == TurnOrigin::Composer,
            })
        })
        .collect()
}

/// Every running turn, in the order the turns started. A failed record read
/// must not hide a turn that is running, so the conversation details are best
/// effort.
pub(crate) async fn active_turns() -> Vec<ActiveTurn> {
    let mut running = current_turns();
    if running.is_empty() {
        return running;
    }
    let ids: Vec<String> = running.iter().map(|turn| turn.session_id.clone()).collect();
    let sessions = run_store(move |store| {
        Ok(ids
            .iter()
            .map(|id| store.session_snapshot(id).ok().map(|found| found.session))
            .collect::<Vec<_>>())
    })
    .await
    .unwrap_or_default();
    for (turn, session) in running.iter_mut().zip(sessions) {
        let Some(session) = session else {
            continue;
        };
        turn.title = Some(session.title);
        turn.workspace_id = session.workspace_id;
        if let Some(runtime) = session.overrides["runtime"].as_str() {
            turn.runtime = runtime.into();
        }
    }
    running
}

/// One conversation's running turn.
#[cfg(test)]
pub(crate) async fn active_turn(session_id: &str) -> Option<ActiveTurn> {
    active_turns()
        .await
        .into_iter()
        .find(|turn| turn.session_id == session_id)
}

/// Tells every listener to reread the running turns. The event names no turn,
/// so the query stays the one source of identity. A failed submission is named,
/// because a page reopened during its setup has no promise of its own to await.
pub(crate) fn announce_active_turn(
    app: &tauri::AppHandle,
    failure: Option<(&str, &RuntimeCommandError)>,
) {
    let (session_id, send_error) = failure.unzip();
    let _ = live_events::send(
        app,
        &json!({
            "kind": "activeTurnChanged",
            "epoch": 0,
            "sessionId": session_id,
            "sendError": send_error
        }),
    );
}

/// A server request and the conversation waiting on it. Only a running turn can
/// ask, and its thread is recorded before dispatch, so a request whose thread
/// belongs to no running turn has no conversation to name.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PendingRequest {
    #[serde(flatten)]
    event: NormalizedEvent,
    session_id: Option<String>,
    /// What the request card shows. Nothing in it is an App Server shape.
    details: Option<crate::workbench::codex::RequestDetails>,
    can_remember: bool,
}

fn request_session(turns: &Turns, event: &NormalizedEvent) -> Option<String> {
    let NormalizedEvent::ServerRequest { params, .. } = event else {
        return None;
    };
    let thread = params.get("threadId").and_then(Value::as_str)?;
    let state = turns.get(turns.session_for_thread(thread)?)?;
    state.owner.as_ref().map(|owner| owner.session_id.clone())
}

pub(crate) fn with_session(event: NormalizedEvent) -> PendingRequest {
    let session_id = request_session(&turns(), &event);
    let details = match &event {
        NormalizedEvent::ServerRequest { method, params, .. } => {
            crate::workbench::codex::request_details(method, params)
        }
        _ => None,
    };
    let can_remember = super::chat_approval::can_remember(&event);
    PendingRequest {
        event,
        session_id,
        details,
        can_remember,
    }
}

#[cfg(test)]
mod tests;
