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
mod tests {
    use super::*;

    /// A message queued to follow another is the researcher's own, so it keeps
    /// the access they chose. Only an automation's turn gives it up.
    #[test]
    fn a_queued_message_keeps_the_saved_approvals_and_an_automation_does_not() {
        use super::super::submission::{codex_approval_mode, kept_approval_mode};
        use crate::workbench::capabilities::ApprovalMode;
        for saved in [ApprovalMode::Ask, ApprovalMode::Auto, ApprovalMode::Sandbox] {
            for origin in [TurnOrigin::Composer, TurnOrigin::FollowUp] {
                assert_eq!(kept_approval_mode(origin, Some(saved)), Some(saved));
                let automation = origin == TurnOrigin::Automation;
                assert_eq!(codex_approval_mode(Some(saved), automation, false), saved);
            }
            assert_eq!(
                kept_approval_mode(TurnOrigin::Automation, Some(saved)),
                None
            );
        }
        assert_eq!(TurnOrigin::of(false, true), TurnOrigin::FollowUp);
    }
    use crate::test_support::{disposable_workspace, exclusive_turn_state};
    use crate::workbench::store::{CreateSessionRequest, Store};
    use std::time::Duration;

    fn conversation(store: &Store, title: &str, draft: &str) -> String {
        let created = store
            .create_session(CreateSessionRequest {
                workspace_id: None,
                title: title.into(),
                operation_id: format!("active-turn-{}", title.replace(' ', "-")),
            })
            .unwrap();
        store
            .update_session(UpdateSessionRequest {
                session_id: created.record.id.clone(),
                expected_revision: created.record.revision,
                operation_id: format!("active-turn-draft-{}", title.replace(' ', "-")),
                title: None,
                draft: Some(draft.into()),
                overrides: None,
                archived: None,
                preset_id: None,
                paper_id: None,
                clear_paper: None,
            })
            .unwrap();
        created.record.id
    }

    fn send(session_id: &str, submission: &str, text: &str) -> SendTurnRequest {
        SendTurnRequest {
            session_id: session_id.into(),
            text: text.into(),
            client_submission_id: submission.into(),
            model: None,
            effort: None,
            expected_primary: None,
            second: None,
            queued: None,
        }
    }

    fn task(session_id: &str, cursor: &str) -> crate::workbench::tasks::TaskBinding {
        crate::workbench::tasks::TaskBinding {
            session_id: session_id.into(),
            workspace_id: None,
            cursor: cursor.into(),
            harness_fingerprint: String::new(),
            connection_id: None,
            runtime_root: String::new(),
            root_identity: String::new(),
            permission_profile: None,
            preset_id: None,
            access: None,
            reach: None,
            follows: false,
        }
    }

    #[tokio::test]
    async fn the_active_turn_query_reports_the_owner_through_the_database_gate() {
        let _turn = exclusive_turn_state().await;
        let store = disposable_workspace();
        let session = conversation(&store, "Tariff paper", "");
        assert_eq!(active_turns().await, vec![]);

        let permit = admit_turn(&session).unwrap();
        begin_turn_setup(session.clone(), TurnOrigin::Composer, permit);
        let setup = serde_json::to_value(active_turns().await).unwrap();
        assert_eq!(
            setup,
            json!([{
                "sessionId": session,
                "workspaceId": null,
                "title": "Tariff paper",
                "threadId": null,
                "turnId": null,
                "epoch": null,
                "setup": true,
                "runtime": "codex",
                "automated": false,
                "composer": true
            }])
        );

        // The query reads the conversation through the shared gate, so it waits
        // for whole-store work the same way every other store read does.
        let exclusive = DATABASE_GATE.write().await;
        let mut gated = Box::pin(active_turn(&session));
        assert!(
            tokio::time::timeout(Duration::from_millis(50), gated.as_mut())
                .await
                .is_err()
        );
        drop(exclusive);
        assert_eq!(gated.await.unwrap().title.as_deref(), Some("Tariff paper"));

        accept_local_turn(&session, 7, "api-thread", "api-turn");
        let accepted = active_turn(&session).await.unwrap();
        assert_eq!(accepted.thread_id.as_deref(), Some("api-thread"));
        assert_eq!(accepted.turn_id.as_deref(), Some("api-turn"));
        assert_eq!(accepted.epoch, Some(7));
        assert!(accepted.setup);

        finish_turn_setup(&session, false);
        assert!(!active_turn(&session).await.unwrap().setup);

        finish_local_turn(7, "api-thread", "api-turn");
        assert_eq!(active_turns().await, vec![]);
        assert!(admit_turn(&session).is_ok());
    }

    #[tokio::test]
    async fn the_active_turn_names_a_runtime_and_automation_for_every_origin() {
        let _turn = exclusive_turn_state().await;
        let store = disposable_workspace();
        let session = conversation(&store, "Automated run", "");
        let record = store.session_snapshot(&session).unwrap().session;
        store
            .update_session(UpdateSessionRequest {
                session_id: session.clone(),
                expected_revision: record.revision,
                operation_id: "active-turn-runtime".into(),
                title: None,
                draft: None,
                overrides: Some(json!({"runtime": "claude"})),
                archived: None,
                preset_id: None,
                paper_id: None,
                clear_paper: None,
            })
            .unwrap();
        for (origin, automated, composer) in [
            (TurnOrigin::Automation, true, false),
            (TurnOrigin::FollowUp, false, false),
            (TurnOrigin::Composer, false, true),
        ] {
            let permit = admit_turn(&session).unwrap();
            begin_turn_setup(session.clone(), origin, permit);
            let turn = active_turn(&session).await.unwrap();
            assert_eq!(turn.runtime, "claude");
            assert_eq!((turn.automated, turn.composer), (automated, composer));
            finish_turn_setup(&session, true);
            assert_eq!(active_turn(&session).await, None);
        }
    }

    #[tokio::test]
    async fn an_idea_team_occupies_only_its_own_conversation() {
        let _turn = exclusive_turn_state().await;
        let store = disposable_workspace();
        let team = conversation(&store, "Idea team", "");
        let other = conversation(&store, "Another conversation", "");
        let permit = research_team_permit(team.clone(), None, None).unwrap();
        let turn = active_turn(&team).await.unwrap();
        assert_eq!(turn.session_id, team);
        assert!(turn.automated && !turn.composer && !turn.setup);
        assert_eq!(turn.turn_id, None);
        assert!(!super::super::turns::turn_in_setup(&team));
        assert!(research_team_permit(team.clone(), None, None).is_err());
        let refused = submit_turn(
            None,
            send(&team, "submission-during-team", "Question"),
            None,
            Default::default(),
        )
        .await
        .unwrap_err();
        assert_eq!(refused.code, "turn_busy");

        // Another conversation is admitted while the team runs: its send gets
        // as far as setup and stops only for want of a runtime.
        let elsewhere = Box::pin(submit_turn(
            None,
            send(&other, "submission-beside-team", "Question"),
            None,
            Default::default(),
        ))
        .await
        .unwrap_err();
        assert_eq!(elsewhere.code, "turn_not_sent");
        assert!(active_turn(&team).await.is_some());

        drop(permit);
        assert_eq!(active_turns().await, vec![]);
        assert!(admit_turn(&team).is_ok());
    }

    #[tokio::test]
    async fn an_idle_files_session_admits_a_project_turn_and_a_running_command_names_itself() {
        let _turn = exclusive_turn_state().await;
        let store = disposable_workspace();
        let folder = tempfile::tempdir().unwrap();
        let ws = store
            .create_workspace(crate::workbench::store::CreateWorkspaceRequest {
                name: "Interpreter project".into(),
                root: Some(folder.path().to_string_lossy().into_owned()),
                operation_id: "interpreter-project".into(),
            })
            .unwrap()
            .record
            .id;
        let session = store
            .create_session(CreateSessionRequest {
                workspace_id: Some(ws.clone()),
                title: "Beside the interpreter".into(),
                operation_id: "interpreter-conversation".into(),
            })
            .unwrap()
            .record
            .id;
        let root = crate::workbench::project::root(&store, &ws).unwrap();
        let submit = |submission: &str| {
            Box::pin(submit_turn(
                None,
                send(&session, submission, "Question"),
                None,
                Default::default(),
            ))
        };
        {
            let _running = crate::workbench::research::console::open_test_session(&ws, &root, true);
            let refused = submit("submission-interpreter-running").await.unwrap_err();
            assert!(
                refused.message.starts_with(
                    "The Files interpreter session in this project is running a command."
                ),
                "{refused:?}"
            );
        }
        let _idle = crate::workbench::research::console::open_test_session(&ws, &root, false);
        // Admitted: the send stops only for want of a runtime.
        let sent = submit("submission-interpreter-idle").await.unwrap_err();
        assert_eq!(sent.code, "turn_not_sent", "{sent:?}");
        assert!(sent.message.contains("desktop runtime"), "{sent:?}");
        assert_eq!(active_turns().await, vec![]);
    }

    #[tokio::test]
    async fn a_message_waits_for_a_sync_pass_and_an_automation_does_not() {
        use super::super::{hold_turns, submission::admit_message, Busy, TurnScope};
        let _turn = exclusive_turn_state().await;
        let control = Default::default();
        let pass = hold_turns(TurnScope::App).unwrap();
        let wait = Duration::from_millis(60);
        let refused = admit_message("waiting", wait, &control).await;
        assert_eq!(
            serde_json::to_value(refused.err().unwrap()).unwrap()["code"],
            "turn_busy",
            "a pass that never ends still answers"
        );
        let (admitted, ()) = tokio::join!(
            admit_message("waiting", Duration::from_secs(5), &control),
            async {
                tokio::time::sleep(Duration::from_millis(60)).await;
                drop(pass);
            }
        );
        let admitted = admitted.unwrap();
        // The conversation's own turn is refused without waiting.
        let started = std::time::Instant::now();
        assert!(admit_message("waiting", Duration::from_secs(5), &control)
            .await
            .is_err());
        assert!(started.elapsed() < Duration::from_secs(1));
        drop(admitted);
        let _pass = hold_turns(TurnScope::App).unwrap();
        assert_eq!(admit_turn("waiting").err(), Some(Busy::Maintenance));
    }

    #[tokio::test]
    async fn a_send_to_a_busy_conversation_is_refused_at_once_and_changes_nothing() {
        let _turn = exclusive_turn_state().await;
        let store = disposable_workspace();
        let busy = conversation(&store, "Busy", "Earlier draft");
        let before = store.conversation_snapshot(&busy).unwrap();

        let permit = admit_turn(&busy).unwrap();
        begin_turn_setup(busy.clone(), TurnOrigin::Composer, permit);
        let first = active_turn(&busy).await.unwrap();
        let refused = tokio::time::timeout(
            Duration::from_secs(2),
            Box::pin(submit_turn(
                None,
                send(&busy, "submission-refused", "Second question"),
                None,
                Default::default(),
            )),
        )
        .await
        .expect("a busy conversation must refuse the send, not make it wait")
        .unwrap_err();
        let refused = serde_json::to_value(refused).unwrap();
        assert_eq!(refused["code"], "turn_busy");
        assert_eq!(refused["retryable"], true);

        // An automation's send is still reported as its own kind of busy.
        let (_stop, stopped) = tokio::sync::watch::channel(false);
        let busy_task = Box::pin(submit_turn(
            None,
            send(&busy, "submission-task", "Scheduled question"),
            Some(task(&busy, "")),
            crate::workbench::runtime::control::Control(Some(stopped)),
        ))
        .await
        .unwrap_err();
        assert_eq!(
            serde_json::to_value(busy_task).unwrap()["code"],
            "task_busy"
        );

        let after = store.conversation_snapshot(&busy).unwrap();
        assert_eq!(after.session.draft, "Earlier draft");
        assert_eq!(after.session.revision, before.session.revision);
        assert!(after.turns.is_empty());
        assert_eq!(
            active_turn(&busy).await.unwrap(),
            first,
            "a refusal leaves the running turn's state alone"
        );

        finish_turn_setup(&busy, true);
        let unsent = serde_json::to_value(
            Box::pin(submit_turn(
                None,
                send(&busy, "submission-admitted", "Second question"),
                None,
                Default::default(),
            ))
            .await
            .unwrap_err(),
        )
        .unwrap();
        assert_eq!(
            unsent["code"], "turn_not_sent",
            "once free, the same send reaches setup and stops only for want of a runtime"
        );
        assert_eq!(
            store.session_snapshot(&busy).unwrap().session.draft,
            "Second question"
        );
        assert_eq!(active_turn(&busy).await, None);

        // A follow-up whose binding went stale is refused before anything is
        // written, so it is reported as definitely not sent.
        let stale = Box::pin(submit_turn(
            None,
            send(&busy, "submission-stale", "Scheduled question"),
            Some(task(&busy, "stale")),
            Default::default(),
        ))
        .await
        .unwrap_err();
        assert!(super::super::definitely_not_sent(&stale));
        assert_eq!(stale.code, "turn_not_sent");
        assert_eq!(active_turn(&busy).await, None);
    }

    /// Which turns have someone to ask is read from this origin, so it must be
    /// what the send itself records.
    #[tokio::test]
    async fn a_queued_message_is_admitted_as_the_researchers_own_and_a_step_is_not() {
        let _turn = exclusive_turn_state().await;
        let store = disposable_workspace();
        let session = conversation(&store, "Queued origin", "");
        for (automated, expected) in [
            (false, TurnOrigin::FollowUp),
            (true, TurnOrigin::Automation),
        ] {
            let (_stop, stopped) = tokio::sync::watch::channel(false);
            let mut request = send(&session, &format!("submission-queued-{automated}"), "Next");
            request.queued = (!automated).then_some(super::super::QueuedTurn {
                connection: crate::connections::ConnectionId::Chatgpt,
                workspace_id: None,
            });
            let binding =
                automated.then(|| crate::workbench::tasks::binding(&store, &session).unwrap());
            let sending = tokio::spawn(Box::pin(submit_turn(
                None,
                request,
                binding,
                crate::workbench::runtime::control::Control(automated.then_some(stopped)),
            )));
            let mut origin = None;
            while origin.is_none() && !sending.is_finished() {
                origin = with_turn(&session, |state| {
                    state.owner.as_ref().map(|owner| owner.origin)
                })
                .flatten();
                tokio::task::yield_now().await;
            }
            assert_eq!(origin, Some(expected));
            let unsent = sending.await.unwrap().unwrap_err();
            assert!(unsent.message.contains("desktop runtime"), "{unsent:?}");
        }
    }

    #[tokio::test]
    async fn a_command_can_be_remembered_whenever_the_researcher_is_there_to_ask() {
        let _turn = exclusive_turn_state().await;
        for (origin, expected) in [
            (TurnOrigin::Composer, true),
            (TurnOrigin::FollowUp, true),
            (TurnOrigin::Automation, false),
        ] {
            let permit = admit_turn("remembered").unwrap();
            begin_turn_setup("remembered".into(), origin, permit);
            with_turn("remembered", |state| {
                state.epoch = Some(3);
                state.thread_id = Some("remembered-thread".into());
            });
            let request = NormalizedEvent::ServerRequest {
                epoch: 3,
                request_id: json!(5),
                method: "item/commandExecution/requestApproval".into(),
                params: json!({"threadId":"remembered-thread","turnId":"turn","itemId":"item",
                    "command":"make tables","cwd":std::env::temp_dir()}),
            };
            let shown = serde_json::to_value(with_session(request)).unwrap();
            assert_eq!(shown["canRemember"], expected, "{origin:?}");
            finish_turn_setup("remembered", true);
        }
    }

    /// Sync brings a project's further folder without its place on this
    /// computer. Nothing may run in another folder instead.
    #[tokio::test]
    async fn a_send_names_the_working_folder_that_is_not_on_this_computer() {
        let _turn = exclusive_turn_state().await;
        let store = disposable_workspace();
        let temp = tempfile::tempdir().unwrap();
        let (paper, code) = (temp.path().join("paper"), temp.path().join("code"));
        std::fs::create_dir(&paper).unwrap();
        std::fs::create_dir(&code).unwrap();
        let project = store
            .create_workspace(crate::workbench::store::CreateWorkspaceRequest {
                name: "Away".into(),
                root: Some(paper.to_string_lossy().into_owned()),
                operation_id: "away-project".into(),
            })
            .unwrap()
            .record
            .id;
        let folder = store
            .add_project_folder(crate::workbench::store::AddFolderRequest {
                workspace_id: project.clone(),
                root: code.to_string_lossy().into_owned(),
                name: Some("Code".into()),
                operation_id: "away-folder".into(),
            })
            .unwrap()
            .id;
        let session = store
            .create_session(CreateSessionRequest {
                workspace_id: Some(project),
                title: "Works in Code".into(),
                operation_id: "away-conversation".into(),
            })
            .unwrap()
            .record
            .id;
        crate::workbench::project::conversation_copy::work_in(&store, &session, Some(&folder))
            .unwrap();
        let refused = |label: &'static str| {
            Box::pin(submit_turn(
                None,
                send(&session, label, "Question"),
                None,
                Default::default(),
            ))
        };
        std::fs::remove_dir(&code).unwrap();
        let away = refused("submission-away").await.unwrap_err();
        assert_eq!(away.code, "turn_not_sent");
        assert!(away.message.contains("Code can't be found"), "{away:?}");
        store
            .connection()
            .unwrap()
            .execute(
                "UPDATE workspaces SET root=NULL,root_identity=NULL WHERE id=?1",
                [&folder],
            )
            .unwrap();
        let unset = refused("submission-unset").await.unwrap_err();
        assert_eq!(unset.code, "turn_not_sent");
        assert!(unset.message.contains("Code isn't set up"), "{unset:?}");
        assert!(store
            .session_snapshot(&session)
            .unwrap()
            .session
            .draft
            .is_empty());
        assert_eq!(active_turn(&session).await, None);
    }

    #[tokio::test]
    async fn the_primary_connection_and_revision_are_checked_before_touching_the_draft() {
        let _turn = exclusive_turn_state().await;
        let store = disposable_workspace();
        let session = conversation(&store, "Saved choice", "Keep this");
        let before = store.session_snapshot(&session).unwrap().session;
        for (runtime, revision) in [("local", before.revision), ("codex", before.revision - 1)] {
            let request = serde_json::from_value(json!({
                "sessionId":session,"text":"Local only","clientSubmissionId":"submission-primary",
                "expectedPrimary":{"runtime":runtime,"revision":revision}
            }))
            .unwrap();
            let error = Box::pin(submit_turn(None, request, None, Default::default()))
                .await
                .unwrap_err();
            assert_eq!(error.code, "turn_not_sent");
            assert!(error.message.contains("changed"));
            let after = store.session_snapshot(&session).unwrap().session;
            assert_eq!(after.revision, before.revision);
            assert_eq!(after.draft, before.draft);
        }
    }

    #[tokio::test]
    async fn a_generated_primary_response_leaves_the_addressed_draft_intact() {
        let _turn = exclusive_turn_state().await;
        let store = disposable_workspace();
        let session = conversation(&store, "Second opinion", "Keep this");
        let revision = store.session_snapshot(&session).unwrap().session.revision;
        let before = store
            .update_session(
                serde_json::from_value(json!({
                    "sessionId":session,"expectedRevision":revision,"operationId":"address-draft",
                    "draft":"Keep this","overrides":{"secondModel":{"runtime":"claude"},
                        "draftRecipient":{"to":"second","expected":{"runtime":"claude"}}}
                }))
                .unwrap(),
            )
            .unwrap()
            .record;
        let request: SendTurnRequest = serde_json::from_value(json!({
            "sessionId":session,"text":"Respond to Claude","clientSubmissionId":"submission-reply",
            "expectedPrimary":{"runtime":"codex","revision":before.revision,"generatedReply":true}
        }))
        .unwrap();
        assert!(request.keeps_draft());
        assert!(request.check_primary(&json!({"runtime":"local"})).is_err());
        assert!(request.check_primary(&json!({"model":"changed"})).is_err());
        let error = Box::pin(submit_turn(None, request, None, Default::default()))
            .await
            .unwrap_err();
        assert_eq!(error.code, "turn_not_sent");
        assert!(error.message.contains("desktop runtime"));
        let after = store.session_snapshot(&session).unwrap().session;
        assert_eq!(after.overrides, before.overrides);
        assert_eq!(after.draft, before.draft);
        assert!(super::super::clear_sent_draft(&store, &session, "Keep this", "reply").unwrap());
        let cleared = store.session_snapshot(&session).unwrap().session;
        assert!(cleared.draft.is_empty());
        assert!(cleared.overrides.get("draftRecipient").is_none());
        assert_eq!(
            cleared.overrides["secondModel"],
            before.overrides["secondModel"]
        );
    }

    #[tokio::test]
    async fn a_claude_send_that_fails_in_setup_is_reported_as_not_sent() {
        let _turn = exclusive_turn_state().await;
        let store = disposable_workspace();
        let session = conversation(&store, "Claude setup", "Saved question");
        let record = store.session_snapshot(&session).unwrap().session;
        store
            .update_session(UpdateSessionRequest {
                session_id: session.clone(),
                expected_revision: record.revision,
                operation_id: "claude-setup-runtime".into(),
                title: None,
                draft: None,
                overrides: Some(json!({"runtime": "claude"})),
                archived: None,
                preset_id: None,
                paper_id: None,
                clear_paper: None,
            })
            .unwrap();
        let failed = Box::pin(submit_turn(
            None,
            send(&session, "submission-claude-setup", "Saved question"),
            None,
            Default::default(),
        ))
        .await
        .unwrap_err();
        assert_eq!(
            serde_json::to_value(failed).unwrap()["code"],
            "turn_not_sent"
        );
        assert_eq!(active_turn(&session).await, None);
    }

    #[test]
    fn a_turn_belongs_to_the_automation_page_only_when_an_automation_sent_it() {
        assert_eq!(TurnOrigin::of(false, false), TurnOrigin::Composer);
        assert_eq!(TurnOrigin::of(false, true), TurnOrigin::FollowUp);
        assert_eq!(TurnOrigin::of(true, false), TurnOrigin::Automation);
        assert_eq!(TurnOrigin::of(true, true), TurnOrigin::Automation);
    }

    #[tokio::test]
    async fn a_pending_request_names_the_conversation_running_its_thread() {
        let _turn = exclusive_turn_state().await;
        for (session, thread) in [("session-a", "thread-a"), ("session-b", "thread-b")] {
            let permit = admit_turn(session).unwrap();
            begin_turn_setup(session.into(), TurnOrigin::Automation, permit);
            with_turn(session, |state| state.thread_id = Some(thread.into()));
        }
        let request = |thread: &str| NormalizedEvent::ServerRequest {
            epoch: 3,
            request_id: json!(5),
            method: "item/fileChange/requestApproval".into(),
            params: json!({"threadId": thread, "turnId": "turn"}),
        };
        let session = |event: NormalizedEvent| serde_json::to_value(with_session(event)).unwrap();
        let named = session(request("thread-a"));
        assert_eq!(named["sessionId"], "session-a");
        assert_eq!(named["kind"], "serverRequest");
        assert_eq!(named["requestId"], 5);
        assert_eq!(named["params"]["threadId"], "thread-a");
        assert_eq!(session(request("thread-b"))["sessionId"], "session-b");
        assert_eq!(session(request("thread-c"))["sessionId"], Value::Null);
        for session in ["session-a", "session-b"] {
            finish_turn_setup(session, true);
        }
    }

    #[test]
    fn a_pending_request_reaches_the_card_as_an_app_record() {
        let event = NormalizedEvent::ServerRequest {
            epoch: 3,
            request_id: json!(5),
            method: "item/fileChange/requestApproval".into(),
            params: json!({"threadId": "t", "turnId": "u", "grantRoot": "/output"}),
        };
        let pending = serde_json::to_value(with_session(event)).unwrap();
        assert_eq!(pending["kind"], "serverRequest");
        assert_eq!(pending["details"]["type"], "fileChange");
        assert_eq!(pending["details"]["grantRoot"], "/output");
        assert_eq!(pending["details"]["declineDecision"], "decline");
    }
}
