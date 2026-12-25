//! The registry of running turns, one slot for each conversation.
//!
//! A conversation with a turn running or being set up refuses a second send,
//! and no other conversation notices. Work that must not overlap a turn takes a
//! hold on one conversation, one project or the whole app: a hold is refused
//! while a turn in its scope runs, and refuses turns in its scope until it is
//! dropped. Nothing here waits, and nothing here caps how many conversations
//! run at once.

use super::admission::TurnOwner;
use crate::workbench::store::{WorkbenchError, WorkbenchResult};
use std::collections::{HashMap, HashSet};
use std::sync::{Mutex, MutexGuard, OnceLock};

/// The project a turn works in. A turn is admitted before its conversation is
/// read, so for a moment its project is not known, and it counts as being in
/// every project.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) enum TurnProject {
    #[default]
    Unresolved,
    Known(Option<String>),
}

/// How a turn ended, for the messages that wait for it (`queued`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Ending {
    /// Its runtime reported it completed. Any other ending leaves this false.
    pub(crate) completed: bool,
    /// The first half of a message to both models: the second half comes next.
    pub(crate) first_half: bool,
}

#[derive(Default)]
pub(crate) struct ActiveTurnState {
    pub(crate) setup_in_progress: bool,
    pub(crate) epoch: Option<u64>,
    pub(crate) thread_id: Option<String>,
    pub(crate) turn_id: Option<String>,
    pub(crate) completion_during_setup: Option<(String, String)>,
    pub(crate) connection_closed_during_setup: bool,
    pub(crate) account_lease: Option<tokio::sync::OwnedRwLockReadGuard<()>>,
    /// Other processes must leave this native turn open until it ends.
    pub(crate) session_lease: Option<crate::workbench::runtime::lease::SessionLease>,
    /// An Automation's turn counts toward the app's limit until it ends.
    pub(crate) model_call: Option<crate::model_calls::Slots>,
    pub(crate) owner: Option<TurnOwner>,
    /// The conversation's second model is answering, not its own.
    pub(crate) second: bool,
    /// How the turn ends, as far as its runtime has said.
    pub(crate) ending: Ending,
    /// The researcher chose Stop, so nothing that waits for this turn follows.
    pub(crate) stopping: bool,
    pub(crate) project: TurnProject,
    /// The project's further folder the turn works in, if not the main one.
    pub(crate) folder: Option<String>,
    /// Admission order. It tells one admission of a conversation from the next,
    /// and it is the order the renderer lists running turns in.
    pub(crate) admitted: u64,
}

impl ActiveTurnState {
    /// Ends setup. True when nothing is left running: the send failed before a
    /// turn was acknowledged, its connection closed, or the turn completed
    /// while it was still being set up.
    fn finish_setup(&mut self, failed: bool) -> bool {
        self.setup_in_progress = false;
        let completed = self
            .thread_id
            .as_ref()
            .zip(self.turn_id.as_ref())
            .is_some_and(|(thread, turn)| {
                self.completion_during_setup.as_ref() == Some(&(thread.clone(), turn.clone()))
            });
        // An ending recorded during setup can be the turn before this one's.
        self.ending.completed &= completed;
        (failed && self.turn_id.is_none()) || self.connection_closed_during_setup || completed
    }

    fn in_project(&self, workspace_id: &str) -> bool {
        match &self.project {
            TurnProject::Unresolved => true,
            TurnProject::Known(project) => {
                project.as_deref() == Some(workspace_id)
                    || self.folder.as_deref() == Some(workspace_id)
            }
        }
    }
}

#[derive(Default)]
pub(crate) struct Turns {
    slots: HashMap<String, ActiveTurnState>,
    app_hold: bool,
    project_holds: HashSet<String>,
    conversation_holds: HashSet<String>,
    /// How each conversation's latest turn ended since the app opened.
    endings: HashMap<String, Ending>,
    admitted: u64,
}

static TURNS: OnceLock<Mutex<Turns>> = OnceLock::new();

/// The registry. Callers read or change it and let go at once; it is never
/// held across an await.
pub(crate) fn turns() -> MutexGuard<'static, Turns> {
    TURNS
        .get_or_init(Default::default)
        .lock()
        .unwrap_or_else(|error| error.into_inner())
}

impl Turns {
    pub(crate) fn get(&self, session_id: &str) -> Option<&ActiveTurnState> {
        self.slots.get(session_id)
    }

    pub(crate) fn get_mut(&mut self, session_id: &str) -> Option<&mut ActiveTurnState> {
        self.slots.get_mut(session_id)
    }

    /// Every slot with its conversation, in admission order.
    pub(crate) fn running(&self) -> Vec<(&str, &ActiveTurnState)> {
        let mut running: Vec<_> = self
            .slots
            .iter()
            .map(|(session, state)| (session.as_str(), state))
            .collect();
        running.sort_by_key(|(_, state)| state.admitted);
        running
    }

    /// The conversation whose slot holds this thread. A thread belongs to one
    /// conversation, so at most one slot can hold it.
    pub(crate) fn session_for_thread(&self, thread_id: &str) -> Option<&str> {
        self.slots
            .iter()
            .find(|(_, state)| state.thread_id.as_deref() == Some(thread_id))
            .map(|(session, _)| session.as_str())
    }

    /// The conversations whose turns run on this connection.
    pub(crate) fn sessions_on(&self, epoch: u64) -> Vec<String> {
        self.slots
            .iter()
            .filter(|(_, state)| state.epoch == Some(epoch))
            .map(|(session, _)| session.clone())
            .collect()
    }

    /// Frees the conversation for its next turn.
    pub(crate) fn release(&mut self, session_id: &str) -> Option<ActiveTurnState> {
        self.slots.remove(session_id)
    }

    /// Frees the conversation whose turn just ended, and keeps how it ended.
    pub(crate) fn end(&mut self, session_id: &str) -> Option<ActiveTurnState> {
        let state = self.slots.remove(session_id)?;
        self.endings.insert(session_id.to_owned(), state.ending);
        Some(state)
    }

    pub(crate) fn ending(&self, session_id: &str) -> Ending {
        self.endings.get(session_id).copied().unwrap_or_default()
    }

    /// Ends a conversation's setup and frees it when nothing is left running.
    /// True when it was freed.
    pub(crate) fn finish_setup(&mut self, session_id: &str, failed: bool) -> bool {
        self.slots
            .get_mut(session_id)
            .is_some_and(|state| state.finish_setup(failed))
            && self.end(session_id).is_some()
    }
}

/// Reads or changes one conversation's slot. `None` when it has none.
pub(crate) fn with_turn<R>(
    session_id: &str,
    change: impl FnOnce(&mut ActiveTurnState) -> R,
) -> Option<R> {
    turns().get_mut(session_id).map(change)
}

/// Why a conversation cannot take a turn right now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Busy {
    /// It already has a turn running or being set up.
    Turn,
    /// A change to it or to its project is in progress.
    Hold,
    /// Dropbox sync or other storage maintenance holds every conversation.
    Maintenance,
}

/// A conversation's slot between admission and the start of setup. Dropping it
/// before setup begins frees the conversation.
pub(crate) struct TurnAdmission {
    session_id: String,
    admitted: u64,
    begun: bool,
}

impl TurnAdmission {
    /// Hands the slot to setup, which releases it from then on.
    pub(crate) fn begin(mut self) -> u64 {
        self.begun = true;
        self.admitted
    }
}

impl Drop for TurnAdmission {
    fn drop(&mut self) {
        if self.begun {
            return;
        }
        release_unused(&self.session_id, self.admitted);
    }
}

/// Frees a conversation held without a turn of its own. How its latest turn
/// ended still stands, so a message that found it busy meanwhile goes out now.
pub(crate) fn release_unused(session_id: &str, admitted: u64) {
    {
        let mut turns = turns();
        if turns
            .get(session_id)
            .is_none_or(|state| state.admitted != admitted)
        {
            return;
        }
        turns.release(session_id);
    }
    super::queued::settle(session_id);
}

/// Takes the conversation's slot, or refuses at once. This writes nothing and
/// never waits, and it looks at no other conversation.
pub(crate) fn admit_turn(session_id: &str) -> Result<TurnAdmission, Busy> {
    let mut turns = turns();
    if turns.slots.contains_key(session_id) {
        return Err(Busy::Turn);
    }
    if turns.app_hold {
        return Err(Busy::Maintenance);
    }
    if turns.conversation_holds.contains(session_id) {
        return Err(Busy::Hold);
    }
    turns.admitted += 1;
    let admitted = turns.admitted;
    turns.slots.insert(
        session_id.to_owned(),
        ActiveTurnState {
            admitted,
            ..Default::default()
        },
    );
    Ok(TurnAdmission {
        session_id: session_id.to_owned(),
        admitted,
        begun: false,
    })
}

/// Records the project an admitted turn works in. Refused while a change to
/// that project is in progress; the caller then ends the turn as not sent.
pub(crate) fn bind_turn_project(session_id: &str, workspace_id: Option<&str>) -> Result<(), Busy> {
    let mut turns = turns();
    if workspace_id.is_some_and(|id| turns.project_holds.contains(id)) {
        return Err(Busy::Hold);
    }
    if let Some(state) = turns.get_mut(session_id) {
        state.project = TurnProject::Known(workspace_id.map(str::to_owned));
    }
    Ok(())
}

/// Records the further folder an admitted turn works in, so a change to that
/// folder's files, such as a pull, waits for the turn. Refused as
/// `bind_turn_project` is.
pub(crate) fn bind_turn_folder(session_id: &str, folder_id: &str) -> Result<(), Busy> {
    let mut turns = turns();
    if turns.project_holds.contains(folder_id) {
        return Err(Busy::Hold);
    }
    if let Some(state) = turns.get_mut(session_id) {
        state.folder = Some(folder_id.to_owned());
    }
    Ok(())
}

/// What a hold covers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum TurnScope {
    /// Every conversation: restoring a backup, storage maintenance.
    App,
    /// The conversations of one project: changes to its files.
    Project(String),
    /// One conversation: moving or deleting it, changing what it reads.
    Conversation(String),
}

/// Keeps turns out of a scope until dropped.
#[derive(Debug)]
pub(crate) struct TurnHold(TurnScope);

/// Takes a hold, or `None` when a turn in the scope is running or another hold
/// overlaps it. An action on one project looks only at that project's turns.
pub(crate) fn hold_turns(scope: TurnScope) -> Option<TurnHold> {
    let mut turns = turns();
    if turns.app_hold {
        return None;
    }
    match &scope {
        TurnScope::App => {
            if !turns.slots.is_empty()
                || !turns.project_holds.is_empty()
                || !turns.conversation_holds.is_empty()
            {
                return None;
            }
            turns.app_hold = true;
        }
        TurnScope::Project(workspace_id) => {
            if turns.project_holds.contains(workspace_id)
                || turns
                    .slots
                    .values()
                    .any(|state| state.in_project(workspace_id))
            {
                return None;
            }
            turns.project_holds.insert(workspace_id.clone());
        }
        TurnScope::Conversation(session_id) => {
            if turns.conversation_holds.contains(session_id) || turns.slots.contains_key(session_id)
            {
                return None;
            }
            turns.conversation_holds.insert(session_id.clone());
        }
    }
    Some(TurnHold(scope))
}

/// Takes a hold, or refuses with `message` as a conflict the researcher can
/// clear by waiting or stopping the response.
pub(crate) fn hold_turns_or(scope: TurnScope, message: &str) -> WorkbenchResult<TurnHold> {
    hold_turns(scope).ok_or_else(|| WorkbenchError::conflict(message))
}

/// The hold for a change to one conversation's files: its project when it has
/// one, since its files may be the project's own, and otherwise the
/// conversation alone.
pub(crate) fn conversation_files_scope(
    session_id: &str,
    workspace_id: Option<String>,
) -> TurnScope {
    match workspace_id {
        Some(workspace_id) => TurnScope::Project(workspace_id),
        None => TurnScope::Conversation(session_id.to_owned()),
    }
}

impl Drop for TurnHold {
    fn drop(&mut self) {
        let mut turns = turns();
        match &self.0 {
            TurnScope::App => turns.app_hold = false,
            TurnScope::Project(workspace_id) => {
                turns.project_holds.remove(workspace_id);
            }
            TurnScope::Conversation(session_id) => {
                turns.conversation_holds.remove(session_id);
            }
        }
    }
}

/// Whether the conversation could take a turn now.
pub(crate) fn conversation_available(session_id: &str) -> bool {
    let turns = turns();
    !turns.slots.contains_key(session_id)
        && !turns.app_hold
        && !turns.conversation_holds.contains(session_id)
}

/// Whether this conversation's turn is still being set up.
pub(crate) fn turn_in_setup(session_id: &str) -> bool {
    turns()
        .get(session_id)
        .is_some_and(|state| state.setup_in_progress)
}

/// Whether the turn on this thread is still being set up. The thread is
/// recorded before its turn is dispatched, so its tools and events find it.
pub(crate) fn thread_in_setup(thread_id: &str) -> bool {
    turns()
        .slots
        .values()
        .any(|state| state.setup_in_progress && state.thread_id.as_deref() == Some(thread_id))
}

/// How long a native tool request waits for its turn's setup, and how often
/// it looks.
const SETUP_WAIT: std::time::Duration = std::time::Duration::from_secs(30);
const SETUP_POLL: std::time::Duration = std::time::Duration::from_millis(25);

/// Waits until the turn on this thread has finished setup. A native tool
/// request can race the turn/start acknowledgement, and the turn's row and
/// snapshots exist only once setup records them; only this thread's setup
/// counts. Never wait inside a store worker: setup needs one to record the
/// turn.
pub(crate) async fn wait_for_thread_setup(thread_id: &str) -> WorkbenchResult<()> {
    tokio::time::timeout(SETUP_WAIT, async {
        while thread_in_setup(thread_id) {
            tokio::time::sleep(SETUP_POLL).await;
        }
    })
    .await
    .map_err(|_| {
        WorkbenchError::invalid("Conversation setup has not finished; this tool did not run")
    })
}

/// Puts a running turn in a conversation's slot, as a finished setup leaves it.
#[cfg(test)]
pub(crate) fn run_test_turn(session_id: &str, epoch: u64, thread: &str, turn: &str) {
    let admission = admit_turn(session_id).expect("the conversation is free");
    let _ = admission.begin();
    with_turn(session_id, |state| {
        state.epoch = Some(epoch);
        state.thread_id = Some(thread.into());
        state.turn_id = Some(turn.into());
        state.project = TurnProject::Known(None);
    });
}

#[cfg(test)]
mod tests;
