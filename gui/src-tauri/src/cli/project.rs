//! `pipeline-cli project`: what the app's project Overview knows about a
//! folder, for a terminal or a CI job.
//!
//! The folder is read as it is now by `workbench::project::folder_map`.
//! Nothing is run, no model is called, and nothing is written to the folder
//! or to the store. `checks` exits with `NEEDS_A_LOOK` when a check needs a
//! look, so a CI job can fail on it.

use super::args::{ProjectAction, ProjectArgs, ProjectOutput};
use super::io::emit_stdout;
use crate::external_path::display_path;
use crate::workbench::project::folder_map::{self, FolderReading};
use crate::workbench::project::map::checks::Check;
use crate::workbench::project::map::{
    Built, Coverage, Exhibit, Numbering, Paper, ProjectMap, ProjectMapView,
};
use serde::Serialize;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

#[path = "project_markdown.rs"]
mod markdown;
#[path = "project_text.rs"]
mod text;

/// The exit status when `project checks` read the folder and a check needs a
/// look.
pub(super) const NEEDS_A_LOOK: i32 = 3;

/// What one command printed, and its exit status.
pub(super) struct Outcome {
    pub(super) code: i32,
    pub(super) stdout: String,
    pub(super) stderr: String,
}

fn refused(code: i32, message: impl std::fmt::Display) -> Outcome {
    Outcome {
        code,
        stdout: String::new(),
        stderr: format!("Error: {message}"),
    }
}

pub(super) fn cmd_project(args: ProjectArgs) -> i32 {
    let outcome = run(&args, folder_map::default_store().as_deref());
    if !outcome.stderr.is_empty() {
        eprintln!("{}", outcome.stderr);
    }
    if !outcome.stdout.is_empty() {
        emit_stdout(&outcome.stdout);
    }
    outcome.code
}

/// Whether an exhibit belongs in the list of what is not current. A table
/// typed in the paper has no file to be behind.
fn not_current(exhibit: &Exhibit) -> bool {
    !matches!(exhibit.state.state.as_str(), "current" | "in_paper")
}

/// The Overview's counts that are not about one table or figure: references
/// to labels that do not exist, and numbers in the text whose cell changed.
fn other_counts(map: &ProjectMap) -> (usize, usize) {
    let changed = map
        .numbers
        .iter()
        .filter(|note| note.status == "changed")
        .count();
    (map.references.len(), changed)
}

/// The folder to read: the one named, else the current one. Resolved the way
/// the app resolves a folder it attaches, so both see the same folder.
fn folder(given: Option<&str>) -> Result<PathBuf, String> {
    let named = given.unwrap_or(".");
    match Path::new(named).canonicalize() {
        Ok(folder) if folder.is_dir() => Ok(folder),
        _ => Err(format!("project: {named} is not a folder")),
    }
}

/// `--root` as a path inside the folder. It may be given from the folder or
/// from the current directory.
fn main_paper(folder: &Path, given: &str) -> Result<String, String> {
    [folder.join(given), PathBuf::from(given)]
        .into_iter()
        .filter_map(|path| path.canonicalize().ok())
        .filter(|path| path.is_file())
        .find_map(|path| {
            let inside = path.strip_prefix(folder).ok()?;
            let parts: Vec<_> = inside
                .components()
                .map(|part| part.as_os_str().to_string_lossy())
                .collect();
            Some(parts.join("/"))
        })
        .ok_or_else(|| {
            format!(
                "project: --root {given} is not a file in {}",
                display_path(folder)
            )
        })
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct StatusJson<'a> {
    folder: &'a str,
    /// `ready`, `no_paper` or `empty`.
    state: &'a str,
    paper: Option<&'a Paper>,
    built: Option<&'a Built>,
    exhibits: usize,
    /// How many tables and figures have each state.
    states: BTreeMap<&'a str, usize>,
    not_current: Vec<&'a Exhibit>,
    /// References to labels that do not exist.
    undefined_references: usize,
    /// Numbers in the text whose table cell changed.
    numbers_to_check: usize,
    numbering: &'a Numbering,
    coverage: &'a Coverage,
    earlier_readings: bool,
    read_at: &'a str,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ChecksJson<'a> {
    folder: &'a str,
    /// How many checks need a look.
    attention: usize,
    checks: &'a [Check],
    meaning: &'a str,
    coverage: &'a Coverage,
    earlier_readings: bool,
    checked_at: &'a str,
}

/// The map as the app's own views receive it, with where it was read.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct MapJson<'a> {
    folder: &'a str,
    earlier_readings: bool,
    #[serde(flatten)]
    view: &'a ProjectMapView,
}

fn json(value: &impl Serialize) -> Result<String, String> {
    serde_json::to_string_pretty(value).map_err(|error| format!("failed to encode: {error}"))
}

fn status(folder: &str, reading: &FolderReading, output: ProjectOutput) -> Result<String, String> {
    if output != ProjectOutput::Json {
        return Ok(text::status(folder, reading));
    }
    let map = &reading.view.map;
    let mut states = BTreeMap::new();
    for exhibit in &map.exhibits {
        *states.entry(exhibit.state.state.as_str()).or_default() += 1;
    }
    let (undefined_references, numbers_to_check) = other_counts(map);
    json(&StatusJson {
        folder,
        state: &map.state,
        paper: map.paper.as_ref(),
        built: reading.view.built.as_ref(),
        exhibits: map.exhibits.len(),
        states,
        not_current: map
            .exhibits
            .iter()
            .filter(|exhibit| not_current(exhibit))
            .collect(),
        undefined_references,
        numbers_to_check,
        numbering: &map.numbering,
        coverage: &map.coverage,
        earlier_readings: reading.remembered,
        read_at: &reading.view.read_at,
    })
}

/// Read the folder and answer one command. `store` is the store's folder on
/// this computer, when there is one.
pub(super) fn run(args: &ProjectArgs, store: Option<&Path>) -> Outcome {
    let folder = match folder(args.folder.as_deref()) {
        Ok(folder) => folder,
        Err(message) => return refused(2, message),
    };
    let main = match args
        .root
        .as_deref()
        .map(|given| main_paper(&folder, given))
        .transpose()
    {
        Ok(main) => main,
        Err(message) => return refused(2, message),
    };
    let reading = match folder_map::read(&folder, main.as_deref(), store) {
        Ok(reading) => reading,
        Err(error) => return refused(if error.invalid { 2 } else { 1 }, error.message),
    };
    let shown = display_path(&folder);
    let mut code = 0;
    let printed = match (args.action, args.output) {
        (ProjectAction::Status, output) => status(&shown, &reading, output),
        (ProjectAction::Checks, output) => {
            let found = folder_map::checks(&folder, &reading);
            let attention = found
                .checks
                .iter()
                .filter(|check| check.status == "attention")
                .count();
            if attention > 0 && !args.no_fail {
                code = NEEDS_A_LOOK;
            }
            if output == ProjectOutput::Json {
                json(&ChecksJson {
                    folder: &shown,
                    attention,
                    checks: &found.checks,
                    meaning: &found.meaning,
                    coverage: &reading.view.map.coverage,
                    earlier_readings: reading.remembered,
                    checked_at: &found.checked_at,
                })
            } else {
                Ok(text::checks(&shown, &reading, &found))
            }
        }
        (ProjectAction::Map, ProjectOutput::Json) => json(&MapJson {
            folder: &shown,
            earlier_readings: reading.remembered,
            view: &reading.view,
        }),
        (ProjectAction::Map, ProjectOutput::Markdown) => Ok(markdown::readme_table(&reading.view)),
        (ProjectAction::Map, ProjectOutput::Agents) => Ok(markdown::marked_block(&reading.view)),
        (ProjectAction::Map, ProjectOutput::Text) => Ok(text::map(&shown, &reading)),
    };
    match printed {
        Ok(stdout) => Outcome {
            code,
            stdout,
            stderr: String::new(),
        },
        Err(message) => refused(1, message),
    }
}

#[cfg(test)]
#[path = "project_tests.rs"]
mod tests;
