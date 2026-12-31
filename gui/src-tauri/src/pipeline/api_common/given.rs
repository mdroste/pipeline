//! Leaves text a model already has out of a file it opens.
//!
//! Every step that shares a document starts with all of it. Smaller models
//! open the file anyway, which fills a small window with a second copy and
//! costs a slow computer the time to read it again. Another draft of the same
//! paper is nearly all repetition too, but the lines that differ are why the
//! step opened it, so those always come back.

use super::ToolResult;
use crate::pipeline::context_cache::PreparedContext;
use std::collections::HashSet;
use std::fmt::Write as _;

const NOTE: &str = "You already have this text: it is in the material at the start of this conversation. It is not repeated here. Use what you have.";
/// What comes before the lines of such a text that the document lacks.
const NEW_LINES: &str = "You already have the rest of this text: it is in the material at the start of this conversation, and is not repeated here. That material may also have lines this text lacks. These lines are only in this text:";
/// Shorter results cost little and may be a deliberate look at one passage.
const LEAST_BYTES: usize = 1_500;
/// Lines long enough to recognize. A heading or a number is on many pages.
const LEAST_LINE: usize = 40;

/// What to send instead of `text` when nearly every recognizable line of it is
/// in the shared document. `first` is the file's number for its first line,
/// when that is known.
fn note(text: &str, first: Option<usize>, context: &PreparedContext) -> Option<String> {
    if text.len() < LEAST_BYTES {
        return None;
    }
    let document = context.content();
    let whole: HashSet<&str> = document.lines().map(str::trim).collect();
    let last = text.lines().count().saturating_sub(1);
    let mut lines = 0usize;
    let mut found = 0usize;
    let mut new = String::new();
    for (index, line) in text.lines().map(str::trim).enumerate() {
        let recognizable = line.len() >= LEAST_LINE;
        // A short line inside a longer one says nothing, unless it is where
        // a range was cut.
        let within = recognizable || index == 0 || index == last;
        let known = line.is_empty() || whole.contains(line) || (within && document.contains(line));
        if recognizable {
            lines += 1;
            found += usize::from(known);
        }
        if !known {
            let _ = match first {
                Some(first) => write!(new, "\nLine {}: {line}", first.saturating_add(index)),
                None => write!(new, "\nLine {} of this part: {line}", index + 1),
            };
        }
    }
    if lines < 3 || found * 20 < lines * 19 {
        return None;
    }
    if new.is_empty() {
        return Some(NOTE.into());
    }
    let note = format!("{NEW_LINES}{new}");
    (note.len() < text.len()).then_some(note)
}

/// A tool's result without what the step was already given.
pub(super) fn leave_out(result: ToolResult, context: Option<&PreparedContext>) -> ToolResult {
    let (ToolResult::Text(text), Some(context)) = (&result, context) else {
        return result;
    };
    if let Some(note) = note(text, Some(1), context) {
        return ToolResult::Text(note);
    }
    // Several ranges come back as JSON, each with its own text.
    let Ok(mut batch) = serde_json::from_str::<serde_json::Value>(text) else {
        return result;
    };
    let items = match &mut batch {
        serde_json::Value::Array(items) => items,
        serde_json::Value::Object(all) => match all.get_mut("items") {
            Some(serde_json::Value::Array(items)) => items,
            _ => return result,
        },
        _ => return result,
    };
    let mut left_out = false;
    for item in items {
        let first = item["requested_start_line"]
            .as_u64()
            .and_then(|line| usize::try_from(line).ok())
            .or_else(|| (item["start_offset"] == 0).then_some(1));
        let content = item.get("content").and_then(serde_json::Value::as_str);
        if let Some(note) = content.and_then(|content| note(content, first, context)) {
            item["content"] = note.into();
            left_out = true;
        }
    }
    if left_out {
        ToolResult::Text(batch.to_string())
    } else {
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn paper() -> String {
        (0..60)
            .map(|row| {
                format!("Row {row} reports an estimate of 0.{row} for the treated schools.\n")
            })
            .collect()
    }

    fn text(result: ToolResult) -> String {
        match result {
            ToolResult::Text(text) => text,
            _ => panic!("expected text"),
        }
    }

    #[test]
    fn a_document_the_step_was_given_is_not_repeated() {
        let context = PreparedContext::new(&paper(), &serde_json::Value::Null).unwrap();
        let read = |text: String| leave_out(ToolResult::Text(text), Some(&context));
        assert_eq!(text(read(paper())), NOTE);
        // Another file, a short look, and a step without a shared document.
        let other = paper().replace("treated", "control");
        assert_eq!(text(read(other.clone())), other);
        let short: String = paper().lines().take(4).collect::<Vec<_>>().join("\n");
        assert_eq!(text(read(short.clone())), short);
        assert_eq!(text(leave_out(ToolResult::Text(paper()), None)), paper());
        // In a batch, only the repeated part goes.
        let batch = serde_json::json!({"items":[{"index":0,"content":paper()},{"index":1,"content":other}]});
        let kept: serde_json::Value = serde_json::from_str(&text(read(batch.to_string()))).unwrap();
        assert_eq!(kept["items"][0]["content"], NOTE);
        assert_eq!(kept["items"][1]["content"], other);
    }

    #[test]
    fn the_lines_that_differ_in_another_draft_come_back() {
        let context = PreparedContext::new(&paper(), &serde_json::Value::Null).unwrap();
        let read = |file: String| text(leave_out(ToolResult::Text(file), Some(&context)));
        // Two lines were revised, and a short one is new.
        let draft = paper()
            .replace("Row 7 reports", "Row 7 no longer reports")
            .replace("0.41 for the treated", "0.14 for the treated")
            + "N = 812\n";
        let new = [
            "Line 8: Row 7 no longer reports an estimate of 0.7 for the treated schools.",
            "Line 42: Row 41 reports an estimate of 0.14 for the treated schools.",
            "Line 61: N = 812",
        ];
        assert_eq!(
            read(draft.clone()),
            format!("{NEW_LINES}\n{}", new.join("\n"))
        );

        // Ranges of a file count from where they start in it.
        let item = |range: serde_json::Value| {
            let mut item = range;
            item["content"] = draft.clone().into();
            item
        };
        let batch = serde_json::json!({"items":[
            item(serde_json::json!({"start_offset":9_000,"requested_start_line":101})),
            item(serde_json::json!({"start_offset":9_000,"requested_start_line":null})),
            item(serde_json::json!({"start_offset":0,"requested_start_line":null})),
        ]});
        let kept: serde_json::Value = serde_json::from_str(&read(batch.to_string())).unwrap();
        for (item, line) in [
            "Line 108: Row 7",
            "Line 8 of this part: Row 7",
            "Line 8: Row 7",
        ]
        .iter()
        .enumerate()
        {
            let content = kept["items"][item]["content"].as_str().unwrap();
            assert!(
                content.starts_with(NEW_LINES) && content.contains(line),
                "{content}"
            );
        }

        // A range cut inside a line of the document has nothing new.
        let cut = paper();
        assert_eq!(read(cut[60..cut.len() - 60].to_string()), NOTE);

        // A file that is mostly short new lines isn't a draft of the paper.
        let table = paper() + &"17 | 0.42\n".repeat(400);
        assert_eq!(read(table.clone()), table);
    }
}
