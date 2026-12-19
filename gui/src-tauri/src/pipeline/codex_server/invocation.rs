//! One Review call on the shared Workflow App Server connection.
//!
//! The attempt receipt is written before `turn/start` and finalized with output
//! and usage. A timeout, disconnect or lost acknowledgement never resubmits: the
//! `Attempt` guard's Drop hands cleanup to a task that outlives the call. That
//! task interrupts the exact turn and stops the connection if it can't confirm
//! termination. Only an item marked `final_answer` becomes the report. Cumulative
//! usage replaces earlier totals instead of being summed. An oversized prompt,
//! result or output fails the call; nothing falls back to the legacy CLI adapter.
//! A `thread/start` that fails for a transient reason (a lingering Guardian
//! rejection, a timeout or a dropped connection) submitted nothing, so it stays
//! retryable; only a contract refusal carries the capability marker.

use super::connection::{connect, Connection, PROFILE};
use super::tools::HostTools;
use crate::agent_runtime::codex::invocation::{NativeThreadStart, TextTurnStart};
use crate::agent_runtime::codex::session::{private_write, same_existing_path};
use crate::agent_runtime::codex::{NormalizedEvent, DEFAULT_REQUEST_TIMEOUT};
use crate::pipeline::{logging, providers::LlmOverrides};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::{broadcast, OwnedRwLockReadGuard};

const MAX_OUTPUT: usize = 50 * 1024 * 1024;
const UNKNOWN: &str = "[codex-outcome-unknown]";
const GUARDIAN_START_REJECTION: &str =
    "Guardian policy changed during startup; retry starting the thread";

struct Attempt {
    connection: Arc<Connection>,
    lease: Option<OwnedRwLockReadGuard<()>>,
    account_lease: Option<OwnedRwLockReadGuard<()>>,
    path: PathBuf,
    record: Value,
    thread: Option<String>,
    turn: Option<String>,
    terminal: bool,
}

impl Attempt {
    fn save(&self) -> Result<(), String> {
        private_write(
            &self.path,
            &serde_json::to_vec_pretty(&self.record).map_err(|e| e.to_string())?,
        )
    }

    /// Settle the call from its finished turn in one receipt write: outcome,
    /// usage and report or native error. Then delete the native thread.
    async fn finish(
        &mut self,
        state: &str,
        native_error: Option<Value>,
        result: Result<String, String>,
        usage: Option<logging::CallUsage>,
    ) -> Result<String, String> {
        self.terminal = true;
        self.record["state"] = json!(state);
        self.record["usage"] = usage.map_or(Value::Null, |usage| json!(usage));
        self.record["finished_at"] = json!(chrono::Utc::now().to_rfc3339());
        if let Some(error) = native_error {
            self.record["native_error"] = error;
        }
        if let Ok(output) = &result {
            self.record["output"] = json!(output);
        }
        self.save()?;
        self.forget_thread().await;
        result
    }

    /// Delete the native thread of a settled call and note it in the receipt.
    /// Only for receipts that will never need `thread/read` again.
    async fn forget_thread(&mut self) {
        let Some(thread) = self.thread.clone() else {
            return;
        };
        let deleted = delete_thread(&self.connection, &thread).await.is_ok();
        self.record["native_thread_deleted"] = json!(deleted);
        let _ = self.save();
        if !deleted {
            let _ = self
                .connection
                .native
                .client
                .request(
                    "thread/unsubscribe",
                    json!({"threadId":thread}),
                    Duration::from_secs(3),
                )
                .await;
        }
    }
}

/// Codex keeps every non-ephemeral thread on disk (a rollout with the whole
/// prompt, tool results and output, plus index rows). A settled call's
/// receipt never needs the thread again, so delete it rather than let the
/// review Codex home grow without limit.
pub(super) async fn delete_thread(
    c: &Connection,
    thread: &str,
) -> Result<Value, crate::agent_runtime::codex::RequestError> {
    c.native
        .client
        .request(
            "thread/delete",
            json!({"threadId":thread}),
            Duration::from_secs(3),
        )
        .await
}

/// [`Attempt::forget_thread`] for the cleanup task, which owns a copy of the
/// receipt instead of the guard.
async fn forget_settled_thread(
    c: &Connection,
    thread: &str,
    path: &std::path::Path,
    record: &mut Value,
) {
    record["native_thread_deleted"] = json!(delete_thread(c, thread).await.is_ok());
    let _ = private_write(path, &serde_json::to_vec_pretty(record).unwrap_or_default());
}

impl Drop for Attempt {
    fn drop(&mut self) {
        if self.terminal {
            // A settled call cut short before its thread was deleted (a failed
            // receipt write, say) still releases the thread now rather than
            // leave it loaded until the next startup.
            if self.record.get("native_thread_deleted").is_none() {
                if let Some(thread) = self.thread.clone() {
                    let c = self.connection.clone();
                    let path = self.path.clone();
                    let mut record = self.record.clone();
                    tokio::spawn(async move {
                        forget_settled_thread(&c, &thread, &path, &mut record).await;
                    });
                }
            }
            return;
        }
        let c = self.connection.clone();
        let thread = self.thread.clone();
        let turn = self.turn.clone();
        let lease = self.lease.take();
        let account_lease = self.account_lease.take();
        let path = self.path.clone();
        let mut record = self.record.clone();
        // A cleanup owner outlives the dropped call task. Native tools have no
        // artifact roots, and host tools stop polling with the call future.
        tokio::spawn(async move {
            let _lease = lease;
            let _account_lease = account_lease;
            record["state"] = json!("outcome_unknown");
            let _ = private_write(
                &path,
                &serde_json::to_vec_pretty(&record).unwrap_or_default(),
            );
            match (thread.as_deref(), turn.as_deref()) {
                (Some(thread), Some(turn)) => {
                    let mut events = c.native.client.subscribe();
                    let interrupted = c
                        .native
                        .client
                        .request(
                            "turn/interrupt",
                            json!({"threadId":thread,"turnId":turn}),
                            Duration::from_secs(3),
                        )
                        .await;
                    if interrupted.is_ok() {
                        let terminal = tokio::time::timeout(Duration::from_secs(3), async {
                            loop {
                                match events.recv().await {
                                    Ok(NormalizedEvent::TurnCompleted {
                                        thread_id,
                                        turn_id,
                                        ..
                                    }) if thread_id == thread && turn_id == turn => return true,
                                    Ok(NormalizedEvent::ConnectionClosed { .. }) | Err(_) => {
                                        return false
                                    }
                                    _ => {}
                                }
                            }
                        })
                        .await
                        .unwrap_or(false);
                        if terminal {
                            record["cleanup"] = json!("interrupted_terminal_observed");
                            let _ = private_write(
                                &path,
                                &serde_json::to_vec_pretty(&record).unwrap_or_default(),
                            );
                            forget_settled_thread(&c, thread, &path, &mut record).await;
                            return;
                        }
                    }
                    // Completion can precede subscription or an interrupt response.
                    if let Ok(snapshot) = c
                        .native
                        .client
                        .request(
                            "thread/read",
                            json!({"threadId":thread,"includeTurns":true}),
                            Duration::from_secs(3),
                        )
                        .await
                    {
                        if snapshot["thread"]["turns"].as_array().is_some_and(|turns| {
                            turns.iter().any(|t| {
                                t["id"] == turn
                                    && matches!(
                                        t["status"].as_str(),
                                        Some("completed" | "failed" | "interrupted")
                                    )
                            })
                        }) {
                            record["cleanup"] = json!("terminal_reconciled");
                            let _ = private_write(
                                &path,
                                &serde_json::to_vec_pretty(&record).unwrap_or_default(),
                            );
                            forget_settled_thread(&c, thread, &path, &mut record).await;
                            return;
                        }
                    }
                }
                // Nothing was submitted. A thread started for the call (one that
                // then failed validation) is settled too, so delete it.
                (thread, None) if record["state_before_drop"] == "prepared" => {
                    record["state"] = json!("not_submitted");
                    let _ = private_write(
                        &path,
                        &serde_json::to_vec_pretty(&record).unwrap_or_default(),
                    );
                    if let Some(thread) = thread {
                        forget_settled_thread(&c, thread, &path, &mut record).await;
                    }
                    return;
                }
                _ => {}
            }
            c.native.terminate().await;
        });
    }
}

fn hash(text: &str) -> String {
    format!("{:x}", Sha256::digest(text.as_bytes()))
}

#[allow(clippy::too_many_arguments)] // Matches the existing provider dispatcher contract.
pub async fn call_codex(
    app: &crate::emit::EventBus,
    prompt: &str,
    allowed_tools: &[&str],
    instructions: Option<&str>,
    timeout_secs: u64,
    label: &str,
    roots: &[&str],
    overrides: &LlmOverrides<'_>,
) -> Result<String, String> {
    let pass = logging::current_pass();
    let operation = run(
        app,
        prompt,
        allowed_tools,
        instructions,
        label,
        roots,
        overrides,
    );
    let result = tokio::time::timeout(
        Duration::from_secs(timeout_secs),
        crate::cancellation::await_or_cancel(operation, pass.as_deref()),
    )
    .await;
    match result {
        Ok(Ok(result)) => result,
        Ok(Err(error)) => Err(error),
        Err(_) => Err(format!("{UNKNOWN} Workflow Codex deadline elapsed; do not retry until the recorded attempt is reconciled")),
    }
}

async fn run(
    app: &crate::emit::EventBus,
    prompt: &str,
    allowed_tools: &[&str],
    instructions: Option<&str>,
    label: &str,
    roots: &[&str],
    overrides: &LlmOverrides<'_>,
) -> Result<String, String> {
    run_connected(
        connect().await?,
        app,
        prompt,
        allowed_tools,
        instructions,
        label,
        roots,
        overrides,
    )
    .await
}

#[allow(clippy::too_many_arguments)]
pub(super) async fn run_connected(
    c: Arc<Connection>,
    app: &crate::emit::EventBus,
    prompt: &str,
    allowed_tools: &[&str],
    instructions: Option<&str>,
    label: &str,
    roots: &[&str],
    overrides: &LlmOverrides<'_>,
) -> Result<String, String> {
    let prompt = match overrides.shared_context.as_ref() {
        Some(context) => context.prefixed_prompt(prompt)?,
        None => prompt.to_string(),
    };
    if prompt.len() > 2 * 1024 * 1024 {
        return Err("[codex-capability] Expanded Workflow prompt exceeds the App Server 2 MiB submission limit".into());
    }
    let mut tools = HostTools::new(allowed_tools, roots, overrides.write_dir)?;
    tools.configure_reader(overrides);
    let schema = overrides
        .output_schema
        .map(crate::pipeline::structured::codex_schema)
        .transpose()?
        .flatten();
    let lease = c.activity.clone().read_owned().await;
    let account_lease = match &c.account {
        Some(account) => Some(
            account
                .lease(&c.native.client)
                .await
                .map_err(|e| format!("[codex-auth] {e}"))?,
        ),
        None => None,
    };
    if !c.recovery.lock().await.is_empty() {
        return Err("[codex-outcome-unknown] Review the unresolved ChatGPT attempt in Settings → Models → OpenAI before another run".into());
    }
    if c.native
        .client
        .account_state(false)
        .await
        .map_err(|e| e.to_string())?
        .status
        != crate::agent_runtime::codex::AccountStatus::Chatgpt
    {
        return Err(
            "[codex-auth] Sign in with a ChatGPT account in Settings → Models → OpenAI".into(),
        );
    }
    let model = overrides.model.filter(|s| !s.is_empty());
    let effort = overrides.effort.filter(|s| !s.is_empty());
    if let Some(model) = model {
        c.native
            .client
            .validate_model_selection(model, effort)
            .await
            .map_err(|e| format!("[codex-capability] {e}"))?;
    }
    let mut bytes = [0u8; 16];
    getrandom::fill(&mut bytes).map_err(|e| e.to_string())?;
    let id: String = bytes.iter().map(|b| format!("{b:02x}")).collect();
    crate::pipeline::executor::budget_dispatch::reserve(None, true)?;
    let mut attempt = Attempt {
        connection: c.clone(),
        lease: Some(lease),
        account_lease,
        path: c.attempts.join(format!("{id}.json")),
        record: json!({"schema_version":1,"id":id,"state":"prepared","state_before_drop":"prepared","pass":logging::current_pass(),"label":label,"backend":"codex_app_server","runtime_version":c.native.version,"epoch":c.native.client.epoch(),"model_requested":model,"effort":effort,"instructions":instructions,"instructions_sha256":hash(instructions.unwrap_or("")),"prompt_sha256":hash(&prompt),"prompt":prompt,"read_roots":roots,"write_root":overrides.write_dir,"allowed_tools":allowed_tools,"output_schema":overrides.output_schema,"native_schema":schema.is_some(),"native_context_reuse":false,"created_at":chrono::Utc::now().to_rfc3339()}),
        thread: None,
        turn: None,
        terminal: false,
    };
    attempt.save()?;
    let mut events = c.native.client.subscribe();
    let declarations = tools.declarations();
    let start_thread = || {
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
            config: Some(json!({"web_search":if allowed_tools.contains(&"WebSearch") {"live"} else {"disabled"}})),
        })
    };
    // Only an explicit rejection of thread/start is safe to retry here.
    // Stagger parallel reviewers using the random attempt ID, before turn/start.
    let mut start = start_thread().await;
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
        start = start_thread().await;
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
    // Tool calls must never be lost to event-queue lag: take them through the
    // thread's lossless request channel for the life of this call.
    let mut requests = c.native.client.server_request_sink(&thread);
    let effective_model = start["model"].as_str().unwrap_or_default();
    c.native
        .client
        .validate_model_selection(effective_model, effort)
        .await
        .map_err(|e| format!("[codex-capability] {e}"))?;
    attempt.record["model_reported"] = json!(effective_model);
    attempt.record["state"] = json!("submitting");
    attempt.record["state_before_drop"] = json!("submitting");
    attempt.save()?;
    logging::record_reported_model(effective_model);
    // The request line already names the step and model, and validate_thread
    // has refused a different model. Keep the attempt identity for diagnosis.
    crate::pipeline::cli_process::verbose_log(app, format!("[App Server] {label}: {effective_model}; attempt {id}; selected context supplied in a fresh thread"));
    let turn = match c
        .native
        .client
        .start_text_turn(TextTurnStart {
            thread_id: &thread,
            text: &prompt,
            client_user_message_id: Some(&id),
            model: None,
            effort,
            output_schema: schema.as_ref(),
        })
        .await
    {
        Ok(value) => value["turn"]["id"]
            .as_str()
            .map(str::to_string)
            .ok_or_else(|| format!("{UNKNOWN} Missing turn identity after submission"))?,
        Err(error) if error.rpc_code.is_some() => {
            attempt.terminal = true;
            attempt.record["state"] = json!("rejected");
            attempt.save()?;
            attempt.forget_thread().await;
            return Err(format!("[codex-rejected] {}", error.message));
        }
        Err(error) => return Err(format!("{UNKNOWN} {error}")),
    };
    attempt.turn = Some(turn.clone());
    attempt.record["turn_id"] = json!(turn);
    attempt.record["state"] = json!("accepted");
    attempt.save()?;
    let mut items = BTreeMap::new();
    let mut completed_tools = HashSet::new();
    let mut tool_results: HashMap<String, (String, Value)> = HashMap::new();
    let mut usage = logging::CallUsage::default();
    let mut usage_available = false;
    let mut output_bytes = 0usize;
    let mut lagged = false;
    let mut response_preview = logging::ResponsePreview::default();
    // Every exit from the turn, including the early failures below, reports
    // the tokens the turn has used so far, exactly once.
    let result: Result<String, String> = async {
    loop {
        let next = tokio::select! {
            biased;
            request = requests.recv() => request.ok_or(broadcast::error::RecvError::Closed),
            event = events.recv() => event,
        };
        match next {
            Ok(NormalizedEvent::AgentMessageDelta {
                thread_id,
                turn_id,
                item_id,
                delta,
                ..
            }) if thread_id == thread && turn_id == turn => {
                response_preview.delta(app, &item_id, &delta);
            }
            Ok(NormalizedEvent::ItemCompleted {
                thread_id,
                turn_id,
                item_id,
                item_kind,
                item,
                ..
            }) if thread_id == thread && turn_id == turn => {
                output_bytes = output_bytes.saturating_add(compact_json_len(&item));
                if output_bytes > MAX_OUTPUT {
                    return Err(format!(
                        "{UNKNOWN} App Server output exceeded its safety budget"
                    ));
                }
                if item_kind == "agentMessage" {
                    if let Some(text) = item.get("text").and_then(Value::as_str) {
                        logging::emit_response(app, text, "streaming");
                    }
                    items.insert(item_id.clone(), item.clone());
                }
                if completed_tools.insert(item_id)
                    && matches!(
                        item_kind.as_str(),
                        "webSearch" | "dynamicToolCall" | "mcpToolCall"
                    )
                {
                    let mut counts = crate::models::ToolCallCounts::default();
                    counts.add_kind(
                        logging::classify_tool_name(
                            item.get("tool")
                                .and_then(Value::as_str)
                                .unwrap_or(&item_kind),
                        ),
                        1,
                    );
                    logging::emit_tool_calls(app, counts);
                }
            }
            Ok(NormalizedEvent::ServerRequest {
                request_id,
                method,
                params,
                ..
            }) if params["threadId"] == thread => {
                // Skip questions on this exact turn. An empty response makes no
                // choice and cannot grant an approval or expand tool access.
                if params["turnId"] == turn && method == "item/tool/requestUserInput" {
                    if attempt.record.get("clarification_skipped").is_none() {
                        attempt.record["clarification_skipped"] = json!(true);
                        logging::emit(app, format!("{label}: Continuing without user input. Unresolved questions should be noted in the result."));
                    }
                    c.native.client.respond_to_server_request(request_id, Ok(json!({"answers":{}}))).await
                        .map_err(|e| format!("{UNKNOWN} {e}"))?;
                    continue;
                }
                if params["turnId"] != turn || method != "item/tool/call" {
                    let _ = c.native.client.respond_to_server_request(request_id, Err(crate::agent_runtime::codex::RequestError::invalid("Unattended Workflow cannot approve native actions or answer questions"))).await;
                    return Err(
                        "[codex-capability] Native approval or unsupported tool request was denied"
                            .into(),
                    );
                }
                let call_id = params["callId"]
                    .as_str()
                    .ok_or("[codex-capability] Tool request omitted call identity")?
                    .to_string();
                let fingerprint = hash(&json!([params["tool"], params["arguments"]]).to_string());
                let response = if let Some((previous, result)) = tool_results.get(&call_id) {
                    if previous != &fingerprint {
                        return Err("[codex-capability] Tool call identity was reused with different arguments".into());
                    }
                    result.clone()
                } else {
                    // Allow a bounded final turn of explicit refusals before stopping a runaway tool loop.
                    if tool_results.len() >= tools.max_calls() + 8 {
                        return Err(format!("{} Workflow tool budget exhausted", crate::pipeline::provider_error::TOOL_LIMIT_MARKER));
                    }
                    let name = params["tool"].as_str().unwrap_or_default();
                    let result = tools.execute(app, name, &params["arguments"]).await;
                    tool_results.insert(call_id, (fingerprint, result.clone()));
                    // Kept in memory and written with the next state change:
                    // rewriting the whole receipt around every tool call cost
                    // two full writes each.
                    attempt.record["tool_calls"] = json!(tool_results.len());
                    attempt.record["last_tool"] = json!(name);
                    result
                };
                c.native
                    .client
                    .respond_to_server_request(request_id, Ok(response))
                    .await
                    .map_err(|e| format!("{UNKNOWN} {e}"))?;
            }
            Ok(NormalizedEvent::UnknownNotification { method, params, .. })
                if method == "thread/tokenUsage/updated"
                    && params["threadId"] == thread
                    && params["turnId"] == turn =>
            {
                if let Some(last) = update_usage(&mut usage, &params["tokenUsage"]) {
                    crate::pipeline::cli_process::verbose_log(app, format!("[App Server] {label}: tokens in={} out={} cached={}",last.input_tokens,last.output_tokens,last.cached_input_tokens));
                }
                usage_available = true;
            }
            Ok(NormalizedEvent::TurnCompleted {
                thread_id,
                turn_id,
                status,
                turn: terminal,
                ..
            }) if thread_id == thread && turn_id == turn => {
                let usage = usage_available.then_some(usage);
                if status != "completed" {
                    let message =
                        native_error(terminal.get("error").filter(|e| !e.is_null()), &status);
                    return attempt
                        .finish(&status, Some(terminal["error"].clone()), Err(message), usage)
                        .await;
                }
                if !lagged {
                    return attempt
                        .finish("completed", None, final_answer(items.values()), usage)
                        .await;
                }
                // Item events may have been skipped; the thread is the source
                // of truth for the finished turn's items. Record the outcome
                // first, so a failed read leaves a settled receipt.
                attempt.terminal = true;
                attempt.record["state"] = json!("completed");
                attempt.save()?;
                let result = read_turn(&c, &thread, &turn)
                    .await
                    .and_then(|snapshot| turn_answer(&snapshot));
                return attempt
                    .finish("completed_reconciled", None, result, usage)
                    .await;
            }
            Ok(NormalizedEvent::ConnectionClosed { .. })
            | Err(broadcast::error::RecvError::Closed) => {
                return Err(format!("{UNKNOWN} Workflow App Server disconnected after submission; inspect attempt {id}"));
            }
            Err(broadcast::error::RecvError::Lagged(skipped)) => {
                // Never lose terminal output silently. Fresh threads contain exactly
                // one submitted turn; read is reconciliation, never a new submission.
                logging::emit(
                    app,
                    format!("[App Server] {label}: event stream lagged by {skipped}; reconciling from the thread"),
                );
                let terminal = read_turn(&c, &thread, &turn).await?;
                let usage_so_far = usage_available.then_some(usage);
                match terminal["status"].as_str() {
                    // The turn is still running: tool requests arrive through
                    // the lossless sink, so keep waiting and reconcile items at
                    // the end.
                    Some("inProgress") | None => {
                        lagged = true;
                        attempt.record["lagged"] = json!(true);
                        attempt.save()?;
                    }
                    // The skipped events may have held this turn's own
                    // turn/completed, which will never arrive now.
                    Some("completed") => {
                        return attempt
                            .finish(
                                "completed_reconciled",
                                None,
                                turn_answer(&terminal),
                                usage_so_far,
                            )
                            .await;
                    }
                    Some(status) => {
                        let message =
                            native_error(terminal.get("error").filter(|e| !e.is_null()), status);
                        return attempt
                            .finish(
                                status,
                                Some(terminal["error"].clone()),
                                Err(message),
                                usage_so_far,
                            )
                            .await;
                    }
                }
            }
            _ => {}
        }
    }
    }
    .await;
    logging::emit_usage(app, usage);
    result
}

/// The submitted turn as the App Server records it (thread/read), used to
/// reconcile after the event stream lagged.
async fn read_turn(c: &Arc<Connection>, thread: &str, turn: &str) -> Result<Value, String> {
    let snapshot = c
        .native
        .client
        .request(
            "thread/read",
            json!({"threadId":thread,"includeTurns":true}),
            DEFAULT_REQUEST_TIMEOUT,
        )
        .await
        .map_err(|e| format!("{UNKNOWN} Reconciliation failed: {e}"))?;
    snapshot["thread"]["turns"]
        .as_array()
        .and_then(|turns| turns.iter().find(|t| t["id"] == turn).cloned())
        .ok_or_else(|| format!("{UNKNOWN} Reconciliation did not return the submitted turn"))
}

pub(super) fn validate_thread(
    value: &Value,
    cwd: &std::path::Path,
    model: Option<&str>,
) -> Result<(), String> {
    let valid = value["modelProvider"] == "openai"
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

/// The report in a turn read back from the thread.
fn turn_answer(turn: &Value) -> Result<String, String> {
    turn["items"]
        .as_array()
        .ok_or_else(|| format!("{UNKNOWN} Reconciliation omitted items"))
        .and_then(|values| final_answer(values.iter()))
}

fn final_answer<'a>(items: impl Iterator<Item = &'a Value>) -> Result<String, String> {
    let final_items: Vec<_> = items
        .filter(|item| item["type"] == "agentMessage" && item["phase"] == "final_answer")
        .collect();
    if final_items.len() != 1 {
        return Err("[codex-capability] App Server did not return exactly one explicitly marked final answer".into());
    }
    final_items[0]["text"]
        .as_str()
        .filter(|text| !text.trim().is_empty())
        .map(str::to_string)
        .ok_or_else(|| "[codex-capability] App Server final answer is empty".into())
}

fn native_error(error: Option<&Value>, status: &str) -> String {
    let code = error
        .and_then(|e| e["codexErrorInfo"].as_str())
        .unwrap_or("");
    let message = error.and_then(|e| e["message"].as_str()).unwrap_or(status);
    match code {
        "usageLimitExceeded" => format!("[codex-terminal] usage limit exceeded: {message}"),
        "unauthorized" => format!("[codex-auth] {message}"),
        "contextWindowExceeded" | "sessionBudgetExceeded" | "badRequest" | "sandboxError" => {
            format!("[codex-capability] {code}: {message}")
        }
        _ => format!("[codex-terminal] {message}"),
    }
}

// The server sends cumulative snapshots. Only a fresh last-request
// measurement can establish an observed peak or another generation.
fn update_usage(usage: &mut logging::CallUsage, snapshot: &Value) -> Option<logging::CallUsage> {
    let mut total = parse_usage(&snapshot["total"]);
    if total.input_tokens < usage.input_tokens || total.output_tokens < usage.output_tokens {
        return None;
    }
    let fresh =
        (total.input_tokens, total.output_tokens) != (usage.input_tokens, usage.output_tokens);
    let last = snapshot["last"]["inputTokens"]
        .as_u64()
        .filter(|&n| fresh && n > 0 && n <= total.input_tokens);
    total.peak_input_tokens = usage.peak_input_tokens.max(last);
    total.model_round_trips = usage
        .model_round_trips
        .saturating_add(u64::from(last.is_some()));
    *usage = total;
    last.map(|_| parse_usage(&snapshot["last"]))
}

fn parse_usage(value: &Value) -> logging::CallUsage {
    logging::CallUsage {
        input_tokens: value["inputTokens"].as_u64().unwrap_or(0),
        output_tokens: value["outputTokens"].as_u64().unwrap_or(0),
        cached_input_tokens: value["cachedInputTokens"].as_u64().unwrap_or(0),
        cache_write_input_tokens: value["cacheWriteInputTokens"].as_u64().unwrap_or(0),
        ..Default::default()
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

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn request_peaks_ignore_repeated_snapshots_and_missing_last() {
        let mut usage = logging::CallUsage::default();
        for (total, last) in [(125, 125), (125, 125), (200, 75)] {
            update_usage(
                &mut usage,
                &json!({"total":{"inputTokens":total},"last":{"inputTokens":last}}),
            );
        }
        update_usage(&mut usage, &json!({"total":{"inputTokens":250}}));
        assert_eq!(
            (
                usage.input_tokens,
                usage.peak_input_tokens,
                usage.model_round_trips
            ),
            (250, Some(125), 2)
        );
    }
    #[test]
    fn typed_provider_failures_preserve_retry_and_fallback_policy() {
        let quota = native_error(
            Some(&json!({"codexErrorInfo":"usageLimitExceeded","message":"Unavailable"})),
            "failed",
        );
        assert!(crate::pipeline::provider_error::is_usage_limit_error(
            &quota
        ));
        assert!(!crate::pipeline::provider_error::is_non_retryable_error(
            &quota
        ));
        let auth = native_error(
            Some(&json!({"codexErrorInfo":"unauthorized","message":"Sign in"})),
            "failed",
        );
        assert!(crate::pipeline::provider_error::is_non_retryable_error(
            &auth
        ));
        let transient = native_error(
            Some(&json!({"codexErrorInfo":"serverOverloaded","message":"Busy"})),
            "failed",
        );
        assert!(!crate::pipeline::provider_error::is_usage_limit_error(
            &transient
        ));
        assert!(!crate::pipeline::provider_error::is_non_retryable_error(
            &transient
        ));
    }
    #[test]
    fn commentary_is_never_a_report_and_cumulative_usage_is_not_added() {
        let items = [
            json!({"type":"agentMessage","phase":"commentary","text":"Working"}),
            json!({"type":"agentMessage","phase":"final_answer","text":"{\"content\":\"Report\"}"}),
        ];
        assert_eq!(
            final_answer(items.iter()).unwrap(),
            "{\"content\":\"Report\"}"
        );
        assert!(final_answer(items[..1].iter()).is_err());
        assert!(final_answer([json!({"type":"agentMessage","text":"Unmarked"})].iter()).is_err());
        let usage = parse_usage(
            &json!({"inputTokens":120,"cachedInputTokens":100,"cacheWriteInputTokens":15,"outputTokens":20}),
        );
        assert_eq!(usage.input_tokens, 120);
        assert_eq!(usage.cached_input_tokens, 100);
        assert_eq!(usage.cache_write_input_tokens, 15);
        // The field is optional in the protocol and defaults to zero.
        assert_eq!(
            parse_usage(&json!({"inputTokens":1})).cache_write_input_tokens,
            0
        );
    }
}

/// The length of `value.to_string()`, counted without building the string.
fn compact_json_len(value: &Value) -> usize {
    struct Count(usize);
    impl std::io::Write for Count {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            self.0 += bytes.len();
            Ok(bytes.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    let mut count = Count(0);
    // Writing a `Value` to a writer that never fails cannot fail.
    let _ = serde_json::to_writer(&mut count, value);
    count.0
}

#[cfg(test)]
mod compact_length_tests {
    #[test]
    fn counts_what_to_string_produces() {
        let value = serde_json::json!({"z": [1, 2.5, null], "a": "é\"\n", "m": {"k": true}});
        assert_eq!(super::compact_json_len(&value), value.to_string().len());
    }
}
