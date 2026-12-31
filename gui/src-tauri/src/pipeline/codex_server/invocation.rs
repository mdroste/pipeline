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
use super::turn_events::TurnWatch;
use crate::agent_runtime::codex::chatgpt;
use crate::agent_runtime::codex::invocation::TextTurnStart;
use crate::agent_runtime::codex::thread_events::ThreadEvents;
use crate::agent_runtime::events::NormalizedEvent;
use crate::pipeline::correction::CorrectionSlot;
use crate::pipeline::logging;
use crate::pipeline::request::{LlmOverrides, ProviderCall};
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::broadcast;

pub(super) const UNKNOWN: &str = "[codex-outcome-unknown]";
/// How a call that ran out of time ends. The call's supervisor has the same
/// limit and says it better, with the step's name.
pub(crate) const TIMED_OUT: &str =
    "[codex-outcome-unknown] The ChatGPT call reached its time limit, and may have finished anyway";
/// The server refused to continue or fork a thread, so nothing was submitted.
const NOT_CONTINUED: &str = "[codex-not-continued]";

pub async fn call_codex(call: ProviderCall<'_>) -> Result<String, String> {
    let pass = logging::current_pass();
    let operation = run(call);
    let result = tokio::time::timeout(
        Duration::from_secs(call.timeout_secs),
        crate::cancellation::await_or_cancel(operation, pass.as_deref()),
    )
    .await;
    match result {
        Ok(Ok(result)) => result,
        Ok(Err(error)) => Err(error),
        Err(_) => Err(TIMED_OUT.into()),
    }
}

async fn run(call: ProviderCall<'_>) -> Result<String, String> {
    let account = chatgpt::connect().await?;
    let (connection, _held) = account.connect_when_free(connect()).await?;
    run_connected(
        connection,
        call.app,
        call.prompt,
        call.allowed_tools,
        call.system_prompt,
        call.label,
        call.read_dirs,
        call.overrides,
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
pub(super) enum Events {
    Broadcast(broadcast::Receiver<NormalizedEvent>),
    Thread(ThreadEvents),
}

impl Events {
    pub(super) async fn recv(&mut self) -> Result<NormalizedEvent, broadcast::error::RecvError> {
        match self {
            Self::Broadcast(events) => events.recv().await,
            Self::Thread(events) => events.recv().await,
        }
    }
}

/// What stays the same however many turns a call needs.
pub(super) struct Call<'a> {
    pub app: &'a crate::emit::EventBus,
    pub allowed_tools: &'a [&'a str],
    pub instructions: Option<&'a str>,
    pub label: &'a str,
    pub roots: &'a [&'a str],
    pub overrides: &'a LlmOverrides<'a>,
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
            return Err("[codex-outcome-unknown] Review the unresolved ChatGPT attempt in Settings → Models → ChatGPT before another run".into());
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
            crate::pipeline::budget::dispatch::reserve(None, !loads)?;
        }
        let mut attempt = Attempt {
            connection: c.clone(),
            lease: Some(lease),
            account_lease,
            path: c.attempts.join(format!("{id}.json")),
            record: json!({
                "schema_version": 1,
                "id": id,
                "state": "prepared",
                "state_before_drop": "prepared",
                "pass": logging::current_pass(),
                "label": label,
                "backend": "codex_app_server",
                "runtime_version": c.native.version,
                "epoch": c.native.client.epoch(),
                "model_requested": model,
                "effort": effort,
                "instructions": instructions,
                "instructions_sha256": crate::sha256::hex(instructions.unwrap_or("")),
                "prompt_sha256": crate::sha256::hex(prompt),
                "prompt": prompt,
                "read_roots": roots,
                "write_root": overrides.write_dir,
                "allowed_tools": allowed_tools,
                "output_schema": overrides.output_schema,
                "native_schema": schema.is_some(),
                "native_context_reuse": matches!(origin, Origin::Continue(_) | Origin::Fork(_)),
                "created_at": chrono::Utc::now().to_rfc3339(),
            }),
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
        let mut spent = crate::models::CallUsage::default();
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
                crate::pipeline::budget::dispatch::reserve(None, true)?;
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
        let mut watch = TurnWatch {
            call: self,
            c,
            attempt: &mut attempt,
            tools: &mut tools,
            id: &id,
            thread: &thread,
            turn: &turn,
            loads,
            spent,
            parent,
            items: BTreeMap::new(),
            completed_tools: HashSet::new(),
            tool_results: HashMap::new(),
            usage: Default::default(),
            usage_available: false,
            output_bytes: 0,
            lagged: false,
            response_preview: Default::default(),
        };
        // Every exit from the turn, including the early failures below, reports
        // the tokens the turn has used so far, exactly once.
        let result = watch.follow(&mut requests, &mut events).await;
        let usage = watch.usage;
        logging::emit_usage(app, usage);
        result
    }
}
