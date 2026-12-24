//! Leaves text a model already has out of a file it opens.
//!
//! Every step that shares a document starts with all of it. Smaller models
//! open the file anyway, which fills a small window with a second copy and
//! costs a slow computer the time to read it again.

use super::ToolResult;
use crate::pipeline::context_cache::PreparedContext;

const NOTE: &str = "You already have this text: it is in the material at the start of this conversation. It is not repeated here. Use what you have.";
/// Shorter results cost little and may be a deliberate look at one passage.
const LEAST_BYTES: usize = 1_500;
/// Lines long enough to recognize. A heading or a number is on many pages.
const LEAST_LINE: usize = 40;

/// Whether nearly every recognizable line of `text` is in the shared document.
fn given(text: &str, context: &PreparedContext) -> bool {
    if text.len() < LEAST_BYTES {
        return false;
    }
    let mut lines = 0usize;
    let mut found = 0usize;
    for line in text.lines().map(str::trim) {
        if line.len() >= LEAST_LINE {
            lines += 1;
            found += usize::from(context.content().contains(line));
        }
    }
    lines >= 3 && found * 20 >= lines * 19
}

/// A tool's result without the parts the step was already given.
pub(super) fn leave_out(result: ToolResult, context: Option<&PreparedContext>) -> ToolResult {
    let (ToolResult::Text(text), Some(context)) = (&result, context) else {
        return result;
    };
    if given(text, context) {
        return ToolResult::Text(NOTE.into());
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
        let content = item.get("content").and_then(serde_json::Value::as_str);
        if content.is_some_and(|content| given(content, context)) {
            item["content"] = NOTE.into();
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
}
