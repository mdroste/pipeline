//! ChatGPT's side of the runtime: one event bridge for each conversation's App
//! Server, and stopping servers that are unused or on quit. What serves every
//! model is in `reconcile.rs` and `interrupt.rs`.

pub(crate) mod account;
pub(crate) mod bridge_events;
#[cfg(test)]
mod bridge_tests;
#[cfg(test)]
mod conversation_servers_tests;
pub(crate) mod requests;
#[cfg(test)]
pub(crate) mod test_server;
pub(crate) mod turn_events;

#[cfg(test)]
pub(crate) use requests::claim_pending_request;
pub(crate) use requests::refuse_unsupported_request;
pub(crate) use requests::validate_pending_request;
use requests::{clear_pending, has_pending, record_pending, remove_pending};

use super::{
    announce_active_turn, close_active_connection, complete_active_turn, has_saved_chat_approval,
    record_ending, spawn_title_generation, stop_connection_tools, turn_has_live_owner, turns,
    turns_on_connection, with_session, RuntimeCommandError, TitleRuntime,
};
use crate::agent_runtime::events::NormalizedEvent;
use crate::workbench::capabilities::ApprovalMode;
use crate::workbench::codex::AppServerSupervisor;
use crate::workbench::live_events;
use crate::workbench::runtime_kind::codex_reopens;
use crate::workbench::store::run_store;
use crate::workbench::store::WorkbenchError;
use serde_json::{json, Value};
use std::collections::HashSet;
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};
use tauri::Emitter;

/// The connections with a live event bridge. Each conversation's App Server has
/// its own bridge, and one ending leaves the others running.
static EVENT_BRIDGES: OnceLock<Mutex<HashSet<u64>>> = OnceLock::new();

fn event_bridges() -> MutexGuard<'static, HashSet<u64>> {
    EVENT_BRIDGES
        .get_or_init(Default::default)
        .lock()
        .unwrap_or_else(|error| error.into_inner())
}

fn bridge_live(epoch: u64) -> bool {
    event_bridges().contains(&epoch)
}

/// Retires a connection's bridge when its event loop ends on any path.
struct Bridge(u64);

impl Bridge {
    fn register(epoch: u64) -> Option<Self> {
        if !event_bridges().insert(epoch) {
            return None;
        }
        clear_pending(epoch);
        Some(Self(epoch))
    }
}

impl Drop for Bridge {
    fn drop(&mut self) {
        event_bridges().remove(&self.0);
    }
}

/// How long a conversation's App Server may sit unused before it is stopped.
const IDLE_APP_SERVER: std::time::Duration = std::time::Duration::from_secs(5 * 60);

/// Checks every half minute for conversations whose App Server sits unused.
fn start_idle_reaper() {
    static STARTED: std::sync::Once = std::sync::Once::new();
    STARTED.call_once(|| {
        tokio::spawn(async {
            let mut interval = tokio::time::interval(std::time::Duration::from_secs(30));
            loop {
                interval.tick().await;
                stop_idle_app_servers(
                    crate::workbench::codex::supervisor_manager(),
                    IDLE_APP_SERVER,
                )
                .await;
            }
        });
    });
}

/// Stops each conversation's App Server that has had no turn, no request
/// waiting and no other use for `idle`. Its bridge is retired first, so a
/// deliberate stop is never reported as a lost connection.
pub(crate) async fn stop_idle_app_servers(
    manager: &crate::workbench::codex::SupervisorManager,
    idle: std::time::Duration,
) -> usize {
    let retired = manager.take_idle(idle, |session, epoch| {
        turns().get(session).is_some() || has_pending(epoch)
    });
    for supervisor in &retired {
        let epoch = supervisor.status().epoch;
        event_bridges().remove(&epoch);
        clear_pending(epoch);
        supervisor.shutdown().await;
    }
    retired.len()
}

/// The connection running this thread's turn: its own conversation's.
pub(super) async fn thread_supervisor(thread_id: &str) -> Option<Arc<AppServerSupervisor>> {
    let epoch = {
        let turns = turns();
        turns
            .session_for_thread(thread_id)
            .and_then(|session| turns.get(session))
            .and_then(|state| state.epoch)
    }?;
    crate::workbench::codex::supervisor_manager()
        .for_epoch(epoch)
        .await
}
pub(crate) use bridge_events::BridgeEvents;

pub(super) async fn reconcile_codex_thread(
    app: &tauri::AppHandle,
    session_id: &str,
) -> Result<bool, RuntimeCommandError> {
    let lookup_session_id = session_id.to_string();
    let (binding, root, harness) = run_store(move |store| {
        Ok::<_, WorkbenchError>((
            store.active_binding(&lookup_session_id)?,
            store.runtime_root(&lookup_session_id)?,
            crate::workbench::research::resolve_harness(&store, &lookup_session_id)?,
        ))
    })
    .await
    .map_err(RuntimeCommandError::from)?;
    // A thread Codex can't reopen still has its open turns read and closed by
    // the caller.
    let Some(binding) = binding.filter(|binding| codex_reopens(&binding.runtime_namespace)) else {
        return Ok(false);
    };
    let Some(approval_mode) = [ApprovalMode::Ask, ApprovalMode::Auto, ApprovalMode::Sandbox]
        .into_iter()
        .find(|mode| {
            binding.harness_fingerprint.as_deref()
                == Some(&mode.codex_fingerprint(&harness.fingerprint))
        })
    else {
        return Ok(false);
    };
    let permission_profile = harness.permission_profile.as_str();
    // A conversation's App Server starts when the conversation needs it: here,
    // when a turn's ending or some of its messages are not recorded yet.
    // Opening a settled conversation starts nothing, and one already connected
    // is reconciled as it is.
    let manager = crate::workbench::codex::supervisor_manager();
    let supervisor = match manager.existing_for(session_id) {
        Some(supervisor) => supervisor,
        None => {
            let open_binding = binding.id.clone();
            let id = session_id.to_string();
            let unsettled = run_store(move |store| {
                Ok(!store.open_provider_turns(&open_binding)?.is_empty()
                    || crate::workbench::codex::turns_owed(&store, &id)?)
            })
            .await
            .map_err(RuntimeCommandError::from)?;
            if !unsettled {
                return Ok(false);
            }
            manager.connect_for(session_id).await?
        }
    };
    ensure_event_bridge(app.clone(), supervisor.clone());
    let root = crate::external_path::system_path(&root)
        .to_string_lossy()
        .into_owned();
    let Some(connection) = supervisor
        .resume_thread(crate::workbench::codex::ResumeThread {
            workbench_session_id: session_id,
            thread_id: &binding.provider_thread_id,
            permissions: permission_profile,
            approval_mode,
            cwd: &root,
            runtime_workspace_roots: vec![root.clone()],
            config: Some(harness.codex_config()),
        })
        .await?
    else {
        // The next message continues on a successor thread.
        return Ok(false);
    };
    let binding_id = connection
        .workbench_binding_id
        .ok_or_else(|| RuntimeCommandError {
            code: "binding_unavailable".to_string(),
            message: "Workspace could not resume the durable conversation binding".to_string(),
            retryable: true,
            recovery: None,
        })?;
    supervisor
        .reconcile_thread(&binding_id, &connection.thread_id)
        .await?;
    reconcile_active_turn(app, &supervisor).await;
    Ok(true)
}

pub(crate) fn ensure_event_bridge(app: tauri::AppHandle, supervisor: Arc<AppServerSupervisor>) {
    let epoch = supervisor.status().epoch;
    let Some(bridge) = Bridge::register(epoch) else {
        return;
    };
    start_idle_reaper();
    let events = supervisor.subscribe();
    let source = BridgeEvents::after_subscription(events, supervisor.status().connected, || {
        supervisor.request_sink()
    });
    if source.is_some() {
        tokio::spawn(watch_connection(supervisor.clone(), app.clone(), epoch));
    }
    tokio::spawn(pump_events(source, supervisor, app, bridge));
}

/// Notices within seconds that a connection ended without saying so, and
/// settles turns whose ending was lost.
async fn watch_connection(supervisor: Arc<AppServerSupervisor>, app: tauri::AppHandle, epoch: u64) {
    let mut interval = tokio::time::interval(std::time::Duration::from_secs(5));
    loop {
        interval.tick().await;
        if !bridge_live(epoch) {
            break;
        }
        if !supervisor.status().connected {
            retire_connection(&supervisor, epoch).await;
            announce_active_turn(&app, None);
            break;
        }
        reconcile_active_turn(&app, &supervisor).await;
    }
}

/// Stops a connection that ended. Transport failure alone does not prove the
/// native process stopped, so it is reaped before its turns give up the
/// account.
async fn retire_connection(supervisor: &AppServerSupervisor, epoch: u64) {
    supervisor.shutdown().await;
    stop_connection_tools(epoch).await;
    close_active_connection(epoch);
}

/// Handles a connection's events in the server's order until it ends.
async fn pump_events(
    source: Option<BridgeEvents>,
    supervisor: Arc<AppServerSupervisor>,
    app: tauri::AppHandle,
    bridge: Bridge,
) {
    let epoch = bridge.0;
    let Some(mut source) = source else {
        // The connection ended before its reader started. Give its turns
        // the same cleanup and notice the watcher would have provided.
        if bridge_live(epoch) {
            retire_connection(&supervisor, epoch).await;
            announce_active_turn(&app, None);
        }
        return;
    };
    while let Some(received) = source.next().await {
        match received {
            Ok(event) => {
                if !bridge_live(epoch) {
                    return;
                }
                if answered_by_host(&supervisor, &app, epoch, &event).await {
                    continue;
                }
                record_event(&supervisor, &app, epoch, &event).await;
                let _ = match event {
                    // Nothing in the app reads these, and some carry a whole
                    // command's output or the turn's cumulative diff.
                    NormalizedEvent::UnknownNotification { .. } => continue,
                    NormalizedEvent::ServerRequest { .. } => {
                        live_events::send(&app, &with_session(event))
                    }
                    event => live_events::publish(&app, &event),
                };
            }
            Err(tokio::sync::broadcast::error::RecvError::Lagged(skipped)) => {
                reconcile_active_turn(&app, &supervisor).await;
                live_events::flush(&app);
                let _ = app.emit(
                    "workbench:event-lagged",
                    json!({"epoch":epoch,"skipped":skipped}),
                );
            }
            Err(tokio::sync::broadcast::error::RecvError::Closed) => {
                retire_connection(&supervisor, epoch).await;
                announce_active_turn(&app, None);
                return;
            }
        }
    }
}

/// Whether the app dealt with this event itself, so neither the turn's records
/// nor the page may see it.
async fn answered_by_host(
    supervisor: &Arc<AppServerSupervisor>,
    app: &tauri::AppHandle,
    epoch: u64,
    event: &NormalizedEvent,
) -> bool {
    // Host-owned side calls (conversation titles) run in their own ephemeral
    // threads; their events must not reach the pending-request registry, turn
    // state, or the frontend.
    if crate::workbench::codex::event_thread_id(event)
        .is_some_and(|thread| supervisor.is_side_thread(thread))
    {
        return true;
    }
    if let NormalizedEvent::ServerRequest {
        request_id,
        method,
        params,
        ..
    } = event
    {
        if method == "item/tool/call" {
            tokio::spawn(run_tool_call(
                supervisor.clone(),
                app.clone(),
                epoch,
                request_id.clone(),
                params.clone(),
            ));
            return true;
        }
    }
    if requests::resolve_autonomous_request(supervisor, event).await
        || refuse_unsupported_request(supervisor, event).await
    {
        return true;
    }
    if let NormalizedEvent::ServerRequest { request_id, .. } = event {
        if has_saved_chat_approval(event).await {
            let _ = supervisor
                .respond_to_server_request(request_id.clone(), Ok(json!({"decision":"accept"})))
                .await;
            return true;
        }
    }
    false
}

/// Runs one of the app's own tools for the model and says when it is done.
async fn run_tool_call(
    supervisor: Arc<AppServerSupervisor>,
    app: tauri::AppHandle,
    epoch: u64,
    request_id: Value,
    params: Value,
) {
    let turn_events = turn_events::CodexTurn {
        events: app.clone(),
        supervisor: supervisor.clone(),
    };
    let response = turn_events::answer_tool_call(params, &turn_events).await;
    let succeeded = response
        .get("success")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let delivered = supervisor.respond_to_tool_call(request_id, response).await;
    let success = succeeded && matches!(delivered, Ok(true));
    let _ = live_events::send(
        &app,
        &json!({"kind":"researchToolCompleted","epoch":epoch,"success":success}),
    );
}

/// Updates what the app keeps about running turns before the page hears of an
/// event.
async fn record_event(
    supervisor: &Arc<AppServerSupervisor>,
    app: &tauri::AppHandle,
    epoch: u64,
    event: &NormalizedEvent,
) {
    crate::workbench::tasks::activity::observe(event);
    turn_events::observe_ended_call(event);
    match event {
        NormalizedEvent::ServerRequest { request_id, .. } => {
            record_pending(request_id, event);
        }
        NormalizedEvent::ServerRequestResolved { request_id, .. } => {
            remove_pending(epoch, request_id);
        }
        NormalizedEvent::ConnectionClosed { epoch, .. } => {
            clear_pending(*epoch);
            retire_connection(supervisor, *epoch).await;
        }
        NormalizedEvent::TurnCompleted {
            epoch,
            thread_id,
            turn_id,
            status,
            ..
        } => {
            crate::workbench::conversation_tools::report_capture(
                app,
                *epoch,
                crate::workbench::conversation_tools::finish(thread_id, turn_id).await,
            );
            record_ending(thread_id, turn_id, status);
            complete_active_turn(*epoch, thread_id, turn_id);
            if status == "completed" {
                spawn_title_generation(
                    app.clone(),
                    TitleRuntime::Codex(supervisor.clone()),
                    thread_id.clone(),
                    turn_id.clone(),
                );
            }
        }
        _ => {}
    }
}

/// Stops ChatGPT conversations for an app exit: every running turn is asked to
/// stop and given a moment to record how it ended, then each App Server is
/// stopped. A turn left open is closed as interrupted on the next launch, and a
/// connection still starting can't hold up the exit: App Server stops by itself
/// when this process ends.
pub(crate) async fn stop_codex_runtime() {
    let stop = stop_codex(crate::workbench::codex::supervisor_manager());
    let _ = tokio::time::timeout(std::time::Duration::from_secs(12), stop).await;
}

pub(crate) async fn stop_codex(manager: &crate::workbench::codex::SupervisorManager) {
    // Conversations stop side by side, so one slow connection costs the exit
    // no more than its own few seconds.
    let mut stopping = tokio::task::JoinSet::new();
    for supervisor in manager.all().await {
        for (thread, turn) in turns_on_connection(supervisor.status().epoch) {
            let supervisor = supervisor.clone();
            stopping.spawn(async move {
                let interrupted = tokio::time::timeout(
                    std::time::Duration::from_secs(3),
                    supervisor.interrupt_turn(&thread, &turn),
                )
                .await;
                if matches!(interrupted, Ok(Ok(()))) {
                    for _ in 0..40 {
                        if !turn_has_live_owner(&thread, &turn) {
                            break;
                        }
                        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
                    }
                }
            });
        }
    }
    while stopping.join_next().await.is_some() {}
    manager.shutdown().await;
    // Quitting is the one stop that reaches every conversation's tools.
    crate::workbench::conversation_tools::stop_all().await;
}

/// Recover each turn's ownership on this connection from authoritative native
/// state after event loss.
async fn reconcile_active_turn(app: &tauri::AppHandle, supervisor: &AppServerSupervisor) {
    let epoch = supervisor.status().epoch;
    for (thread, turn) in turns_on_connection(epoch) {
        // Status only: the heartbeat runs every few seconds for the whole turn,
        // so it must not reread the conversation's items.
        let Ok(recent) = supervisor.recent_turns(&thread).await else {
            continue;
        };
        if let Some(native_turn) = recovered_terminal(&recent, &turn) {
            crate::workbench::conversation_tools::report_capture(
                app,
                epoch,
                crate::workbench::conversation_tools::finish(&thread, &turn).await,
            );
            let status = native_turn["status"].as_str().unwrap_or_default();
            record_ending(&thread, &turn, status);
            complete_active_turn(epoch, &thread, &turn);
            // The same loss that hid completion from the permit owner can hide
            // it from the renderer. Re-emit the authoritative terminal identity.
            let ended = NormalizedEvent::TurnCompleted {
                epoch,
                thread_id: thread,
                turn_id: turn,
                status: native_turn["status"].as_str().unwrap().into(),
                turn: native_turn.clone(),
            };
            let _ = live_events::publish(app, &ended);
        }
    }
}

/// The terminal native turn with this id in a `thread/turns/list` page.
pub(crate) fn recovered_terminal<'a>(recent: &'a Value, turn: &str) -> Option<&'a Value> {
    recent["data"].as_array()?.iter().find(|t| {
        t["id"] == turn
            && matches!(
                t["status"].as_str(),
                Some("completed" | "failed" | "interrupted")
            )
    })
}
