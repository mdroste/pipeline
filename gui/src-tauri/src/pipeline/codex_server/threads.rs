//! Starting, forking and checking a call's native thread.

use super::attempt::{Attempt, KeptThread};
use super::connection::{Connection, PROFILE};
use super::tools::HostTools;
use crate::agent_runtime::codex::invocation::{EphemeralFork, NativeThreadStart};
use crate::agent_runtime::codex::session::same_existing_path;
use serde_json::{json, Value};
use std::sync::Arc;
use std::time::Duration;

const GUARDIAN_START_REJECTION: &str =
    "Guardian policy changed during startup; retry starting the thread";

/// The most text a host tool returns in one result. Codex passes on 40,000
/// bytes of what a script prints and cuts the middle out of anything longer, so
/// a read has to fit with its JSON envelope. A longer one says where to go on.
///
/// Codex can be told to pass on more, but then a script that prints a long
/// string one character at a time, an easy slip with an image's data, sends
/// more parts than OpenAI accepts and fails the whole call.
pub(super) const TEXT_RESULT_BYTES: usize = 34 * 1024;

/// Thread-local Codex settings. A fork must state the same ones as its parent.
/// Codex's own search is off: a ChatGPT plan can't use it, so a step that may
/// search gets Pipeline's `WebSearch` and `WebFetch` instead.
fn config() -> Value {
    json!({"web_search":"disabled"})
}

/// The step's instructions, with how to spend round trips when it has tools
/// that gather evidence.
pub(super) fn with_tool_guidance(
    instructions: Option<&str>,
    allowed_tools: &[&str],
) -> Option<String> {
    const GUIDANCE: &str = "Each tool call or script is a round trip that sends this whole conversation \
         again. Decide what you need first. Then run independent reads and searches together, in one script \
         where scripts are available (for example with Promise.all), and print what you need from their \
         results in that same script instead of storing it for a later one.\n\
         In a script, a reading tool returns one string, never a list. Each image is a line of it that starts \
         with data:. Print results with this helper, and never loop over a result's characters:\n\
         const show = r => { const lines = r.split(\"\\n\"), isImage = l => l.startsWith(\"data:\"); \
         text(lines.filter(l => !isImage(l)).join(\"\\n\")); lines.filter(isImage).forEach(l => image(l)); };\n\
         One script can print about 40,000 characters of text in total. Beyond that the middle is cut out, so \
         spread longer reading over several scripts. Never skip evidence you need to save a round trip.";
    let gathers = allowed_tools
        .iter()
        .any(|tool| tool.starts_with("Read") || *tool == "WebSearch");
    match instructions.filter(|text| !text.trim().is_empty()) {
        _ if !gathers => instructions.map(str::to_string),
        Some(instructions) => Some(format!("{instructions}\n\n{GUIDANCE}")),
        None => Some(GUIDANCE.to_string()),
    }
}

/// Start the call's thread and check that the server honored its contract.
/// Returns the thread and the model it runs.
#[allow(clippy::too_many_arguments)]
pub(super) async fn start_thread(
    c: &Arc<Connection>,
    app: &crate::emit::EventBus,
    attempt: &mut Attempt,
    tools: &HostTools,
    instructions: Option<&str>,
    label: &str,
    model: Option<&str>,
    effort: Option<&str>,
    bytes: [u8; 16],
) -> Result<(String, String), String> {
    let declarations = tools.declarations();
    let request = || {
        c.native.client.start_native_thread(NativeThreadStart {
            cwd: &c.cwd,
            runtime_workspace_roots: &[],
            permissions: PROFILE,
            approval_policy: "never",
            approvals_reviewer: "user",
            developer_instructions: instructions,
            base_instructions: None,
            dynamic_tools: &declarations,
            model,
            reasoning_effort: effort,
            ephemeral: false,
            service_name: "pipeline_workflows",
            config: Some(config()),
        })
    };
    // Only an explicit rejection of thread/start is safe to retry here.
    // Stagger parallel reviewers using the random attempt ID, before turn/start.
    let mut start = request().await;
    for (base_ms, jitter) in [100, 400].into_iter().zip(bytes) {
        let Err(error) = &start else { break };
        if error.rpc_code.is_none() || error.message != GUARDIAN_START_REJECTION {
            break;
        }
        let delay_ms = base_ms + u64::from(jitter);
        crate::pipeline::cli_process::verbose_log(
            app,
            format!("[App Server] {label}: Guardian policy changed, retrying thread/start in {delay_ms} ms"),
        );
        tokio::time::sleep(Duration::from_millis(delay_ms)).await;
        start = request().await;
    }
    let start = start.map_err(|error| thread_start_error(&error))?;
    let thread = start["thread"]["id"]
        .as_str()
        .ok_or("[codex-capability] Missing thread identity")?
        .to_string();
    // Known before validation, so a thread that fails it is still deleted.
    attempt.thread = Some(thread.clone());
    attempt.record["thread_id"] = json!(thread);
    validate_thread(&start, &c.cwd, model)?;
    let model = start["model"].as_str().unwrap_or_default().to_string();
    Ok((thread, model))
}

/// Fork the thread that loaded this call's shared material. The copy keeps the
/// parent's tools and instructions, is told to keep its model, and shares its
/// prompt cache.
pub(super) async fn fork_thread(
    c: &Arc<Connection>,
    attempt: &mut Attempt,
    parent: &KeptThread,
    model: Option<&str>,
    bytes: [u8; 16],
) -> Result<(String, String), String> {
    let request = || {
        c.native.client.fork_ephemeral_thread(EphemeralFork {
            thread_id: parent.thread().unwrap_or_default(),
            model: parent.model(),
            cwd: &c.cwd,
            runtime_workspace_roots: &[],
            permissions: PROFILE,
            approval_policy: "never",
            approvals_reviewer: "user",
            config: Some(config()),
        })
    };
    // A wave's reviewers fork together, and the server can turn one away for a
    // moment. A refusal submitted nothing, so asking again is safe, and much
    // cheaper than sending the material again.
    let mut forked = request().await;
    for (base_ms, jitter) in [100, 400, 1_000].into_iter().zip(bytes) {
        let Err(error) = &forked else { break };
        if error.rpc_code.is_none() {
            break;
        }
        attempt.record["fork_refused"] = json!(error.message);
        tokio::time::sleep(Duration::from_millis(base_ms + u64::from(jitter))).await;
        forked = request().await;
    }
    let forked = forked.map_err(|error| {
        attempt.record["fork_refused"] = json!(error.message);
        error.to_string()
    })?;
    let thread = forked["thread"]["id"]
        .as_str()
        .ok_or("Missing thread identity")?
        .to_string();
    attempt.thread = Some(thread.clone());
    attempt.ephemeral = true;
    attempt.record["thread_id"] = json!(thread);
    attempt.record["native_thread_ephemeral"] = json!(true);
    validate_thread(&forked, &c.cwd, model)?;
    if forked["thread"]["ephemeral"] != true {
        return Err("App Server saved a copy that was meant to be temporary".into());
    }
    let model = forked["model"].as_str().unwrap_or_default().to_string();
    Ok((thread, model))
}

pub(super) fn validate_thread(
    value: &Value,
    cwd: &std::path::Path,
    model: Option<&str>,
) -> Result<(), String> {
    let valid = value["modelProvider"] == crate::agent_runtime::codex::chatgpt::provider::PROVIDER
        && value["cwd"]
            .as_str()
            .is_some_and(|p| same_existing_path(std::path::Path::new(p), cwd))
        && value["runtimeWorkspaceRoots"]
            .as_array()
            .is_some_and(Vec::is_empty)
        && value["instructionSources"]
            .as_array()
            .is_some_and(Vec::is_empty)
        && value["activePermissionProfile"]["id"] == PROFILE
        && value["approvalPolicy"] == "never"
        && value["approvalsReviewer"] == "user"
        && value["sandbox"]["type"] == "readOnly"
        && model.is_none_or(|m| value["model"] == m);
    if valid {
        Ok(())
    } else {
        Err("[codex-capability] App Server did not honor the Workflow provider, instruction, model or filesystem contract".into())
    }
}

/// Nothing is submitted before `turn/start`, so a step retry is safe. A
/// Guardian rejection that outlasted the local retries, a timeout, a dropped
/// connection or an overloaded server can succeed on the next attempt and
/// stay retryable. Any other refusal of `thread/start` is a contract problem
/// that the same request would hit again.
fn thread_start_error(error: &crate::agent_runtime::codex::RequestError) -> String {
    let guardian = error.rpc_code.is_some() && error.message == GUARDIAN_START_REJECTION;
    if guardian || error.retryable {
        format!("Cannot start Workflow thread: {error}")
    } else {
        format!("[codex-capability] Cannot start Workflow thread: {error}")
    }
}
