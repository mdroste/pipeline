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
//! A correction submits its turn on the finished thread its predecessor left
//! open, and a call that shares its material with others submits on a fork of the
//! thread that loaded it. If the server refuses either, nothing ran, and the call
//! starts over on a fresh thread with the full prompt.

use super::attempt::{Attempt, KeepOpen, KeptThread};
use super::connection::{connect, Connection};
use super::shared;
use super::threads::{fork_thread, start_thread, with_tool_guidance};
use super::tools::HostTools;
use crate::agent_runtime::codex::chatgpt;
use crate::agent_runtime::codex::invocation::TextTurnStart;
use crate::agent_runtime::codex::thread_events::ThreadEvents;
use crate::agent_runtime::codex::{NormalizedEvent, DEFAULT_REQUEST_TIMEOUT};
use crate::pipeline::correction::CorrectionSlot;
use crate::pipeline::{logging, providers::LlmOverrides};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::broadcast;

const MAX_OUTPUT: usize = 50 * 1024 * 1024;
const UNKNOWN: &str = "[codex-outcome-unknown]";
/// The server refused to continue or fork a thread, so nothing was submitted.
const NOT_CONTINUED: &str = "[codex-not-continued]";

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
    let account = chatgpt::connect().await?;
    let (connection, _held) = account.connect_when_free(connect()).await?;
    run_connected(
        connection,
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
    let instructions = with_tool_guidance(instructions, allowed_tools);
    let instructions = instructions.as_deref();
    // What a thread is started with. A correction may continue one only if it
    // asks for exactly the same.
    let contract = json!([
        overrides.model,
        overrides.effort,
        instructions,
        allowed_tools,
        roots,
        overrides.write_dir
    ]);
    let call = Call {
        app,
        allowed_tools,
        instructions,
        label,
        roots,
        overrides,
    };
    let keep = overrides
        .correction
        .as_ref()
        .filter(|correction| correction.keep)
        .map(|correction| correction.slot.clone());
    if let Some((kept, notice)) = overrides.correction.as_ref().and_then(|correction| {
        let notice = correction.notice.as_deref()?;
        let kept = correction.slot.take()?;
        kept.fits(&c, &contract).then_some((kept, notice))
    }) {
        let result = call
            .run_turn(
                &c,
                notice,
                Origin::Continue(Box::new(kept)),
                keep.clone(),
                &contract,
            )
            .await;
        match not_continued(result) {
            Ok(result) => return result,
            Err(reason) => call.note(format!(
                "could not continue the conversation; starting over. {reason}"
            )),
        }
    }
    let Some(context) = overrides.shared_context.as_ref() else {
        return call
            .run_turn(&c, prompt, Origin::Fresh, keep, &contract)
            .await;
    };
    if let Some((parent, shared_contract)) = call.shared_material(&c, context).await {
        let task = shared::task_prompt(prompt);
        let result = call
            .run_turn(&c, &task, Origin::Fork(parent), keep.clone(), &contract)
            .await;
        match not_continued(result) {
            Ok(result) => return result,
            Err(reason) => {
                context.codex_threads().give_up(&shared_contract).await;
                call.note(format!(
                    "could not share the loaded material; sending it again. {reason}"
                ));
            }
        }
    }
    let prompt = context.prefixed_prompt(prompt)?;
    call.run_turn(&c, &prompt, Origin::Fresh, keep, &contract)
        .await
}

/// Where a turn runs.
enum Origin {
    /// A new thread, which gets the whole prompt.
    Fresh,
    /// The finished thread whose answer this turn corrects.
    Continue(Box<KeptThread>),
    /// An unsaved copy of the thread that loaded this call's shared material.
    Fork(Arc<KeptThread>),
    /// A new thread that only loads shared material for others to fork.
    Load,
}

/// Sets apart a turn that never started because its thread could not be
/// continued or forked. Those calls start over; any other result stands.
fn not_continued(result: Result<String, String>) -> Result<Result<String, String>, String> {
    match result {
        Err(error) if error.starts_with(NOT_CONTINUED) => {
            Err(error[NOT_CONTINUED.len()..].trim().to_string())
        }
        result => Ok(result),
    }
}

/// A call's notifications. An unsaved thread can't be read back after a lag,
/// so it gets a registration of its own.
enum Events {
    Broadcast(broadcast::Receiver<NormalizedEvent>),
    Thread(ThreadEvents),
}

impl Events {
    async fn recv(&mut self) -> Result<NormalizedEvent, broadcast::error::RecvError> {
        match self {
            Self::Broadcast(events) => events.recv().await,
            Self::Thread(events) => events.recv().await,
        }
    }
}

/// What stays the same however many turns a call needs.
struct Call<'a> {
    app: &'a crate::emit::EventBus,
    allowed_tools: &'a [&'a str],
    instructions: Option<&'a str>,
    label: &'a str,
    roots: &'a [&'a str],
    overrides: &'a LlmOverrides<'a>,
}

impl Call<'_> {
    fn note(&self, message: String) {
        crate::pipeline::cli_process::verbose_log(
            self.app,
            format!("[App Server] {}: {message}", self.label),
        );
    }

    /// The thread that holds this call's shared material and what it was
    /// started with, if several calls will start from it. `None` means this
    /// call sends the material itself.
    async fn shared_material(
        &self,
        c: &Arc<Connection>,
        context: &crate::pipeline::context_cache::PreparedContext,
    ) -> Option<(Arc<KeptThread>, Value)> {
        let threads = context.codex_threads();
        let schema = self.overrides.output_schema;
        if !threads.worthwhile(schema, context.bytes()) {
            return None;
        }
        let tools = HostTools::new(self.allowed_tools, self.roots, self.overrides.write_dir)
            .ok()?
            .declarations();
        let contract = json!([
            self.overrides.model,
            self.overrides.effort,
            self.instructions,
            tools,
            self.allowed_tools.contains(&"WebSearch"),
            schema
        ]);
        let parent = threads
            .get(c, &contract, |slot| async {
                let label = format!("{} · shared material", self.label);
                let loader = Call {
                    label: &label,
                    roots: &[],
                    ..*self
                };
                let prompt = shared::load_prompt(context.content());
                let loaded = loader
                    .run_turn(c, &prompt, Origin::Load, Some(slot), &contract)
                    .await;
                match loaded {
                    Ok(_) => {
                        self.note("loaded the shared material for the calls that follow".into());
                        Ok(())
                    }
                    Err(error) => {
                        self.note(format!("could not load shared material: {error}"));
                        Err(error)
                    }
                }
            })
            .await?;
        Some((parent, contract))
    }

    /// Submit one turn where `origin` says and wait for its report. A finished
    /// thread goes to `keep`, if given, described by `contract`.
    async fn run_turn(
        &self,
        c: &Arc<Connection>,
        prompt: &str,
        origin: Origin,
        keep: Option<CorrectionSlot>,
        contract: &Value,
    ) -> Result<String, String> {
        let Self {
            app,
            allowed_tools,
            instructions,
            label,
            roots,
            overrides,
        } = *self;
        if prompt.len() > 2 * 1024 * 1024 {
            return Err("[codex-capability] Expanded Workflow prompt exceeds the App Server 2 MiB submission limit".into());
        }
        let mut tools = HostTools::new(allowed_tools, roots, overrides.write_dir)?;
        tools.configure_reader(overrides);
        let loads = matches!(origin, Origin::Load);
        if loads {
            tools = tools.declared_only();
        }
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
        // Every request counts toward the run's call limit. Loading shared
        // material isn't an attempt at this step, though, and a copy the
        // server refuses was never one, so neither may read as a retry.
        if !matches!(origin, Origin::Fork(_)) {
            crate::pipeline::executor::budget_dispatch::reserve(None, !loads)?;
        }
        let mut attempt = Attempt {
            connection: c.clone(),
            lease: Some(lease),
            account_lease,
            path: c.attempts.join(format!("{id}.json")),
            record: json!({"schema_version":1,"id":id,"state":"prepared","state_before_drop":"prepared","pass":logging::current_pass(),"label":label,"backend":"codex_app_server","runtime_version":c.native.version,"epoch":c.native.client.epoch(),"model_requested":model,"effort":effort,"instructions":instructions,"instructions_sha256":hash(instructions.unwrap_or("")),"prompt_sha256":hash(prompt),"prompt":prompt,"read_roots":roots,"write_root":overrides.write_dir,"allowed_tools":allowed_tools,"output_schema":overrides.output_schema,"native_schema":schema.is_some(),"native_context_reuse":matches!(origin, Origin::Continue(_) | Origin::Fork(_)),"created_at":chrono::Utc::now().to_rfc3339()}),
            thread: None,
            turn: None,
            terminal: false,
            ephemeral: false,
            rounds: Default::default(),
            keep: None,
        };
        if loads {
            attempt.record["purpose"] = json!(shared::PURPOSE);
        }
        let broadcast = c.native.client.subscribe();
        let reuses = matches!(origin, Origin::Continue(_) | Origin::Fork(_));
        // Usage of the thread's earlier turns, which its totals include.
        let mut spent = logging::CallUsage::default();
        let mut parent = None;
        let source = match &origin {
            Origin::Fresh => "selected context supplied in a fresh thread",
            Origin::Load => "shared material loaded for the calls that follow",
            Origin::Continue(_) => "correction sent to the conversation it corrects",
            Origin::Fork(_) => "task sent to a copy of the loaded shared material",
        };
        let (thread, effective_model) = match origin {
            Origin::Continue(kept) => {
                let thread = kept.thread().unwrap_or_default().to_string();
                let model = kept.model().to_string();
                spent = kept.spent();
                attempt.thread = Some(thread.clone());
                attempt.record["thread_id"] = json!(thread);
                attempt.ephemeral = kept.ephemeral();
                if attempt.ephemeral {
                    attempt.record["native_thread_ephemeral"] = json!(true);
                }
                attempt.save()?;
                kept.hand_over(&id)?;
                (thread, model)
            }
            Origin::Fork(loaded) => {
                // The material is in the receipt this one names.
                attempt.record["forked_from"] = json!(loaded.attempt());
                attempt.save()?;
                let forked = fork_thread(c, &mut attempt, &loaded, model, bytes)
                    .await
                    .map_err(|error| format!("{NOT_CONTINUED} {error}"))?;
                crate::pipeline::executor::budget_dispatch::reserve(None, true)?;
                spent = loaded.spent();
                parent = Some(loaded);
                forked
            }
            Origin::Fresh | Origin::Load => {
                attempt.save()?;
                start_thread(
                    c,
                    app,
                    &mut attempt,
                    &tools,
                    instructions,
                    label,
                    model,
                    effort,
                    bytes,
                )
                .await?
            }
        };
        let mut events = if attempt.ephemeral {
            Events::Thread(c.native.client.thread_events(&thread))
        } else {
            Events::Broadcast(broadcast)
        };
        // Tool calls must never be lost to event-queue lag: take them through the
        // thread's lossless request channel for the life of this call.
        let mut requests = c.native.client.server_request_sink(&thread);
        c.native
            .client
            .validate_model_selection(&effective_model, effort)
            .await
            .map_err(|e| format!("[codex-capability] {e}"))?;
        attempt.keep = keep.map(|slot| KeepOpen {
            slot,
            contract: contract.clone(),
            model: effective_model.clone(),
            spent,
        });
        attempt.record["model_reported"] = json!(effective_model);
        attempt.record["state"] = json!("submitting");
        attempt.record["state_before_drop"] = json!("submitting");
        attempt.save()?;
        logging::record_reported_model(&effective_model);
        // The request line already names the step and model, and validate_thread
        // has refused a different model. Keep the attempt identity for diagnosis.
        self.note(format!("{effective_model}; attempt {id}; {source}"));
        let turn = match c
            .native
            .client
            .start_text_turn(TextTurnStart {
                thread_id: &thread,
                text: prompt,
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
                let marker = if reuses {
                    NOT_CONTINUED
                } else {
                    "[codex-rejected]"
                };
                return Err(format!("{marker} {}", error.message));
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
                // The reply to a loading turn is nobody's answer.
                if !loads {
                    response_preview.delta(app, &item_id, &delta);
                }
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
                    if let Some(text) = item.get("text").and_then(Value::as_str).filter(|_| !loads) {
                        logging::emit_response(app, text, "streaming");
                    }
                    items.insert(item_id.clone(), item.clone());
                }
                let first_seen = completed_tools.insert(item_id);
                if first_seen {
                    attempt.rounds.item(&item_kind, &item);
                }
                if first_seen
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
                    attempt.rounds.read(name, &params["arguments"], &result);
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
                if let Some(last) = update_usage(&mut usage, &spent, &params["tokenUsage"]) {
                    attempt.rounds.close(last);
                    if let Some(loaded) = parent.take() {
                        loaded.note_first_round(last);
                    }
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
                let result = read_turn(c, &thread, &turn)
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
                let terminal = read_turn(c, &thread, &turn).await?;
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
        .map(|mut turn| {
            crate::agent_runtime::codex::turn_error::name(&mut turn);
            turn
        })
        .ok_or_else(|| format!("{UNKNOWN} Reconciliation did not return the submitted turn"))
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
// `spent` is what earlier turns of the same thread used, which the server
// includes in its totals and an earlier attempt has already reported.
fn update_usage(
    usage: &mut logging::CallUsage,
    spent: &logging::CallUsage,
    snapshot: &Value,
) -> Option<logging::CallUsage> {
    let mut total = parse_usage(&snapshot["total"]);
    for (total, spent) in [
        (&mut total.input_tokens, spent.input_tokens),
        (&mut total.output_tokens, spent.output_tokens),
        (&mut total.cached_input_tokens, spent.cached_input_tokens),
        (
            &mut total.cache_write_input_tokens,
            spent.cache_write_input_tokens,
        ),
    ] {
        *total = total.saturating_sub(spent);
    }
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

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn request_peaks_ignore_repeated_snapshots_and_missing_last() {
        let mut usage = logging::CallUsage::default();
        for (total, last) in [(125, 125), (125, 125), (200, 75)] {
            update_usage(
                &mut usage,
                &Default::default(),
                &json!({"total":{"inputTokens":total},"last":{"inputTokens":last}}),
            );
        }
        update_usage(
            &mut usage,
            &Default::default(),
            &json!({"total":{"inputTokens":250}}),
        );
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
