//! Compiled built-in regexes, kept for the life of the process.
//!
//! For patterns that are fixed in the source, or built from a fixed list, that
//! sit inside functions run once per file or document. Never pass a pattern
//! built from user input: the cache would grow with it.
use regex::Regex;
use std::collections::HashMap;
use std::sync::{LazyLock, Mutex};

static CACHE: LazyLock<Mutex<HashMap<String, Regex>>> = LazyLock::new(Mutex::default);

/// The compiled `pattern`; a clone shares the compiled program. Panics on an
/// invalid pattern, which only a programming error can produce.
pub(crate) fn regex(pattern: &str) -> Regex {
    let mut cache = CACHE.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(regex) = cache.get(pattern) {
        return regex.clone();
    }
    let regex = Regex::new(pattern).expect("built-in regex is invalid");
    cache.insert(pattern.to_string(), regex.clone());
    regex
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_cached_regex_matches_like_a_fresh_one() {
        let pattern = r"(?i)^\s*(figure|table)\s+(\d+)";
        let first = super::regex(pattern);
        let second = super::regex(pattern);
        for text in ["Figure 2", "  table 10", "Fig 2", ""] {
            assert_eq!(
                first.is_match(text),
                regex::Regex::new(pattern).unwrap().is_match(text)
            );
            assert_eq!(first.is_match(text), second.is_match(text));
        }
    }
}
