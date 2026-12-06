//! Bounded response previews for the Review console, independent of verbose logs.
use super::{current, current_pass, write_to_sink};
use crate::emit::EventBus;
use std::time::{Duration, Instant};

pub const MAX_RESPONSE_PREVIEW: usize = 64 * 1024;

fn preview(text: &str) -> (&str, bool) {
    let mut end = text.len().min(MAX_RESPONSE_PREVIEW);
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    (&text[..end], end < text.len())
}

pub fn emit_response(app: &EventBus, text: &str, state: &str) {
    emit_snapshot(app, text, state, false);
}

fn emit_snapshot(app: &EventBus, text: &str, state: &str, truncated: bool) {
    let Some(session) = current() else {
        return;
    };
    let (text, cut) = preview(text);
    let line = match state {
        "complete" => "Model response available",
        "error" => "ERROR: model session failed",
        _ => "Model output updated",
    };
    let level = if state == "error" { "error" } else { "info" };
    // Full retained responses already have their own response-journal artifacts.
    // Keep the console transcript compact; never write every streaming snapshot.
    if state != "streaming" {
        write_to_sink(line, level, Some(session.id), Some(&session.label));
    }
    app.emit_event(
        "pipeline:log",
        serde_json::json!({
            "line": line, "level": level, "session": session.id, "label": session.label,
            "pass": current_pass(),
            "response": { "text": text, "state": state, "truncated": truncated || cut }
        }),
    )
    .ok();
}

/// One current message per call. Bound allocation and emit at most five snapshots
/// per second even when the native provider emits a delta for every token.
pub struct ResponsePreview {
    item: String,
    text: String,
    truncated: bool,
    emitted: Instant,
}
impl Default for ResponsePreview {
    fn default() -> Self {
        Self {
            item: String::new(),
            text: String::new(),
            truncated: false,
            emitted: Instant::now() - Duration::from_secs(1),
        }
    }
}
impl ResponsePreview {
    pub fn delta(&mut self, app: &EventBus, item: &str, delta: &str) {
        if self.item != item {
            self.item = item.to_string();
            self.text.clear();
            self.truncated = false;
        }
        if self.truncated {
            return;
        }
        let room = MAX_RESPONSE_PREVIEW.saturating_sub(self.text.len());
        let mut end = delta.len().min(room);
        while !delta.is_char_boundary(end) {
            end -= 1;
        }
        self.text.push_str(&delta[..end]);
        self.truncated = end < delta.len();
        if self.truncated || self.emitted.elapsed() >= Duration::from_millis(200) {
            emit_snapshot(app, &self.text, "streaming", self.truncated);
            self.emitted = Instant::now();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[derive(Default)]
    struct Events(std::sync::Mutex<Vec<serde_json::Value>>);
    impl crate::emit::Events for Events {
        fn emit_event(
            &self,
            _: &str,
            payload: serde_json::Value,
        ) -> Result<(), crate::emit::EmitError> {
            self.0.lock().unwrap().push(payload);
            Ok(())
        }
    }
    #[test]
    fn previews_are_bounded_unicode_safe_and_session_tagged() {
        let events = std::sync::Arc::new(Events::default());
        let bus: EventBus = events.clone();
        tokio::runtime::Builder::new_current_thread()
            .build()
            .unwrap()
            .block_on(super::super::with_session(42, "Review", async {
                emit_response(&bus, &"🙂".repeat(MAX_RESPONSE_PREVIEW), "complete");
                let mut live = ResponsePreview::default();
                live.delta(&bus, "first", "hello");
                live.delta(&bus, "first", &"🙂".repeat(MAX_RESPONSE_PREVIEW));
                assert!(live.text.len() <= MAX_RESPONSE_PREVIEW);
                assert!(live.truncated);
            }));
        let values = events.0.lock().unwrap();
        assert_eq!(values[0]["session"], 42);
        assert_eq!(values[0]["response"]["state"], "complete");
        assert_eq!(values[0]["response"]["truncated"], true);
        assert!(values[0]["response"]["text"].as_str().unwrap().len() <= MAX_RESPONSE_PREVIEW);
    }
}
