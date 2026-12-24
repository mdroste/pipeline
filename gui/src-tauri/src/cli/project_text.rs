//! What `pipeline-cli project` prints for a person or an assistant to read,
//! in the Overview's words for each state and check. Every statement names
//! the file, and the line where there is one, that it was read from.

use super::markdown::exhibit_name;
use super::not_current;
use crate::workbench::project::folder_map::{FolderChecks, FolderReading};
use crate::workbench::project::map::checks::Check;
use crate::workbench::project::map::{Exhibit, ExhibitFile, ProjectMap};

/// A state, as "What Pipeline reads from the folder" names it.
fn state_label(state: &str) -> String {
    match state {
        "current" => "Current",
        "behind_script" => "Behind its script",
        "behind_data" => "Behind its data",
        "not_in_code" => "Not in code",
        "missing" => "File missing",
        "in_paper" => "Typed in the paper",
        "unknown" => "Not compared",
        // A state this build has no words for is shown as the map names it.
        other => return other.replace('_', " "),
    }
    .to_owned()
}

fn match_label(matched: &str) -> &str {
    match matched {
        "path" => "Path matches",
        "file_name" => "Matched by file name",
        "pattern" => "Matched by a pattern in a loop",
        other => other,
    }
}

fn status_label(status: &str) -> &'static str {
    match status {
        "pass" => "Holds",
        "attention" => "Needs a look",
        "info" => "For information",
        _ => "Could not be checked",
    }
}

fn group_label(group: &str) -> &str {
    match group {
        "manuscript" => "Manuscript",
        "results" => "Results",
        "replication" => "Replication package",
        other => other,
    }
}

/// `9,412`.
fn grouped(number: usize) -> String {
    let digits = number.to_string();
    let mut text = String::with_capacity(digits.len() + digits.len() / 3);
    for (index, digit) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index).is_multiple_of(3) {
            text.push(',');
        }
        text.push(digit);
    }
    text
}

fn count(number: usize, one: &str, many: &str) -> String {
    format!(
        "{} {}",
        grouped(number),
        if number == 1 { one } else { many }
    )
}

/// A time on this computer's clock, to the minute.
fn stamp(ms: u64) -> String {
    i64::try_from(ms)
        .ok()
        .and_then(chrono::DateTime::from_timestamp_millis)
        .map_or_else(
            || "at an unknown time".to_owned(),
            |time| {
                time.with_timezone(&chrono::Local)
                    .format("%Y-%m-%d %H:%M")
                    .to_string()
            },
        )
}

/// `8 in the paper · 1 missing · 2 behind · 1 not found in code`
fn exhibit_summary(map: &ProjectMap) -> String {
    let with = |states: &[&str]| {
        map.exhibits
            .iter()
            .filter(|exhibit| states.contains(&exhibit.state.state.as_str()))
            .count()
    };
    let mut parts = vec![format!("{} in the paper", grouped(map.exhibits.len()))];
    for (number, what) in [
        (with(&["missing"]), "missing"),
        (with(&["behind_script", "behind_data"]), "behind"),
        (with(&["not_in_code"]), "not found in code"),
    ] {
        if number > 0 {
            parts.push(format!("{} {what}", grouped(number)));
        }
    }
    parts.join(" · ")
}

/// What was read and what was not: the map's own notes, and this reading's.
fn coverage(map: &ProjectMap) -> Vec<String> {
    let coverage = &map.coverage;
    let mut lines = vec![format!(
        "Pipeline read {} of the paper and {}{}.",
        count(coverage.tex_files, "file", "files"),
        count(coverage.code_files, "script", "scripts"),
        if coverage.complete {
            ""
        } else {
            ", and stopped at a limit"
        }
    )];
    lines.extend(coverage.notes.iter().cloned());
    if !coverage.skipped.is_empty() {
        let shown: Vec<String> = coverage
            .skipped
            .iter()
            .take(8)
            .map(|skipped| format!("{} ({})", skipped.path, skipped.reason))
            .collect();
        let more = coverage.skipped.len() - shown.len();
        lines.push(format!(
            "Not read: {}{}.",
            shown.join("; "),
            if more > 0 {
                format!("; and {} more", grouped(more))
            } else {
                String::new()
            }
        ));
    }
    lines
}

const NOTHING_RUN: &str = "Read from the files as they are now; nothing was run.";

/// What to say of a folder with no paper in it.
fn no_paper(map: &ProjectMap) -> &'static str {
    if map.state == "empty" {
        "This folder has no files to read."
    } else {
        "No paper was found in this folder, so there are no tables or figures to list."
    }
}

/// The lines every listing of an exhibit starts with.
fn heading(exhibit: &Exhibit) -> Vec<String> {
    let mut lines = vec![format!(
        "{} · {}",
        exhibit_name(exhibit),
        state_label(&exhibit.state.state)
    )];
    if let Some(caption) = exhibit.caption.as_deref().filter(|text| !text.is_empty()) {
        lines.push(format!("  Caption: {}", one_line(caption)));
    }
    lines.push(format!("  In the paper: {}:{}", exhibit.path, exhibit.line));
    lines
}

fn one_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Who writes one file of an exhibit, in a few words.
fn written_by(file: &ExhibitFile, map: &ProjectMap) -> String {
    if !file.exists {
        return "not in the folder".to_owned();
    }
    if file.producers.is_empty() {
        return if map.coverage.code_unread {
            "named by no script Pipeline read"
        } else {
            "named by no script in the folder"
        }
        .to_owned();
    }
    let writers: Vec<String> = file
        .producers
        .iter()
        .map(|producer| {
            format!(
                "{}:{} ({})",
                producer.script,
                producer.line,
                match_label(&producer.matched)
            )
        })
        .collect();
    format!("written by {}", writers.join(" and "))
}

/// One sentence on why the exhibit has the state it has.
fn why(exhibit: &Exhibit, map: &ProjectMap) -> Option<String> {
    let state = &exhibit.state;
    Some(match state.state.as_str() {
        "behind_script" | "behind_data" => {
            let cause = state.because.as_deref().unwrap_or("Its code");
            let changed = state.because_ms.map_or_else(
                || "changed".to_owned(),
                |ms| format!("changed {}", stamp(ms)),
            );
            let written = state.written_ms.map_or_else(
                || "after the file was written".to_owned(),
                |ms| format!("after the file was written {}", stamp(ms)),
            );
            let basis = state.basis.as_ref().map_or("", |_| " (file times)");
            format!("{cause} {changed}, {written}{basis}")
        }
        "not_in_code" => "No script in the folder names this file".to_owned(),
        "missing" => "The paper shows a file that is not in the folder".to_owned(),
        "unknown" => match (state.because.as_deref(), state.because_ms) {
            (Some(cause), Some(ms)) => format!(
                "{cause} was committed {}, after this file. Commit dates can't show whether it was run again",
                stamp(ms)
            ),
            _ if map.coverage.code_unread
                && exhibit.files.iter().all(|file| file.producers.is_empty()) =>
            {
                "Not all of the folder's code was read, and no script that was read names this file"
                    .to_owned()
            }
            _ => "Its file and its script could not be compared".to_owned(),
        },
        _ => return None,
    })
}

/// `project status`: where the paper stands, and what is not current.
pub(super) fn status(folder: &str, reading: &FolderReading) -> String {
    let map = &reading.view.map;
    let mut lines = vec![format!("Folder: {folder}")];
    let Some(paper) = &map.paper else {
        lines.push(no_paper(map).to_owned());
        if map.state != "empty" {
            lines.push(String::new());
            lines.extend(coverage(map));
        }
        return lines.join("\n");
    };
    lines.push(format!("Paper: {}", paper.root));
    if let Some(title) = paper.title.as_deref().filter(|title| !title.is_empty()) {
        lines.push(format!("Title: {}", one_line(title)));
    }
    match &reading.view.built {
        Some(built) => {
            let when = built
                .built_ms
                .map_or_else(|| "at an unknown time".to_owned(), stamp);
            let behind = match (&built.behind, built.behind_ms) {
                (Some(path), Some(ms)) => format!(", before {path} changed {}", stamp(ms)),
                (Some(path), None) => format!(", before {path} changed"),
                (None, _) => String::new(),
            };
            match paper.format.as_str() {
                // A Word paper is its own output: when it was saved, and by whom.
                "word" => {
                    let by = built
                        .by
                        .as_deref()
                        .filter(|by| !by.is_empty())
                        .map(|by| format!(" by {}", one_line(by)))
                        .unwrap_or_default();
                    lines.push(format!("Last saved: {when}{by}"));
                }
                "quarto" | "rmarkdown" => {
                    lines.push(format!("Last rendered: {when} ({}){behind}", built.pdf));
                }
                _ => lines.push(format!("Last built: {when} ({}){behind}", built.pdf)),
            }
            if let Some(pages) = built.pages {
                lines.push(format!("Pages: {}", grouped(pages as usize)));
            }
        }
        None => match paper.format.as_str() {
            "quarto" | "rmarkdown" => lines.push("Last rendered: not rendered yet".to_owned()),
            "word" => {}
            _ => lines.push("Last built: not built yet".to_owned()),
        },
    }
    lines.push(format!("Words: {}", grouped(paper.words)));
    // The Overview's other counts, which the checks list one by one.
    let (references, numbers) = super::other_counts(map);
    let mut others = Vec::new();
    if references > 0 {
        others.push(count(
            references,
            "undefined reference",
            "undefined references",
        ));
    }
    if numbers > 0 {
        others.push(count(numbers, "number to check", "numbers to check"));
    }
    if !others.is_empty() {
        lines.push(format!(
            "Also needs a look: {}. `pipeline-cli project checks` lists each.",
            others.join(" · ")
        ));
    }
    lines.push(String::new());
    lines.push(format!("Tables and figures: {}", exhibit_summary(map)));
    let open: Vec<&Exhibit> = map
        .exhibits
        .iter()
        .filter(|exhibit| not_current(exhibit))
        .collect();
    if open.is_empty() && !map.exhibits.is_empty() {
        lines.push("Every table and figure with a file is current.".to_owned());
    }
    for exhibit in open {
        lines.push(String::new());
        lines.extend(heading(exhibit));
        for file in &exhibit.files {
            lines.push(format!("  File: {}, {}", file.path, written_by(file, map)));
        }
        if let Some(why) = why(exhibit, map) {
            lines.push(format!("  Why: {why}"));
        }
    }
    lines.push(String::new());
    lines.push(NOTHING_RUN.to_owned());
    lines.extend(coverage(map));
    lines.join("\n")
}

/// `project checks`: each check, what it found, and where.
pub(super) fn checks(folder: &str, reading: &FolderReading, found: &FolderChecks) -> String {
    let mut lines = vec![format!("Folder: {folder}"), found.meaning.clone()];
    if found.checks.is_empty() {
        lines.push(String::new());
        lines.push(
            "No paper and no code were found in this folder, so there is nothing to check."
                .to_owned(),
        );
        return lines.join("\n");
    }
    // The app's groups in its order, then any group this build does not know.
    let mut groups = vec!["manuscript", "results", "replication"];
    for check in &found.checks {
        if !groups.contains(&check.group.as_str()) {
            groups.push(check.group.as_str());
        }
    }
    let needs = |check: &Check| check.status == "attention";
    for group in groups {
        let in_group: Vec<&Check> = found
            .checks
            .iter()
            .filter(|check| check.group == group)
            .collect();
        if in_group.is_empty() {
            continue;
        }
        lines.push(String::new());
        lines.push(format!(
            "{} · {}",
            group_label(group),
            match in_group.iter().filter(|check| needs(check)).count() {
                0 => "nothing needs a look".to_owned(),
                1 => "1 needs a look".to_owned(),
                several => format!("{several} need a look"),
            }
        ));
        // What needs a look comes first, then the rest in their own order.
        let ordered = in_group
            .iter()
            .filter(|check| needs(check))
            .chain(in_group.iter().filter(|check| !needs(check)));
        for check in ordered {
            lines.push(format!(
                "  {} · {}",
                status_label(&check.status),
                check.title
            ));
            lines.push(format!("    {}", one_line(&check.detail)));
            for evidence in &check.evidence {
                let place = match (&evidence.path, evidence.line) {
                    (Some(path), Some(line)) => format!("{path}:{line}"),
                    (Some(path), None) => path.clone(),
                    (None, _) => String::new(),
                };
                let text = one_line(&evidence.text);
                let gap = if place.is_empty() || text.is_empty() {
                    ""
                } else {
                    "  "
                };
                lines.push(format!("      {place}{gap}{text}"));
            }
            if check.more > 0 {
                lines.push(format!("      and {} more.", grouped(check.more)));
            }
        }
    }
    lines.push(String::new());
    lines.push(
        match found.checks.iter().filter(|check| needs(check)).count() {
            0 => "Nothing needs a look.".to_owned(),
            1 => "1 check needs a look.".to_owned(),
            several => format!("{several} checks need a look."),
        },
    );
    lines.extend(coverage(&reading.view.map));
    lines.join("\n")
}

/// `project map`: each table and figure, the script line that writes it, how
/// that was matched, and the data that script reads.
pub(super) fn map(folder: &str, reading: &FolderReading) -> String {
    let map = &reading.view.map;
    let mut lines = vec![format!("Folder: {folder}")];
    let Some(paper) = &map.paper else {
        lines.push(no_paper(map).to_owned());
        if map.state != "empty" {
            lines.push(String::new());
            lines.extend(coverage(map));
        }
        return lines.join("\n");
    };
    lines.push(format!("Paper: {}", paper.root));
    if let Some(main) = &map.roles.main_script {
        lines.push(format!("Main script: {main}"));
    }
    if map.exhibits.is_empty() {
        lines.push(String::new());
        lines.push("The paper shows no tables or figures.".to_owned());
    }
    for exhibit in &map.exhibits {
        lines.push(String::new());
        lines.extend(heading(exhibit));
        for file in &exhibit.files {
            lines.push(format!("  File: {}", file.path));
            if !file.exists || file.producers.is_empty() {
                lines.push(format!("    {}", sentence(&written_by(file, map))));
            }
            for producer in &file.producers {
                lines.push(format!(
                    "    Written by: {}:{} ({})",
                    producer.script,
                    producer.line,
                    match_label(&producer.matched)
                ));
                if !producer.statement.trim().is_empty() {
                    lines.push(format!("      {}", one_line(&producer.statement)));
                }
                // What the script reads, but for files it writes itself.
                let script = map
                    .scripts
                    .iter()
                    .find(|script| script.path == producer.script);
                let mut reads = Vec::new();
                for link in script.into_iter().flat_map(|script| &script.reads) {
                    let written = script.is_some_and(|script| {
                        script.writes.iter().any(|own| own.path == link.path)
                    });
                    if link.path != file.path && !written {
                        reads.push(format!("{} (line {})", link.path, link.line));
                    }
                }
                if !reads.is_empty() {
                    let more = reads.len().saturating_sub(12);
                    lines.push(format!(
                        "    That script reads: {}{}",
                        reads[..reads.len() - more].join(", "),
                        if more > 0 {
                            format!(", and {} more", grouped(more))
                        } else {
                            String::new()
                        }
                    ));
                }
            }
        }
    }
    lines.push(String::new());
    lines.push(NOTHING_RUN.to_owned());
    lines.extend(coverage(map));
    lines.join("\n")
}

/// `text` with its first letter in upper case.
fn sentence(text: &str) -> String {
    let mut letters = text.chars();
    letters.next().map_or_else(String::new, |first| {
        first.to_uppercase().chain(letters).collect()
    })
}
