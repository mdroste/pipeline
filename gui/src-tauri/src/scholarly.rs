//! Stateless scholarly-index mechanics shared by the Dashboard and
//! Automations: request addresses for OpenAlex and arXiv, and parsers that
//! keep only the fields Pipeline shows. Nothing here fetches. Each caller
//! sends requests through its own guarded client and owns its budgets,
//! credentials and pacing (arXiv asks for one request every three seconds).
pub(crate) mod arxiv;
pub(crate) mod openalex;

use serde::Serialize;

/// One paper as Pipeline lists it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Work {
    pub id: String,
    pub title: String,
    pub authors: String,
    pub venue: String,
    /// "YYYY-MM-DD" where the index gives a day.
    pub date: String,
    pub url: Option<String>,
    pub doi: Option<String>,
    /// Which of the researcher's own works this one cites, by title.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub cites: Vec<String>,
    pub source: &'static str,
}

/// Up to `most` characters of trimmed text with runs of space collapsed.
pub(crate) fn clean(text: &str, most: usize) -> String {
    text.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .take(most)
        .collect()
}

/// "First", "First and Second", or "First et al.".
pub(crate) fn author_line(names: &[String]) -> String {
    match names {
        [] => String::new(),
        [one] => one.clone(),
        [one, two] => format!("{one} and {two}"),
        [one, ..] => format!("{one} et al."),
    }
}

/// Search words a query may hold: letters, digits and hyphens, at most eight.
pub(crate) fn words(query: &str) -> Vec<String> {
    query
        .split(|c: char| !(c.is_alphanumeric() || c == '-'))
        .filter(|w| !w.is_empty() && w.chars().count() <= 40)
        .take(8)
        .map(str::to_lowercase)
        .collect()
}
