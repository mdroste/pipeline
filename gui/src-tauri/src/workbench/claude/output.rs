//! What one Claude Code process writes, one frame at a time.
//!
//! Frames are read as the turn needs them, so a process that writes faster
//! waits. While a tool works, the turn reads a little ahead to hear that Claude
//! Code gave up on that tool; those frames are kept, in order, for the turn.

use serde_json::Value;
use std::collections::VecDeque;
use std::future::Future;
use std::pin::Pin;
use tokio::io::BufReader;
use tokio::process::ChildStdout;

pub(super) const CLOSED: &str = "Claude Code closed its output before completing the turn. Check its selected sign-in and CLI version.";
/// The most Claude Code may write in one frame. It echoes each tool result, and
/// the echo can carry the result twice, so this is twice the input limit.
const FRAME_LIMIT: usize = 2 * super::input::INPUT_FRAME_LIMIT;
/// How far ahead a turn reads while a tool works.
const AHEAD_FRAMES: usize = 4096;
const AHEAD_BYTES: usize = 16 * 1024 * 1024;

/// One frame and its size on the wire.
type Frame = Result<(Value, usize), String>;
type Reading = Pin<Box<dyn Future<Output = (BufReader<ChildStdout>, Frame)> + Send>>;

pub(super) struct Output {
    /// None while `reading` holds it.
    stdout: Option<BufReader<ChildStdout>>,
    /// A frame begun and not finished. It outlives a wait that is given up, so
    /// no part of a frame is lost.
    reading: Option<Reading>,
    ahead: VecDeque<Frame>,
    ahead_bytes: usize,
}

impl Output {
    pub(super) fn new(stdout: ChildStdout) -> Self {
        Self {
            stdout: Some(BufReader::new(stdout)),
            reading: None,
            ahead: VecDeque::new(),
            ahead_bytes: 0,
        }
    }

    pub(super) async fn read(&mut self) -> Frame {
        if let Some(frame) = self.ahead.pop_front() {
            self.ahead_bytes -= frame.as_ref().map_or(0, |(_, size)| *size);
            return frame;
        }
        self.next().await
    }

    async fn next(&mut self) -> Frame {
        if let Some(mut stdout) = self.stdout.take() {
            self.reading = Some(Box::pin(async move {
                let frame = read_frame(&mut stdout).await;
                (stdout, frame)
            }));
        }
        let Some(reading) = self.reading.as_mut() else {
            return Err(CLOSED.into());
        };
        let (stdout, frame) = reading.await;
        self.reading = None;
        self.stdout = Some(stdout);
        frame
    }

    /// Why there is nothing left to read, once that is known.
    pub(super) fn ended(&self) -> Option<String> {
        self.ahead.iter().find_map(|frame| frame.clone().err())
    }

    /// Returns once nobody waits for the answer to this control request: Claude
    /// Code canceled it, or its output ended. Until then it only keeps frames.
    pub(super) async fn given_up(&mut self, request: &Value) {
        let over = |frame: &Frame| match frame {
            Ok((frame, _)) => cancels(frame, request),
            Err(_) => true,
        };
        if self.ahead.iter().any(over) {
            return;
        }
        while self.ahead.len() < AHEAD_FRAMES && self.ahead_bytes < AHEAD_BYTES {
            let frame = self.next().await;
            let over = over(&frame);
            self.ahead_bytes += frame.as_ref().map_or(0, |(_, size)| *size);
            self.ahead.push_back(frame);
            if over {
                return;
            }
        }
        // Far enough ahead. The rest waits in the pipe until the tool is done.
        std::future::pending::<()>().await;
    }
}

/// Claude Code withdraws a tool call with MCP's own notice, and any control
/// request with a frame that names it.
fn cancels(frame: &Value, request: &Value) -> bool {
    let message = &frame["request"]["message"];
    let call = &request["request"]["message"]["id"];
    (frame["type"] == "control_cancel_request" && frame["request_id"] == request["request_id"])
        || (message["method"] == "notifications/cancelled"
            && !call.is_null()
            && message["params"]["requestId"] == *call)
}

async fn read_frame(stdout: &mut BufReader<ChildStdout>) -> Frame {
    let line = crate::agent_runtime::io::next_bounded_line(stdout, FRAME_LIMIT)
        .await
        .map_err(|e| e.to_string())?
        .ok_or(CLOSED)?;
    if line.truncated {
        return Err("Claude output exceeded its frame limit".into());
    }
    serde_json::from_str(&line.text)
        .map(|value| (value, line.text.len()))
        .map_err(|_| "Claude Code emitted invalid stream-json".into())
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use serde_json::json;
    use std::time::Duration;

    fn output(script: &str) -> (tokio::process::Child, Output) {
        let mut child = tokio::process::Command::new("/bin/sh")
            .arg("-c")
            .arg(script)
            .stdout(std::process::Stdio::piped())
            .kill_on_drop(true)
            .spawn()
            .unwrap();
        let stdout = child.stdout.take().unwrap();
        (child, Output::new(stdout))
    }

    #[tokio::test]
    async fn frames_read_ahead_keep_their_order_and_no_part_is_lost() {
        let request = json!({"request_id":"r1","request":{"message":{"id":4}}});
        let (_child, mut output) = output(
            r#"printf '{"n":1}\n{"n":'
sleep 1
printf '2}\n{"type":"control_cancel_request","request_id":"r1"}\n{"n":3}\n'"#,
        );
        // The tool finished while half of the second frame had arrived.
        let waited =
            tokio::time::timeout(Duration::from_millis(500), output.given_up(&request)).await;
        assert!(waited.is_err());
        assert_eq!(output.read().await.unwrap().0["n"], 1);
        output.given_up(&request).await;
        // Heard again by a call that starts later, without reading on.
        output.given_up(&request).await;
        assert_eq!(output.read().await.unwrap().0["n"], 2);
        assert_eq!(output.read().await.unwrap().0["request_id"], "r1");
        assert_eq!(output.read().await.unwrap().0["n"], 3);
        output.given_up(&request).await;
        assert_eq!(output.read().await.unwrap_err(), CLOSED);
        assert_eq!(output.read().await.unwrap_err(), CLOSED);
    }

    #[test]
    fn only_the_named_call_is_canceled() {
        let request = json!({"request_id":"r1","request":{"message":{"id":4}}});
        let notice = |id: Value| json!({"request_id":"r2","request":{"message":{"method":"notifications/cancelled","params":{"requestId":id}}}});
        assert!(cancels(&notice(json!(4)), &request));
        assert!(!cancels(&notice(json!(5)), &request));
        let command = json!({"request_id":"r1","request":{"subtype":"can_use_tool"}});
        assert!(!cancels(&notice(Value::Null), &command));
        let cancel = json!({"type":"control_cancel_request","request_id":"r1"});
        assert!(cancels(&cancel, &command) && cancels(&cancel, &request));
    }
}
