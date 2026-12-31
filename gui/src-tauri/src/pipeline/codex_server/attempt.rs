//! The durable record of one submitted turn, and the thread it ran on.
//!
//! A settled attempt normally deletes its native thread. When the step may
//! still ask for a correction, a finished attempt hands the open thread to its
//! [`CorrectionSlot`] instead. The next attempt continues there with its own
//! receipt, and from then on that receipt owns the thread: the earlier one
//! names it in `native_thread_kept_by`, so startup cleanup never deletes a
//! thread an unresolved call still needs.
//!
//! An ephemeral thread (a fork of shared material, see `shared.rs`) isn't on
//! disk. It is closed rather than deleted, and only its status can be read.

use super::connection::{Connection, ThreadHold};
use super::rounds::Rounds;
use crate::agent_runtime::events::NormalizedEvent;
use crate::pipeline::correction::CorrectionSlot;
use crate::safety::private_write;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::OwnedRwLockReadGuard;

pub(super) struct Attempt {
    pub connection: Arc<Connection>,
    pub lease: Option<OwnedRwLockReadGuard<()>>,
    pub account_lease: Option<OwnedRwLockReadGuard<()>>,
    pub path: PathBuf,
    pub record: Value,
    pub thread: Option<String>,
    pub turn: Option<String>,
    pub terminal: bool,
    pub ephemeral: bool,
    pub rounds: Rounds,
    /// Where a finished thread goes when its answer may need correcting.
    pub keep: Option<KeepOpen>,
}

/// What the next attempt needs to know about a thread left open for it.
pub(super) struct KeepOpen {
    pub slot: CorrectionSlot,
    pub contract: Value,
    pub model: String,
    /// Usage of the thread's earlier turns.
    pub spent: crate::models::CallUsage,
}

/// A finished thread waiting for its answer to be accepted or corrected, or
/// for other calls to start from what it loaded. Dropping it deletes the
/// thread. If its connection has closed, the next startup does.
pub struct KeptThread {
    hold: ThreadHold,
    /// Taken once another attempt owns the thread or it has been deleted.
    thread: Option<String>,
    /// The settled receipt of the turn that finished last.
    path: PathBuf,
    record: Value,
    contract: Value,
    model: String,
    spent: crate::models::CallUsage,
    /// A copy of this thread started without its prompt cache.
    copies_miss: AtomicBool,
}

impl KeptThread {
    /// Whether the next attempt on `connection` can continue here. Everything
    /// fixed when the thread started must still be what the attempt asks for.
    pub(super) fn fits(&self, connection: &Arc<Connection>, contract: &Value) -> bool {
        self.thread.is_some()
            && self.hold.is_on(connection)
            && !connection.native.client.is_closed()
            && self.contract == *contract
            && !self.copies_miss()
    }

    pub(super) fn thread(&self) -> Option<&str> {
        self.thread.as_deref()
    }

    /// The attempt whose receipt holds this thread's prompt.
    pub(super) fn attempt(&self) -> &str {
        self.record["id"].as_str().unwrap_or_default()
    }

    /// Check that a copy reused what this thread loaded. If it paid for the
    /// material again, later calls gain nothing from copies.
    pub(super) fn note_first_round(&self, usage: crate::models::CallUsage) {
        if usage.cached_input_tokens < self.spent.input_tokens / 2 {
            self.copies_miss.store(true, Ordering::Relaxed);
        }
    }

    pub(super) fn copies_miss(&self) -> bool {
        self.copies_miss.load(Ordering::Relaxed)
    }

    pub(super) fn ephemeral(&self) -> bool {
        is_ephemeral(&self.record)
    }

    pub(super) fn model(&self) -> &str {
        &self.model
    }

    /// The App Server counts usage per thread, so a later turn's totals
    /// include these.
    pub(super) fn spent(&self) -> crate::models::CallUsage {
        self.spent
    }

    /// Make attempt `id` the owner of the thread. Call only once that
    /// attempt's receipt names the thread, so one always does.
    pub(super) fn hand_over(mut self, id: &str) -> Result<(), String> {
        self.thread = None;
        self.record["native_thread_kept_by"] = json!(id);
        private_write(
            &self.path,
            &serde_json::to_vec_pretty(&self.record).map_err(|e| e.to_string())?,
        )
    }

    pub(crate) async fn delete(mut self) {
        let Some(thread) = self.thread.take() else {
            return;
        };
        if let Some(connection) = self.hold.open() {
            forget_settled_thread(&connection, &thread, &self.path, &mut self.record).await;
        }
    }
}

impl Drop for KeptThread {
    fn drop(&mut self) {
        let Some(thread) = self.thread.take() else {
            return;
        };
        // Without a runtime the next startup deletes it.
        let Ok(runtime) = tokio::runtime::Handle::try_current() else {
            return;
        };
        let hold = self.hold.clone();
        let path = std::mem::take(&mut self.path);
        let mut record = self.record.take();
        runtime.spawn(async move {
            if let Some(connection) = hold.open() {
                forget_settled_thread(&connection, &thread, &path, &mut record).await;
            }
        });
    }
}

impl Attempt {
    pub fn save(&mut self) -> Result<(), String> {
        self.note_rounds();
        private_write(
            &self.path,
            &serde_json::to_vec_pretty(&self.record).map_err(|e| e.to_string())?,
        )
    }

    fn note_rounds(&mut self) {
        if let Some(rounds) = self.rounds.record() {
            self.record["rounds"] = rounds;
        }
    }

    /// Settle the call from its finished turn in one receipt write: outcome,
    /// usage and report or native error. Then delete the native thread, or
    /// leave it open for a correction if the turn produced a report.
    pub async fn finish(
        &mut self,
        state: &str,
        native_error: Option<Value>,
        result: Result<String, String>,
        usage: Option<crate::models::CallUsage>,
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
        match self.keep.take().filter(|_| result.is_ok()) {
            Some(keep) => self.keep_thread(keep, usage),
            None => self.forget_thread().await,
        }
        result
    }

    fn keep_thread(&mut self, keep: KeepOpen, usage: Option<crate::models::CallUsage>) {
        let mut spent = keep.spent;
        spent.add_usage(usage.unwrap_or_default());
        keep.slot.put(KeptThread {
            hold: ThreadHold::on(&self.connection),
            thread: self.thread.take(),
            path: self.path.clone(),
            record: self.record.clone(),
            contract: keep.contract,
            model: keep.model,
            spent,
            copies_miss: AtomicBool::new(false),
        });
    }

    /// Delete the native thread of a settled call and note it in the receipt.
    /// Only for receipts that will never need `thread/read` again.
    pub async fn forget_thread(&mut self) {
        let Some(thread) = self.thread.clone() else {
            return;
        };
        let deleted = close_thread(&self.connection, &thread, self.ephemeral).await;
        self.record["native_thread_deleted"] = json!(deleted);
        let _ = self.save();
        if !deleted && !self.ephemeral {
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

pub(super) fn is_ephemeral(record: &Value) -> bool {
    record["native_thread_ephemeral"] == true
}

/// Leave nothing of a settled thread behind: delete a saved one, unload an
/// ephemeral one.
async fn close_thread(c: &Connection, thread: &str, ephemeral: bool) -> bool {
    if !ephemeral {
        return delete_thread(c, thread).await.is_ok();
    }
    c.native
        .client
        .request(
            "thread/unsubscribe",
            json!({"threadId":thread}),
            Duration::from_secs(3),
        )
        .await
        .is_ok()
}

/// Whether the thread shows that `turn` is no longer running. An ephemeral
/// thread can't list its turns, but it only ever runs the one that was
/// submitted, so an idle thread answers the same question.
async fn turn_has_ended(c: &Connection, thread: &str, turn: &str, ephemeral: bool) -> bool {
    let snapshot = c
        .native
        .client
        .request(
            "thread/read",
            json!({"threadId":thread,"includeTurns":!ephemeral}),
            Duration::from_secs(3),
        )
        .await;
    let Ok(snapshot) = snapshot else {
        return false;
    };
    if ephemeral {
        return snapshot["thread"]["status"]["type"] == "idle";
    }
    snapshot["thread"]["turns"].as_array().is_some_and(|turns| {
        turns.iter().any(|t| {
            t["id"] == turn
                && matches!(
                    t["status"].as_str(),
                    Some("completed" | "failed" | "interrupted")
                )
        })
    })
}

/// [`Attempt::forget_thread`] for the cleanup task, which owns a copy of the
/// receipt instead of the guard.
async fn forget_settled_thread(c: &Connection, thread: &str, path: &Path, record: &mut Value) {
    let ephemeral = is_ephemeral(record);
    record["native_thread_deleted"] = json!(close_thread(c, thread, ephemeral).await);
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
        self.note_rounds();
        let c = self.connection.clone();
        let thread = self.thread.clone();
        let turn = self.turn.clone();
        let lease = self.lease.take();
        let account_lease = self.account_lease.take();
        let path = self.path.clone();
        let ephemeral = self.ephemeral;
        let mut record = self.record.clone();
        // A cleanup owner outlives the dropped call task. Native tools have no
        // artifact roots, and host tools stop polling with the call future.
        tokio::spawn(async move {
            let _lease = lease;
            let _account_lease = account_lease;
            // Nobody needs the answer of a turn that only loaded material.
            record["state"] = json!(if record["purpose"] == super::shared::PURPOSE {
                "abandoned"
            } else {
                "outcome_unknown"
            });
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
                    if turn_has_ended(&c, thread, turn, ephemeral).await {
                        record["cleanup"] = json!("terminal_reconciled");
                        let _ = private_write(
                            &path,
                            &serde_json::to_vec_pretty(&record).unwrap_or_default(),
                        );
                        forget_settled_thread(&c, thread, &path, &mut record).await;
                        return;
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
