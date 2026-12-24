//! Whether a request fits what a local model reads at once, and whether the
//! server read all of it. Arithmetic only: callers decide what to shorten,
//! what to resend, and what to tell the researcher.
use serde_json::Value;

/// The most text one token stands for once runs of one character are counted
/// once. English prose has about 4.5 characters to a token and tables of
/// numbers about 3, so text divided by this is fewer tokens than it can have.
const CHARS_PER_TOKEN: u64 = 6;
/// Shorter requests are left alone: a chat template can outweigh their text.
const MIN_CHECKED_TOKENS: u64 = 1_000;

/// A request longer than the model reads at once.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Overflow {
    pub needed: u64,
    pub window: u64,
}

const TOO_LONG: &str = "This is longer than the local model can read at once";

impl std::fmt::Display for Overflow {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "{TOO_LONG} ({} of {} tokens). Use less text, or give the model a larger context size. For Ollama, that is Context size in Settings → Models.",
            self.needed, self.window
        )
    }
}

impl Overflow {
    /// The server's own refusal, in llama.cpp's words, which Ollama passes on:
    /// "request (17173 tokens) exceeds the available context size (8192 tokens)".
    pub(crate) fn from_refusal(body: &str) -> Option<Self> {
        let (before, after) = body.split_once("exceeds the available context size")?;
        Some(Self {
            needed: number_before(before.rsplit_once('(')?.1)?,
            window: number_before(after.split_once('(')?.1)?,
        })
    }

    /// Reads back an error this type wrote.
    pub(crate) fn from_error(error: &str) -> Option<Self> {
        let (needed, rest) = error
            .split_once(TOO_LONG)?
            .1
            .split_once('(')?
            .1
            .split_once(" of ")?;
        Some(Self {
            needed: needed.parse().ok()?,
            window: number_before(rest)?,
        })
    }
}

fn number_before(text: &str) -> Option<u64> {
    text.split_whitespace().next()?.parse().ok()
}

/// The least a request's text can come to in tokens. Images aren't counted.
pub(crate) fn least_tokens(messages: &Value) -> u64 {
    messages
        .as_array()
        .into_iter()
        .flatten()
        .map(|message| match &message["content"] {
            Value::String(text) => weight(text),
            Value::Array(parts) => parts
                .iter()
                .filter_map(|part| part["text"].as_str())
                .map(weight)
                .sum(),
            _ => 0,
        })
        .sum::<u64>()
        / CHARS_PER_TOKEN
}

/// Characters, with a run of one character counted once. Table rules and
/// padding can fit hundreds of characters in a token.
fn weight(text: &str) -> u64 {
    let mut last = None;
    text.chars()
        .filter(|&char| last.replace(char) != Some(char))
        .count() as u64
}

/// A request that can't fit, whatever its exact count.
pub(crate) fn surely_too_long(messages: &Value, window: Option<u64>) -> Option<Overflow> {
    let window = window?;
    let needed = least_tokens(messages);
    (needed > window).then_some(Overflow { needed, window })
}

/// What to say when the server read clearly less than it was sent. A server
/// that cuts a prompt just over its limit can pass, so this is a second line
/// of defense after the limit itself.
pub(crate) fn dropped_text(messages: &Value, usage: &Value) -> Option<String> {
    let sent = least_tokens(messages);
    // A server that doesn't count can say 0.
    let read = usage["prompt_tokens"].as_u64().filter(|read| *read > 0)?;
    // Most servers count reused text in `prompt_tokens`. Adding it again only
    // makes this check more lenient.
    let reused = usage["prompt_tokens_details"]["cached_tokens"]
        .as_u64()
        .unwrap_or(0);
    (sent >= MIN_CHECKED_TOKENS && read.saturating_add(reused) < sent).then(|| {
        format!(
            "The local server read only {read} tokens of at least {sent}, so it left out part of the text and its answer was not used. Give the model a larger context size on the server, or use less text."
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_refusal_gives_its_numbers_and_survives_as_an_error() {
        for body in [
            r#"{"error":{"code":400,"message":"request (17173 tokens) exceeds the available context size (8192 tokens), try increasing it","type":"exceed_context_size_error","n_prompt_tokens":17173,"n_ctx":8192}}"#,
            r#"{"error":"{\"error\":{\"code\":400,\"message\":\"request (17173 tokens) exceeds the available context size (8192 tokens), try increasing it\"}}"}"#,
        ] {
            let overflow = Overflow::from_refusal(body).unwrap();
            assert_eq!((overflow.needed, overflow.window), (17173, 8192));
            assert_eq!(
                Overflow::from_error(&format!("Step: {overflow}")),
                Some(overflow)
            );
        }
        assert_eq!(Overflow::from_refusal("model is loading"), None);
        assert_eq!(Overflow::from_error("model is loading"), None);
    }

    /// The counts are real: a paper of numbers came to 2.9 characters a token.
    #[test]
    fn a_cut_prompt_is_noticed_and_a_whole_one_never_is() {
        let row = "The estimate for district 41 is 0.41 with a standard error of 0.02. ";
        let messages = json!([{"role":"user","content":row.repeat(888)}]);
        let read = |tokens: u64| json!({"prompt_tokens": tokens});
        assert!(dropped_text(&messages, &read(20_982)).is_none());
        for cut in [704, 4_098] {
            assert!(dropped_text(&messages, &read(cut)).is_some(), "{cut}");
        }
        // What a server reused was read, whichever way it counts.
        let reused = json!({"prompt_tokens":40,"prompt_tokens_details":{"cached_tokens":20_942}});
        assert!(dropped_text(&messages, &reused).is_none());
        // A server that says nothing, and a short message, prove nothing.
        assert!(dropped_text(&messages, &json!(null)).is_none());
        assert!(dropped_text(&messages, &read(0)).is_none());
        assert!(dropped_text(&json!([{"role":"user","content":"Hi"}]), &read(1)).is_none());
    }

    #[test]
    fn padding_and_images_do_not_count_as_text() {
        let table = format!("| a |{}|\n{}\n", " ".repeat(5_000), "-".repeat(5_000));
        assert!(least_tokens(&json!([{"content": table}])) < 10);
        let image = json!([{"content":[
            {"type":"image_url","image_url":{"url":"x".repeat(9_000)}},
            {"type":"text","text":"abcdef"}
        ]}]);
        assert_eq!(least_tokens(&image), 1);
        let long = json!([{"content":"ab".repeat(9_000)}]);
        assert!(surely_too_long(&long, Some(2_000)).is_some());
        assert!(surely_too_long(&long, Some(4_000)).is_none());
        assert!(surely_too_long(&long, None).is_none());
    }
}
