//! Claude's success result identifies the final answer. Until it arrives, the
//! latest assistant item remains open; a following assistant completes it as
//! commentary. Each item is completed once, matching the projector's replay key.
use super::{NormalizedEvent, Turn};
use serde_json::{json, Value};

/// Whether a `result` carries Claude's answer. Claude Code marks a finished
/// answer as an error when Automatic review could not check some of its actions.
/// Those did not run, Claude was told so, and the answer still stands.
pub(super) fn succeeded(result: &Value) -> bool {
    let unchecked = || {
        result["terminal_reason"] == "completed"
            && result["permission_denials"]
                .as_array()
                .is_some_and(|denied| {
                    denied
                        .iter()
                        .any(|action| !action["auto_mode_unchecked"].is_null())
                })
    };
    result["subtype"] == "success" && (result["is_error"] == false || unchecked())
}

#[derive(Default)]
pub(super) struct Answers {
    pub index: usize,
    pending: Option<String>,
    pub final_received: bool,
    /// Tools were refused at the turn's limit, so its answer may be partial.
    pub cut_off: bool,
}

impl Answers {
    pub fn stream_index(&self) -> usize {
        self.index + usize::from(self.pending.is_some())
    }
    /// `last` says whether a successful result ends the turn. One that does not
    /// is followed by the answer to a message added while Claude worked.
    pub fn observe(&mut self, value: &Value, turn: &Turn, last: bool) -> Vec<NormalizedEvent> {
        let mut events = Vec::new();
        match value["type"].as_str() {
            Some("assistant") if value["parent_tool_use_id"].is_null() => {
                let text = value["message"]["content"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter(|part| part["type"] == "text")
                    .filter_map(|part| part["text"].as_str())
                    .collect::<Vec<_>>()
                    .join("\n");
                if let Some(previous) = self.pending.take() {
                    events.push(self.event(turn, &previous, true, false));
                    self.index += 1;
                }
                if !text.is_empty() {
                    events.push(self.event(turn, &text, false, false));
                    self.pending = Some(text);
                }
            }
            Some("result") => {
                let success = succeeded(value);
                let text = if success {
                    value["result"]
                        .as_str()
                        .filter(|s| !s.is_empty())
                        .map(str::to_owned)
                        .or_else(|| self.pending.take())
                } else {
                    self.pending.take()
                };
                if let Some(text) = text {
                    events.push(self.event(turn, &text, true, success && last));
                    self.final_received = success && last;
                    self.index += usize::from(!last);
                }
                self.pending = None;
            }
            _ => {}
        }
        events
    }

    fn event(
        &self,
        turn: &Turn,
        text: &str,
        complete: bool,
        final_answer: bool,
    ) -> NormalizedEvent {
        let item_id = format!("{}-assistant-{}", turn.id, self.index);
        let phase = match (final_answer, self.cut_off) {
            (true, true) => "incomplete",
            (true, false) => "final_answer",
            (false, _) => "commentary",
        };
        let item = json!({"id":item_id,"type":"agentMessage","text":text,"runtime":turn.runtime,"model":turn.model,"phase":phase});
        if complete {
            NormalizedEvent::ItemCompleted {
                epoch: turn.epoch,
                thread_id: turn.thread.clone(),
                turn_id: turn.id.clone(),
                item_id,
                item_kind: "agentMessage".into(),
                item,
            }
        } else {
            NormalizedEvent::ItemStarted {
                epoch: turn.epoch,
                thread_id: turn.thread.clone(),
                turn_id: turn.id.clone(),
                item_id,
                item_kind: "agentMessage".into(),
                item,
            }
        }
    }
}
