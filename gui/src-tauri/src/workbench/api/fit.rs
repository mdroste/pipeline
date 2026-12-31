//! Shortens a local model's turn after its server refused it as too long. The
//! refusal comes before any work, so sending the shorter turn repeats nothing.
//!
//! What goes first is what the model can get back: older tool results, then the
//! images before the newest, then the oldest messages of the conversation. A
//! summary of even older ones outlasts them. The newest results are cut only if
//! that isn't enough. The instructions and the researcher's message always stay
//! whole.
use crate::agent_runtime::api::{context_budget::Overflow, wire};
use crate::connections::ApiProvider;
use crate::text::prefix;
use crate::workbench::history;
use serde_json::{json, Value};

/// How often one request may be shortened. Each time removes a counted part.
pub(super) const ATTEMPTS: usize = 6;
/// Text removed for each token over the limit. More than a token usually has,
/// so one attempt is normally enough.
const BYTES_PER_TOKEN: u64 = 5;
/// What one image frees, in the same measure.
const IMAGE_BYTES: usize = 5_000;
const SMALLEST_RESULT: usize = 2_000;

const LEFT_OUT: &str = "This earlier result was left out to fit what the model can read at once. Run the tool again if you still need it.";
const CUT: &str =
    "\n[Cut here to fit what the model can read at once. Ask for a smaller part to see the rest.]";

/// Whether anything was removed. The model needs room to answer, so the goal
/// is four fifths of what it can read.
pub(super) fn shorten(messages: &mut [Value], overflow: Overflow) -> bool {
    let over = overflow.needed.saturating_sub(overflow.window / 5 * 4);
    let mut excess = usize::try_from(over * BYTES_PER_TOKEN).unwrap_or(usize::MAX);
    let before = excess;
    let newest = messages
        .iter()
        .rposition(|message| message["role"] == "assistant")
        .unwrap_or(0);
    for message in &mut messages[..newest] {
        if excess == 0 {
            break;
        }
        excess = excess.saturating_sub(replace_result(message, |_| LEFT_OUT.into()));
    }
    while excess > 0 && wire::leave_out_oldest_image(ApiProvider::Local, &mut messages[..newest]) {
        excess = excess.saturating_sub(IMAGE_BYTES);
    }
    if excess > 0 {
        if let Some(prompt) = messages.get_mut(1) {
            if let Some((shorter, freed)) = prompt["content"]
                .as_str()
                .and_then(|text| history::shorten(text, excess))
            {
                prompt["content"] = json!(shorter);
                excess = excess.saturating_sub(freed);
            }
        }
    }
    for message in &mut messages[newest..] {
        if excess == 0 {
            break;
        }
        let keep = |text: &str| {
            let keep = text.len().saturating_sub(excess).max(SMALLEST_RESULT);
            if text.len() <= keep + CUT.len() {
                return text.to_owned();
            }
            format!("{}{CUT}", prefix(text, keep))
        };
        excess = excess.saturating_sub(replace_result(message, keep));
    }
    excess < before
}

/// Changes the text of a tool result and returns the bytes that freed. The
/// result still says whether the tool worked.
fn replace_result(message: &mut Value, change: impl Fn(&str) -> String) -> usize {
    if message["role"] != "tool" {
        return 0;
    }
    let Some(content) = message["content"].as_str() else {
        return 0;
    };
    let mut result: Value = serde_json::from_str(content).unwrap_or_default();
    let Some(text) = result["content"].as_str() else {
        return 0;
    };
    let changed = change(text);
    let freed = text.len().saturating_sub(changed.len());
    if freed > 0 {
        result["content"] = json!(changed);
        message["content"] = json!(result.to_string());
    }
    freed
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tool(text: &str) -> Value {
        json!({"role":"tool","tool_call_id":"c","content":json!({"success":true,"content":text}).to_string()})
    }

    fn text(message: &Value) -> String {
        let result: Value = serde_json::from_str(message["content"].as_str().unwrap()).unwrap();
        assert_eq!(result["success"], true);
        result["content"].as_str().unwrap().to_owned()
    }

    fn turn(first: usize, second: usize) -> Vec<Value> {
        let past = json!([
            {"role":"user","text":"old ".repeat(1_000)},
            {"role":"assistant","speaker":"Local model","text":"recent"}
        ]);
        vec![
            json!({"role":"system","content":"instructions"}),
            json!({"role":"user","content":format!("{}\n{past}\nHistory truncated: false\n\nCurrent user message:\nWhich table?", history::HEADER)}),
            json!({"role":"assistant","content":""}),
            tool(&"a".repeat(first)),
            json!({"role":"assistant","content":""}),
            tool(&"b".repeat(second)),
        ]
    }

    #[test]
    fn older_results_go_before_history_and_the_newest_result() {
        let mut messages = turn(60_000, 3_000);
        let before = messages.clone();
        assert!(shorten(
            &mut messages,
            Overflow {
                needed: 40_000,
                window: 40_000
            }
        ));
        assert_eq!(text(&messages[3]), LEFT_OUT);
        for kept in [0, 1, 2, 4, 5] {
            assert_eq!(messages[kept], before[kept]);
        }
    }

    #[test]
    fn history_goes_next_and_the_question_always_stays() {
        let mut messages = turn(100, 3_000);
        assert!(shorten(
            &mut messages,
            Overflow {
                needed: 8_600,
                window: 10_000
            }
        ));
        let prompt = messages[1]["content"].as_str().unwrap();
        assert!(!prompt.contains("old old") && prompt.contains("recent"));
        assert!(prompt.contains("History truncated: true"));
        assert!(prompt.ends_with("Current user message:\nWhich table?"));
        assert_eq!(text(&messages[5]).len(), 3_000);
    }

    #[test]
    fn the_newest_result_is_cut_last_and_says_so() {
        let mut messages = turn(100, 90_000);
        assert!(shorten(
            &mut messages,
            Overflow {
                needed: 24_000,
                window: 10_000
            }
        ));
        let kept = text(&messages[5]);
        assert!(kept.ends_with(CUT) && kept.len() < 20_000, "{}", kept.len());
        // With nothing left to remove, the refusal stands.
        let mut bare = vec![
            json!({"role":"system","content":"x".repeat(90_000)}),
            json!({"role":"user","content":"Which table?"}),
        ];
        assert!(!shorten(
            &mut bare,
            Overflow {
                needed: 24_000,
                window: 10_000
            }
        ));
    }
}
