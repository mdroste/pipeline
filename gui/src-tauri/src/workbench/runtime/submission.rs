//! Provider-neutral admission, preparation, dispatch and acknowledgement.
use super::{
    admit_turn, announce_active_turn, begin_turn_setup, bind_turn_folder, bind_turn_project,
    close_active_connection, conversation_available, finish_turn_setup, with_turn, Busy,
    RuntimeCommandError, SendTurnRequest, SendTurnResult, TurnAdmission, TurnOrigin,
};
use crate::agent_runtime::codex::CHATGPT_UNREACHABLE;
use crate::workbench::capabilities::ApprovalMode;
use crate::workbench::codex::AppServerSupervisor;
use crate::workbench::runtime::codex_submission::submit_codex;
use crate::workbench::runtime_kind::{chosen_approval_mode, chosen_connection, claude_sign_in};
use crate::workbench::store::run_store;
use crate::workbench::store::{SessionBinding, WorkbenchResult};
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

/// Saves the message as the conversation's draft before anything is sent, so a
/// send that fails leaves it in the composer.
async fn save_send_draft(request: &SendTurnRequest) -> WorkbenchResult<()> {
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
    .await
}

/// What a turn works from, read once its working folder is ready.
pub(super) struct PreparedTurn {
    pub(super) binding: Option<SessionBinding>,
    pub(super) runtime_root: std::path::PathBuf,
    pub(super) prepared: crate::workbench::research::PreparedHarness,
    /// The settings the answering model runs with.
    pub(super) runtime: serde_json::Value,
    pub(super) second: Option<crate::workbench::second::SecondTurn>,
    /// The project has files locked for assistants, so the turn stays in the
    /// sandbox.
    pub(super) locked: bool,
}

async fn prepare_turn(request: &mut SendTurnRequest) -> WorkbenchResult<PreparedTurn> {
    let session_id = request.session_id.clone();
    let mut second = request.second.take();
    let (second_submission, second_text) =
        (request.client_submission_id.clone(), request.text.clone());
    run_store(move |store| {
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
        Ok(PreparedTurn {
            binding: store.active_binding(&session_id)?,
            runtime_root: store.runtime_root(&session_id)?,
            prepared: crate::workbench::research::prepare_turn_as(&store, &session_id, seen)?,
            runtime: match seen {
                Some(seen) => seen.clone(),
                None => store.session_snapshot(&session_id)?.session.overrides,
            },
            locked: match folder {
                Some(folder) => {
                    !crate::workbench::project::agent_locks::list(&store, &folder.id)?.is_empty()
                }
                None => false,
            },
            second,
        })
    })
    .await
}

/// Ends the setup of a turn: names what a failure means for the message, stops
/// a connection that never acknowledged it, and tells the page.
async fn settle(
    result: &mut Result<SendTurnResult, RuntimeCommandError>,
    owner_session: &str,
    origin: TurnOrigin,
    dispatched: Option<Arc<AppServerSupervisor>>,
    announcer: Option<&tauri::AppHandle>,
) {
    let mut outage = false;
    if dispatched.is_none() {
        if let Err(error) = result {
            outage = origin == TurnOrigin::Automation && error.code == CHATGPT_UNREACHABLE;
            error.code = TURN_NOT_SENT.into();
        }
    }
    // An unacknowledged dispatch retains ownership until its connection is reaped.
    let unacknowledged = result.is_err()
        && with_turn(owner_session, |state| state.turn_id.is_none()).unwrap_or(true);
    if unacknowledged {
        if let Some(supervisor) = dispatched.as_ref() {
            supervisor.shutdown().await;
            close_active_connection(supervisor.status().epoch);
        }
    }
    if with_turn(owner_session, |state| state.turn_id.is_some()).unwrap_or(false) {
        if let Err(error) = result {
            error.code = "accepted_turn_bookkeeping_failed".into();
            error.retryable = false;
            error.recovery = Some("The native turn was accepted. Reconcile the conversation before deciding whether another submission is needed.".into());
        }
    }
    finish_turn_setup(owner_session, result.is_err());
    if let Some(app) = announcer {
        let failure = result.as_ref().err();
        announce_active_turn(app, failure.map(|error| (owner_session, error)));
    }
    // An automation tries again after an outage, so its caller is told of one. To
    // everyone else this is a message that was not sent.
    if let (true, Err(error)) = (outage, result) {
        error.code = CHATGPT_UNREACHABLE.into();
    }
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
        if origin == TurnOrigin::Composer {
            save_send_draft(&request).await?;
        }

        let mut turn = prepare_turn(&mut request).await?;
        control.check()?;
        request.check_primary(&turn.runtime)?;
        if automated || request.queued.is_some() {
            request.inherit_selection(&turn.runtime);
        }
        if turn.second.is_some() {
            // The composer's model and thinking belong to the first model.
            request.model = turn.runtime["model"].as_str().map(str::to_owned);
            request.effort = turn.runtime["effort"].as_str().map(str::to_owned);
        }
        request.second = turn.second.take();
        let desktop = |app: Option<tauri::AppHandle>| {
            app.ok_or_else(|| {
                WorkbenchError::invalid("Workspace execution requires the desktop runtime")
            })
        };
        let saved_mode = ApprovalMode::parse(&turn.runtime["approvalMode"]);
        let approval_mode = if turn.locked {
            Some(ApprovalMode::Sandbox)
        } else {
            kept_approval_mode(origin, saved_mode)
        };
        let chosen = chosen_connection(&turn.runtime)?;
        if let Some(provider) = chosen.api() {
            return crate::workbench::api::submit(
                desktop(app)?,
                request,
                turn.binding,
                turn.prepared,
                automated,
                !turn.locked
                    && kept_approval_mode(origin, Some(chosen_approval_mode(&turn.runtime)?))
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
                turn.binding,
                turn.prepared,
                automated,
                approval_mode.unwrap_or(ApprovalMode::Sandbox),
                auth_mode,
                control,
            )
            .await;
        }
        submit_codex(
            desktop(app)?,
            request,
            turn,
            origin,
            &control,
            &mut dispatched_supervisor,
        )
        .await
    }
    .await;
    settle(
        &mut result,
        &owner_session,
        origin,
        dispatched_supervisor,
        announcer.as_ref(),
    )
    .await;
    result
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
