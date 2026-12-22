//! What Pipeline writes to one Claude Code process, including messages the
//! researcher adds while the response runs.
//!
//! Claude Code reads an added message at its next step. One that arrives too
//! late for that gets a round of its own, after the `result` that would
//! otherwise end the turn, and that `result` does not say so. Its
//! `command_lifecycle` frames do: a message is waiting until it is reported
//! `started`. So a turn ends at a `result` only when nothing is waiting, and
//! deciding that and refusing later messages is one step under the same lock
//! as each write. No message can fall between them.

use serde_json::{json, Value};
use std::collections::HashSet;
use std::sync::Arc;
use tokio::io::AsyncWriteExt;
use tokio::process::ChildStdin;
use tokio::sync::Mutex;

/// The most Pipeline writes to Claude Code in one frame.
pub(super) const INPUT_FRAME_LIMIT: usize = 8 * 1024 * 1024;

struct State {
    stdin: ChildStdin,
    /// This Claude Code reports what becomes of each added message.
    reports: bool,
    /// The turn has ended, so an added message would never be read.
    closed: bool,
    waiting: HashSet<String>,
}

#[derive(Clone)]
pub(super) struct Input(Arc<Mutex<State>>);

impl Input {
    pub(super) fn new(stdin: ChildStdin) -> Self {
        Self(Arc::new(Mutex::new(State {
            stdin,
            reports: false,
            closed: false,
            waiting: HashSet::new(),
        })))
    }

    /// Writes one frame and returns its size on the wire.
    pub(super) async fn write(&self, value: &Value) -> Result<usize, String> {
        write(&mut self.0.lock().await.stdin, value).await
    }

    /// Reads what the CLI said it supports when it started.
    pub(super) async fn initialized(&self, initialization: &Value) {
        self.0.lock().await.reports = initialization["capabilities"]
            .as_array()
            .is_some_and(|names| names.iter().any(|name| name == "msg_lifecycle_v1"));
    }

    /// Adds a message to the running turn and returns its ID. An error means
    /// Claude Code never read it.
    pub(super) async fn add(&self, text: &str) -> Result<String, String> {
        let mut state = self.0.lock().await;
        if state.closed {
            return Err("The response has already finished.".into());
        }
        if !state.reports {
            return Err("Update Claude Code to send a message while a response is running.".into());
        }
        let id = message_id()?;
        let message = json!({"type":"user","message":{"role":"user","content":text},"parent_tool_use_id":null,"session_id":"","uuid":id,"priority":"next"});
        write(&mut state.stdin, &message)
            .await
            .map_err(|_| "The response has already finished.".to_string())?;
        state.waiting.insert(id.clone());
        Ok(id)
    }

    /// Follows one `command_lifecycle` frame.
    pub(super) async fn observe(&self, frame: &Value) {
        if frame["state"] == "queued" {
            return;
        }
        if let Some(id) = frame["command_uuid"].as_str() {
            self.0.lock().await.waiting.remove(id);
        }
    }

    /// Ends the turn unless an added message is still waiting to be read.
    pub(super) async fn finish(&self) -> bool {
        let mut state = self.0.lock().await;
        if state.waiting.is_empty() {
            state.closed = true;
        }
        state.closed
    }

    /// Closes the pipe before the process is stopped. A write in progress
    /// holds the lock, and stopping the process ends it.
    pub(super) async fn shut_down(&self) {
        if let Ok(mut state) = self.0.try_lock() {
            state.closed = true;
            let _ = state.stdin.shutdown().await;
        }
    }
}

async fn write(stdin: &mut ChildStdin, value: &Value) -> Result<usize, String> {
    let mut text = serde_json::to_vec(value).map_err(|e| e.to_string())?;
    if text.len() > INPUT_FRAME_LIMIT {
        return Err("Claude input exceeded its 8 MiB limit".into());
    }
    text.push(b'\n');
    stdin.write_all(&text).await.map_err(|e| e.to_string())?;
    stdin.flush().await.map_err(|e| e.to_string())?;
    Ok(text.len())
}

/// Claude Code reports on a message only when its ID is a UUID.
fn message_id() -> Result<String, String> {
    let mut bytes = [0u8; 16];
    getrandom::fill(&mut bytes).map_err(|e| e.to_string())?;
    bytes[6] = (bytes[6] & 0x0f) | 0x40;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    let hex: String = bytes.iter().map(|byte| format!("{byte:02x}")).collect();
    Ok(format!(
        "{}-{}-{}-{}-{}",
        &hex[..8],
        &hex[8..12],
        &hex[12..16],
        &hex[16..20],
        &hex[20..]
    ))
}
