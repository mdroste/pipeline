//! Provider-neutral admission, preparation, dispatch and acknowledgement.
use super::codex::ensure_event_bridge;
use super::{
    admit_turn, announce_active_turn, begin_turn_setup, bind_turn_folder, bind_turn_project,
    clear_sent_draft, close_active_connection, conversation_available, finish_turn_setup,
    with_turn, Busy, RuntimeCommandError, SendTurnRequest, SendTurnResult, TurnAdmission,
    TurnOrigin,
};
use crate::agent_runtime::codex::CHATGPT_UNREACHABLE;
use crate::workbench::capabilities::ApprovalMode;
use crate::workbench::codex::{AppServerSupervisor, StartTurnRequest};
use crate::workbench::runtime_kind::{chosen_approval_mode, chosen_connection, claude_sign_in};
use crate::workbench::store::run_store;
use crate::workbench::store::{Store, UpdateSessionRequest, WorkbenchError};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// How long a message waits for Dropbox sync, or other storage maintenance,
/// that began before it was sent. A pass normally takes well under a second.
const MAINTENANCE_WAIT: Duration = Duration::from_secs(10);

/// Whether this conversation could take an automation's turn now. No other
/// conversation's turn counts.
pub(crate) fn task_turn_available(session_id: &str) -> bool {
    conversation_available(session_id)
}

/// The refusal for a conversation that cannot take a turn right now.
fn refused(automated: bool, busy: Busy) -> RuntimeCommandError {
    let (code, message) = match (automated, busy) {
        (true, Busy::Turn) => (
            "task_busy",
            "task_busy: The conversation is running another turn",
        ),
        (true, Busy::Hold) => ("task_busy", "task_busy: The conversation is being changed"),
        (true, Busy::Maintenance) => (
            "task_busy",
            "task_busy: Dropbox sync or storage maintenance is running",
        ),
        (false, Busy::Turn) => (
            TURN_BUSY,
            "A response is still running in this conversation",
        ),
        (false, Busy::Hold) => (
            TURN_BUSY,
            "A change to this conversation or its project is still in progress",
        ),
        (false, Busy::Maintenance) => (
            TURN_BUSY,
            "Pipeline is syncing with Dropbox or updating its storage. Try again in a moment.",
        ),
    };
    RuntimeCommandError {
        code: code.into(),
        message: message.into(),
        retryable: true,
        recovery: None,
    }
}

/// Admits a researcher's message, letting a pass that already holds the store
/// finish first: sync runs by itself, so it must not turn a message away.
/// Everything else that keeps the conversation busy refuses it at once.
pub(super) async fn admit_message(
    session_id: &str,
    wait: Duration,
    control: &crate::workbench::runtime::control::Control,
) -> Result<TurnAdmission, RuntimeCommandError> {
    let deadline = Instant::now() + wait;
    loop {
        match admit_turn(session_id) {
            Err(Busy::Maintenance) if Instant::now() < deadline => {
                tokio::time::sleep(Duration::from_millis(25)).await;
                control.check()?;
            }
            admitted => return admitted.map_err(|busy| refused(false, busy)),
        }
    }
}

/// Records the project an admitted turn works in, before anything is written,
/// so a change to that project's files waits for it. A change already in
/// progress there refuses the send the way a busy conversation does. Turns in
/// other projects never look at this.
async fn bind_project(
    request: &SendTurnRequest,
    automated: bool,
) -> Result<(), RuntimeCommandError> {
    let session = request.session_id.clone();
    let (saved, folder) = run_store(move |store| {
        let snapshot = store.session_snapshot(&session)?;
        Ok((snapshot.session, snapshot.folder))
    })
        .await
        .and_then(|(saved, folder)| {
            if let Some(primary) = &request.expected_primary {
                if saved.revision != primary.revision {
                    return Err(WorkbenchError::conflict(
                        "This conversation changed. Check the connection and draft before sending again.",
                    ));
                }
                request.check_primary(&saved.overrides)?;
            }
            if let Some(queued) = &request.queued {
                if queued.workspace_id != saved.workspace_id {
                    return Err(WorkbenchError::conflict(super::QUEUED_FOR_ANOTHER));
                }
            }
            if let Some(folder) = &folder {
                Store::require_folder_here(folder)?;
            }
            Ok((saved, folder))
        })
        .map_err(|error| {
            let mut error = RuntimeCommandError::from(error);
            error.code = TURN_NOT_SENT.into();
            error
        })?;
    bind_turn_project(&request.session_id, saved.workspace_id.as_deref())
        .map_err(|busy| refused(automated, busy))?;
    if let Some(folder) = folder {
        bind_turn_folder(&request.session_id, &folder.id)
            .map_err(|busy| refused(automated, busy))?;
    }
    Ok(())
}

/// `app` is required to reach a runtime. Without it the checks and preparation
/// still run and the message is reported as not sent, which lets a test drive a
/// real task submission up to this boundary with no provider.
pub(crate) async fn submit_turn(
    app: Option<tauri::AppHandle>,
    request: SendTurnRequest,
    task_binding: Option<crate::workbench::tasks::TaskBinding>,
    control: crate::workbench::runtime::control::Control,
) -> Result<SendTurnResult, RuntimeCommandError> {
    control.check()?;
    let mut request = request;
    let automated = task_binding.is_some();
    // An automation's turn belongs to the conversation's own model.
    if automated {
        request.second = None;
        request.expected_primary = None;
    } else if app.is_some()
        && request.queued.is_none()
        && request.second.is_some() == request.expected_primary.is_some()
    {
        let mut error = RuntimeCommandError::from(WorkbenchError::invalid(
            "Choose a connection before sending this message.",
        ));
        error.code = TURN_NOT_SENT.into();
        return Err(error);
    }
    let keeps_draft = request.keeps_draft();
    // Such a turn has no draft of its own, so a page that reopens while it runs
    // must not take the draft for its text.
    let origin = TurnOrigin::of(automated, keeps_draft);
    // Only an Automation's turn waits for a model-call slot, and it waits before
    // admission so its conversation stays free meanwhile. A message someone
    // sends, or queued to follow one, always goes out.
    let model_call = match origin {
        TurnOrigin::Automation => Some(
            control
                .preflight(async { Ok(crate::model_calls::take(1).await) })
                .await?,
        ),
        TurnOrigin::Composer | TurnOrigin::FollowUp => None,
    };
    // Admission writes nothing, so a refused send leaves its draft and its
    // conversation exactly as they were. Only this conversation's own turn can
    // refuse it: every other conversation runs beside it.
    let permit = if automated {
        admit_turn(&request.session_id).map_err(|busy| refused(true, busy))?
    } else {
        admit_message(&request.session_id, MAINTENANCE_WAIT, &control).await?
    };
    bind_project(&request, automated).await?;
    if let Some(binding) = task_binding {
        // Nothing has been written yet, so a stale binding is a definite non-send.
        run_store(move |store| crate::workbench::tasks::validate_binding(&store, &binding))
            .await
            .map_err(|mut error| {
                error.code = TURN_NOT_SENT.into();
                error
            })?;
    }
    let owner_session = request.session_id.clone();
    let announcer = app.clone();
    begin_turn_setup(owner_session.clone(), origin, permit);
    with_turn(&owner_session, |state| {
        state.second = request.second.is_some();
        state.ending.first_half = request
            .client_submission_id
            .starts_with(FIRST_HALF_SUBMISSION);
        state.model_call = model_call;
    });
    if let Some(app) = &announcer {
        announce_active_turn(app, None);
    }

    // Set when the message is about to be written to App Server. A failure
    // before then proves the message was not sent. API and Claude never set it:
    // each one fails only before its prompt leaves, and succeeds from there on.
    let mut dispatched_supervisor = None;
    let mut result: Result<SendTurnResult, RuntimeCommandError> = async {
        if !automated && !keeps_draft {
            let draft_operation = format!("send-draft-{}", request.client_submission_id);
            let session_id = request.session_id.clone();
            let text = request.text.clone();
            run_store(move |store| {
                for attempt in 0..2 {
                    let snapshot = store.session_snapshot(&session_id)?;
                    if snapshot.session.draft == text {
                        return Ok(());
                    }
                    match store.update_session(UpdateSessionRequest {
                        session_id: session_id.clone(),
                        expected_revision: snapshot.session.revision,
                        operation_id: draft_operation.clone(),
                        title: None,
                        draft: Some(text.clone()),
                        overrides: None,
                        archived: None,
                        preset_id: None,
                        paper_id: None,
                        clear_paper: None,
                    }) {
                        Ok(_) => return Ok(()),
                        Err(error) if error.code == "storage_conflict" && attempt == 0 => continue,
                        Err(error) => return Err(error),
                    }
                }
                Err(WorkbenchError::worker(
                    "Workspace draft changed repeatedly while starting the turn",
                    true,
                ))
            })
            .await?;
        }

        let session_id = request.session_id.clone();
        let mut second = request.second.take();
        let (second_submission, second_text) =
            (request.client_submission_id.clone(), request.text.clone());
        let (binding, runtime_root, prepared, runtime, second, locked) = run_store(move |store| {
            let folder = store
                .session_snapshot(&session_id)?
                .working_folder()
                .cloned();
            if let Some(folder) = &folder {
                crate::workbench::research::jobs::ensure_project_idle(
                    &folder.id,
                    "starting a new response",
                )?;
            }
            // The second model reads the folder the conversation already works
            // in. It never gets a review copy of its own. Every other turn may
            // write, whoever sent it, so its copy is readied here.
            if let Some(turn) = second.as_mut() {
                crate::workbench::second::prepare(
                    &store,
                    &session_id,
                    &second_submission,
                    &second_text,
                    turn,
                )?;
                // One that can't be brought up to date can still be read.
                let _ = crate::workbench::project::conversation_copy::refresh(&store, &session_id);
            } else {
                crate::workbench::project::conversation_copy::prepare(&store, &session_id)?;
            }
            let seen = second.as_ref().map(|turn| &turn.overrides);
            Ok::<_, WorkbenchError>((
                store.active_binding(&session_id)?,
                store.runtime_root(&session_id)?,
                crate::workbench::research::prepare_turn_as(&store, &session_id, seen)?,
                match seen {
                    Some(seen) => seen.clone(),
                    None => store.session_snapshot(&session_id)?.session.overrides,
                },
                second,
                match folder {
                    Some(folder) => {
                        !crate::workbench::project::agent_locks::list(&store, &folder.id)?
                            .is_empty()
                    }
                    None => false,
                },
            ))
        })
        .await?;
        control.check()?;
        request.check_primary(&runtime)?;
        if automated || request.queued.is_some() {
            request.inherit_selection(&runtime);
        }
        if second.is_some() {
            // The composer's model and thinking belong to the first model.
            request.model = runtime["model"].as_str().map(str::to_owned);
            request.effort = runtime["effort"].as_str().map(str::to_owned);
        }
        request.second = second;
        let desktop = |app: Option<tauri::AppHandle>| {
            app.ok_or_else(|| {
                WorkbenchError::invalid("Workspace execution requires the desktop runtime")
            })
        };
        let saved_mode = ApprovalMode::parse(&runtime["approvalMode"]);
        let approval_mode = if locked {
            Some(ApprovalMode::Sandbox)
        } else {
            kept_approval_mode(origin, saved_mode)
        };
        let chosen = chosen_connection(&runtime)?;
        if let Some(provider) = chosen.api() {
            return crate::workbench::api::submit(
                desktop(app)?,
                request,
                binding,
                prepared,
                automated,
                !locked
                    && kept_approval_mode(origin, Some(chosen_approval_mode(&runtime)?))
                        == Some(ApprovalMode::Ask),
                provider,
                control,
            )
            .await;
        }
        if let Some(auth_mode) = claude_sign_in(chosen) {
            crate::workbench::claude::plan_notice_confirmed(auth_mode)
                .map_err(WorkbenchError::invalid)?;
            crate::usage_allowance::claude_dispatch(
                auth_mode == crate::agent_runtime::claude::AuthMode::Api,
            )
            .map_err(WorkbenchError::invalid)?;
            return crate::workbench::claude::submit(
                desktop(app)?,
                request,
                binding,
                prepared,
                automated,
                approval_mode.unwrap_or(ApprovalMode::Sandbox),
                auth_mode,
                control,
            )
            .await;
        }
        let app = desktop(app)?;
        let lease = super::local_submission::turn_lease(&request.session_id).await?;
        // The slot outlives setup and is released by this turn's own ending.
        with_turn(&owner_session, |state| state.session_lease = Some(lease));
        let history_session = request.session_id.clone();
        let history_binding = binding.clone();
        let approval_mode =
            codex_approval_mode(saved_mode, origin == TurnOrigin::Automation, locked);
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
                    message: "Workspace could not establish a durable conversation binding"
                        .to_string(),
                    retryable: true,
                    recovery: None,
                })?;
        let sent_text = request.text.clone();
        // The thread opened with the chosen model, or the automatic one.
        let answer_model = connection.model.clone();
        let turn_request = StartTurnRequest {
            workbench_binding_id: binding_id.clone(),
            thread_id: connection.thread_id.clone(),
            text: request.text,
            client_user_message_id: request.client_submission_id.clone(),
            model: request.model,
            effort: request.effort,
        };
        let turn_id = dispatch_codex_turn(
            &supervisor,
            &owner_session,
            &control,
            turn_request,
            fingerprint,
            connection.instruction_sources,
            &mut dispatched_supervisor,
        )
        .await?;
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
            if let Err(error) =
                store.record_turn_model(&snapshot_binding, &model_turn, &answer_model)
            {
                eprintln!(
                    "Couldn't record the conversation turn's model: {}",
                    error.message
                );
            }
            Ok(())
        })
        .await?;

        let draft_cleared = if automated || keeps_draft {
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
    .await;
    let mut outage = false;
    if dispatched_supervisor.is_none() {
        if let Err(error) = &mut result {
            outage = origin == TurnOrigin::Automation && error.code == CHATGPT_UNREACHABLE;
            error.code = TURN_NOT_SENT.into();
        }
    }
    // An unacknowledged dispatch retains ownership until its connection is reaped.
    let unacknowledged = result.is_err()
        && with_turn(&owner_session, |state| state.turn_id.is_none()).unwrap_or(true);
    if unacknowledged {
        if let Some(supervisor) = dispatched_supervisor.as_ref() {
            supervisor.shutdown().await;
            close_active_connection(supervisor.status().epoch);
        }
    }
    if with_turn(&owner_session, |state| state.turn_id.is_some()).unwrap_or(false) {
        if let Err(error) = &mut result {
            error.code = "accepted_turn_bookkeeping_failed".into();
            error.retryable = false;
            error.recovery = Some("The native turn was accepted. Reconcile the conversation before deciding whether another submission is needed.".into());
        }
    }
    finish_turn_setup(&owner_session, result.is_err());
    if let Some(app) = &announcer {
        let failure = result.as_ref().err();
        announce_active_turn(app, failure.map(|error| (owner_session.as_str(), error)));
    }
    // An automation tries again after an outage, so its caller is told of one. To
    // everyone else this is a message that was not sent.
    if let (true, Err(error)) = (outage, &mut result) {
        error.code = CHATGPT_UNREACHABLE.into();
    }
    result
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
) -> Result<String, RuntimeCommandError> {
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

/// The saved approval mode a Claude Code turn runs with. A queued message keeps
/// it, because the researcher who queued it is there to answer. An automation
/// has nobody to ask, so its commands stay in the sandbox.
pub(super) fn kept_approval_mode(
    origin: TurnOrigin,
    saved: Option<ApprovalMode>,
) -> Option<ApprovalMode> {
    match origin {
        TurnOrigin::Composer | TurnOrigin::FollowUp => saved,
        TurnOrigin::Automation => None,
    }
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
            .resume_thread(
                &request.session_id,
                &binding.provider_thread_id,
                (permission_profile, approval_mode),
                &root,
                vec![root.clone()],
                config(),
            )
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

/// Code for a submission that failed before the message left Pipeline. The
/// message was definitely not sent, so the renderer can restore it as an
/// unsent draft instead of reporting an uncertain delivery.
pub(super) const TURN_NOT_SENT: &str = "turn_not_sent";

/// Whether a refused submission certainly never reached a runtime: a
/// pre-hand-off failure, or a send refused at admission.
pub(crate) fn definitely_not_sent(error: &RuntimeCommandError) -> bool {
    matches!(
        error.code.as_str(),
        TURN_NOT_SENT | TURN_BUSY | CHATGPT_UNREACHABLE | "task_busy"
    )
}

/// How the page names the first half of a message to both models, which the
/// second model answers next.
const FIRST_HALF_SUBMISSION: &str = "submission-both-";

/// Code for a composer send refused because its conversation is busy. A send
/// never waits: the turn ahead may be waiting on an approval.
const TURN_BUSY: &str = "turn_busy";
