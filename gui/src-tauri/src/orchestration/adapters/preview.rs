//! Bounded task result presentation and terminal Workspace classification.
use serde_json::{json, Value};

/// History rows keep small previews. The full immutable response is loaded only
/// when requested; bindings use the latest full value for each step.
pub fn output_preview(value: &Value) -> Value {
    fn compact(v: &Value, depth: usize) -> Value {
        if depth > 5 {
            return json!("[Open output for nested content]");
        }
        match v {
            Value::String(s) if s.len() > 2048 => {
                let mut n = 2048;
                while !s.is_char_boundary(n) {
                    n -= 1;
                }
                json!(format!("{}… [Open output for the full response]", &s[..n]))
            }
            Value::Array(a) => {
                Value::Array(a.iter().take(12).map(|v| compact(v, depth + 1)).collect())
            }
            Value::Object(o) => Value::Object(
                o.iter()
                    .take(32)
                    .map(|(k, v)| (k.clone(), compact(v, depth + 1)))
                    .collect(),
            ),
            _ => v.clone(),
        }
    }
    compact(value, 0)
}

/// A retained terminal receipt is distinct from an ambiguous submission error.
pub(in crate::orchestration) fn terminal_failure(value: &Value) -> bool {
    matches!(
        value["state"].as_str(),
        Some("failed" | "interrupted" | "cancelled")
    ) || oversized_reply(value)
        || cut_off(value)
}

/// A turn that ran out of steps and answered with what it had. The step fails
/// on the record, so nothing after it takes a partial answer for the whole one.
fn cut_off(value: &Value) -> bool {
    value["state"] == "completed" && value["cutOff"] == true
}

/// A turn that finished with a reply too long for a step to carry. The step
/// fails on the record instead of passing on a cut answer as a complete one.
pub(in crate::orchestration) fn oversized_reply(value: &Value) -> bool {
    value["state"] == "completed" && value["replyTooLong"] == true
}

pub(in crate::orchestration) fn failure_message(value: &Value) -> String {
    if value.get("reviewRunId").is_some() {
        return value["error"]
            .as_str()
            .unwrap_or("The Review failed")
            .to_string();
    }
    if value.get("receiptId").is_some() && value.get("query").is_some() {
        return format!(
            "Literature lookup failed: {}",
            value["error"].as_str().unwrap_or("No reason was recorded.")
        );
    }
    if oversized_reply(value) {
        return "The assistant's reply is over 512 KiB, too long for this step to use. The complete reply stays in its conversation.".into();
    }
    if cut_off(value) {
        return "The assistant used all the steps one message may take and stopped before it finished. The conversation has its answer, which says what remains.".into();
    }
    if value["outputTooLarge"] == true {
        if let Some(reason) = value["error"].as_str() {
            return reason.to_string();
        }
    }
    let ending = match value["state"].as_str() {
        Some("interrupted") => "was interrupted",
        Some("cancelled") => "was cancelled",
        _ => "failed",
    };
    match value["error"].as_str() {
        Some(reason) => format!("This step's conversation turn {ending}: {reason}"),
        None => format!("This step's conversation turn {ending}. No reason was recorded."),
    }
}
