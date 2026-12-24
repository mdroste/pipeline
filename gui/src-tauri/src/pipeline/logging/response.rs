//! Bounded response previews for the Review console, independent of verbose logs.
use super::{current, current_pass, write_to_sink};
use crate::emit::EventBus;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

pub const MAX_RESPONSE_PREVIEW: usize = 64 * 1024;
/// How often a live answer's new text goes to the window.
const PART_EVERY: Duration = Duration::from_millis(200);
/// How often the whole live answer goes instead, so a window that opened late
/// or missed a part catches up without asking.
const WHOLE_EVERY: Duration = Duration::from_secs(5);

static NEXT_STREAM: AtomicU64 = AtomicU64::new(1);

/// Where a piece of live text belongs. `stream` names one answer and is never
/// reused, so a retry or a later message can't be joined to earlier text.
/// `offset` counts the UTF-16 units before the piece, which is how the window
/// measures the text it holds; zero means the piece is the whole answer so far.
#[derive(Clone, Copy)]
struct Part {
    stream: u64,
    offset: usize,
}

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
    emit_snapshot(app, text, state, &line, false, None);
}

/// The final snapshot of one call, with how long it took. "Received", not
/// "complete": the response is journaled before its envelope and schema are
/// checked, and it can still be rejected.
pub fn emit_finished(app: &EventBus, result: Result<&str, &str>, elapsed: Duration) {
    match result {
        Ok(text) => {
            let line = format!("Response received ({})", elapsed_text(elapsed));
            emit_snapshot(app, text, "complete", &line, false, None);
        }
        Err(error) => {
            let line = failure_line(error, Some(elapsed));
            emit_snapshot(app, error, "error", &line, false, None);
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

fn emit_snapshot(
    app: &EventBus,
    text: &str,
    state: &str,
    line: &str,
    truncated: bool,
    part: Option<Part>,
) {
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
    let mut response =
        serde_json::json!({ "text": text, "state": state, "truncated": truncated || cut });
    if let Some(part) = part {
        response["stream"] = part.stream.into();
        response["offset"] = part.offset.into();
    }
    app.emit_event(
        "pipeline:log",
        serde_json::json!({
            "line": line, "level": level, "session": session.id, "label": session.label,
            "pass": current_pass(),
            "response": response
        }),
    )
    .ok();
}

/// What the window already has of the current message.
struct Sent {
    stream: u64,
    bytes: usize,
    utf16: usize,
    whole_at: Instant,
}

/// One current message per call. Bound allocation and emit at most five parts
/// per second even when the native provider emits a delta for every token.
#[derive(Default)]
pub struct ResponsePreview {
    item: String,
    text: String,
    truncated: bool,
    emitted: Option<Instant>,
    sent: Option<Sent>,
}
impl ResponsePreview {
    pub fn delta(&mut self, app: &EventBus, item: &str, delta: &str) {
        self.delta_at(app, item, delta, Instant::now());
    }

    fn delta_at(&mut self, app: &EventBus, item: &str, delta: &str, now: Instant) {
        if self.item != item {
            self.item = item.to_string();
            self.text.clear();
            self.truncated = false;
            self.sent = None;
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
        let due = self
            .emitted
            .is_none_or(|at| now.duration_since(at) >= PART_EVERY);
        if self.truncated || due {
            self.emit(app, now);
        }
    }

    /// Send the text added since the last part. The first part, the last one
    /// before the size limit, and one every few seconds carry the whole text.
    fn emit(&mut self, app: &EventBus, now: Instant) {
        self.emitted = Some(now);
        let sent = self.sent.get_or_insert_with(|| Sent {
            stream: NEXT_STREAM.fetch_add(1, Ordering::Relaxed),
            bytes: 0,
            utf16: 0,
            whole_at: now,
        });
        let added = &self.text[sent.bytes..];
        let whole = self.truncated || now.duration_since(sent.whole_at) >= WHOLE_EVERY;
        let (text, offset) = if whole {
            sent.whole_at = now;
            (self.text.as_str(), 0)
        } else {
            (added, sent.utf16)
        };
        sent.bytes = self.text.len();
        sent.utf16 += added.encode_utf16().count();
        let part = Part {
            stream: sent.stream,
            offset,
        };
        emit_snapshot(
            app,
            text,
            "streaming",
            STREAMING_LINE,
            self.truncated,
            Some(part),
        );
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

    /// What a window holds after these events, by the same rule as `runViews.ts`.
    fn held(events: &[serde_json::Value]) -> String {
        let (mut stream, mut text) = (serde_json::Value::Null, String::new());
        for event in events {
            let part = &event["response"];
            let added = part["text"].as_str().unwrap();
            let offset = part["offset"].as_u64().unwrap_or(0) as usize;
            if offset == 0 {
                stream = part["stream"].clone();
                text = added.into();
            } else if stream == part["stream"] && offset == text.encode_utf16().count() {
                text.push_str(added);
            }
        }
        text
    }

    fn in_session(work: impl FnOnce(&EventBus)) -> Vec<serde_json::Value> {
        let events = std::sync::Arc::new(Events::default());
        let bus: EventBus = events.clone();
        tokio::runtime::Builder::new_current_thread()
            .build()
            .unwrap()
            .block_on(super::super::with_session(7, "Review", async {
                work(&bus)
            }));
        let sent = events.0.lock().unwrap().clone();
        sent
    }

    /// A 30 KB answer arriving over a minute, 20 small pieces a second.
    #[test]
    fn a_long_live_answer_sends_only_its_new_text() {
        let start = Instant::now();
        let mut full = String::new();
        let mut whole_snapshots = 0;
        let sent = in_session(|bus| {
            let mut live = ResponsePreview::default();
            for step in 0..1_200u64 {
                let piece = if step % 40 == 0 {
                    "é🙂 x\n"
                } else {
                    "The estimate holds here. "
                };
                full.push_str(piece);
                live.delta_at(bus, "a", piece, start + Duration::from_millis(50 * step));
                if step % 4 == 0 {
                    whole_snapshots += full.len();
                }
            }
        });
        let size: usize = sent.iter().map(|event| event.to_string().len()).sum();
        assert_eq!(sent.len(), 300);
        assert!(size * 10 < whole_snapshots, "{size} of {whole_snapshots}");
        // Everything up to the last part, which waits for its turn.
        assert!(full.starts_with(&held(&sent)));
        assert!(full.len() - held(&sent).len() < 100);
        // A window that opens late catches up within the repeat interval.
        for missed in [1, 13, 140, 251] {
            assert_eq!(held(&sent[missed..]), held(&sent));
        }
        // So does one that loses a part in the middle.
        let mut gap = sent.clone();
        gap.remove(200);
        assert_eq!(held(&gap), held(&sent));
    }

    #[test]
    fn another_message_or_a_retry_starts_its_own_text() {
        let start = Instant::now();
        let at = |step: u32| start + PART_EVERY * step;
        let sent = in_session(|bus| {
            let mut live = ResponsePreview::default();
            live.delta_at(bus, "a", "first ", at(0));
            live.delta_at(bus, "a", "answer", at(1));
            live.delta_at(bus, "b", "second", at(2));
            live.delta_at(bus, "b", " answer", at(3));
            // A retry has its own preview, and may reuse the message name.
            let mut retry = ResponsePreview::default();
            retry.delta_at(bus, "b", "third ", at(4));
            retry.delta_at(bus, "b", "answer", at(5));
        });
        let parts: Vec<_> = sent.iter().map(|event| &event["response"]).collect();
        assert_eq!(held(&sent[..2]), "first answer");
        assert_eq!(held(&sent[..4]), "second answer");
        assert_eq!(held(&sent), "third answer");
        // Without the piece that starts it, a new message is not joined to the
        // earlier text, even where the lengths happen to match.
        let missed = [sent[0].clone(), sent[3].clone(), sent[5].clone()];
        assert_eq!(held(&missed), "first ");
        assert_ne!(parts[0]["stream"], parts[2]["stream"]);
        assert_ne!(parts[2]["stream"], parts[4]["stream"]);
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
