//! What each event of one Codex turn does to the call that waits for it.
//!
//! `TurnWatch` follows the turn from its acceptance to its end: it streams the
//! reply, answers tool requests, keeps the usage, and settles the attempt's
//! receipt. After a gap in the event stream it reads the turn back from the
//! thread; it never submits anything again.

use super::attempt::{Attempt, KeptThread};
use super::connection::Connection;
use super::invocation::{Call, Events, UNKNOWN};
use super::tools::HostTools;
use crate::agent_runtime::codex::transport::ServerRequestSink;
use crate::agent_runtime::codex::{RequestError, DEFAULT_REQUEST_TIMEOUT};
use crate::agent_runtime::events::NormalizedEvent;
use crate::pipeline::logging;
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::Arc;
use tokio::sync::broadcast;

const MAX_OUTPUT: usize = 50 * 1024 * 1024;

pub(super) struct TurnWatch<'a> {
    pub call: &'a Call<'a>,
    pub c: &'a Arc<Connection>,
    pub attempt: &'a mut Attempt,
    pub tools: &'a mut HostTools,
    /// The attempt's identity, for the researcher to look up.
    pub id: &'a str,
    pub thread: &'a str,
    pub turn: &'a str,
    /// The turn only loads shared material; its reply is nobody's answer.
    pub loads: bool,
    /// Usage of the thread's earlier turns, which its totals include.
    pub spent: crate::models::CallUsage,
    /// The loaded thread this turn's thread was copied from.
    pub parent: Option<Arc<KeptThread>>,
    pub items: BTreeMap<String, Value>,
    pub completed_tools: HashSet<String>,
    /// Each tool request's fingerprint and answer, by call identity.
    pub tool_results: HashMap<String, (String, Value)>,
    pub usage: crate::models::CallUsage,
    pub usage_available: bool,
    pub output_bytes: usize,
    pub lagged: bool,
    pub response_preview: logging::ResponsePreview,
}

impl TurnWatch<'_> {
    /// Handles the turn's events until one of them ends it.
    pub(super) async fn follow(
        &mut self,
        requests: &mut ServerRequestSink,
        events: &mut Events,
    ) -> Result<String, String> {
        loop {
            let next = tokio::select! {
                biased;
                request = requests.recv() => request.ok_or(broadcast::error::RecvError::Closed),
                event = events.recv() => event,
            };
            if let Some(report) = self.on_event(next).await? {
                return Ok(report);
            }
        }
    }

    /// Applies one event. A report means that the turn is over.
    async fn on_event(
        &mut self,
        next: Result<NormalizedEvent, broadcast::error::RecvError>,
    ) -> Result<Option<String>, String> {
        let (thread, turn) = (self.thread, self.turn);
        match next {
            Ok(NormalizedEvent::AgentMessageDelta {
                thread_id,
                turn_id,
                item_id,
                delta,
                ..
            }) if thread_id == thread && turn_id == turn => {
                if !self.loads {
                    self.response_preview.delta(self.call.app, &item_id, &delta);
                }
                Ok(None)
            }
            Ok(NormalizedEvent::ItemCompleted {
                thread_id,
                turn_id,
                item_id,
                item_kind,
                item,
                ..
            }) if thread_id == thread && turn_id == turn => {
                self.on_item_completed(item_id, &item_kind, item)?;
                Ok(None)
            }
            Ok(NormalizedEvent::ServerRequest {
                request_id,
                method,
                params,
                ..
            }) if params["threadId"] == thread => {
                self.on_server_request(request_id, &method, &params).await?;
                Ok(None)
            }
            Ok(NormalizedEvent::UnknownNotification { method, params, .. })
                if method == "thread/tokenUsage/updated"
                    && params["threadId"] == thread
                    && params["turnId"] == turn =>
            {
                self.on_usage_updated(&params["tokenUsage"]);
                Ok(None)
            }
            Ok(NormalizedEvent::TurnCompleted {
                thread_id,
                turn_id,
                status,
                turn: terminal,
                ..
            }) if thread_id == thread && turn_id == turn => {
                self.on_turn_completed(&status, &terminal).await.map(Some)
            }
            Ok(NormalizedEvent::ConnectionClosed { .. })
            | Err(broadcast::error::RecvError::Closed) => Err(format!(
                "{UNKNOWN} Workflow App Server disconnected after submission; inspect attempt {}",
                self.id
            )),
            Err(broadcast::error::RecvError::Lagged(skipped)) => self.on_lagged(skipped).await,
            _ => Ok(None),
        }
    }

    fn on_item_completed(
        &mut self,
        item_id: String,
        item_kind: &str,
        item: Value,
    ) -> Result<(), String> {
        self.output_bytes = self.output_bytes.saturating_add(compact_json_len(&item));
        if self.output_bytes > MAX_OUTPUT {
            return Err(format!(
                "{UNKNOWN} App Server output exceeded its safety budget"
            ));
        }
        if item_kind == "agentMessage" {
            if let Some(text) = item
                .get("text")
                .and_then(Value::as_str)
                .filter(|_| !self.loads)
            {
                logging::emit_response(self.call.app, text, "streaming");
            }
            self.items.insert(item_id.clone(), item.clone());
        }
        if !self.completed_tools.insert(item_id) {
            return Ok(());
        }
        self.attempt.rounds.item(item_kind, &item);
        if matches!(item_kind, "webSearch" | "dynamicToolCall" | "mcpToolCall") {
            let mut counts = crate::models::ToolCallCounts::default();
            counts.add_kind(
                logging::classify_tool_name(
                    item.get("tool")
                        .and_then(Value::as_str)
                        .unwrap_or(item_kind),
                ),
                1,
            );
            logging::emit_tool_calls(self.call.app, counts);
        }
        Ok(())
    }

    async fn on_server_request(
        &mut self,
        request_id: Value,
        method: &str,
        params: &Value,
    ) -> Result<(), String> {
        let client = &self.c.native.client;
        // Skip questions on this exact turn. An empty response makes no
        // choice and cannot grant an approval or expand tool access.
        if params["turnId"] == self.turn && method == "item/tool/requestUserInput" {
            if self.attempt.record.get("clarification_skipped").is_none() {
                self.attempt.record["clarification_skipped"] = json!(true);
                logging::emit(self.call.app, format!("{}: Continuing without user input. Unresolved questions should be noted in the result.", self.call.label));
            }
            return client
                .respond_to_server_request(request_id, Ok(json!({"answers":{}})))
                .await
                .map_err(|e| format!("{UNKNOWN} {e}"));
        }
        if params["turnId"] != self.turn || method != "item/tool/call" {
            let _ = client
                .respond_to_server_request(
                    request_id,
                    Err(RequestError::invalid(
                        "Unattended Workflow cannot approve native actions or answer questions",
                    )),
                )
                .await;
            return Err(
                "[codex-capability] Native approval or unsupported tool request was denied".into(),
            );
        }
        let call_id = params["callId"]
            .as_str()
            .ok_or("[codex-capability] Tool request omitted call identity")?
            .to_string();
        let fingerprint =
            crate::sha256::hex(json!([params["tool"], params["arguments"]]).to_string());
        let response = if let Some((previous, result)) = self.tool_results.get(&call_id) {
            if previous != &fingerprint {
                return Err(
                    "[codex-capability] Tool call identity was reused with different arguments"
                        .into(),
                );
            }
            result.clone()
        } else {
            // Allow a bounded final turn of explicit refusals before stopping a runaway tool loop.
            if self.tool_results.len() >= self.tools.max_calls() + 8 {
                return Err(format!(
                    "{} Workflow tool budget exhausted",
                    crate::pipeline::provider_error::TOOL_LIMIT_MARKER
                ));
            }
            let name = params["tool"].as_str().unwrap_or_default();
            let result = self
                .tools
                .execute(self.call.app, name, &params["arguments"])
                .await;
            self.attempt
                .rounds
                .read(name, &params["arguments"], &result);
            self.tool_results
                .insert(call_id, (fingerprint, result.clone()));
            // Kept in memory and written with the next state change:
            // rewriting the whole receipt around every tool call cost
            // two full writes each.
            self.attempt.record["tool_calls"] = json!(self.tool_results.len());
            self.attempt.record["last_tool"] = json!(name);
            result
        };
        client
            .respond_to_server_request(request_id, Ok(response))
            .await
            .map_err(|e| format!("{UNKNOWN} {e}"))
    }

    fn on_usage_updated(&mut self, snapshot: &Value) {
        if let Some(last) = update_usage(&mut self.usage, &self.spent, snapshot) {
            self.attempt.rounds.close(last);
            if let Some(loaded) = self.parent.take() {
                loaded.note_first_round(last);
            }
            crate::pipeline::cli_process::verbose_log(
                self.call.app,
                format!(
                    "[App Server] {}: tokens in={} out={} cached={}",
                    self.call.label,
                    last.input_tokens,
                    last.output_tokens,
                    last.cached_input_tokens
                ),
            );
        }
        self.usage_available = true;
    }

    /// The turn's usage, once the server has sent any.
    fn usage_so_far(&self) -> Option<crate::models::CallUsage> {
        self.usage_available.then_some(self.usage)
    }

    /// Settles a turn that ended in any way but completion.
    async fn finish_failed(&mut self, status: &str, terminal: &Value) -> Result<String, String> {
        let message = native_error(terminal.get("error").filter(|e| !e.is_null()), status);
        let usage = self.usage_so_far();
        self.attempt
            .finish(status, Some(terminal["error"].clone()), Err(message), usage)
            .await
    }

    async fn on_turn_completed(
        &mut self,
        status: &str,
        terminal: &Value,
    ) -> Result<String, String> {
        if status != "completed" {
            return self.finish_failed(status, terminal).await;
        }
        let usage = self.usage_so_far();
        if !self.lagged {
            return self
                .attempt
                .finish("completed", None, final_answer(self.items.values()), usage)
                .await;
        }
        // Item events may have been skipped; the thread is the source
        // of truth for the finished turn's items. Record the outcome
        // first, so a failed read leaves a settled receipt.
        self.attempt.terminal = true;
        self.attempt.record["state"] = json!("completed");
        self.attempt.save()?;
        let result = read_turn(self.c, self.thread, self.turn)
            .await
            .and_then(|snapshot| turn_answer(&snapshot));
        self.attempt
            .finish("completed_reconciled", None, result, usage)
            .await
    }

    /// Never lose terminal output silently. Fresh threads contain exactly
    /// one submitted turn; read is reconciliation, never a new submission.
    async fn on_lagged(&mut self, skipped: u64) -> Result<Option<String>, String> {
        logging::emit(
            self.call.app,
            format!(
                "[App Server] {}: event stream lagged by {skipped}; reconciling from the thread",
                self.call.label
            ),
        );
        let terminal = read_turn(self.c, self.thread, self.turn).await?;
        match terminal["status"].as_str() {
            // The turn is still running: tool requests arrive through
            // the lossless sink, so keep waiting and reconcile items at
            // the end.
            Some("inProgress") | None => {
                self.lagged = true;
                self.attempt.record["lagged"] = json!(true);
                self.attempt.save()?;
                Ok(None)
            }
            // The skipped events may have held this turn's own
            // turn/completed, which will never arrive now.
            Some("completed") => {
                let usage = self.usage_so_far();
                self.attempt
                    .finish("completed_reconciled", None, turn_answer(&terminal), usage)
                    .await
                    .map(Some)
            }
            Some(status) => self.finish_failed(status, &terminal).await.map(Some),
        }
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
pub(super) fn update_usage(
    usage: &mut crate::models::CallUsage,
    spent: &crate::models::CallUsage,
    snapshot: &Value,
) -> Option<crate::models::CallUsage> {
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

fn parse_usage(value: &Value) -> crate::models::CallUsage {
    crate::models::CallUsage {
        input_tokens: value["inputTokens"].as_u64().unwrap_or(0),
        output_tokens: value["outputTokens"].as_u64().unwrap_or(0),
        cached_input_tokens: value["cachedInputTokens"].as_u64().unwrap_or(0),
        cache_write_input_tokens: value["cacheWriteInputTokens"].as_u64().unwrap_or(0),
        ..Default::default()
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
#[path = "turn_events_tests.rs"]
mod tests;

#[cfg(test)]
mod compact_length_tests {
    #[test]
    fn counts_what_to_string_produces() {
        let value = serde_json::json!({"z": [1, 2.5, null], "a": "é\"\n", "m": {"k": true}});
        assert_eq!(super::compact_json_len(&value), value.to_string().len());
    }
}
