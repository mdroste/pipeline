//! Deslopify's current contract. Model steps find sentences, write new versions
//! of them, and check what those keep, as ordinary steps with plain schemas.
//! Several may search the same text, each for its own patterns. Between them,
//! model-free steps decide what goes on and what the author sees:
//!
//! - `find` numbers the paragraphs for the readers, and divides a document too
//!   long for one.
//! - `marks` keeps a mark only if the document has its sentence and the
//!   sentence has the words said to give it away. It joins the marks that
//!   different searches put on one sentence.
//! - `versions` drops a version that loses a number or a reference, repeats
//!   the habit it was meant to remove, or cites a source that isn't there.
//! - `report` publishes the marks with the versions that kept the meaning.
//!
//! Every step reads the same document text, so a paragraph's number means the
//! same paragraph throughout. A mark whose versions all fail is still shown:
//! the author can write their own.

mod marks;
mod product;
pub(crate) mod schemas;
mod versions;

pub(super) use product::from_outputs;

use crate::pipeline::analyzers::prose::passages::{self, Passage};
use crate::pipeline::analyzers::UpstreamReport;
use crate::pipeline::executor::ITEM_TEXT_KEY;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

pub(crate) const FIND: &str = "prose_find";
pub(crate) const MARKS: &str = "prose_marks";
pub(crate) const VERSIONS: &str = "prose_versions";
pub(crate) const REPORT: &str = "prose_report";
pub(crate) const PART_WORDS_OPTION: &str = "part_words";

/// A limit the document states in more than one place. Its mark has to name the
/// paragraph that keeps it.
pub(crate) const REPEATED_CAVEAT: &str = "Repeated caveat";

/// Sentences one mark may cover.
const MAX_SENTENCES: usize = 3;
/// Marks a writer or a checker takes at once.
const BATCH: usize = 12;
/// Used when a workflow's later step sets no limit.
const DEFAULT_LIMIT: usize = 20;

/// A mark the host accepted.
#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
struct Mark {
    /// "M7".
    id: String,
    /// The paragraph's number, and the sentences in it, end exclusive.
    paragraph: usize,
    sentences: (usize, usize),
    original: String,
    /// The words that give it away, as the document has them.
    words: Vec<String>,
    pattern: String,
    strong: bool,
    why: String,
    says: String,
    /// The number of the paragraph that says it too, for a repeated caveat.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    elsewhere: Option<usize>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    versions: Vec<Version>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    question: String,
}

/// A version the host accepted, before its meaning is checked.
#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
struct Version {
    /// "M7.2".
    id: String,
    kind: String,
    /// Empty to delete the sentence.
    text: String,
    /// The passage it replaces, when that is more than the marked sentence.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    original: String,
}

/// What a model-free step passes on: the marks so far, the batches the next
/// step runs over, and what was left out.
#[derive(Clone, Debug, Default, Deserialize, Serialize)]
struct Marked {
    marks: Vec<Mark>,
    batches: Vec<Value>,
    /// Lines for Details: what was read, what wasn't, and what was dropped.
    read: Vec<String>,
    not_read: Vec<String>,
    notes: Vec<String>,
}

impl Marked {
    /// Say which batches the step that ran over them didn't finish.
    fn note_missing<T>(&mut self, reports: &[(String, T)], what: &str) {
        let missing: Vec<_> = self
            .batches
            .iter()
            .filter_map(|batch| batch["id"].as_str())
            .filter(|id| !reports.iter().any(|(item, _)| item == id))
            .map(|id| id.replacen('S', "s", 1).replacen('M', "m", 1))
            .collect();
        if !missing.is_empty() {
            self.notes
                .push(format!("{what} {}.", missing.join(" and ")));
        }
    }
}

/// One item for a step that runs once per item: `id` is how the progress view
/// names it, and `text` is what the prompt's `{item}` becomes.
fn item(id: String, text: String) -> Value {
    json!({"id": id, ITEM_TEXT_KEY: text})
}

/// The other passage that says what a repeated caveat does, for the steps that
/// see only the mark's own paragraph and would think a cut loses it.
fn said_elsewhere(mark: &Mark, passages: &[Passage]) -> String {
    mark.elsewhere
        .and_then(|number| passages.get(number.checked_sub(1)?))
        .map(|passage| format!("\nSaid elsewhere: {}", passage.text))
        .unwrap_or_default()
}

/// "1 mark" or "3 marks".
fn counted(count: usize, one: &str) -> String {
    format!("{count} {one}{}", if count == 1 { "" } else { "s" })
}

fn reports<T: DeserializeOwned>(upstream: &[UpstreamReport]) -> Vec<(String, T)> {
    upstream
        .iter()
        .filter_map(|report| {
            Some((
                report.item.clone().unwrap_or_default(),
                serde_json::from_value(report.value.clone()).ok()?,
            ))
        })
        .collect()
}

/// The product of the last model-free step among `upstream`.
fn marked(upstream: &[UpstreamReport]) -> Result<Marked, String> {
    reports::<Marked>(upstream)
        .pop()
        .map(|(_, marked)| marked)
        .ok_or_else(|| "The list of marked sentences is missing".into())
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
struct Parts {
    parts: Vec<Value>,
    /// Each part's name and the paragraphs it has, end exclusive.
    ranges: Vec<(String, usize, usize)>,
}

fn divide(source: &str, limit: usize, words: usize) -> Result<Parts, String> {
    let passages = passages::read(source);
    if passages.is_empty() {
        return Err("Pipeline found no paragraphs of prose in this document".into());
    }
    let mut result = Parts::default();
    for (index, range) in passages::parts(&passages, limit, words)
        .into_iter()
        .enumerate()
    {
        let part = &passages[range.clone()];
        let pages: Vec<u32> = part
            .iter()
            .flat_map(|p| &p.pages)
            .flatten()
            .copied()
            .collect();
        let name = match (pages.iter().min(), pages.iter().max()) {
            (Some(first), Some(last)) if first == last => format!("Page {first}"),
            (Some(first), Some(last)) => format!("Pages {first}–{last}"),
            _ if part.len() == passages.len() => "Whole document".into(),
            _ => format!("Part {}", index + 1),
        };
        let text: Vec<_> = part
            .iter()
            .map(|passage| format!("[P{}] {}", passage.number, passage.text))
            .collect();
        result.parts.push(item(name.clone(), text.join("\n\n")));
        result.ranges.push((name, range.start, range.end));
    }
    Ok(result)
}

fn to_value(value: &impl Serialize) -> Result<Value, String> {
    serde_json::to_value(value).map_err(|error| error.to_string())
}

/// Whether the step `id` lists shares of the document for the step after it.
pub(crate) fn divides(id: &str) -> bool {
    [FIND, MARKS, VERSIONS].contains(&id)
}

/// The words in one reader's part, from the options of the step that divides
/// the document.
pub(crate) fn part_words(options: &Value) -> usize {
    options[PART_WORDS_OPTION]
        .as_u64()
        .map_or(passages::PART_WORDS, |words| words as usize)
}

/// Run the model-free step `id` over the document's readable text.
pub(crate) fn run(
    id: &str,
    options: &Value,
    source: &str,
    upstream: &[UpstreamReport],
    limit: Option<usize>,
) -> Result<Value, String> {
    let limit = limit.unwrap_or(DEFAULT_LIMIT);
    match id {
        FIND => to_value(&divide(source, limit, part_words(options))?),
        MARKS => to_value(&marks::screen(source, upstream, limit)?),
        VERSIONS => to_value(&versions::screen(source, upstream, limit)?),
        REPORT => product::publish(source, upstream),
        other => Err(format!("Unknown prose step '{other}'")),
    }
}

#[cfg(test)]
mod tests;
