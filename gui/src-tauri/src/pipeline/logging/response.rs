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

/// Log views leave streaming snapshots out; the step view shows their text.
const STREAMING_LINE: &str = "Writing response…";
/// The longest failure reason a console line carries; the snapshot keeps all of it.
const MAX_REASON_CHARS: usize = 240;

pub fn emit_response(app: &EventBus, text: &str, state: &str) {
    let line = match state {
        "complete" => "Response received".to_string(),
        "error" => failure_line(text, None),
        _ => STREAMING_LINE.to_string(),
    };
    emit_snapshot(app, text, state, &line, false);
}

/// The final snapshot of one call, with how long it took. "Received", not
/// "complete": the response is journaled before its envelope and schema are
/// checked, and it can still be rejected.
pub fn emit_finished(app: &EventBus, result: Result<&str, &str>, elapsed: Duration) {
    match result {
        Ok(text) => {
            let line = format!("Response received ({})", elapsed_text(elapsed));
            emit_snapshot(app, text, "complete", &line, false);
        }
        Err(error) => {
            let line = failure_line(error, Some(elapsed));
            emit_snapshot(app, error, "error", &line, false);
        }
    }
}

/// The first non-empty line of the reason, bounded for the console.
fn failure_line(error: &str, elapsed: Option<Duration>) -> String {
    let reason = error
        .lines()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .unwrap_or("no reason given");
    let mut short: String = reason.chars().take(MAX_REASON_CHARS).collect();
    if short.len() < reason.len() {
        short.push('…');
    }
    match elapsed {
        Some(elapsed) => format!(
            "ERROR: model call failed after {}: {short}",
            elapsed_text(elapsed)
        ),
        None => format!("ERROR: model call failed: {short}"),
    }
}

fn elapsed_text(elapsed: Duration) -> String {
    let secs = elapsed.as_secs();
    match secs {
        0 => "under 1s".to_string(),
        1..60 => format!("{secs}s"),
        60..3600 => format!("{}m {:02}s", secs / 60, secs % 60),
        _ => format!("{}h {:02}m", secs / 3600, secs % 3600 / 60),
    }
}

fn emit_snapshot(app: &EventBus, text: &str, state: &str, line: &str, truncated: bool) {
    let Some(session) = current() else {
        return;
    };
    let (text, cut) = preview(text);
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
            emit_snapshot(app, &self.text, "streaming", STREAMING_LINE, self.truncated);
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
                emit_finished(&bus, Ok("done"), Duration::from_secs(75));
            }));
        let values = events.0.lock().unwrap();
        assert_eq!(values[0]["session"], 42);
        assert_eq!(values[0]["response"]["state"], "complete");
        assert_eq!(values[0]["response"]["truncated"], true);
        assert!(values[0]["response"]["text"].as_str().unwrap().len() <= MAX_RESPONSE_PREVIEW);
        assert_eq!(values[1]["line"], STREAMING_LINE);
        let last = values.last().unwrap();
        assert_eq!(last["line"], "Response received (1m 15s)");
        assert_eq!(last["label"], "Review");
    }

    #[test]
    fn finished_lines_give_the_time_and_the_first_line_of_a_failure() {
        assert_eq!(elapsed_text(Duration::from_millis(400)), "under 1s");
        assert_eq!(elapsed_text(Duration::from_secs(48)), "48s");
        assert_eq!(elapsed_text(Duration::from_secs(192)), "3m 12s");
        assert_eq!(elapsed_text(Duration::from_secs(3_900)), "1h 05m");
        assert_eq!(
            failure_line(
                "\n  Rate limited  \nretry later",
                Some(Duration::from_secs(5))
            ),
            "ERROR: model call failed after 5s: Rate limited"
        );
        assert_eq!(
            failure_line("   ", None),
            "ERROR: model call failed: no reason given"
        );
        let long = failure_line(&"é".repeat(MAX_REASON_CHARS + 60), None);
        assert!(long.ends_with('…'));
        assert_eq!(
            long.chars().count(),
            "ERROR: model call failed: ".len() + MAX_REASON_CHARS + 1
        );
    }
}
