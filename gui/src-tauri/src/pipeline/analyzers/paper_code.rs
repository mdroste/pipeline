//! Paper and Code Check: the host steps around the model's comparisons of
//! each table and figure with the code that writes it.
//!
//! - `run_map` reads the paper and the code folder with the project map and
//!   records, for each table and figure, what the paper says about it and
//!   the script that writes the file it shows.
//! - `run_plan` adds the links a model proposed for what the check could not
//!   tie. A link the check made always wins, and a model's link is labelled.
//! - `run_report` writes the coverage table and the findings.
//!
//! Nothing is run and no model is called here.

mod folder;
mod items;
mod paper;
mod plan;
mod report;
#[cfg(test)]
mod tests;

use super::UpstreamReport;
use crate::workbench::project::map;
use folder::Tree;
use items::{CodeIndex, Item};
use serde_json::{json, Value};
use std::path::Path;

pub const MAP: &str = "paper_code_map";
pub const PLAN: &str = "paper_code_plan";
pub const REPORT: &str = "paper_code_report";
/// The named input that holds the code folder, unless the step names another.
pub const DEFAULT_CODE_INPUT: &str = "code";

const MAX_SKIPPED: usize = 50;
/// Single-file papers whose source the project map may read. A PDF has none.
const SOURCE_FILE_TYPES: &[&str] = &["tex", "qmd", "rmd", "docx"];

/// The named input a step reads the code folder from.
pub fn code_input(options: &Value) -> &str {
    options
        .get("code_input")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|key| !key.is_empty())
        .unwrap_or(DEFAULT_CODE_INPUT)
}

/// The code folder: the named input, or the paper's own folder when the
/// review was started on a folder that holds both.
fn code_root<'a>(paper: &'a Path, code: Option<&'a Path>) -> Result<&'a Path, String> {
    match code {
        Some(code) if code.is_dir() => Ok(code),
        Some(_) => {
            Err("The code input is not a folder. Choose the folder that holds the code.".to_owned())
        }
        None if paper.is_dir() => Ok(paper),
        None => Err(
            "Paper and Code Check needs the code folder. Choose it when you start the review."
                .to_owned(),
        ),
    }
}

fn same_folder(a: &Path, b: &Path) -> bool {
    match (a.canonicalize(), b.canonicalize()) {
        (Ok(a), Ok(b)) => a == b,
        _ => a == b,
    }
}

fn extension(path: &str) -> String {
    path.rsplit('/')
        .next()
        .and_then(|name| name.rsplit_once('.'))
        .map(|(_, extension)| extension.to_ascii_lowercase())
        .unwrap_or_default()
}

/// The map of the tree. Bytes are read too, so a Word paper is read and its
/// pictures are matched to the files that made them.
fn read_map(tree: &Tree, context: &map::Context) -> map::ProjectMap {
    let listed = tree.source_files();
    let read = |path: &str| tree.read(path);
    let raw = |path: &str| tree.raw(path);
    map::read_with_bytes(
        &map::Folder {
            files: &listed,
            read: &read,
        },
        Some(&raw),
        context,
    )
    .0
}

/// Whether the map read a paper with something in it.
fn readable(project: &map::ProjectMap) -> bool {
    project.state == "ready"
        && project.paper.as_ref().is_some_and(|paper| {
            paper.words > 0 || !project.sections.is_empty() || !project.exhibits.is_empty()
        })
}

/// Where the paper's source was read from.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Found {
    /// The paper given is a file inside the code folder, or the code folder.
    InCode,
    /// The paper given is outside the code folder; its files are listed
    /// under a prefix.
    Beside,
    /// The paper given has no source Pipeline reads.
    None,
}

impl Found {
    fn word(self) -> &'static str {
        match self {
            Found::InCode => "in_code_folder",
            Found::Beside => "beside_code_folder",
            Found::None => "none",
        }
    }
}

/// Lists the paper given beside the code folder, or finds the same file
/// inside it, and names its main file for the map.
fn place_paper(paper: &Path, code: &Path, tree: &mut Tree) -> (Found, Option<String>, String) {
    let mut own = Tree::default();
    let root = if paper.is_dir() {
        if same_folder(paper, code) {
            return (Found::InCode, None, String::new());
        }
        own.add(paper, "");
        read_map(&own, &map::Context::default())
            .paper
            .map(|paper| paper.root)
    } else {
        let name = paper
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default();
        if !SOURCE_FILE_TYPES.contains(&extension(&name).as_str()) {
            return (Found::None, None, String::new());
        }
        Some(name)
    };
    let Some(root) = root else {
        return (Found::None, None, String::new());
    };
    if let (Ok(selected), Ok(package)) = (
        if paper.is_dir() {
            paper.join(&root)
        } else {
            paper.to_owned()
        }
        .canonicalize(),
        code.canonicalize(),
    ) {
        if let Ok(inside) = selected.strip_prefix(package) {
            let inside = inside.to_string_lossy().replace('\\', "/");
            if tree.contains(&inside) {
                return (Found::InCode, Some(inside), String::new());
            }
        }
    }
    let mut prefix = "paper-source/".to_owned();
    let mut copy = 2;
    while tree
        .source_files()
        .iter()
        .any(|file| file.path.starts_with(&prefix))
    {
        prefix = format!("paper-source-{copy}/");
        copy += 1;
    }
    if paper.is_dir() {
        tree.add(paper, &prefix);
    } else {
        tree.add_file(paper, &format!("{prefix}{root}"));
    }
    (Found::Beside, Some(format!("{prefix}{root}")), prefix)
}

/// Why the paper given could not be read, in a few words.
fn unreadable_reason(paper: &Path) -> &'static str {
    let name = paper.to_string_lossy().to_ascii_lowercase();
    if name.ends_with(".pdf") {
        "The paper is a PDF, which has no source Pipeline can read."
    } else if name.ends_with(".docx") {
        "Pipeline could not read the tables and figures of the paper's Word file."
    } else {
        "Pipeline could not read the paper's tables and figures from its source."
    }
}

/// The paper and the code folder as the project map reads them, with a
/// record for each table and figure.
pub fn run_map(paper: &Path, code: Option<&Path>) -> Result<Value, String> {
    let code = code_root(paper, code)?;
    let mut tree = Tree::default();
    tree.add(code, "");
    tree.add_left_out(code);
    if tree.is_empty() {
        return Err("The code folder has no files Pipeline can read.".to_owned());
    }

    let (mut found, root, prefix) = place_paper(paper, code, &mut tree);
    let mut project = read_map(
        &tree,
        &map::Context {
            root,
            separate_paper: (found == Found::Beside).then(|| prefix.clone()),
            ..map::Context::default()
        },
    );
    if !readable(&project) && found != Found::None {
        // The paper given could not be read; a paper in the code folder may.
        found = Found::None;
        project = read_map(&tree, &map::Context::default());
    }
    let readable = readable(&project);
    // The tables and figures came from a paper in the code folder, not from
    // the paper given.
    let from_code_folder = readable && found == Found::None;
    let index = items::code_index(&project);
    let records = if readable {
        items::from_map(&project, &tree, &index)
    } else {
        Vec::new()
    };
    let root = project
        .paper
        .as_ref()
        .filter(|_| readable)
        .map(|paper| paper.root.clone());

    let mut notes: Vec<String> = Vec::new();
    if !readable {
        notes.push(format!(
            "{} Pipeline found no paper it could read in the code folder either, so it tied no table or figure to code. The model lists them from the paper's text and proposes the script for each; the coverage table marks every link the model made.",
            unreadable_reason(paper)
        ));
    } else if from_code_folder {
        notes.push(format!(
            "{} Pipeline listed the tables and figures from {} in the code folder, which may be another version of the paper. The model checks this list against the paper given.",
            unreadable_reason(paper),
            root.as_deref().unwrap_or("a paper")
        ));
    } else if found == Found::Beside {
        notes.push(format!(
            "The paper's source is not in the code folder. Its files are listed under {prefix}, so a table or figure is tied to a script only by its file name."
        ));
    }
    if tree.truncated {
        notes.push("The code folder holds more files than Pipeline lists for one review. The rest were not read.".to_owned());
    }
    if !tree.left_out.is_empty() {
        let shown: Vec<&str> = tree.left_out.iter().take(8).map(String::as_str).collect();
        notes.push(format!(
            "{} file{} or folder{} left out of the review's copy of the code folder{}: {}{}.",
            tree.left_out.len(),
            if tree.left_out.len() == 1 { "" } else { "s" },
            if tree.left_out.len() == 1 {
                " was"
            } else {
                "s were"
            },
            match tree.left_out_code {
                0 => String::new(),
                1 => ", including 1 code file".to_owned(),
                count => format!(", including {count} code files"),
            },
            shown.join(", "),
            if tree.left_out.len() > shown.len() {
                ", …"
            } else {
                ""
            },
        ));
    }
    if project.scripts.is_empty() {
        notes
            .push("Pipeline found no script in the code folder in a language it reads.".to_owned());
    }
    notes.extend(project.coverage.notes.iter().cloned());

    let of = |status: &str| records.iter().filter(|item| item.status == status).count();
    let needed = !readable
        || from_code_folder
        || records.is_empty()
        || records.iter().any(|item| item.status != "tied");
    let paper_info = json!({
        "source": if !readable { "none" } else if from_code_folder { "code_folder" } else { "paper" },
        "found": if readable { found.word() } else { "none" },
        "format": root.as_deref().map(extension),
        "root": root,
        "title": project.paper.as_ref().filter(|_| readable).and_then(|paper| paper.title.clone()),
        "files": project.paper.as_ref().filter(|_| readable).map(|paper| paper.files.clone()).unwrap_or_default(),
    });
    let brief = |item: &Item| {
        json!({
            "id": item.id,
            "name": item.name,
            "kind": item.kind,
            "number": item.number,
            "caption": item.caption,
            "appendix": item.appendix,
            "status": item.status,
            "reason": item.reason,
            "files": item.files,
            "paper_path": item.paper.path,
            "paper_line": item.paper.line,
            "script": item.script.as_ref().map(|script| format!("{}:{}", script.path, script.line)),
        })
    };
    Ok(json!({
        "analyzer": MAP,
        "version": 1,
        "meaning": "Read from the files as they are. Nothing was run. A link shows which command names the file a table or figure shows; it does not show that the file is current or that the paper describes it correctly.",
        "orientation_needed": needed,
        "paper": paper_info,
        "coverage": {
            "items": records.len(),
            "tied": of("tied"),
            "not_tied": of("not_tied"),
            "typed": of("typed"),
            "scripts": project.scripts.len(),
            "complete": project.coverage.complete && !tree.truncated,
            "notes": notes,
            "skipped": project.coverage.skipped.iter().take(MAX_SKIPPED).map(|skipped| {
                json!({"path": skipped.path, "reason": skipped.reason})
            }).collect::<Vec<_>>(),
        },
        "orientation": {
            "paper": paper_info,
            "not_tied": records.iter().filter(|item| item.status != "tied").map(brief).collect::<Vec<_>>(),
            "tied": records.iter().filter(|item| item.status == "tied").map(brief).collect::<Vec<_>>(),
        },
        "code_index": index,
        "items": records,
    }))
}

fn note_list(value: &Value) -> Vec<String> {
    value
        .as_array()
        .map(|notes| {
            notes
                .iter()
                .filter_map(|note| note.as_str().map(str::to_owned))
                .collect()
        })
        .unwrap_or_default()
}

fn product<'a>(upstream: &'a [UpstreamReport], analyzer: &str) -> Option<&'a Value> {
    upstream
        .iter()
        .map(|report| &report.value)
        .find(|value| value.get("analyzer").and_then(Value::as_str) == Some(analyzer))
}

/// The list the comparisons run over, and a row for every table and figure.
/// `upstream` holds the map's product and, when it ran, the model's links.
pub fn run_plan(
    paper: &Path,
    code: Option<&Path>,
    upstream: &[UpstreamReport],
    limit: Option<usize>,
) -> Result<Value, String> {
    let mapped = product(upstream, MAP).ok_or(
        "This check reads the paper and code map. Select that step's report in this step's inputs.",
    )?;
    let records: Vec<Item> = serde_json::from_value(mapped["items"].clone())
        .map_err(|error| format!("The paper and code map could not be read: {error}"))?;
    let index: CodeIndex = serde_json::from_value(mapped["code_index"].clone()).unwrap_or_default();
    let orientation = upstream
        .iter()
        .map(|report| &report.value)
        .find(|value| value.get("links").is_some_and(Value::is_array));
    let mut tree = Tree::default();
    if let Ok(code) = code_root(paper, code) {
        tree.add(code, "");
    }
    let limit = limit.unwrap_or(plan::DEFAULT_LIMIT).max(1);
    let planned = plan::plan(records, &index, orientation, &tree, limit);

    let mut notes = note_list(&mapped["coverage"]["notes"]);
    if orientation.is_none() && mapped["orientation_needed"] == json!(true) {
        notes.push(
            "No model proposed scripts for what Pipeline could not tie, so only Pipeline's own links were used."
                .to_owned(),
        );
    }
    notes.extend(planned.notes);
    Ok(json!({
        "analyzer": PLAN,
        "version": 1,
        "limit": limit,
        "paper": mapped["paper"],
        "items": planned.items,
        "rows": planned.rows,
        "notes": notes,
    }))
}

/// The coverage table and the findings, as the report's text. `upstream`
/// holds the plan, each comparison, and the checked findings.
pub fn run_report(upstream: &[UpstreamReport]) -> Result<Value, String> {
    let planned = product(upstream, PLAN).ok_or(
        "This check reads the comparison list. Select that step's report in this step's inputs.",
    )?;
    let rows: Vec<plan::Row> = serde_json::from_value(planned["rows"].clone())
        .map_err(|error| format!("The comparison list could not be read: {error}"))?;
    // A comparison is one run of a step over one item. The item it ran for
    // decides which table or figure it covers, whatever id the model echoed.
    let comparisons: Vec<Value> = upstream
        .iter()
        .filter_map(|report| {
            let echoed = report.value.get("item_id").and_then(Value::as_str);
            let id = report.item.as_deref().or(echoed)?;
            let mut value = report.value.clone();
            value
                .as_object_mut()?
                .insert("item_id".to_owned(), json!(id));
            Some(value)
        })
        .collect();
    // The checked findings carry a ledger; prefer them to the combined list.
    let findings = upstream
        .iter()
        .filter(|report| report.item.is_none() && report.value.get("item_id").is_none())
        .map(|report| &report.value)
        .filter(|value| value.get("findings").is_some_and(Value::is_array))
        .max_by_key(|value| value.get("validation_dispositions").is_some())
        .and_then(|value| value["findings"].as_array());
    let covered = report::covered(&rows, &comparisons);
    let markdown = report::markdown(
        &rows,
        &covered,
        &comparisons,
        findings.map(Vec::as_slice),
        &note_list(&planned["notes"]),
    );
    Ok(json!({
        "analyzer": REPORT,
        "version": 1,
        "coverage": covered,
        "findings": findings.map_or(0, Vec::len),
        super::REPORT_MARKDOWN_KEY: markdown,
    }))
}
