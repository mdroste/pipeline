//! The edits Deslopify proposes and what the author chose, as a run saves them.
use serde::{Deserialize, Serialize};

/// The accepted edits of a Deslopify review, as the reader shows them. Built by
/// the host from the consolidated candidates and their verification, so exact
/// source text never passes through Markdown. `pipeline::editorial` owns it.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct EditSet {
    pub schema_version: u32,
    /// The step whose verification accepted these edits.
    pub source_step_id: String,
    /// SHA-256 of the saved readable text that spans and pages refer to. Empty
    /// when that text was not at hand.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub source_hash: String,
    pub edits: Vec<DocumentEdit>,
    /// Sentences the document repeats word for word, found without a model.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub repeats: Vec<RepeatedSentence>,
    /// Passages the editors could not change without knowing what was meant.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub questions: Vec<EditQuestion>,
    /// How many marks each main section has. Only for reviews that mark
    /// sentences, from schema version 2.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sections: Vec<EditSection>,
    /// What the reader made of each paragraph. None for reviews from before
    /// one read them all.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reading: Option<EditReading>,
    pub brief: EditBrief,
}

impl EditSet {
    /// The number each edit has on screen. Where a reader judged the paragraphs
    /// there is a card for each paragraph, so its edits share one.
    pub fn numbers(&self) -> Vec<usize> {
        let mut number = 0;
        let mut last = None;
        self.edits
            .iter()
            .map(|edit| {
                if self.reading.is_none() || last != Some(edit.paragraph) {
                    number += 1;
                    last = Some(edit.paragraph);
                }
                number
            })
            .collect()
    }
}

/// The document as the reader judged it, paragraph by paragraph.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct EditReading {
    pub test: ReaderTest,
    /// Every paragraph in order. Empty when the model failed the test.
    pub paragraphs: Vec<ReadParagraph>,
}

/// How the model did on passages of known origin, read beside the document.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct ReaderTest {
    /// False when the model gave no answer at all.
    pub finished: bool,
    /// Whether its verdicts on the document can be shown.
    pub passed: bool,
    pub human: u32,
    /// Human passages it took for AI, and AI passages it took for human.
    pub human_wrong: u32,
    pub ai: u32,
    pub ai_missed: u32,
}

#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Verdict {
    /// Reads as AI.
    Ai,
    /// No clear signs.
    Clear,
    /// Too few words to judge.
    Short,
    /// The reader gave no usable answer.
    #[default]
    Unread,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct ReadParagraph {
    /// From 1, in document order.
    pub number: u32,
    /// The main section, and the nearest heading or the exhibit it explains.
    pub chapter: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub section: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub page: Option<u32>,
    /// A note, a footnote, or part of the exhibits and appendices, which an
    /// author gets to last.
    #[serde(default, skip_serializing_if = "is_false")]
    pub behind: bool,
    #[serde(default, skip_serializing_if = "is_false")]
    pub footnote: bool,
    pub verdict: Verdict,
    /// Most of its wording was already in the earlier draft the author gave.
    #[serde(default, skip_serializing_if = "is_false")]
    pub stood: bool,
    /// What the reader noticed in one that reads as AI.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub quote: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub reason: String,
    /// Whether a second reader went through its sentences for habits, for one
    /// that reads as AI: only so many get that far. None when nothing says.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub checked: Option<bool>,
    pub text: String,
}

/// A main section of the document and the marks in it.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct EditSection {
    pub name: String,
    pub strong: u32,
    pub likely: u32,
}

/// One accepted edit. `original` and `replacement` are exact source text.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct DocumentEdit {
    pub id: String,
    /// What is wrong with the passage. Empty in runs before editors named it.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub title: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub kind: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub page: Option<u32>,
    /// The section or exhibit, without the page or paragraph.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub section: String,
    /// The editor's full description of where the passage is.
    pub location: String,
    pub original: String,
    /// Empty when the edit deletes the passage.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub replacement: String,
    pub reason: String,
    /// The final reviewer's reason for accepting the edit.
    pub check: String,
    #[serde(default, skip_serializing_if = "is_false")]
    pub optional: bool,
    /// Edits that must be accepted with this one.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub requires: Vec<String>,
    /// Where a deleted passage's content remains.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub retained: Vec<RetainedPassage>,
    /// Byte range in the saved readable text, for tools that apply the edit.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub span: Option<(usize, usize)>,
    /// Its places only work as a set, such as a footnote and its number.
    #[serde(default, skip_serializing_if = "is_false")]
    pub together: bool,
    /// The other places the same problem occurs, changed with this one.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub more: Vec<EditChange>,
    /// The words in `original` that give it away.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub words: Vec<String>,
    /// What the author can put in its place, the first choice first. An empty
    /// list means none was good enough, or with `unwritten` that none was
    /// written, and `replacement` says nothing. None for reviews that suggest
    /// one replacement.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub versions: Option<Vec<EditVersion>>,
    /// No writer answered for it: the document has more marked sentences than a
    /// review writes versions for, or the call failed. `versions` is then an
    /// empty list and never absent, because `chosen` takes an edit without the
    /// list for one whose `replacement` is ready to use.
    #[serde(default, skip_serializing_if = "is_false")]
    pub unwritten: bool,
    /// What only the author can settle about the sentence.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub question: String,
    /// The number of the paragraph in `EditSet::reading` it is part of.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub paragraph: Option<u32>,
    /// The whole paragraph, for the author's own wording. Its only version, if
    /// any, is what an earlier draft had in its place.
    #[serde(default, skip_serializing_if = "is_false")]
    pub whole: bool,
    /// What new wording has to keep, as the document writes it: numbers,
    /// citations, cross-references, and formulas. Only for a whole paragraph.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub keep: Vec<String>,
}

/// One way to put a marked sentence.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct EditVersion {
    /// Its number among the versions written, which a saved choice names.
    pub id: String,
    /// What it does: "cut", "trim", "say it", "join", or "finish it". For a
    /// whole paragraph, "earlier draft".
    pub kind: String,
    /// Empty to delete the sentence.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub text: String,
    /// The passage it replaces when that is more than the marked sentence.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub original: String,
}

/// What the author put in place of one accepted edit.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct EditChoice {
    pub edit: String,
    /// The version chosen. The first when nothing says otherwise.
    #[serde(default)]
    pub version: Option<String>,
    /// The author's own wording, in place of any version.
    #[serde(default)]
    pub text: Option<String>,
    /// The LaTeX paragraph that wording was written from, as the author was
    /// shown it. None when they wrote from the document's own text.
    #[serde(default)]
    pub source: Option<String>,
}

impl DocumentEdit {
    /// This edit with the text the author chose, or None when they didn't
    /// accept it or there is nothing to put in its place. Everything that uses
    /// accepted edits goes through here, so the LaTeX and the exports can't
    /// differ.
    pub fn chosen(&self, choices: &[EditChoice]) -> Option<DocumentEdit> {
        let choice = choices.iter().find(|choice| choice.edit == self.id)?;
        let mut edit = self.clone();
        if let Some(text) = &choice.text {
            edit.replacement = text.trim().to_string();
            return Some(edit);
        }
        let Some(versions) = &self.versions else {
            return Some(edit);
        };
        let version = match &choice.version {
            Some(id) => versions.iter().find(|version| version.id == *id)?,
            None => versions.first()?,
        };
        edit.replacement.clone_from(&version.text);
        if !version.original.is_empty() {
            edit.original.clone_from(&version.original);
            // It covers more than the sentence this span is for.
            edit.span = None;
        }
        Some(edit)
    }
}

/// A further place an edit changes.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct EditChange {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub page: Option<u32>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub section: String,
    pub original: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub replacement: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub span: Option<(usize, usize)>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct RetainedPassage {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub page: Option<u32>,
    pub text: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct RepeatedSentence {
    pub text: String,
    pub count: u32,
    /// How many more sentences each copy goes on for.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub following: u32,
    /// The page each occurrence starts on, in order. Empty without page marks.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub pages: Vec<u32>,
    /// The edit that changes a copy of it, if any.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub edit: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct EditQuestion {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub page: Option<u32>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub section: String,
    pub original: String,
    pub question: String,
}

/// What the editors were told and what they read, for Details.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct EditBrief {
    /// The document's title, when the review made no overview to record it.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub title: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub audience: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub style: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub reviewed: Vec<String>,
    /// Text an editor did not get to.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub not_read: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub caveats: Vec<String>,
}

fn is_zero(value: &u32) -> bool {
    *value == 0
}

fn is_false(value: &bool) -> bool {
    !value
}
