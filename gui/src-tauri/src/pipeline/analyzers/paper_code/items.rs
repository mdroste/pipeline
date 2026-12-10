//! One record for each table and figure of the paper: what the paper says
//! about it, the file it shows, and the script that writes that file.

use super::folder::{numbered, Tree};
use super::paper::{self, Quote};
use crate::workbench::project::map::{Exhibit, ProjectMap, Script};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

/// Lines of the writing script shown before and after the line that writes.
const EXCERPT_BEFORE: usize = 60;
const EXCERPT_AFTER: usize = 15;
const MAX_EXCERPT_BYTES: usize = 8 * 1024;
const MAX_LINEAGE: usize = 12;
const MAX_INDEX_SCRIPTS: usize = 400;
const MAX_INDEX_LINKS: usize = 25;

pub(super) const LINKED_BY_CHECK: &str = "check";
pub(super) const LINKED_BY_MODEL: &str = "model";

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
pub(super) struct Item {
    pub id: String,
    /// `table` or `figure`.
    pub kind: String,
    #[serde(default)]
    pub number: Option<String>,
    /// As the paper names it: "Table 2".
    pub name: String,
    #[serde(default)]
    pub label: Option<String>,
    #[serde(default)]
    pub caption: Option<String>,
    #[serde(default)]
    pub appendix: bool,
    /// Who found it in the paper: the check, or the model.
    pub listed_by: String,
    #[serde(default)]
    pub paper: PaperSide,
    #[serde(default)]
    pub files: Vec<ShownFile>,
    /// `tied`, `not_tied`, or `typed`.
    pub status: String,
    /// Why it is not tied to code. Empty when it is.
    #[serde(default)]
    pub reason: String,
    #[serde(default)]
    pub script: Option<ScriptLink>,
    #[serde(default)]
    pub other_writers: Vec<ScriptLink>,
    /// Scripts that build what the writing script reads, in run order.
    #[serde(default)]
    pub lineage: Vec<LineageStep>,
    #[serde(default)]
    pub excerpt: Option<Excerpt>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
pub(super) struct PaperSide {
    #[serde(default)]
    pub path: Option<String>,
    #[serde(default)]
    pub line: Option<usize>,
    #[serde(default)]
    pub section: Option<String>,
    #[serde(default)]
    pub notes: Vec<Quote>,
    #[serde(default)]
    pub mentions: Vec<Quote>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
pub(super) struct ShownFile {
    pub path: String,
    pub exists: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
pub(super) struct ScriptLink {
    pub path: String,
    pub line: usize,
    /// The command at that line.
    #[serde(default)]
    pub statement: String,
    /// The file it writes.
    #[serde(default)]
    pub output: String,
    /// How the link was matched: `path`, `file_name`, `pattern`, or `model`.
    pub matched: String,
    /// `check` when Pipeline made the link, `model` when the model proposed it.
    pub linked_by: String,
    /// The model's reason for its link. Empty for a link the check made.
    #[serde(default)]
    pub reason: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
pub(super) struct LineageStep {
    pub path: String,
    #[serde(default)]
    pub order: Option<usize>,
    /// What it writes that a later script reads.
    #[serde(default)]
    pub writes: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
pub(super) struct Excerpt {
    pub path: String,
    pub line_start: usize,
    pub line_end: usize,
    pub text: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
pub(super) struct CodeIndex {
    #[serde(default)]
    pub main_script: Option<String>,
    #[serde(default)]
    pub scripts: Vec<ScriptEntry>,
    /// Scripts in the folder, when more than are listed.
    #[serde(default)]
    pub scripts_total: usize,
    #[serde(default)]
    pub code_folders: Vec<String>,
    #[serde(default)]
    pub data_folders: Vec<String>,
    #[serde(default)]
    pub output_folders: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
pub(super) struct ScriptEntry {
    pub path: String,
    #[serde(default)]
    pub language: String,
    /// Its place in the main script's run order, when the main script runs it.
    #[serde(default)]
    pub order: Option<usize>,
    #[serde(default)]
    pub reads: Vec<String>,
    #[serde(default)]
    pub writes: Vec<String>,
    #[serde(default)]
    pub calls: Vec<String>,
}

pub(super) fn display_name(kind: &str, number: Option<&str>) -> String {
    let kind = if kind == "figure" { "Figure" } else { "Table" };
    match number.map(str::trim).filter(|number| !number.is_empty()) {
        Some(number) => format!("{kind} {number}"),
        None => format!("{kind} (not numbered)"),
    }
}

/// A short id that stays the same between runs: `table-2`, `figure-a1`.
pub(super) fn item_id(
    kind: &str,
    number: Option<&str>,
    fallback: &str,
    taken: &HashSet<String>,
) -> String {
    let tail: String = number
        .unwrap_or(fallback)
        .trim()
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() {
                c.to_ascii_lowercase()
            } else {
                '-'
            }
        })
        .collect();
    let tail = tail.trim_matches('-');
    let base = format!(
        "{}-{}",
        if kind == "figure" { "figure" } else { "table" },
        if tail.is_empty() { fallback } else { tail }
    );
    let mut id = base.clone();
    let mut copy = 2;
    while taken.contains(&id) {
        id = format!("{base}-{copy}");
        copy += 1;
    }
    id
}

/// The scripts that build what `writer` reads, earliest first.
pub(super) fn lineage(scripts: &[ScriptEntry], writer: &str) -> Vec<LineageStep> {
    let mut steps: Vec<LineageStep> = Vec::new();
    let mut seen: HashSet<&str> = HashSet::from([writer]);
    let mut frontier = vec![writer];
    for _ in 0..6 {
        let mut next = Vec::new();
        for reader in &frontier {
            let Some(reader) = scripts.iter().find(|script| script.path == *reader) else {
                continue;
            };
            for read in &reader.reads {
                for producer in scripts.iter().filter(|script| script.writes.contains(read)) {
                    if let Some(step) = steps.iter_mut().find(|step| step.path == producer.path) {
                        if !step.writes.contains(read) {
                            step.writes.push(read.clone());
                        }
                        continue;
                    }
                    if !seen.insert(producer.path.as_str()) || steps.len() >= MAX_LINEAGE {
                        continue;
                    }
                    steps.push(LineageStep {
                        path: producer.path.clone(),
                        order: producer.order,
                        writes: vec![read.clone()],
                    });
                    next.push(producer.path.as_str());
                }
            }
        }
        if next.is_empty() {
            break;
        }
        frontier = next;
    }
    steps.sort_by(|a, b| {
        (a.order.unwrap_or(usize::MAX), &a.path).cmp(&(b.order.unwrap_or(usize::MAX), &b.path))
    });
    steps
}

/// The script around `line`, with line numbers. Estimation usually sits
/// above the command that writes the file, so more is shown before it.
pub(super) fn excerpt(tree: &Tree, path: &str, line: usize) -> Option<Excerpt> {
    let text = tree.read(path)?;
    let from = line.saturating_sub(EXCERPT_BEFORE).max(1);
    let (text, last) = numbered(&text, from, line.max(1) + EXCERPT_AFTER, MAX_EXCERPT_BYTES);
    (!text.is_empty()).then(|| Excerpt {
        path: path.to_owned(),
        line_start: from,
        line_end: last,
        text,
    })
}

pub(super) fn code_index(map: &ProjectMap) -> CodeIndex {
    let paths = |links: &[crate::workbench::project::map::Link]| -> Vec<String> {
        let mut paths: Vec<String> = Vec::new();
        for link in links {
            if !paths.contains(&link.path) && paths.len() < MAX_INDEX_LINKS {
                paths.push(link.path.clone());
            }
        }
        paths
    };
    let mut scripts: Vec<&Script> = map.scripts.iter().collect();
    scripts.sort_by(|a, b| {
        (a.order.unwrap_or(usize::MAX), &a.path).cmp(&(b.order.unwrap_or(usize::MAX), &b.path))
    });
    let folders = |roles: &[crate::workbench::project::map::FolderRole]| {
        roles.iter().map(|role| role.path.clone()).collect()
    };
    CodeIndex {
        main_script: map.roles.main_script.clone(),
        scripts_total: scripts.len(),
        scripts: scripts
            .into_iter()
            .take(MAX_INDEX_SCRIPTS)
            .map(|script| ScriptEntry {
                path: script.path.clone(),
                language: script.language.clone(),
                order: script.order,
                reads: paths(&script.reads),
                writes: paths(&script.writes),
                calls: script.calls.iter().take(MAX_INDEX_LINKS).cloned().collect(),
            })
            .collect(),
        code_folders: folders(&map.roles.code),
        data_folders: folders(&map.roles.data),
        output_folders: folders(&map.roles.outputs),
    }
}

fn appendix(map: &ProjectMap, exhibit: &Exhibit) -> bool {
    let in_appendix = exhibit.section.as_deref().and_then(|section| {
        map.sections
            .iter()
            .find(|other| other.id == section || other.title == section)
            .map(|section| section.appendix)
    });
    // "Table A1" is an appendix table wherever its section was read from.
    in_appendix.unwrap_or(false)
        || exhibit
            .number
            .as_deref()
            .and_then(|number| number.trim().chars().next())
            .is_some_and(char::is_alphabetic)
}

fn section_title(map: &ProjectMap, exhibit: &Exhibit) -> Option<String> {
    let section = exhibit.section.as_deref()?;
    Some(
        map.sections
            .iter()
            .find(|other| other.id == section || other.title == section)
            .map_or_else(
                || section.to_owned(),
                |found| {
                    format!("{} {}", found.number, found.title)
                        .trim()
                        .to_owned()
                },
            ),
    )
}

/// The record of every exhibit the map read from the paper.
pub(super) fn from_map(map: &ProjectMap, tree: &Tree, index: &CodeIndex) -> Vec<Item> {
    let paper_files: Vec<(String, String)> = map
        .paper
        .iter()
        .flat_map(|paper| paper.files.iter())
        .filter_map(|path| Some((path.clone(), tree.read(path)?)))
        .collect();
    let mut taken = HashSet::new();
    let mut items = Vec::new();
    for exhibit in &map.exhibits {
        let id = item_id(
            &exhibit.kind,
            exhibit.number.as_deref(),
            &exhibit.id,
            &taken,
        );
        taken.insert(id.clone());

        // The float's own lines hold its notes; so may a table it reads in.
        let own = paper_files.iter().find(|(path, _)| *path == exhibit.path);
        let range = own.map(|(_, text)| {
            let lines: Vec<&str> = text.lines().collect();
            paper::float_range(&lines, exhibit.line)
        });
        let mut notes = Vec::new();
        if let (Some((path, text)), Some((from, to))) = (own, range) {
            let lines: Vec<&str> = text.lines().collect();
            notes.extend(paper::notes(path, &lines, from, to));
        }
        for file in exhibit
            .files
            .iter()
            .filter(|file| file.path.ends_with(".tex"))
        {
            if let Some(text) = tree.read(&file.path) {
                let lines: Vec<&str> = text.lines().collect();
                notes.extend(paper::notes(&file.path, &lines, 1, lines.len()));
            }
        }
        let target = paper::Target::new(
            &exhibit.kind,
            exhibit.number.as_deref(),
            exhibit.label.as_deref(),
        );
        let mut mentions = Vec::new();
        for (path, text) in &paper_files {
            let lines: Vec<&str> = text.lines().collect();
            let skip = range.filter(|_| *path == exhibit.path);
            paper::mentions(path, &lines, &target, skip, &mut mentions);
        }

        let mut writers: Vec<ScriptLink> = Vec::new();
        for file in &exhibit.files {
            for producer in &file.producers {
                if writers
                    .iter()
                    .any(|other| other.path == producer.script && other.line == producer.line)
                {
                    continue;
                }
                writers.push(ScriptLink {
                    path: producer.script.clone(),
                    line: producer.line,
                    statement: producer.statement.clone(),
                    output: file.path.clone(),
                    matched: producer.matched.clone(),
                    linked_by: LINKED_BY_CHECK.to_owned(),
                    reason: String::new(),
                });
            }
        }
        let script = (!writers.is_empty()).then(|| writers.remove(0));
        let (status, reason) = match (&script, exhibit.files.as_slice()) {
            (Some(_), _) => ("tied", String::new()),
            (None, []) => (
                "typed",
                if exhibit.kind == "figure" {
                    "The paper draws this figure in its own source; it shows no file.".to_owned()
                } else {
                    "The paper types this table in its own source; it reads in no file.".to_owned()
                },
            ),
            (None, files) => {
                let names = files
                    .iter()
                    .map(|file| file.path.as_str())
                    .collect::<Vec<_>>()
                    .join(", ");
                (
                    "not_tied",
                    if files.iter().any(|file| file.exists) {
                        format!("No script in the code folder names {names}.")
                    } else {
                        format!("{names} is not in the code folder, and no script names it.")
                    },
                )
            }
        };
        items.push(Item {
            name: display_name(&exhibit.kind, exhibit.number.as_deref()),
            id,
            kind: exhibit.kind.clone(),
            number: exhibit.number.clone(),
            label: exhibit.label.clone(),
            caption: exhibit.caption.clone(),
            appendix: appendix(map, exhibit),
            listed_by: LINKED_BY_CHECK.to_owned(),
            paper: PaperSide {
                path: Some(exhibit.path.clone()),
                line: Some(exhibit.line),
                section: section_title(map, exhibit),
                notes,
                mentions,
            },
            files: exhibit
                .files
                .iter()
                .map(|file| ShownFile {
                    path: file.path.clone(),
                    exists: file.exists,
                })
                .collect(),
            status: status.to_owned(),
            reason,
            lineage: script
                .as_ref()
                .map(|script| lineage(&index.scripts, &script.path))
                .unwrap_or_default(),
            excerpt: script
                .as_ref()
                .and_then(|script| excerpt(tree, &script.path, script.line)),
            script,
            other_writers: writers,
        });
    }
    items
}
