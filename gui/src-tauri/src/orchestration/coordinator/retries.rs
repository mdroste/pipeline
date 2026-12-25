//! When a step that failed runs again on its own.
//!
//! Only a failure that provably did nothing is repeated: a step that only
//! reads, such as an arXiv search, an assistant turn that ended in a recorded
//! failure before the assistant used a tool or changed a file, or a message
//! that never left Pipeline because ChatGPT couldn't be reached. A turn
//! whose outcome is unknown is never sent again, and neither is anything whose
//! failure would only recur, such as a missing sign-in.
//!
//! The failed attempt stays on its receipt as `retrying` until its time comes.
//! The scheduler then moves it to the retry journal, which frees the address,
//! and the step is dispatched as a new action. It did nothing, so it doesn't
//! count against an action limit.
use crate::connections::ConnectionId;
use crate::orchestration::adapters;
use crate::orchestration::definition::Kind;
use crate::orchestration::state::TIME_LIMIT_REACHED;
use crate::orchestration::state::{self, Progress, Ready, Receipt};
use crate::orchestration::store::{now, Result, Store, TaskRun};
use crate::workbench::{runtime, tasks};
use serde_json::Value;

/// The receipt state of a failed attempt that is waiting to run again.
pub(in crate::orchestration) const RETRYING: &str = "retrying";
/// Seconds before each automatic attempt; after the last, the run needs you.
const DELAYS: [i64; 3] = [60, 300, 1800];
/// The waits when a plan's limit was reached and its reset isn't known, as with
/// every ChatGPT plan. Together they outlast a five-hour limit.
const UNKNOWN_RESETS: [i64; 3] = [3600, 7200, 7200];
/// Usage is counted a little after the reset the provider reports.
const RESET_MARGIN: i64 = 60;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::orchestration) enum Cause {
    /// A read-only step failed, or the provider could not be reached.
    Unavailable,
    /// The subscription's usage limit was reached, with its reset if known.
    UsageLimit { resets_at: Option<i64> },
}

/// Why a step's failure may be repeated; None when it needs the researcher.
pub(in crate::orchestration) async fn cause(
    store: &Store,
    run: &TaskRun,
    ready: &Ready,
    operation: &str,
    result: &Result<Value>,
) -> Option<Cause> {
    match (Kind::of(&ready.step.action), result) {
        (Kind::PaperSearch | Kind::Digest, Err(error)) => {
            (!error.starts_with("task_busy:")).then_some(Cause::Unavailable)
        }
        // A failed lookup is a saved record, so it comes back as a result.
        (Kind::LiteratureLookup, Ok(value)) => {
            adapters::terminal_failure(value).then_some(Cause::Unavailable)
        }
        (Kind::Workspace, Err(error)) if error != TIME_LIMIT_REACHED => {
            adapters::contract::unreachable(store, operation).then_some(Cause::Unavailable)
        }
        (Kind::Workspace, Ok(value)) if value["state"] == "failed" => {
            let connection = run.scope.connection_id?;
            let limited = usage_limited(value);
            if !(limited && subscription(connection) || unreachable(value)) {
                return None;
            }
            let session = run.scope.session_id.clone()?;
            let turn = value["turnId"].as_str()?.to_owned();
            let idle = crate::workbench::store::run_store(move |s| {
                tasks::turn_only_spoke(&s, &session, &turn)
            })
            .await
            .unwrap_or(false);
            if !idle {
                return None;
            }
            if limited {
                return Some(Cause::UsageLimit {
                    resets_at: runtime::usage_resets_at(connection).await,
                });
            }
            Some(Cause::Unavailable)
        }
        _ => None,
    }
}

/// Only a plan's limit comes back by itself. An API account that ran out of
/// credit needs its owner.
fn subscription(connection: ConnectionId) -> bool {
    matches!(connection, ConnectionId::Chatgpt | ConnectionId::ClaudeCode)
}

fn usage_limited(value: &Value) -> bool {
    value["errorCode"] == "usageLimitExceeded"
        || value["error"]
            .as_str()
            .is_some_and(crate::pipeline::provider_error::is_usage_limit_error)
}

/// The provider could not be reached, or was too busy to answer.
fn unreachable(value: &Value) -> bool {
    if value["errorCode"].as_str().is_some_and(|code| {
        [
            "httpConnectionFailed",
            "responseStreamConnectionFailed",
            "responseStreamDisconnected",
            "responseTooManyFailedAttempts",
            "serverOverloaded",
            "internalServerError",
        ]
        .contains(&code)
    }) {
        return true;
    }
    value["error"].as_str().is_some_and(|error| {
        let lower = error.to_lowercase();
        crate::pipeline::provider_error::is_throttling_error(error)
            || [
                "stream disconnected",
                "connection error",
                "connection refused",
                "connection reset",
                "unable to connect",
                "could not connect",
                "failed to connect",
                "error sending request",
                "network error",
                "network is unreachable",
                "service unavailable",
                "temporarily unavailable",
                "overloaded",
                "bad gateway",
                "gateway timeout",
                "internal server error",
            ]
            .iter()
            .any(|pattern| lower.contains(pattern))
    })
}

/// When this step runs again, or None once it has used its automatic attempts
/// or would only run past a deadline.
pub(in crate::orchestration) fn next(
    run: &TaskRun,
    address: &str,
    cause: Cause,
    time: i64,
) -> Option<i64> {
    let used = run.progress.retries.get(address).copied().unwrap_or(0) as usize;
    let delay = *DELAYS.get(used)?;
    let at = match cause {
        Cause::Unavailable => time + delay,
        Cause::UsageLimit { resets_at } => resets_at
            .filter(|at| *at > time)
            .map_or(time + UNKNOWN_RESETS[used], |at| at + RESET_MARGIN),
    };
    let group_ends = run
        .progress
        .group_deadlines
        .iter()
        .filter(|(group, _)| address.starts_with(&format!("{group}/")))
        .map(|(_, ends)| *ends)
        .min();
    (at < run.deadline_at && group_ends.is_none_or(|ends| at < ends)).then_some(at)
}

/// What the run says while it waits to try again.
pub(in crate::orchestration) fn reason(cause: Cause, error: &str, at: i64) -> String {
    let when = when(at, chrono::Local::now());
    match cause {
        Cause::UsageLimit { .. } => format!("Usage limit reached. Trying again {when}."),
        Cause::Unavailable => {
            let error = crate::text::prefix(error.trim(), 300);
            let stop = if error.ends_with(['.', '!', '?']) {
                ""
            } else {
                "."
            };
            format!("{error}{stop} Trying again {when}.")
        }
    }
}

fn when(at: i64, now: chrono::DateTime<chrono::Local>) -> String {
    let Some(at) = chrono::DateTime::from_timestamp(at, 0) else {
        return "later".into();
    };
    let at = at.with_timezone(&chrono::Local);
    let clock = at.format("%-I:%M %p");
    if at.date_naive() == now.date_naive() {
        format!("at {clock}")
    } else {
        format!("{} at {clock}", at.format("on %b %-d"))
    }
}

impl TaskRun {
    /// When this run tries a failed step again, while it only waits for that.
    pub(in crate::orchestration) fn retry_wait(&self) -> Option<i64> {
        let receipts = self.progress.receipts.values();
        receipts
            .filter(|r| self.state == "waiting" && r.state == RETRYING)
            .filter_map(|r| r.wake_at)
            .min()
    }

    /// Holds a failed step until it runs again, and returns what the run says
    /// meanwhile. None when it has to ask the researcher instead.
    pub(in crate::orchestration) fn wait_to_retry(
        &mut self,
        address: &str,
        cause: Cause,
        error: String,
        output: Option<Value>,
        cursor: Option<&str>,
    ) -> Option<String> {
        if ["cancelled", "cancelling"].contains(&self.state.as_str()) {
            return None;
        }
        let time = now();
        let at = next(self, address, cause, time)?;
        let said = reason(cause, &error, at);
        let receipt = self.progress.receipts.get_mut(address)?;
        receipt.state = RETRYING.into();
        receipt.finished_at = Some(time);
        receipt.wake_at = Some(at);
        receipt.output = output;
        receipt.error = Some(error);
        // The failed turn moved the conversation, as it does for a Retry.
        if let Some(cursor) = cursor {
            self.scope.session_cursor = Some(cursor.into());
        }
        *self.progress.retries.entry(address.into()).or_default() += 1;
        self.progress.actions = self.progress.actions.saturating_sub(1);
        if self.state != "paused" {
            let running = self
                .progress
                .receipts
                .values()
                .any(|r| r.state == "running");
            self.state = if running { "running" } else { "waiting" }.into();
            // Another branch may have a step ready now; otherwise nothing
            // happens before the earliest wait ends.
            let ready = matches!(
                state::advance(&self.chain, &mut self.progress.clone(), &self.inputs),
                state::Advance::Ready(_)
            );
            // A finished timer keeps the time it ended.
            let waits = self.progress.receipts.values();
            let waits = waits
                .filter(|r| ["timer", "input", RETRYING].contains(&r.state.as_str()))
                .filter_map(|r| r.wake_at);
            self.due_at = if ready { Some(time) } else { waits.min() };
            self.reason = Some(said.clone());
        }
        Some(said)
    }
}

impl Progress {
    /// Takes the failed attempts whose time has come, freeing their addresses.
    pub(in crate::orchestration) fn due_retries(&mut self, time: i64) -> Vec<Receipt> {
        let due: Vec<String> = self
            .receipts
            .iter()
            .filter(|(_, r)| r.state == RETRYING && r.wake_at.is_none_or(|at| at <= time))
            .map(|(address, _)| address.clone())
            .collect();
        due.iter()
            .filter_map(|address| self.receipts.remove(address))
            .collect()
    }

    /// Makes every waiting attempt due. False when none is waiting.
    pub(in crate::orchestration) fn hurry_retries(&mut self, time: i64) -> bool {
        let mut any = false;
        for receipt in self.receipts.values_mut() {
            if receipt.state == RETRYING {
                receipt.wake_at = Some(time);
                any = true;
            }
        }
        any
    }

    /// Ends the waits a stop or a new schedule run leaves behind.
    pub(in crate::orchestration) fn drop_retries(&mut self) {
        for receipt in self.receipts.values_mut() {
            if receipt.state == RETRYING {
                receipt.state = "failed".into();
                receipt.wake_at = None;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_limit_or_an_unreachable_provider_is_told_from_a_lasting_failure() {
        for limited in [
            json!({"errorCode":"usageLimitExceeded"}),
            json!({"error":"You've hit your limit · resets 3am"}),
        ] {
            assert!(usage_limited(&limited), "{limited}");
        }
        for away in [
            json!({"errorCode":"responseStreamDisconnected","error":"x"}),
            json!({"error":"API Error: Unable to connect to API"}),
            json!({"error":"429 Too Many Requests"}),
        ] {
            assert!(unreachable(&away), "{away}");
        }
        for lasting in [
            json!({"error":"ChatGPT sign-in needs attention. Reconnect in Settings, then retry."}),
            json!({"error":"The model gpt-0 does not exist"}),
            json!({}),
        ] {
            assert!(
                !unreachable(&lasting) && !usage_limited(&lasting),
                "{lasting}"
            );
        }
        assert!(subscription(ConnectionId::ClaudeCode));
        assert!(!subscription(ConnectionId::OpenAiApi));
    }

    #[test]
    fn the_time_names_the_day_only_when_it_is_another_day() {
        use chrono::TimeZone;
        let now = chrono::Local
            .with_ymd_and_hms(2026, 12, 22, 9, 0, 0)
            .unwrap();
        let later = |hours| (now + chrono::Duration::hours(hours)).timestamp();
        assert_eq!(when(later(5), now), "at 2:00 PM");
        assert_eq!(when(later(24), now), "on Dec 23 at 9:00 AM");
    }
}
