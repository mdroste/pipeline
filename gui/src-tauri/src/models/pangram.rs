//! The saved result of a Pangram Check: Pangram's labels on the document's own
//! text. The shares are Pangram's; the per-section ones are counted from its
//! segments.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PangramLabel {
    Generated,
    Assisted,
    Human,
    /// A label this version of Pipeline doesn't know.
    #[default]
    #[serde(other)]
    Unknown,
}

/// What the labels are drawn on.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PangramPlacement {
    Document,
    /// Pangram's own copy, because it read differently from the document.
    Returned,
    /// Only the shares; the segments couldn't be placed at all.
    #[default]
    #[serde(other)]
    Missing,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct PangramSegment {
    pub label: PangramLabel,
    /// "high", "medium", or "low", as Pangram gave it.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub confidence: String,
    pub words: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub page: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub score: Option<f64>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PangramPiece {
    pub text: String,
    /// Its segment's position in the list.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub segment: Option<usize>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PangramParagraph {
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub chapter: String,
    /// The nearest heading, which can be a subsection.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub section: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub page: Option<u32>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub footnote: bool,
    pub pieces: Vec<PangramPiece>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct PangramSection {
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub name: String,
    pub words: usize,
    /// Characters, which the shares are of.
    #[serde(default)]
    pub letters: usize,
    /// Shares from 0 to 1.
    pub generated: f64,
    pub assisted: f64,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct PangramReport {
    #[serde(default)]
    pub schema_version: u32,
    /// The Pangram model that read the text, such as "4.1".
    pub version: String,
    #[serde(default)]
    pub task: String,
    pub checked_at: String,
    pub words: usize,
    /// At Pangram's list price when Pipeline was released.
    pub cost_usd: f64,
    #[serde(default)]
    pub appendices: bool,
    pub generated: f64,
    pub assisted: f64,
    pub human: f64,
    #[serde(default)]
    pub placement: PangramPlacement,
    #[serde(default)]
    pub segments: Vec<PangramSegment>,
    #[serde(default)]
    pub sections: Vec<PangramSection>,
    #[serde(default)]
    pub paragraphs: Vec<PangramParagraph>,
    /// Parts of the document that weren't sent.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub unchecked: Vec<String>,
}
