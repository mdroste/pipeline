//! What to tell the researcher when a provider reports its own failure inside
//! a reply. A provider's message can echo credentials or research text, and a
//! turn's error is saved with the conversation, so only the short code is read
//! and the words are Pipeline's own.
use serde_json::Value;

/// For a failure of any other kind while a reply streams.
pub(super) const STREAM_FAILED: &str =
    "Model server reported a streaming error; the request was not retried";

const OVERLOADED: &str =
    "The provider is overloaded. The request was not retried. Wait a few minutes, then send the message again.";
const RATE_LIMITED: &str =
    "This connection reached its rate limit. The request was not retried. Wait a few minutes, then send the message again.";
const NO_CREDIT: &str =
    "This connection's account is out of credit or over its spending limit. The request was not retried.";
const TOO_LONG: &str =
    "This conversation is too long for the model. The request was not retried. Start a new conversation, or choose a model that reads more at once.";
const SERVER_ERROR: &str =
    "The provider had an error of its own. The request was not retried. Send the message again to try once more.";

/// The sentence for the code in `error`, if Pipeline knows it.
pub(super) fn sentence(error: &Value) -> Option<&'static str> {
    ["code", "type", "status"]
        .iter()
        .filter_map(|field| error[*field].as_str())
        .find_map(|code| {
            Some(match code {
                "overloaded_error" | "server_is_overloaded" | "UNAVAILABLE" => OVERLOADED,
                "rate_limit_error" | "rate_limit_exceeded" | "RESOURCE_EXHAUSTED" => RATE_LIMITED,
                "insufficient_quota" | "billing_error" => NO_CREDIT,
                "context_length_exceeded" | "exceed_context_size_error" => TOO_LONG,
                "server_error" | "api_error" | "INTERNAL" => SERVER_ERROR,
                _ => return None,
            })
        })
}

/// The same for a stream's event, whose error is a part of it or the event.
pub(super) fn in_stream(event: &Value) -> String {
    let error = event.get("error").filter(|error| error.is_object());
    sentence(error.unwrap_or(event))
        .unwrap_or(STREAM_FAILED)
        .into()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agent_runtime::api::{streaming::Stream, wire};
    use crate::connections::ApiProvider as Provider;
    use serde_json::json;

    fn streamed(provider: Provider, event: Value) -> String {
        Stream::new(provider)
            .push(format!("data: {event}\n\n").as_bytes(), &mut |_| {})
            .unwrap_err()
    }

    #[test]
    fn a_streamed_error_names_its_kind_and_never_the_providers_words() {
        let secret = "secret";
        let openai = |code: &str| json!({"type":"response.failed","response":{"status":"failed","error":{"code":code,"message":secret}}});
        for (provider, event, expected) in [
            (
                Provider::Anthropic,
                json!({"type":"error","error":{"type":"overloaded_error","message":secret}}),
                OVERLOADED,
            ),
            (
                Provider::OpenAi,
                openai("rate_limit_exceeded"),
                RATE_LIMITED,
            ),
            (Provider::OpenAi, openai("insufficient_quota"), NO_CREDIT),
            (
                Provider::OpenAi,
                openai("context_length_exceeded"),
                TOO_LONG,
            ),
            (
                Provider::OpenAi,
                json!({"type":"error","code":"server_error","message":secret}),
                SERVER_ERROR,
            ),
            (
                Provider::Google,
                json!({"error":{"code":503,"status":"UNAVAILABLE","message":secret}}),
                OVERLOADED,
            ),
            (
                Provider::Local,
                json!({"error":{"code":400,"type":"exceed_context_size_error","message":secret}}),
                TOO_LONG,
            ),
            (Provider::OpenAi, openai("something_new"), STREAM_FAILED),
            (Provider::Local, json!({"error":secret}), STREAM_FAILED),
        ] {
            let error = streamed(provider, event);
            assert_eq!(error, expected);
            assert!(error.contains("not retried") && !error.contains(secret));
        }
    }

    #[test]
    fn a_whole_reply_that_failed_names_its_kind_too() {
        let failed = |code: &str| {
            let reply =
                json!({"status":"failed","output":[],"error":{"code":code,"message":"secret"}});
            wire::parse(Provider::OpenAi, reply).err().unwrap()
        };
        assert_eq!(failed("rate_limit_exceeded"), RATE_LIMITED);
        assert!(failed("something_new").contains("could not finish this reply"));
    }
}
