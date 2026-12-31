//! The map restated as checks: what holds, and what needs a look.
//!
//! Each check is a fact about the files as they are now. Nothing is run, and
//! no check says a result is right.

use super::{Exhibit, Paper, ProjectMap};
use serde::Serialize;
use serde_json::Value;
use std::path::Path;

#[derive(Debug, Clone, Default, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Check {
    pub id: String,
    /// `manuscript`, `results` or `replication`.
    pub group: String,
    pub title: String,
    /// `pass`, `attention`, `info` or `unknown`.
    pub status: String,
    pub detail: String,
    pub evidence: Vec<Evidence>,
    /// Evidence beyond what is listed.
    pub more: usize,
}

#[derive(Debug, Clone, Default, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Evidence {
    pub path: Option<String>,
    pub line: Option<usize>,
    pub text: String,
    /// The exhibit this is about, by `Exhibit::id`.
    pub exhibit: Option<String>,
}

/// The most evidence listed under one check.
const MAX_EVIDENCE: usize = 40;

fn check(
    group: &str,
    id: &str,
    title: &str,
    status: &str,
    detail: String,
    mut evidence: Vec<Evidence>,
) -> Check {
    let more = evidence.len().saturating_sub(MAX_EVIDENCE);
    evidence.truncate(MAX_EVIDENCE);
    Check {
        id: id.into(),
        group: group.into(),
        title: title.into(),
        status: status.into(),
        detail,
        evidence,
        more,
    }
}

fn count(number: usize, one: &str, many: &str) -> String {
    format!("{number} {}", if number == 1 { one } else { many })
}

/// `Table 3`, or `Figure` with its label or caption when it has no number.
pub(super) fn name(exhibit: &Exhibit) -> String {
    let kind = if exhibit.kind == "figure" {
        "Figure"
    } else {
        "Table"
    };
    match (&exhibit.number, &exhibit.label) {
        (Some(number), _) => format!("{kind} {number}"),
        (None, Some(label)) => format!("{kind} ({label})"),
        (None, None) => kind.to_owned(),
    }
}

fn about(exhibit: &Exhibit, text: String, path: Option<&str>) -> Evidence {
    Evidence {
        path: Some(path.map_or_else(|| exhibit.path.clone(), str::to_owned)),
        line: path.is_none().then_some(exhibit.line),
        text,
        exhibit: Some(exhibit.id.clone()),
    }
}

/// How a marker reads in a list: a comment or a tracked change says who.
fn marker_text(marker: &super::Marker) -> String {
    let by = |verb: &str| match &marker.author {
        Some(author) => format!("{verb} by {author}: {}", marker.text),
        None => format!("{verb}: {}", marker.text),
    };
    match marker.kind.as_str() {
        "COMMENT" => by("Comment"),
        "INSERTION" => by("Inserted"),
        "DELETION" => by("Deleted"),
        _ => format!("{} {}", marker.kind, marker.text).trim().to_owned(),
    }
}

/// Checks of the paper and its results, from the map alone, in the order they
/// are shown.
pub fn from_map(map: &ProjectMap) -> Vec<Check> {
    let Some(paper) = &map.paper else {
        return manuscript_unread(map).into_iter().collect();
    };
    let mut checks = vec![references(map, paper)];
    checks.extend(exhibit_files(map));
    checks.push(notes_left(map, paper));
    checks.extend(word_picture_copies(map));
    let generated: Vec<&Exhibit> = map
        .exhibits
        .iter()
        .filter(|exhibit| !exhibit.files.is_empty())
        .collect();
    if !generated.is_empty() {
        checks.push(freshness(&generated));
        checks.push(links(map, &generated));
    }
    checks.extend(numbers(map));
    checks.extend(unused_outputs(map));
    checks
}

/// What the checks are, and are not, evidence of.
pub const MEANING: &str = "Read from the files as they are now; nothing was run. A check that passes does not show that a result is right.";

/// The map's checks and, when the folder has code, the replication package's.
/// Nothing is run.
pub fn with_replication(map: &ProjectMap, root: &Path) -> Vec<Check> {
    let mut found = from_map(map);
    if !map.scripts.is_empty() {
        let options = serde_json::json!({ "main_script": map.roles.main_script });
        match crate::replication::run(root, &options) {
            Ok(report) => found.extend(from_replication(&report)),
            Err(message) => found.push(unread("replication", message)),
        }
    }
    found
}

/// The possible manuscripts that were skipped, when none was read.
fn manuscript_unread(map: &ProjectMap) -> Option<Check> {
    let skipped: Vec<_> = map
        .coverage
        .skipped
        .iter()
        .filter(|entry| super::supported_paper_root(&entry.path))
        .map(|entry| Evidence {
            path: Some(entry.path.clone()),
            text: entry.reason.clone(),
            ..Evidence::default()
        })
        .collect();
    (!skipped.is_empty()).then(|| {
        check("manuscript", "manuscript_unread", "No manuscript could be read",
            "attention", "Pipeline skipped possible manuscripts. Check the files below or choose a readable main file.".into(), skipped)
    })
}

/// Cross-references that name nothing.
fn references(map: &ProjectMap, paper: &Paper) -> Check {
    let word = paper.format == "word";
    let broken: Vec<Evidence> = map
        .references
        .iter()
        .map(|reference| Evidence {
            path: Some(reference.path.clone()),
            line: Some(reference.line),
            text: match (&reference.closest, word) {
                (_, true) => format!("Its target is gone: {}", reference.snippet),
                (Some(closest), _) => {
                    format!("{} has no label. Closest: {closest}", reference.label)
                }
                (None, _) => format!("{} has no label", reference.label),
            },
            exhibit: None,
        })
        .collect();
    // What the built paper shows in place of a reference that names nothing.
    let printed = match paper.format.as_str() {
        "word" => "Word shows \u{201c}Error! Reference source not found.\u{201d} for each.",
        "quarto" => "Quarto prints ?@ and the label for each.",
        "rmarkdown" => "R Markdown prints ?? for each.",
        _ => "LaTeX prints ?? for each.",
    };
    if let Some(reason) = &map.reference_coverage {
        let (status, detail) = match reason.as_str() {
            "missing_source" => ("attention", "A file the paper includes is missing or unreadable. References could not all be verified."),
            "unfollowed_labels" => ("unknown", "The paper sets labels with a macro that Pipeline does not follow. References could not all be verified."),
            _ => ("unknown", "This manuscript uses external labels. Their targets could not all be verified."),
        };
        check(
            "manuscript",
            "references",
            "References point at labels",
            status,
            detail.into(),
            broken,
        )
    } else if broken.is_empty() {
        check(
            "manuscript",
            "references",
            "References point at labels",
            "pass",
            match paper.format.as_str() {
                "word" => "Every cross-reference in the paper points at its target.",
                "quarto" | "rmarkdown" => {
                    "Every cross-reference in the paper names a label that exists."
                }
                _ => "Every \\ref in the paper names a label that exists.",
            }
            .into(),
            broken,
        )
    } else {
        check(
            "manuscript",
            "references",
            "References point at labels",
            "attention",
            format!(
                "{} to a label that does not exist. {printed}",
                count(broken.len(), "reference points", "references point")
            ),
            broken,
        )
    }
}

/// Files a table or figure shows that are not in the folder.
fn exhibit_files(map: &ProjectMap) -> Option<Check> {
    let missing: Vec<Evidence> = map
        .exhibits
        .iter()
        .flat_map(|exhibit| {
            exhibit
                .files
                .iter()
                .filter(|file| !file.exists)
                .map(move |file| {
                    about(
                        exhibit,
                        format!(
                            "{} shows {}, which is not in the folder",
                            name(exhibit),
                            file.path
                        ),
                        None,
                    )
                })
        })
        .collect();
    if map.exhibits.is_empty() {
        return None;
    }
    Some(if missing.is_empty() {
        check(
            "manuscript",
            "exhibit_files",
            "Table and figure files are in the folder",
            "pass",
            "Every file a table or figure shows exists.".into(),
            missing,
        )
    } else {
        check(
            "manuscript",
            "exhibit_files",
            "Table and figure files are in the folder",
            "attention",
            format!(
                "{} the paper shows could not be found.",
                count(missing.len(), "file", "files")
            ),
            missing,
        )
    })
}

/// Comments, tracked changes and TODO notes still in the paper.
fn notes_left(map: &ProjectMap, paper: &Paper) -> Check {
    let word = paper.format == "word";
    let paper_files: Vec<&str> = paper.files.iter().map(String::as_str).collect();
    let in_paper: Vec<&super::Marker> = map
        .markers
        .iter()
        .filter(|marker| paper_files.contains(&marker.path.as_str()))
        .collect();
    let notes: Vec<Evidence> = in_paper
        .iter()
        .map(|marker| Evidence {
            path: Some(marker.path.clone()),
            line: Some(marker.line),
            text: marker_text(marker),
            exhibit: None,
        })
        .collect();
    let comments = in_paper.iter().filter(|m| m.kind == "COMMENT").count();
    let changes = in_paper
        .iter()
        .filter(|m| matches!(m.kind.as_str(), "INSERTION" | "DELETION"))
        .count();
    let left = notes.len() - comments - changes;
    if notes.is_empty() {
        check(
            "manuscript",
            "markers",
            "Notes left in the text",
            "pass",
            if word {
                "No comment, tracked change, TODO or FIXME is left in the paper."
            } else {
                "No TODO or FIXME is left in the paper's files."
            }
            .into(),
            notes,
        )
    } else {
        let parts: Vec<String> = [
            (comments, "open comment", "open comments"),
            (changes, "tracked change", "tracked changes"),
            (left, "note", "notes"),
        ]
        .iter()
        .filter(|(number, _, _)| *number > 0)
        .map(|(number, one, many)| count(*number, one, many))
        .collect();
        let listed = match parts.as_slice() {
            [only] => only.clone(),
            [rest @ .., last] => format!("{} and {last}", rest.join(", ")),
            [] => String::new(),
        };
        check(
            "manuscript",
            "markers",
            "Notes left in the text",
            "info",
            if word {
                format!("{listed} in the paper.")
            } else {
                format!(
                    "{} in the paper's files.",
                    count(notes.len(), "note is left", "notes are left")
                )
            },
            notes,
        )
    }
}

/// A Word paper holds its own copy of each picture: whether it is still the
/// file's.
fn word_picture_copies(map: &ProjectMap) -> Option<Check> {
    let copies: Vec<(&Exhibit, &super::ExhibitFile)> = map
        .exhibits
        .iter()
        .flat_map(|exhibit| {
            exhibit
                .files
                .iter()
                .filter(|file| file.copy.is_some())
                .map(move |file| (exhibit, file))
        })
        .collect();
    if copies.is_empty() {
        return None;
    }
    let of = |kind: &str| -> Vec<Evidence> {
        copies
            .iter()
            .filter(|(_, file)| file.copy.as_deref() == Some(kind))
            .map(|(exhibit, file)| {
                let text = if kind == "older" {
                    format!("{} holds an earlier copy of {}", name(exhibit), file.path)
                } else {
                    format!(
                        "{} is named for {}, but stored in another form",
                        name(exhibit),
                        file.path
                    )
                };
                about(exhibit, text, None)
            })
            .collect()
    };
    let (older, named) = (of("older"), of("named"));
    Some(if !older.is_empty() {
        check(
            "results",
            "older_copies",
            "Pictures in the paper are their files as they are now",
            "attention",
            if older.len() == 1 {
                "1 picture in the paper is an earlier copy of the file it is named for. Insert the file again to update it.".to_owned()
            } else {
                format!(
                    "{} pictures in the paper are earlier copies of the files they are named for. Insert each file again to update it.",
                    older.len()
                )
            },
            older,
        )
    } else if !named.is_empty() {
        check(
            "results",
            "older_copies",
            "Pictures in the paper are their files as they are now",
            "unknown",
            format!(
                "{} named for a file but stored at another size or in another format, so the two cannot be compared.",
                count(named.len(), "picture is", "pictures are")
            ),
            named,
        )
    } else {
        check(
            "results",
            "older_copies",
            "Pictures in the paper are their files as they are now",
            "pass",
            format!(
                "{} the same bytes as a file in the folder.",
                count(copies.len(), "picture has", "pictures have")
            ),
            Vec::new(),
        )
    })
}

/// Exhibits older than the code or data behind them.
fn freshness(generated: &[&Exhibit]) -> Check {
    let behind: Vec<Evidence> = generated
        .iter()
        .filter(|exhibit| {
            matches!(
                exhibit.state.state.as_str(),
                "behind_script" | "behind_data"
            )
        })
        .map(|exhibit| {
            let cause = exhibit.state.because.as_deref().unwrap_or("its code");
            about(
                exhibit,
                format!("{} was written before {cause} last changed", name(exhibit)),
                exhibit.state.because.as_deref(),
            )
        })
        .collect();
    let compared = generated
        .iter()
        .filter(|exhibit| {
            matches!(
                exhibit.state.state.as_str(),
                "current" | "behind_script" | "behind_data"
            )
        })
        .count();
    if !behind.is_empty() {
        check(
            "results",
            "behind",
            "Tables and figures are as new as their code and data",
            "attention",
            format!(
                "{} Times are compared, not contents.",
                if behind.len() == 1 {
                    "1 table or figure is older than the code or data behind it.".to_owned()
                } else {
                    format!(
                        "{} tables and figures are older than the code or data behind them.",
                        behind.len()
                    )
                }
            ),
            behind,
        )
    } else if compared == 0 {
        check(
            "results",
            "behind",
            "Tables and figures are as new as their code and data",
            "unknown",
            "No table or figure could be compared with the script that writes it.".into(),
            behind,
        )
    } else {
        check(
            "results",
            "behind",
            "Tables and figures are as new as their code and data",
            "pass",
            {
                let not_compared = generated
                    .iter()
                    .filter(|exhibit| exhibit.state.state == "unknown")
                    .count();
                format!(
                    "{} newer than the script that writes it and the data that script reads.{}",
                    count(compared, "table or figure is", "tables and figures are"),
                    if not_compared > 0 {
                        format!(" {not_compared} could not be compared.")
                    } else {
                        String::new()
                    }
                )
            },
            behind,
        )
    }
}

/// Exhibit files that no script names.
fn links(map: &ProjectMap, generated: &[&Exhibit]) -> Check {
    let unlinked: Vec<Evidence> = generated
        .iter()
        .flat_map(|exhibit| {
            exhibit
                .files
                .iter()
                .filter(|file| file.exists && file.producers.is_empty())
                .map(move |file| {
                    about(
                        exhibit,
                        format!("{}: no script names {}", name(exhibit), file.path),
                        Some(&file.path),
                    )
                })
        })
        .collect();
    if unlinked.is_empty() {
        check(
            "results",
            "not_in_code",
            "Each table and figure is written by a script",
            "pass",
            "Every table and figure file is named by a script in the folder.".into(),
            unlinked,
        )
    } else if map.coverage.code_unread {
        check(
            "results",
            "not_in_code",
            "Each table and figure is written by a script",
            "unknown",
            format!(
                "Pipeline did not read all the code in the folder. No script it read names {}.",
                count(unlinked.len(), "file", "files")
            ),
            unlinked,
        )
    } else if map.scripts.is_empty() {
        check(
            "results",
            "not_in_code",
            "Each table and figure is written by a script",
            "unknown",
            "No code was found in the folder.".into(),
            Vec::new(),
        )
    } else {
        check(
            "results",
            "not_in_code",
            "Each table and figure is written by a script",
            "info",
            format!(
                "{} named by no script. A file like this is made by hand, by a notebook, or under a path built at run time.",
                count(unlinked.len(), "file is", "files are")
            ),
            unlinked,
        )
    }
}

/// Numbers in the text that equal, or once equalled, a table cell.
fn numbers(map: &ProjectMap) -> Option<Check> {
    let changed: Vec<Evidence> = map
        .numbers
        .iter()
        .filter(|note| note.status == "changed")
        .map(|note| Evidence {
            path: Some(note.path.clone()),
            line: Some(note.line),
            text: format!(
                "The text says {}; {}, {}, now reads {}",
                note.value,
                note.row,
                if note.column.starts_with("column") {
                    note.column.clone()
                } else {
                    format!("column {}", note.column)
                },
                note.now.as_deref().unwrap_or("something else")
            ),
            exhibit: Some(note.exhibit.clone()),
        })
        .collect();
    let tied = map
        .numbers
        .iter()
        .filter(|note| note.status == "matches")
        .count();
    if changed.is_empty() && tied == 0 {
        return None;
    }
    Some(if changed.is_empty() {
        check(
            "results",
            "numbers",
            "Numbers in the text match their tables",
            "pass",
            format!(
                "{} a table cell. A number that matches no table is not counted.",
                count(
                    tied,
                    "number in the text equals",
                    "numbers in the text equal"
                )
            ),
            changed,
        )
    } else {
        check(
            "results",
            "numbers",
            "Numbers in the text match their tables",
            "attention",
            format!(
                "{} a table cell that has since changed.",
                count(
                    changed.len(),
                    "number in the text equalled",
                    "numbers in the text equalled"
                )
            ),
            changed,
        )
    })
}

/// Files the code writes and the paper does not show.
fn unused_outputs(map: &ProjectMap) -> Option<Check> {
    if map.unused_outputs.is_empty() {
        return None;
    }
    let unused = map
        .unused_outputs
        .iter()
        .map(|path| Evidence {
            path: Some(path.clone()),
            text: "Written by a script, shown by no table or figure".into(),
            ..Evidence::default()
        })
        .collect::<Vec<_>>();
    Some(check(
        "results",
        "unused_outputs",
        "Outputs the paper does not show",
        "info",
        format!(
            "{} written by the code and not shown in the paper.",
            count(
                unused.len(),
                "table or figure file is",
                "table or figure files are"
            )
        ),
        unused,
    ))
}

/// Replication checks about the deposit rather than the paper: a README, its
/// template sections, and a license file. A working paper's folder rarely has
/// them, so on a project they would only ever nag.
const DEPOSIT_ONLY: &[&str] = &["readme_present", "readme_sections", "license"];

/// The replication analyzer's checks, in this module's words for a status.
pub fn from_replication(report: &Value) -> Vec<Check> {
    let text = |value: &Value| value.as_str().unwrap_or_default().to_owned();
    report["checks"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|found| !DEPOSIT_ONLY.contains(&found["id"].as_str().unwrap_or_default()))
        .map(|found| {
            let evidence = found["locations"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|location| Evidence {
                    path: location["path"].as_str().map(str::to_owned),
                    line: location["line"].as_u64().map(|line| line as usize),
                    text: text(&location["snippet"]),
                    exhibit: None,
                })
                .collect();
            check(
                "replication",
                &format!("replication_{}", text(&found["id"])),
                found["label"].as_str().unwrap_or("Replication package"),
                match found["status"].as_str() {
                    Some("pass") => "pass",
                    Some("warn" | "fail") => "attention",
                    _ => "info",
                },
                text(&found["detail"]),
                evidence,
            )
        })
        .collect()
}

/// A group that could not be checked at all.
pub fn unread(group: &str, message: String) -> Check {
    check(
        group,
        &format!("{group}_unread"),
        "Could not be checked",
        "unknown",
        message,
        Vec::new(),
    )
}
