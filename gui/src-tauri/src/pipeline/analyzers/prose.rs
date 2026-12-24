//! Reads a document's prose for the prose editors, without a model: which
//! parts of it there are to edit, and leads worth an editor's judgment, such
//! as a sentence repeated across sections or one that reads like a language
//! model's. A lead is a reason to look, never a finding.
//!
//! - `text` finds the prose, its sentences, and the pages they are on.
//! - `latex` blanks what isn't prose in a LaTeX file, for `text` to read.
//! - `layout` finds the headings and paragraphs of a PDF's own text layer.
//! - `parts` divides the document into the opening, body, and back matter.
//! - `repeats` finds sentences repeated word for word.
//! - `signs` finds the constructions that model-written prose overuses.
//! - `leads` gathers every lead and gives each to one part's editor.
//! - `passages` numbers the paragraphs for readers that mark sentences.
//! - `leftovers` finds what a chat window left in copied text.

pub(crate) mod latex;
pub(crate) mod layout;
mod leads;
pub(crate) mod leftovers;
mod parts;
pub(crate) mod passages;
mod repeats;
mod signs;
mod text;

pub(crate) use repeats::find as repeated_sentences;
pub(crate) use signs::{added_slip, count as signs_in};
pub(crate) use text::{page_at, page_mark_length};

use serde::{Deserialize, Serialize};

/// Where the planner's notes carry the scan.
pub const KEY: &str = "prose_scan";

/// The parts an editor can be given, in the order a reader meets them. The
/// first always exists; a short document has only that one.
pub const PARTS: [&str; 3] = ["opening", "body", "back"];

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct Scan {
    /// The names in `parts`, which decide the editors that run.
    pub present: Vec<String>,
    pub parts: Vec<Part>,
    pub leads: Vec<Lead>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct Part {
    pub part: String,
    pub words: usize,
    pub ranges: Vec<Range>,
}

/// One stretch of the document, named by the headings and pages it spans.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct Range {
    /// Byte range in the text the scan read.
    pub start: usize,
    pub end: usize,
    /// The heading it starts at. Empty when it starts elsewhere, such as at
    /// an exhibit.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub from: String,
    /// The heading it stops at. Empty when it stops at an exhibit or runs to
    /// the end.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub until: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub first_page: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_page: Option<u32>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct Lead {
    pub id: String,
    /// The part whose editor answers it.
    pub part: String,
    pub kind: String,
    pub note: String,
    pub places: Vec<Place>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct Place {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub page: Option<u32>,
    pub quote: String,
}

pub fn scan(source: &str) -> Scan {
    let document = text::Document::read(source);
    let parts = parts::divide(&document, source);
    let leads = leads::gather(&document, &parts);
    Scan {
        present: parts.iter().map(|part| part.part.clone()).collect(),
        parts,
        leads,
    }
}

#[cfg(test)]
mod latex_tests;
#[cfg(test)]
mod tests;
