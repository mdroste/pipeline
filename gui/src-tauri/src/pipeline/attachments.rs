//! Run-only supporting documents share the captured-input store with workflow
//! slots. An ordered, host-issued key distinguishes them without changing the
//! workflow or allowing a template to address them by name. Workflow keys can
//! never contain a hyphen. The kind survives even when the original is gone.

use crate::pipeline_config::{InputSlot, PipelineConfig};
use std::collections::HashMap;

pub(crate) const MAX_ATTACHMENTS: usize = 12;

// The captured text carries the original display name. In particular,
// private folder snapshots are all called "tree". Its name must survive a
// move or a Resume, and a rename must change what readers see.
const HEADING: &str = "Optional document: ";

/// The name as the researcher sees it, so a report can cite it. It must stay
/// on one line, which `display_name` reads back.
pub(crate) fn heading(name: &str) -> String {
    let breaks = |c: char| c.is_control() || matches!(c, '\u{2028}' | '\u{2029}');
    let name = name.replace(breaks, " ");
    format!("{HEADING}\"{name}\"\n\n")
}

/// Read only the host-written heading. Never inline the document body or
/// inventory into a prompt. An absent label leaves the stable key in place.
pub(crate) fn display_name(text_path: &str) -> String {
    use std::io::{BufRead, BufReader, Read};
    let Ok(file) = std::fs::File::open(text_path) else {
        return String::new();
    };
    let mut line = String::new();
    if BufReader::new(file.take(4096))
        .read_line(&mut line)
        .is_err()
    {
        return String::new();
    }
    line.strip_prefix(HEADING)
        .and_then(|name| name.strip_suffix('\n'))
        .map(|name| format!(" {name}"))
        .unwrap_or_default()
}

/// Single research files read as UTF-8, in addition to the usual document
/// formats. Their contents are reference material and are never executed.
pub(crate) fn research_text(path: &str) -> bool {
    std::path::Path::new(path)
        .extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| {
            matches!(
                ext.to_ascii_lowercase().as_str(),
                "do" | "ado"
                    | "mata"
                    | "r"
                    | "rmd"
                    | "qmd"
                    | "py"
                    | "jl"
                    | "m"
                    | "mod"
                    | "ipynb"
                    | "sql"
                    | "csv"
                    | "tsv"
                    | "json"
                    | "yaml"
                    | "yml"
                    | "bib"
                    | "typ"
            )
        })
}

pub(crate) fn key(number: usize, folder: bool) -> String {
    let kind = if folder { "folder" } else { "document" };
    format!("attachment-{number:02}-{kind}")
}

pub(crate) fn kind(key: &str) -> Option<&'static str> {
    let (index, kind) = key.strip_prefix("attachment-")?.split_once('-')?;
    if index.len() != 2
        || !index.bytes().all(|b| b.is_ascii_digit())
        || !(1..=MAX_ATTACHMENTS).contains(&index.parse().ok()?)
    {
        return None;
    }
    match kind {
        "folder" => Some("folder"),
        "document" => Some("document"),
        _ => None,
    }
}

/// Preserve the order chosen in New review, including across a saved manifest.
pub(crate) fn ordered(inputs: &HashMap<String, String>) -> Vec<(&str, &str)> {
    let mut selected: Vec<_> = inputs
        .keys()
        .filter_map(|key| Some((key.as_str(), kind(key)?)))
        .collect();
    selected.sort_unstable();
    selected
}

/// The file or folder given for an input, if any. A path for a workflow's own
/// input may be typed. An optional document is always an existing item, and a
/// folder's name may end in a space.
pub(crate) fn chosen_path<'a>(inputs: &'a HashMap<String, String>, key: &str) -> Option<&'a str> {
    let path = inputs.get(key)?;
    let path = if kind(key).is_some() {
        path.as_str()
    } else {
        path.trim()
    };
    (!path.is_empty()).then_some(path)
}

/// The same slots drive validation, dependency checks, capture, and restoration.
/// Once supplied, an optional document must be captured and restored in full.
pub(crate) fn slots<'a>(
    config: &'a PipelineConfig,
    inputs: &'a HashMap<String, String>,
) -> impl Iterator<Item = InputSlot> + 'a {
    config
        .extraction
        .extra_inputs
        .iter()
        .cloned()
        .chain(ordered(inputs).into_iter().map(|(key, mode)| {
            let name = std::path::Path::new(&inputs[key])
                .file_name()
                .unwrap_or_default()
                .to_string_lossy();
            InputSlot {
                key: key.into(),
                label: format!("Optional document · {name}"),
                mode: mode.into(),
                required: true,
                ..Default::default()
            }
        }))
}

#[cfg(test)]
mod tests {
    use super::{display_name, heading};

    fn read_back(heading: &str) -> String {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("captured.txt");
        std::fs::write(&file, format!("{heading}The document's text.")).unwrap();
        display_name(&file.to_string_lossy())
    }

    #[test]
    fn reviewers_see_a_document_name_as_it_is_written() {
        for name in [
            "appendix.pdf",
            "दस्तावेज़.pdf",
            "Scha\u{308}tzung.pdf",
            "Scan 9.41.05\u{202f}AM.pdf",
            "The \"new\" draft \\ v2.pdf",
            "分析 👩\u{200d}🔬.docx",
        ] {
            assert_eq!(read_back(&heading(name)), format!(" \"{name}\""));
        }
    }

    #[test]
    fn a_name_cannot_start_a_second_line() {
        let name = "one\ntwo\r\u{2028}three\u{2029}\tfour.pdf";
        assert_eq!(read_back(&heading(name)), " \"one two  three  four.pdf\"");
    }

    #[test]
    fn headings_saved_with_escape_codes_still_read_back() {
        let saved = "Optional document: \"Scha\\u{308}tzung.pdf\"\n\n";
        assert_eq!(read_back(saved), " \"Scha\\u{308}tzung.pdf\"");
    }
}
