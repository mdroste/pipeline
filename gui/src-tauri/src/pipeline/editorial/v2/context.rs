//! What one call is given and how its answer is accepted. An editor gets its
//! part and leads; the checker gets each change beside its passage. An answer
//! is sent back only when most of it can't be used.
use super::super::context::{read, Inputs};
use super::super::{EDITS_V2, VERIFIED_V2};
use super::merge::{apply, unmatched, Folded, Located};
use super::{build, merge, part_of, records, schemas, Edits, Merged, Record, Verdicts};
use crate::pipeline::analyzers::prose::{page_at, Part, Range, Scan, KEY};
use serde_json::Value;
use std::sync::LazyLock;

/// Characters of the document shown on each side of a change.
const AROUND: usize = 500;
const MAX_MISSES_NAMED: usize = 5;

pub(crate) struct Context {
    stage: String,
    step_id: String,
    folded: Folded,
    source: String,
    brief: Value,
    scan: Scan,
    records: Vec<Record>,
    merged: Merged,
    /// The document with every proposed change made.
    preview: Option<String>,
}

impl Context {
    pub(crate) fn load_blocking(
        stage: String,
        step_id: String,
        inputs: Inputs,
    ) -> Result<Self, String> {
        let source = read(&inputs.paper_path)?;
        let brief: Value = serde_json::from_str(&read(&inputs.orientation_path)?)
            .map_err(|error| error.to_string())?;
        let prior: Vec<_> = inputs.prior_outputs.iter().cloned().collect();
        let scan = serde_json::from_value(brief[KEY].clone()).unwrap_or_default();
        let mut context = Self {
            stage,
            step_id,
            folded: Folded::new(&source),
            source,
            brief,
            scan,
            records: Vec::new(),
            merged: Merged::default(),
            preview: None,
        };
        if context.stage == VERIFIED_V2 {
            context.records = records(&prior);
            if context.records.is_empty() {
                return Err("No editor returned a usable list of edits".into());
            }
            context.merged = merge(Some(&context.source), &context.records);
            let path = inputs.view_dir.join("editorial-proposed-document.txt");
            std::fs::write(&path, apply(&context.source, &context.merged))
                .map_err(|error| error.to_string())?;
            context.preview = Some(path.to_string_lossy().into_owned());
        }
        Ok(context)
    }

    pub(crate) fn instruction(&self) -> String {
        if self.stage == VERIFIED_V2 {
            self.checker_instruction()
        } else {
            self.editor_instruction()
        }
    }

    fn part(&self) -> Option<&Part> {
        let part = part_of(&self.step_id);
        self.scan.parts.iter().find(|row| row.part == part)
    }

    fn editor_instruction(&self) -> String {
        let mut text = String::from("\n\nYOUR PART\n");
        match self.part().filter(|_| self.scan.parts.len() > 1) {
            Some(part) => {
                text.push_str(&format!(
                    "Edit only this part of the document, about {} words of prose. Other editors have the rest.\n",
                    part.words
                ));
                for range in &part.ranges {
                    text.push_str(&format!("- {}\n", describe(range)));
                }
                text.push_str("You may also change any passage that one of your leads quotes, wherever it is.\n");
            }
            None => text.push_str("Edit the whole document.\n"),
        }
        let part = part_of(&self.step_id);
        let leads: Vec<_> = self
            .scan
            .leads
            .iter()
            .filter(|lead| lead.part == part)
            .collect();
        if !leads.is_empty() {
            text.push_str("\nYOUR LEADS\nA text search found these. Each is a reason to look, not a finding, and most of what matters is not here. Answer every one in leads.\n");
            for lead in leads {
                text.push_str(&format!("\n{} · {}. {}\n", lead.id, lead.kind, lead.note));
                for place in &lead.places {
                    let page = place
                        .page
                        .map(|page| format!("p. {page}: "))
                        .unwrap_or_default();
                    text.push_str(&format!("  {page}{}\n", place.quote));
                }
            }
        }
        text.push_str("\nQUOTING\nCopy original exactly from the readable document file, including its Markdown and LaTeX. Line breaks and extra spaces don't matter. When the same text occurs more than once, prefix, suffix, and the page in location tell the copies apart.\n");
        text
    }

    fn checker_instruction(&self) -> String {
        let line = |pointer: &str| super::super::product::text_at(&self.brief, pointer);
        let mut text = format!(
            "\n\nTHE DOCUMENT\nAudience: {}\nIntended style: {}\n",
            line("/document/audience"),
            line("/style_target")
        );
        if let Some(protected) = self.brief["protected_content"].as_array() {
            for item in protected.iter().filter_map(Value::as_str) {
                text.push_str(&format!("Protected: {item}\n"));
            }
        }
        text.push_str("\nCHANGES TO CHECK\n");
        if self.merged.edits.is_empty() {
            text.push_str("The editors proposed no changes. Return no decisions.\n");
        }
        for edit in &self.merged.edits {
            text.push_str(&format!(
                "\n## {} ({}, {})\nWhy: {}\n",
                edit.title, edit.kind, edit.priority, edit.reason
            ));
            if edit.together {
                text.push_str(
                    "These changes stand or fall together: rejecting one drops them all.\n",
                );
            }
            for change in &edit.changes {
                text.push_str(&self.passage(change));
            }
        }
        if let Some(preview) = &self.preview {
            text.push_str(&format!(
                "\nEvery change is made in the copy at {preview}. Read it where changes sit close together or one relies on another passage.\n"
            ));
        }
        text
    }

    /// A change where it stands: the text around it, before and after.
    fn passage(&self, change: &Located) -> String {
        let Some(span) = change.span.clone() else {
            return String::new();
        };
        let mut start = span.start.saturating_sub(AROUND);
        while !self.source.is_char_boundary(start) {
            start -= 1;
        }
        let mut end = (span.end + AROUND).min(self.source.len());
        while !self.source.is_char_boundary(end) {
            end += 1;
        }
        let before = &self.source[start..span.start];
        let after = &self.source[span.end..end];
        let page = page_at(&self.source, span.start)
            .map(|page| format!(", p. {page}"))
            .unwrap_or_default();
        let mut text = format!(
            "\nChange {}{page}\nBefore: …{before}[[{}]]{after}…\n",
            change.id, change.original
        );
        if change.replacement.is_empty() {
            text.push_str("After: the bracketed text is deleted.\n");
        } else {
            text.push_str(&format!("After: [[{}]]\n", change.replacement));
        }
        for (verb, from, against) in [
            ("leaves out", &change.original, &change.replacement),
            ("adds", &change.replacement, &change.original),
        ] {
            let there = numbers(against);
            let only: Vec<_> = numbers(from)
                .into_iter()
                .filter(|number| !there.contains(number))
                .collect();
            if !only.is_empty() {
                text.push_str(&format!("Numbers it {verb}: {}\n", only.join(", ")));
            }
        }
        if !change.keeps.is_empty() {
            text.push_str(&format!(
                "Editor says it keeps: {}\n",
                change.keeps.join("; ")
            ));
        }
        for quote in &change.elsewhere {
            text.push_str(
                &match change.copy_elsewhere(&self.source, &self.folded, quote) {
                    None => format!("Editor says the claim is also made here, but the document has no such text elsewhere: {quote}\n"),
                    Some(at) => match page_at(&self.source, at) {
                        Some(page) => format!("The claim is also made on p. {page}: {quote}\n"),
                        None => format!("The claim is also made here: {quote}\n"),
                    },
                },
            );
        }
        text
    }

    pub(crate) fn check(&self, canonical: &str) -> Result<Option<String>, String> {
        let value: Value = serde_json::from_str(canonical).map_err(|error| error.to_string())?;
        if self.stage == EDITS_V2 {
            crate::pipeline::structured::validate(&schemas::edits(), &value)?;
            let record: Edits = serde_json::from_value(value).map_err(|error| error.to_string())?;
            let (total, missing) = unmatched(&self.source, &record);
            // A stray misquotation costs one edit. Mostly misquoting means
            // the editor worked from something other than the document.
            if missing.len() > 2 && missing.len() * 3 > total {
                let quotes: Vec<_> = missing
                    .iter()
                    .take(MAX_MISSES_NAMED)
                    .map(|quote| format!("“{}”", super::super::render::clip(quote, 160)))
                    .collect();
                return Err(format!(
                    "{} of {total} passages are not in the document exactly once as quoted. Copy each from the readable document file, and give prefix, suffix, and page for repeated text. For example: {}",
                    missing.len(),
                    quotes.join(" ")
                ));
            }
            return Ok(None);
        }
        crate::pipeline::structured::validate(&schemas::verdicts(), &value)?;
        let verdicts: Verdicts =
            serde_json::from_value(value).map_err(|error| error.to_string())?;
        let decided: std::collections::HashSet<&str> = verdicts
            .decisions
            .iter()
            .map(|decision| decision.change.as_str())
            .collect();
        let changes: Vec<&str> = self
            .merged
            .edits
            .iter()
            .flat_map(|edit| &edit.changes)
            .map(|change| change.id.as_str())
            .collect();
        let missing: Vec<_> = changes
            .iter()
            .filter(|change| !decided.contains(*change))
            .copied()
            .collect();
        // A change without a decision is left out of the list.
        if missing.len() * 3 > changes.len() {
            return Err(format!(
                "Decide every change. These have no decision: {}",
                missing.join(", ")
            ));
        }
        let set = build(
            &self.step_id,
            &self.records,
            &self.merged,
            &verdicts,
            &self.brief,
            Some(&self.source),
        );
        super::super::render::report(&set).map(Some)
    }
}

/// The numbers in `text` with their signs, each once. A dash inside a range is
/// not a sign.
pub(in super::super) fn numbers(text: &str) -> Vec<String> {
    static NUMBER: LazyLock<regex::Regex> = LazyLock::new(|| {
        regex::Regex::new(r"(?:(?:^|[\s(\[$])[-−])?\d(?:[\d.,]*\d)?").expect("valid number pattern")
    });
    let mut found = Vec::new();
    for number in NUMBER.find_iter(text) {
        let number = number
            .as_str()
            .trim_start_matches(|c: char| c.is_whitespace() || "([$".contains(c))
            .replace('−', "-");
        if !found.contains(&number) {
            found.push(number);
        }
    }
    found
}

fn describe(range: &Range) -> String {
    let pages = match (range.first_page, range.last_page) {
        (Some(first), Some(last)) if first == last => format!("page {first}"),
        (Some(first), Some(last)) => format!("pages {first} to {last}"),
        _ => String::new(),
    };
    let from = if range.from.is_empty() {
        String::new()
    } else {
        format!("from the heading “{}”", range.from)
    };
    let until = if range.until.is_empty() {
        String::new()
    } else {
        format!("up to the heading “{}”", range.until)
    };
    [pages, from, until]
        .into_iter()
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join(", ")
}
