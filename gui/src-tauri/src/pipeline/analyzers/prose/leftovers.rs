//! What a chat window leaves in text that was copied from it: the line that
//! introduces a rewrite, an offer to do more, and citation markers that only
//! the chat could show. Such text is never the author's, so it is found by its
//! exact form. What stands beside it in the sentence is the author's.
use std::ops::Range;
use std::sync::LazyLock;

static LEFTOVER: LazyLock<regex::Regex> = LazyLock::new(|| {
    regex::Regex::new(
        r"(?x)
        # “Here is the revised paragraph:” at the start, up to its colon or stop.
        # Authors write “Here is a condensed version of the argument:”, so what
        # follows “of” has to be the text or its owner.
        ^(?i:(?:certainly|sure|absolutely|of\ course)[!,.]\ )?
        (?i:here(?:’s|'s|\ is)\ (?:the|an?|your)\ (?:\w+,?\ ){0,2}
            (?:revised|rewritten|updated|polished|edited|improved|cleaned[-\ ]up|condensed)\ (?:\w+\ ){0,2}
            (?:version|paragraph|passage|text|section|sentence|draft|abstract|introduction)
            (?:\ (?:of|for)\ (?:your|(?:the|this)\ (?:\w+\ )?
                    (?:paragraph|passage|text|section|sentence|draft|abstract|introduction|conclusion|paper))\b[^:.]{0,60}
                | \ with\ [^:.]{0,60}\b(?:you|your|changes|edits|corrections)\b[^:.]{0,40})?
            (?::|\.|$))
        # A sentence spoken by the assistant.
        | ^(?i:as\ an\ ai\ (?:language\ )?model,\ i\b).*$
        | ^(?i:let\ me\ know\ if\ you(?:’d|'d|\ would)\ like\ (?:me\ to|any)\b).*$
        # Citation markers, with the private characters around them.
        | :?contentReference\[oaicite:\d+\](?:\{index=\d+\})?
        | \x{e200}?(?:file)?cite(?:\x{e202}?turn\d+[a-z]+\d+)+(?:\x{e202}?L\d+(?:-L?\d+)?)?\x{e201}?
        | 【\d+(?::\d+)?†[^】]{0,80}】",
    )
    .expect("valid leftover pattern")
});

/// What a chat window left in the sentence `text`. Markers in a row are one.
pub(crate) fn find(text: &str) -> Vec<Range<usize>> {
    let mut found: Vec<Range<usize>> = Vec::new();
    for range in LEFTOVER.find_iter(text).map(|part| part.range()) {
        match found.last_mut() {
            Some(last) if text[last.end..range.start].trim().is_empty() => last.end = range.end,
            _ => found.push(range),
        }
    }
    found
}

/// Whether the sentence `text` is only an assistant's “Certainly!”, which goes
/// with the line after it.
pub(crate) fn agrees(text: &str) -> bool {
    let word = text.trim().trim_end_matches(['!', '.']).to_lowercase();
    ["certainly", "sure", "absolutely", "of course"].contains(&word.as_str())
}
