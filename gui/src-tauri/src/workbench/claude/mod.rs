//! Workspace-owned Claude Code conversations. The native binary authenticates;
//! app-owned transcripts supply bounded history to independent `claude -p` turns.
//!
//! A Claude turn holds its conversation's slot like any other, and each
//! conversation runs its own `claude` process. Claude bindings use their
//! own namespace, and their IDs are never sent to Codex resume; switching
//! providers starts a new binding with the same bounded history, and truncation
//! is disclosed in the supplied context. Native tools other than sandboxed Bash
//! are disabled; Pipeline tools arrive only through the scoped MCP bridge.
//! `runtime/local_turns.rs` owns a turn's saved submission, Stop, ending and
//! recovery: a stale accepted turn becomes interrupted and is never replayed.

mod activity;
mod answers;
pub(crate) mod approval;
mod budget;
#[cfg(all(test, unix))]
mod concurrency_tests;
#[cfg(all(test, unix))]
mod file_change_tests;
pub(crate) mod idea_team;
mod input;
#[cfg(all(test, unix))]
mod input_tests;
mod output;
mod protocol;
mod shell;
#[cfg(test)]
mod tests;
pub(crate) mod title;
mod tools;
pub(crate) mod transport;
pub(crate) mod usage;
mod wsl;

use super::capabilities::ApprovalMode;
use super::research::PreparedHarness;
use super::runtime::local_turns::{
    acknowledge, Added, LocalRuntime, LocalTurn as Turn, LocalTurns,
};
use super::runtime::{RuntimeCommandError, SendTurnRequest, SendTurnResult};
use super::runtime_kind::{RuntimeKind, CLAUDE_NAMESPACE, CLAUDE_THREAD};
use super::store::{SessionBinding, Store, WorkbenchError, WorkbenchResult};
use super::turn_loop::TurnEvents;
use crate::agent_runtime::events::NormalizedEvent;
use crate::workbench::store::run_store;
use serde_json::{json, Value};
use tokio::sync::watch;

/// A message added to a running turn is written to its process.
static TURNS: LocalTurns<input::Input> = LocalTurns::new(
    LocalRuntime {
        kind: RuntimeKind::Claude,
        namespace: CLAUDE_NAMESPACE,
        prefix: CLAUDE_THREAD,
        instructions: "Claude Code default and Pipeline conversation profile",
        failed: "Claude could not complete this turn",
        inactive: "This Claude turn is no longer active",
        abandoned: "Claude process ended; this turn was not replayed.",
    },
    1 << 40,
);

/// Stops a model call on the Claude subscription until the plan notice is
/// confirmed. The saved setting is read at each start, so confirming or
/// withdrawing it applies from the next message.
pub(crate) fn plan_notice_confirmed(
    mode: crate::agent_runtime::claude::AuthMode,
) -> Result<(), String> {
    crate::agent_runtime::claude::plan_notice_confirmed(
        mode,
        crate::settings::load_persisted().claude_plan_notice,
    )
}

pub(crate) fn error(message: impl Into<String>) -> RuntimeCommandError {
    WorkbenchError::invalid(message).into()
}

/// An event epoch for Claude work that no turn started, such as a title request.
pub(crate) fn fresh_epoch() -> u64 {
    TURNS.next_epoch()
}

// This provider boundary carries the prepared harness and explicit turn authority.
#[allow(clippy::too_many_arguments)]
pub(crate) async fn submit(
    app: tauri::AppHandle,
    request: SendTurnRequest,
    binding: Option<SessionBinding>,
    prepared: PreparedHarness,
    automated: bool,
    approval_mode: ApprovalMode,
    auth_mode: crate::agent_runtime::claude::AuthMode,
    control: crate::workbench::runtime::control::Control,
) -> Result<SendTurnResult, RuntimeCommandError> {
    let session = request.session_id.clone();
    let text = request.text.clone();
    let wsl = control
        .preflight(async {
            wsl::detect_async()
                .await
                .environment()
                .map_err(|message| WorkbenchError::worker(message, true).into())
        })
        .await?;
    let shell = {
        let wsl = wsl.clone();
        tokio::task::spawn_blocking(move || shell::available(wsl.as_ref()))
            .await
            .unwrap_or(false)
    };
    let second = request.second.clone();
    let (prompt, root, readable) = run_store(move |store| {
        let root = if shell {
            Some(store.runtime_root(&session)?)
        } else {
            None
        };
        Ok((
            protocol::prompt(&store, &session, &text, second.as_ref())?,
            root,
            store.readable_folders(&store.session_snapshot(&session)?)?,
        ))
    })
    .await?;
    let tool_specs = tools::catalog(&prepared.effective);
    let approval_root = root
        .as_ref()
        .filter(|_| approval_mode != ApprovalMode::Sandbox)
        .map(|path| path.to_string_lossy().into_owned());
    let args = protocol::arguments(
        &prepared.effective,
        request.model.as_deref(),
        request.effort.as_deref(),
        root.as_deref(),
        approval_mode,
    );
    // Bash starts in a root it can write, so relative paths outlive this
    // turn's temporary process folder.
    let working = root
        .as_deref()
        .filter(|_| prepared.effective.capabilities.shell_write);
    let sandbox = root.as_deref().map(|root| {
        let mut sandbox = shell::sandbox(
            root,
            &prepared.effective.capabilities,
            prepared.effective.command_network,
        );
        if approval_root.is_some() {
            sandbox["autoAllowBashIfSandboxed"] = json!(false);
        }
        // The project's other folders are read, never written.
        if let Some(read) = sandbox["filesystem"]["allowRead"].as_array_mut() {
            read.extend(
                readable
                    .iter()
                    .map(|(_, folder)| json!(folder.to_string_lossy())),
            );
        }
        sandbox
    });
    // CLI auth, configuration and handshake all finish before sending a prompt.
    let mut process = control
        .preflight(async {
            transport::Process::start_in(auth_mode, &args, sandbox.as_ref(), working, wsl)
                .await
                .map_err(error)
        })
        .await?;
    let initialization = control
        .preflight(async {
            // Only a turn started from the message box runs under Auto.
            process
                .initialize_with(&tool_specs, approval_mode == ApprovalMode::Auto)
                .await
                .map_err(error)
        })
        .await?;
    protocol::validate_model(
        &initialization,
        request.model.as_deref(),
        request.effort.as_deref(),
    )
    .map_err(error)?;
    let turn = TURNS.name(
        binding,
        &prepared,
        auth_mode.runtime(),
        request.model.clone(),
        approval_root,
    )?;
    let started = TURNS
        .start(&app, &request, prepared, turn, process.input.clone())
        .await?;
    let sent = started.turn.clone();
    tokio::spawn(async move {
        let _lease = started.lease;
        let turn = started.turn;
        let result = control
            .run(transport::drive(
                &mut process,
                &app,
                &turn,
                &prompt,
                tool_specs,
                transport::turn_clock(),
                started.cancel,
            ))
            .await;
        process.stop().await;
        if TURNS.end(&app, &turn, result, None).await {
            super::runtime::spawn_title_generation(
                app,
                super::runtime::TitleRuntime::Claude {
                    epoch: turn.epoch,
                    auth_mode,
                },
                turn.thread,
                turn.id,
            );
        }
    });
    Ok(acknowledge(request, sent, automated).await)
}

/// Adds a message to a running turn. An error means Claude never read it.
pub(crate) async fn add_message(thread: &str, turn: &str, text: &str) -> Result<Added, String> {
    let (turn, input) = TURNS.find(thread, turn)?;
    let id = input.add(text).await?;
    Ok(Added {
        turn,
        suffix: format!("user-{id}"),
        text: text.into(),
    })
}

pub(crate) fn interrupt(thread: &str, turn: &str) -> Result<(), super::codex::RequestError> {
    TURNS.interrupt(thread, turn)
}

pub(crate) async fn shutdown() {
    TURNS.shutdown().await
}

pub(crate) fn reconcile(store: &Store, session: &str) -> WorkbenchResult<bool> {
    TURNS.reconcile(store, session)
}
