//! Sending a turn to ChatGPT: the conversation's App Server, its thread, and the
//! hand-off after which a message counts as sent.
use super::submission::PreparedTurn;
use super::{
    clear_sent_draft, ensure_event_bridge, with_turn, RuntimeCommandError, SendTurnRequest,
    SendTurnResult, TurnOrigin,
};
use crate::workbench::capabilities::ApprovalMode;
use crate::workbench::codex::{AppServerSupervisor, StartTurnRequest};
use crate::workbench::store::{run_store, WorkbenchError};
use std::sync::Arc;

/// Sends an admitted turn to ChatGPT. `dispatched` is set when the message is
/// about to be written to App Server: a failure before then proves it was not
/// sent.
pub(super) async fn submit_codex(
    app: tauri::AppHandle,
    request: SendTurnRequest,
    turn: PreparedTurn,
    origin: TurnOrigin,
    control: &crate::workbench::runtime::control::Control,
    dispatched: &mut Option<Arc<AppServerSupervisor>>,
) -> Result<SendTurnResult, RuntimeCommandError> {
    let PreparedTurn {
        binding,
        runtime_root,
        prepared,
        runtime,
        locked,
        ..
    } = turn;
    let owner_session = request.session_id.clone();
    let lease = super::local_submission::turn_lease(&request.session_id).await?;
    // The slot outlives setup and is released by this turn's own ending.
    with_turn(&owner_session, |state| state.session_lease = Some(lease));
    let history_session = request.session_id.clone();
    let history_binding = binding.clone();
    let approval_mode = codex_approval_mode(
        ApprovalMode::parse(&runtime["approvalMode"]),
        origin == TurnOrigin::Automation,
        locked,
    );
    let fingerprint = approval_mode.codex_fingerprint(&prepared.effective.fingerprint);
    let history_fingerprint = fingerprint.clone();
    let history_second = request.second.clone();
    // The second model always starts its own thread: it must not continue
    // one that holds another turn's instructions.
    let transferred_history = run_store(move |store| match history_second {
        Some(second) => {
            crate::workbench::history::turn_context(&store, &history_session, Some(&second))
                .map(Some)
        }
        None => crate::workbench::history::codex_context(
            &store,
            &history_session,
            history_binding.as_ref(),
            &history_fingerprint,
        ),
    })
    .await?;
    // Codex runs the model's commands in this folder; a verbatim `\\?\` path
    // would put cmd.exe in C:\Windows. Path checks canonicalize both sides.
    let root = crate::external_path::system_path(&runtime_root)
        .to_string_lossy()
        .into_owned();
    // Each conversation has its own App Server, so another conversation's
    // lost connection or restart cannot end this turn.
    let manager = crate::workbench::codex::supervisor_manager();
    let mut supervisor = manager.connect_for(&owner_session).await?;
    // An automation waits here for a sign-in left open in the browser, and
    // Stop still ends it. One that works closes this App Server; while the
    // lease is held, the next stays open.
    let mut account_lease = control
        .preflight(async { supervisor.account_lease().await.map_err(Into::into) })
        .await?;
    if !supervisor.status().connected {
        supervisor = manager.connect_for(&owner_session).await?;
        account_lease = supervisor.account_lease().await?;
    }
    with_turn(&owner_session, |state| state.account_lease = account_lease);
    with_turn(&owner_session, |state| {
        state.epoch = Some(supervisor.status().epoch)
    });
    ensure_event_bridge(app, supervisor.clone());
    let connection = open_thread(
        &supervisor,
        &request,
        binding,
        transferred_history,
        &prepared,
        root,
        approval_mode,
    )
    .await?;
    with_turn(&owner_session, |state| {
        state.thread_id = Some(connection.thread_id.clone())
    });
    let binding_id =
        connection
            .workbench_binding_id
            .clone()
            .ok_or_else(|| RuntimeCommandError {
                code: "binding_unavailable".to_string(),
                message: "Workspace could not establish a durable conversation binding".to_string(),
                retryable: true,
                recovery: None,
            })?;
    let sent_text = request.text.clone();
    let turn_request = StartTurnRequest {
        workbench_binding_id: binding_id.clone(),
        thread_id: connection.thread_id.clone(),
        text: request.text,
        client_user_message_id: request.client_submission_id.clone(),
        model: request.model,
        effort: request.effort,
    };
    let (turn_id, model) = dispatch_codex_turn(
        &supervisor,
        &owner_session,
        control,
        turn_request,
        fingerprint,
        connection.instruction_sources,
        dispatched,
    )
    .await?;
    // A resumed thread reports its default, which a turn can override.
    let answer_model = model.unwrap_or(connection.model);
    let snapshot_binding = binding_id.clone();
    let snapshot_submission = request.client_submission_id.clone();
    let config_snapshot = prepared.config_snapshot_id;
    let context_snapshot = prepared.context_snapshot_id;
    let model_turn = turn_id.clone();
    run_store(move |store| {
        store.attach_turn_snapshots(
            &snapshot_binding,
            &snapshot_submission,
            &config_snapshot,
            &context_snapshot,
        )?;
        // Only names the answers' model: a sent message never fails on it.
        if let Err(error) = store.record_turn_model(&snapshot_binding, &model_turn, &answer_model) {
            eprintln!(
                "Couldn't record the conversation turn's model: {}",
                error.message
            );
        }
        Ok(())
    })
    .await?;

    let draft_cleared = if origin != TurnOrigin::Composer {
        false
    } else {
        let session_id = request.session_id;
        let submission = request.client_submission_id;
        run_store(move |store| clear_sent_draft(&store, &session_id, &sent_text, &submission))
            .await
            .unwrap_or(false)
    };
    Ok(SendTurnResult {
        epoch: supervisor.status().epoch,
        thread_id: connection.thread_id,
        turn_id,
        draft_cleared,
    })
}

/// A failed setup is a definite non-send until the handoff to App Server.
/// Once handed off, wait for acknowledgement even if Stop arrives.
pub(crate) async fn dispatch_codex_turn(
    supervisor: &Arc<AppServerSupervisor>,
    session: &str,
    control: &crate::workbench::runtime::control::Control,
    request: StartTurnRequest,
    fingerprint: String,
    instruction_sources: Vec<String>,
    dispatched: &mut Option<Arc<AppServerSupervisor>>,
) -> Result<(String, Option<String>), RuntimeCommandError> {
    control
        .preflight(async { supervisor.validate_turn(&request).await.map_err(Into::into) })
        .await?;
    // Save the harness before sending so an uncertain delivery can be reconciled.
    let binding = request.workbench_binding_id.clone();
    run_store(move |store| store.set_binding_harness(&binding, &fingerprint, &instruction_sources))
        .await?;
    control.check()?;
    crate::usage_allowance::subscription_dispatch().map_err(WorkbenchError::invalid)?;
    control.check()?;
    *dispatched = Some(supervisor.clone());
    Ok(supervisor
        .dispatch_turn(request, |turn| {
            with_turn(session, |state| state.turn_id = Some(turn.to_owned()));
        })
        .await?)
}

/// The approval mode of a ChatGPT turn. A project with files locked for
/// assistants runs it in the sandbox. An automation's turn keeps the
/// conversation's saved mode, so it continues the conversation's own thread,
/// except that Auto becomes Sandbox only: an automation never gains automatic
/// approval review. Nobody can answer a request during a step, so a request
/// under Ask stops the step for the researcher.
pub(crate) fn codex_approval_mode(
    saved: Option<ApprovalMode>,
    automated: bool,
    locked: bool,
) -> ApprovalMode {
    match saved.unwrap_or_default() {
        _ if locked => ApprovalMode::Sandbox,
        ApprovalMode::Auto if automated => ApprovalMode::Sandbox,
        mode => mode,
    }
}

/// Continues the bound thread, or starts a successor seeded with the app's own
/// history when there is nothing to continue. Binding the successor retires the
/// old thread. Only `resume_thread`'s definite answers lead here, so an
/// unconfirmed send is never repeated on a new thread.
pub(crate) async fn open_thread(
    supervisor: &crate::workbench::codex::AppServerSupervisor,
    request: &SendTurnRequest,
    binding: Option<crate::workbench::store::SessionBinding>,
    transferred_history: Option<String>,
    prepared: &crate::workbench::research::PreparedHarness,
    root: String,
    approval_mode: ApprovalMode,
) -> Result<crate::workbench::codex::ThreadConnection, RuntimeCommandError> {
    let effective = &prepared.effective;
    let permission_profile = effective.permission_profile.as_str();
    let config = || Some(effective.codex_config());
    if let Some(binding) = binding.filter(|_| transferred_history.is_none()) {
        let resumed = supervisor
            .resume_thread(crate::workbench::codex::ResumeThread {
                workbench_session_id: &request.session_id,
                thread_id: &binding.provider_thread_id,
                permissions: permission_profile,
                approval_mode,
                cwd: &root,
                runtime_workspace_roots: vec![root.clone()],
                config: config(),
            })
            .await?;
        if let Some(connection) = resumed {
            return Ok(connection);
        }
    }
    let history = match transferred_history {
        Some(history) => history,
        None => {
            let session = request.session_id.clone();
            run_store(move |store| crate::workbench::history::recent_context(&store, &session))
                .await?
        }
    };
    Ok(supervisor
        .start_thread(crate::workbench::codex::StartThreadRequest {
            base_instructions: effective.preset.base_instructions.clone(),
            workbench_session_id: request.session_id.clone(),
            cwd: root.clone(),
            runtime_workspace_roots: vec![root],
            permissions: permission_profile.to_string(),
            approval_mode,
            developer_instructions: format!("{}\n{}", effective.developer_instructions, history),
            model: request.model.clone(),
            effort: request.effort.clone(),
            dynamic_tools: effective.dynamic_tools.clone(),
            config: config(),
        })
        .await?)
}

#[cfg(test)]
mod tests;
