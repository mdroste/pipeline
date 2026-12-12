//! `pipeline-cli project` over a small folder: a TeX paper, one script, and a
//! table older than the script that writes it.

use super::super::args::{
    parse_cli, Command, ParseAction, ProjectAction, ProjectArgs, ProjectOutput,
};
use super::super::help::PROJECT_HELP;
use super::{markdown, run, Outcome, NEEDS_A_LOOK};
use crate::workbench::project::map::{ProjectMap, ProjectMapView};
use serde_json::Value;
use std::fs;
use std::path::Path;
use std::time::{Duration, SystemTime};

fn parse(args: &[&str]) -> Result<ParseAction, String> {
    let mut all = vec!["project".to_string()];
    all.extend(args.iter().map(|arg| arg.to_string()));
    parse_cli(&all)
}

fn parsed(args: &[&str]) -> ProjectArgs {
    match parse(args) {
        Ok(ParseAction::Execute(Command::Project(parsed))) => parsed,
        other => panic!("expected a project command for {args:?}, got {other:?}"),
    }
}

#[test]
fn project_commands_parse_a_folder_a_main_paper_and_an_output() {
    assert_eq!(
        parsed(&["status"]),
        ProjectArgs {
            action: ProjectAction::Status,
            folder: None,
            root: None,
            output: ProjectOutput::Text,
            no_fail: false,
        }
    );
    assert_eq!(
        parsed(&[
            "checks",
            "papers/returns",
            "--root=paper/main.tex",
            "--json",
            "--no-fail"
        ]),
        ProjectArgs {
            action: ProjectAction::Checks,
            folder: Some("papers/returns".into()),
            root: Some("paper/main.tex".into()),
            output: ProjectOutput::Json,
            no_fail: true,
        }
    );
    let map = |args: &[&str]| parsed(&[&["map"], args].concat());
    assert_eq!(map(&[]).output, ProjectOutput::Text);
    assert_eq!(map(&["--format", "text"]).output, ProjectOutput::Text);
    assert_eq!(
        map(&["--format", "markdown"]).output,
        ProjectOutput::Markdown
    );
    assert_eq!(map(&["--agents", "."]).output, ProjectOutput::Agents);
    assert_eq!(
        map(&["--root", "main.tex", "paper"]).folder.as_deref(),
        Some("paper")
    );
}

#[test]
fn project_parser_refuses_what_a_command_does_not_take() {
    for args in [
        vec![],
        vec!["build"],
        vec!["--json"],
        vec!["status", "--no-fail"],
        vec!["status", "--format", "markdown"],
        vec!["checks", "--agents"],
        vec!["map", "--no-fail"],
        vec!["map", "--format", "html"],
        vec!["map", "--format"],
        vec!["map", "--json", "--agents"],
        vec!["map", "--format", "markdown", "--agents"],
        vec!["checks", "--json", "--json"],
        vec!["status", "one", "two"],
        vec!["status", "--root"],
        vec!["status", "--root", "a.tex", "--root", "b.tex"],
        vec!["status", "--wat"],
    ] {
        assert!(parse(&args).is_err(), "{args:?}");
    }
    assert_eq!(
        parse(&["map", "--json", "--agents"]).unwrap_err(),
        "project map: --json, --format, and --agents cannot be combined or repeated"
    );
}

#[test]
fn project_help_is_shown_before_anything_is_read() {
    for args in [
        vec!["project", "--help"],
        vec!["project", "checks", "missing-folder", "-h"],
        vec!["help", "project"],
    ] {
        let args: Vec<String> = args.iter().map(|arg| arg.to_string()).collect();
        assert!(
            matches!(parse_cli(&args), Ok(ParseAction::Help(help)) if help == PROJECT_HELP),
            "{args:?}"
        );
    }
}

fn write(root: &Path, path: &str, text: &str) {
    let file = root.join(path);
    fs::create_dir_all(file.parent().unwrap()).unwrap();
    fs::write(file, text).unwrap();
}

/// Date a file `minutes` before now.
fn age(root: &Path, path: &str, minutes: u64) {
    fs::OpenOptions::new()
        .write(true)
        .open(root.join(path))
        .unwrap()
        .set_modified(SystemTime::now() - Duration::from_secs(minutes * 60))
        .unwrap();
}

const PAPER: &str = r"\documentclass{article}
\title{Returns to schooling, revisited}
\begin{document}
\maketitle
\section{Results}
The effect is 0.250, as Table~\ref{tab:main} shows. Table~\ref{tab:mian} has more.
\begin{table}\caption{Main result}\label{tab:main}
\input{../output/t1}
\end{table}
\end{document}
";

const TABLE: &str = "\\begin{tabular}{lc}\n & (1) \\\\\nEffect & 0.250 \\\\\n\\end{tabular}\n";

const SCRIPT: &str =
    "use \"data/panel.dta\", clear\nregress wage schooling\nesttab using \"output/t1.tex\", replace\n";

/// The paper, the script, the data it reads, and its table, which the script
/// was saved after.
fn stale_project() -> tempfile::TempDir {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    write(root, "paper/main.tex", PAPER);
    write(root, "code/make.do", SCRIPT);
    write(root, "data/panel.dta", "wage schooling\n");
    write(root, "output/t1.tex", TABLE);
    age(root, "data/panel.dta", 600);
    age(root, "output/t1.tex", 90);
    age(root, "code/make.do", 30);
    temp
}

fn project(root: &Path, action: ProjectAction, output: ProjectOutput) -> Outcome {
    run(
        &ProjectArgs {
            action,
            folder: Some(root.to_string_lossy().into_owned()),
            root: None,
            output,
            no_fail: false,
        },
        None,
    )
}

fn has(outcome: &Outcome, lines: &[&str]) {
    for line in lines {
        assert!(
            outcome.stdout.lines().any(|printed| printed == *line),
            "missing {line:?} in:\n{}",
            outcome.stdout
        );
    }
}

fn json(outcome: &Outcome) -> Value {
    serde_json::from_str(&outcome.stdout).unwrap()
}

#[test]
fn status_names_the_paper_and_what_is_not_current() {
    let temp = stale_project();
    let text = project(temp.path(), ProjectAction::Status, ProjectOutput::Text);
    assert_eq!((text.code, text.stderr.as_str()), (0, ""));
    has(
        &text,
        &[
            "Paper: paper/main.tex",
            "Title: Returns to schooling, revisited",
            "Last built: not built yet",
            "Also needs a look: 1 undefined reference. `pipeline-cli project checks` lists each.",
            "Tables and figures: 1 in the paper · 1 behind",
            "Table 1 · Behind its script",
            "  Caption: Main result",
            "  In the paper: paper/main.tex:7",
            "  File: output/t1.tex, written by code/make.do:3 (Path matches)",
            "Read from the files as they are now; nothing was run.",
            "Pipeline read 1 file of the paper and 1 script.",
        ],
    );
    assert!(text.stdout.lines().any(|line| {
        line.starts_with("  Why: code/make.do changed ")
            && line.contains(", after the file was written ")
            && line.ends_with(" (file times)")
    }));
    assert!(text
        .stdout
        .lines()
        .any(|line| line.starts_with("Numbers in the text were not checked.")));

    let status = json(&project(
        temp.path(),
        ProjectAction::Status,
        ProjectOutput::Json,
    ));
    assert_eq!(status["state"], "ready");
    assert_eq!(status["paper"]["root"], "paper/main.tex");
    assert_eq!(status["built"], Value::Null);
    assert_eq!(status["exhibits"], 1);
    assert_eq!(status["states"]["behind_script"], 1);
    assert_eq!(
        (&status["undefinedReferences"], &status["numbersToCheck"]),
        (&Value::from(1), &Value::from(0))
    );
    let behind = &status["notCurrent"][0];
    assert_eq!(behind["state"]["because"], "code/make.do");
    assert_eq!(behind["files"][0]["producers"][0]["script"], "code/make.do");
    assert_eq!(behind["files"][0]["producers"][0]["line"], 3);
    assert_eq!(
        (behind["path"].as_str(), behind["line"].as_u64()),
        (Some("paper/main.tex"), Some(7))
    );
    assert_eq!(status["earlierReadings"], false);
    assert_eq!(status["coverage"]["codeFiles"], 1);
}

#[test]
fn checks_exit_with_their_own_status_when_one_needs_a_look() {
    let temp = stale_project();
    let found = json(&project(
        temp.path(),
        ProjectAction::Checks,
        ProjectOutput::Json,
    ));
    let status = |id: &str| {
        found["checks"]
            .as_array()
            .unwrap()
            .iter()
            .find(|check| check["id"] == id)
            .map(|check| check["status"].as_str().unwrap().to_owned())
    };
    assert_eq!(status("references").as_deref(), Some("attention"));
    assert_eq!(status("behind").as_deref(), Some("attention"));
    assert_eq!(status("exhibit_files").as_deref(), Some("pass"));
    assert_eq!(status("numbers"), None);
    let attention = found["attention"].as_u64().unwrap();
    assert!(attention >= 2);
    let reference = &found["checks"][0]["evidence"][0];
    assert_eq!(
        (reference["path"].as_str(), reference["line"].as_u64()),
        (Some("paper/main.tex"), Some(6))
    );

    let text = project(temp.path(), ProjectAction::Checks, ProjectOutput::Text);
    assert_eq!(text.code, NEEDS_A_LOOK);
    assert!(
        text.stdout.lines().all(|line| line == line.trim_end()),
        "{}",
        text.stdout
    );
    has(
        &text,
        &[
            "Read from the files as they are now; nothing was run. A check that passes does not show that a result is right.",
            "Manuscript · 1 needs a look",
            "  Needs a look · References point at labels",
            "    1 reference points to a label that does not exist. LaTeX prints ?? for each.",
            "      paper/main.tex:6  tab:mian has no label. Closest: tab:main",
            "  Holds · Table and figure files are in the folder",
            "  Needs a look · Tables and figures are as new as their code and data",
            "      code/make.do  Table 1 was written before code/make.do last changed",
            &format!("{attention} checks need a look."),
        ],
    );
    // What needs a look is listed before what holds.
    let at = |line: &str| text.stdout.lines().position(|printed| printed == line);
    assert!(
        at("  Needs a look · References point at labels")
            < at("  Holds · Table and figure files are in the folder")
    );

    let allowed = run(
        &ProjectArgs {
            action: ProjectAction::Checks,
            folder: Some(temp.path().to_string_lossy().into_owned()),
            root: None,
            output: ProjectOutput::Text,
            no_fail: true,
        },
        None,
    );
    assert_eq!(allowed.code, 0);
    assert_eq!(allowed.stdout, text.stdout);

    // Evidence with a file and no text, such as the main script, ends at the
    // file.
    write(temp.path(), "code/master.do", "do \"code/make.do\"\n");
    let text = project(temp.path(), ProjectAction::Checks, ProjectOutput::Text);
    has(&text, &["      code/master.do"]);
    assert!(text.stdout.lines().all(|line| line == line.trim_end()));
}

#[test]
fn checks_exit_0_when_nothing_needs_a_look() {
    let temp = tempfile::tempdir().unwrap();
    write(
        temp.path(),
        "main.tex",
        "\\documentclass{article}\n\\begin{document}\n\\section{Results}\\label{sec:results}\nSee Section~\\ref{sec:results}.\n\\end{document}\n",
    );
    let text = project(temp.path(), ProjectAction::Checks, ProjectOutput::Text);
    assert_eq!(text.code, 0, "{}", text.stdout);
    has(
        &text,
        &[
            "Manuscript · nothing needs a look",
            "  Holds · References point at labels",
            "Nothing needs a look.",
        ],
    );
    let found = json(&project(
        temp.path(),
        ProjectAction::Checks,
        ProjectOutput::Json,
    ));
    assert_eq!(found["attention"], 0);
}

#[test]
fn map_ties_each_table_to_its_script_line_and_that_scripts_data() {
    let temp = stale_project();
    let text = project(temp.path(), ProjectAction::Map, ProjectOutput::Text);
    assert_eq!(text.code, 0);
    has(
        &text,
        &[
            "Paper: paper/main.tex",
            "Table 1 · Behind its script",
            "  Caption: Main result",
            "  In the paper: paper/main.tex:7",
            "  File: output/t1.tex",
            "    Written by: code/make.do:3 (Path matches)",
            "      esttab using \"output/t1.tex\", replace",
            "    That script reads: data/panel.dta (line 1)",
        ],
    );

    let map = json(&project(
        temp.path(),
        ProjectAction::Map,
        ProjectOutput::Json,
    ));
    // The app's own shape for the map, beside where it was read.
    assert!(map["folder"].as_str().is_some() && map["readAt"].as_str().is_some());
    assert_eq!(
        map["exhibits"][0]["files"][0]["producers"][0]["match"],
        "path"
    );
    assert_eq!(map["scripts"][0]["reads"][0]["path"], "data/panel.dta");
    assert_eq!(map["earlierReadings"], false);

    let readme = project(temp.path(), ProjectAction::Map, ProjectOutput::Markdown);
    assert_eq!(
        readme.stdout,
        "| Table or figure | Program | Line | Output file | Note |\n\
         | --- | --- | --- | --- | --- |\n\
         | Table 1 | code/make.do | 3 | output/t1.tex | Main result |"
    );

    let agents = project(temp.path(), ProjectAction::Map, ProjectOutput::Agents);
    let lines: Vec<&str> = agents.stdout.lines().collect();
    assert_eq!(lines[0], markdown::BLOCK_START);
    assert_eq!(lines[1], "## Project map");
    assert_eq!(*lines.last().unwrap(), markdown::BLOCK_END);
    has(
        &agents,
        &[
            "- Paper: `paper/main.tex`.",
            "| Table 1 | `output/t1.tex` | `code/make.do`:3 |",
        ],
    );
}

#[test]
fn a_folder_or_main_paper_that_is_not_there_exits_2_before_anything_is_read() {
    let temp = stale_project();
    let missing = project(
        &temp.path().join("nowhere"),
        ProjectAction::Status,
        ProjectOutput::Text,
    );
    assert_eq!(missing.code, 2);
    assert!(missing.stdout.is_empty());
    assert!(
        missing.stderr.ends_with("is not a folder"),
        "{}",
        missing.stderr
    );

    write(
        temp.path(),
        "talks/draft.tex",
        "\\documentclass{article}\n\\begin{document}\nA draft.\n\\end{document}\n",
    );
    let named = |root: &str| {
        run(
            &ProjectArgs {
                action: ProjectAction::Status,
                folder: Some(temp.path().to_string_lossy().into_owned()),
                root: Some(root.into()),
                output: ProjectOutput::Json,
                no_fail: false,
            },
            None,
        )
    };
    let draft = named("talks/draft.tex");
    assert_eq!(draft.code, 0, "{}", draft.stderr);
    assert_eq!(json(&draft)["paper"]["root"], "talks/draft.tex");
    // The file's full path names the same paper.
    let full = temp.path().join("talks").join("draft.tex");
    assert_eq!(
        json(&named(&full.to_string_lossy()))["paper"]["root"],
        "talks/draft.tex"
    );
    let unknown = named("talks/missing.tex");
    assert_eq!(unknown.code, 2);
    assert!(unknown
        .stderr
        .contains("--root talks/missing.tex is not a file in"));
}

#[test]
fn a_folder_with_no_paper_says_so_and_exits_0() {
    let empty = tempfile::tempdir().unwrap();
    for action in [
        ProjectAction::Status,
        ProjectAction::Checks,
        ProjectAction::Map,
    ] {
        let outcome = project(empty.path(), action, ProjectOutput::Text);
        assert_eq!(outcome.code, 0);
        assert!(!outcome.stdout.is_empty());
    }
    has(
        &project(empty.path(), ProjectAction::Status, ProjectOutput::Text),
        &["This folder has no files to read."],
    );
    has(
        &project(empty.path(), ProjectAction::Checks, ProjectOutput::Text),
        &["No paper and no code were found in this folder, so there is nothing to check."],
    );

    let code_only = tempfile::tempdir().unwrap();
    write(code_only.path(), "code/make.do", SCRIPT);
    let status = project(code_only.path(), ProjectAction::Status, ProjectOutput::Text);
    assert_eq!(status.code, 0);
    has(
        &status,
        &["No paper was found in this folder, so there are no tables or figures to list."],
    );
    assert_eq!(
        json(&project(
            code_only.path(),
            ProjectAction::Status,
            ProjectOutput::Json
        ))["state"],
        "no_paper"
    );
}

#[derive(serde::Deserialize)]
struct Case {
    name: String,
    map: Value,
    readme: String,
    agents: String,
}

/// `over` laid on `base`, object by object.
fn overlay(base: &mut Value, over: Value) {
    match (base, over) {
        (Value::Object(base), Value::Object(over)) => {
            for (key, value) in over {
                overlay(base.entry(key).or_insert(Value::Null), value);
            }
        }
        (base, over) => *base = over,
    }
}

/// A map from the fixture. A field the fixture leaves out keeps its default,
/// so a field added to the map later leaves the fixture readable.
fn filled(map: Value) -> ProjectMapView {
    let mut full = serde_json::to_value(ProjectMapView {
        map: ProjectMap::default(),
        built: None,
        read_at: String::new(),
    })
    .unwrap();
    overlay(&mut full, map);
    serde_json::from_value(full).unwrap()
}

/// The app writes these two texts in TypeScript (`cliOutputs.test.ts`). Both
/// sides are held to one fixture, so the README table and the AGENTS.md block
/// read the same whichever wrote them.
#[test]
fn markdown_matches_what_the_app_writes_for_the_same_map() {
    let cases: Vec<Case> = serde_json::from_str(include_str!(
        "../../../tests/fixtures/project-map/cli-outputs-v1.json"
    ))
    .unwrap();
    assert!(cases.len() >= 3);
    for case in cases {
        let map = filled(case.map);
        assert_eq!(markdown::readme_table(&map), case.readme, "{}", case.name);
        assert_eq!(markdown::agents_block(&map), case.agents, "{}", case.name);
    }
}

#[test]
fn automatic_discovery_reports_unreadable_manuscripts_even_with_no_fail() {
    let temp = tempfile::tempdir().unwrap();
    write(temp.path(), "paper.docx", "Not a Word file");
    let folder = temp.path().to_str().unwrap();
    let text = run(&parsed(&["checks", folder]), None);
    assert_eq!(text.code, NEEDS_A_LOOK);
    assert!(text.stdout.contains("paper.docx"));
    assert!(text.stdout.contains("No manuscript could be read"));
    let json = run(&parsed(&["checks", folder, "--json", "--no-fail"]), None);
    assert_eq!(json.code, 0);
    let found: Value = serde_json::from_str(&json.stdout).unwrap();
    assert_eq!(found["checks"][0]["id"], "manuscript_unread");
    assert_eq!(found["checks"][0]["status"], "attention");
    assert_eq!(
        run(
            &parsed(&["checks", folder, "--root", "paper.docx", "--no-fail"]),
            None
        )
        .code,
        2
    );
}
