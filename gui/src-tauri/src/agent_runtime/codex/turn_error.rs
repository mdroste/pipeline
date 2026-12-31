//! What a failed turn on a ChatGPT plan means.
//!
//! On this route Codex passes OpenAI's refusals on as bare HTTP failures: a
//! used-up plan reads "exceeded retry limit, last status: 429". Naming them
//! here, where a turn first arrives, lets conversations, reviews and
//! automations each act on Codex's own error names as they always have.

use serde_json::{json, Value};

const LIMIT: &str = "ChatGPT usage limit reached. To see your limits, choose Manage usage in Settings → Models → ChatGPT.";
const SIGN_IN: &str =
    "Your ChatGPT sign-in needs attention. Sign in again in Settings → Models → ChatGPT.";
const NOT_ALLOWED: &str = "This ChatGPT account or workspace doesn't let Pipeline use its plan. Ask your administrator, choose another account, or use an API key.";
const UNSUPPORTED: &str = "OpenAI doesn't offer part of this request on a ChatGPT plan.";

/// Gives a turn's error the name and message it deserves. The original text
/// stays under `additionalDetails`. Errors Codex already named are left alone.
pub(crate) fn name(turn: &mut Value) {
    let error = &turn["error"];
    if !error.is_object()
        || !matches!(&error["codexErrorInfo"], Value::Object(_) | Value::Null)
            && error["codexErrorInfo"] != "other"
    {
        return;
    }
    let status = error["codexErrorInfo"]
        .as_object()
        .and_then(|kinds| kinds.values().next())
        .and_then(|detail| detail["httpStatusCode"].as_u64());
    let text = error["message"].as_str().unwrap_or_default();
    let said = text.to_ascii_lowercase();
    let (code, message) = if status == Some(429)
        || [
            "subscription_sharing_usage_limit_exceeded",
            "sharing limit",
            "usage limit",
        ]
        .iter()
        .any(|words| said.contains(words))
    {
        ("usageLimitExceeded", LIMIT)
    } else if status == Some(401) || said.contains("provider auth command") {
        ("unauthorized", SIGN_IN)
    } else if status == Some(403) {
        ("unauthorized", NOT_ALLOWED)
    } else if said.contains("subscription_sharing_unsupported_capability") {
        ("badRequest", UNSUPPORTED)
    } else {
        return;
    };
    turn["error"] = json!({
        "codexErrorInfo": code,
        "message": message,
        "additionalDetails": text,
    });
}

/// Whether an error's message already tells the researcher what to do.
pub(crate) fn explained(error: &Value) -> bool {
    [LIMIT, SIGN_IN, NOT_ALLOWED, UNSUPPORTED]
        .iter()
        .any(|message| error["message"] == *message)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn named(info: Value, message: &str) -> (Value, Value) {
        let mut turn = json!({"id":"t","error":{"codexErrorInfo":info,"message":message}});
        name(&mut turn);
        (
            turn["error"]["codexErrorInfo"].take(),
            turn["error"]["message"].take(),
        )
    }

    /// The left-hand sides are what Codex 0.179.0 sends for each refusal.
    #[test]
    fn plan_refusals_get_codexs_own_names() {
        let limit = json!({"responseTooManyFailedAttempts":{"httpStatusCode":429}});
        assert_eq!(
            named(
                limit,
                "exceeded retry limit, last status: 429 Too Many Requests."
            )
            .0,
            "usageLimitExceeded"
        );
        assert_eq!(
            named(
                json!("other"),
                "stream disconnected before completion: A ChatGPT sharing limit has been reached."
            )
            .0,
            "usageLimitExceeded"
        );
        let http = |status: u16| json!({"httpConnectionFailed":{"httpStatusCode":status}});
        assert_eq!(named(http(401), "unexpected status 401").0, "unauthorized");
        assert_eq!(
            named(
                json!("other"),
                "provider auth command `/Applications/Pipeline.app` exited with status 3"
            ),
            (json!("unauthorized"), json!(SIGN_IN))
        );
        assert_eq!(named(http(403), "unexpected status 403").1, NOT_ALLOWED);
        assert_eq!(
            named(
                json!("other"),
                r#"{"error":{"code":"subscription_sharing_unsupported_capability"}}"#
            )
            .0,
            "badRequest"
        );
    }

    #[test]
    fn other_errors_and_finished_turns_are_untouched() {
        let http = json!({"httpConnectionFailed":{"httpStatusCode":503}});
        for (info, message) in [
            (http, "unexpected status 503"),
            (json!("contextWindowExceeded"), "Too long"),
            (json!("serverOverloaded"), "Busy"),
        ] {
            assert_eq!(
                named(info.clone(), message),
                (info, Value::String(message.into()))
            );
        }
        for mut turn in [json!({"id":"t"}), json!({"id":"t","error":null})] {
            let before = turn.clone();
            name(&mut turn);
            assert_eq!(turn, before);
        }
    }
}
