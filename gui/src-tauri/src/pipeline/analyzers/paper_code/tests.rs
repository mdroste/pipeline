//! The map, the comparison list, and the report over small folders on disk.

use super::*;
use std::path::PathBuf;

/// A paper whose table notes say errors are clustered by state and the
/// sample is ages 25 to 54, and a script that uses robust errors and keeps
/// ages 25 to 64.
const PAPER: &str = r"\documentclass{article}
\begin{document}
\section{Data}
We restrict the sample to workers aged 25 to 54.

\section{Results}
Table~\ref{tab:main} reports the effect of the minimum wage on earnings.

\begin{table}
\caption{Minimum wages and earnings}
\label{tab:main}
\input{../output/tables/table2}
\begin{flushleft}
Notes: Standard errors clustered by state in parentheses. All columns include year fixed effects.
\end{flushleft}
\end{table}

\begin{table}
\caption{Summary statistics}
\label{tab:summary}
\begin{tabular}{lr}
Mean wage & 21.3 \\
\end{tabular}
\end{table}

\begin{figure}
\includegraphics{../output/figures/trends.pdf}
\caption{Earnings trends}\label{fig:trends}
\end{figure}

\appendix
\section{More results}
\begin{table}
\caption{Robustness}
\label{tab:robust}
\input{../output/tables/tableA1}
\end{table}
\end{document}
";

const ANALYSIS: &str = r#"use "data/cps.dta", clear
keep if age >= 25 & age <= 64
reg earnings minwage, vce(robust)
esttab using "output/tables/table2.tex", replace
reg earnings minwage i.year, vce(cluster state)
esttab using "output/tables/tableA1.tex", replace
"#;

const FIGURES: &str = r#"use "data/cps.dta", clear
collapse (mean) earnings, by(year)
twoway line earnings year
"#;

fn write(root: &Path, files: &[(&str, &str)]) {
    for (path, text) in files {
        let path = root.join(path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }
}

/// A replication package that holds the paper, and the paper's main file
/// as a review stages it: on its own, outside the package.
struct Fixture {
    _package: tempfile::TempDir,
    _staged: tempfile::TempDir,
    code: PathBuf,
    paper: PathBuf,
}

fn fixture() -> Fixture {
    let package = tempfile::tempdir().unwrap();
    write(
        package.path(),
        &[
            ("paper/main.tex", PAPER),
            (
                "code/master.do",
                "do \"code/analysis.do\"\ndo \"code/figures.do\"\n",
            ),
            ("code/analysis.do", ANALYSIS),
            ("code/figures.do", FIGURES),
            ("data/cps.dta", "binary"),
            (
                "output/tables/table2.tex",
                "\\begin{tabular}{lc}\nMinimum wage & 0.12 \\\\\n\\end{tabular}\n",
            ),
            (
                "output/tables/tableA1.tex",
                "\\begin{tabular}{lc}\nMinimum wage & 0.10 \\\\\n\\end{tabular}\n",
            ),
            ("output/figures/trends.pdf", "%PDF-1.4"),
        ],
    );
    let staged = tempfile::tempdir().unwrap();
    write(staged.path(), &[("main.tex", PAPER)]);
    Fixture {
        code: package.path().to_path_buf(),
        paper: staged.path().to_path_buf(),
        _package: package,
        _staged: staged,
    }
}

fn report(value: Value) -> UpstreamReport {
    UpstreamReport { item: None, value }
}

fn item<'a>(map: &'a Value, id: &str) -> &'a Value {
    map["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["id"] == id)
        .unwrap_or_else(|| panic!("no item {id}: {map:#}"))
}

#[test]
fn the_map_ties_a_table_to_the_script_that_writes_it_and_quotes_both() {
    let fixture = fixture();
    let map = run_map(&fixture.code, Some(&fixture.code)).unwrap();
    assert_eq!(map["analyzer"], MAP);
    assert_eq!(map["paper"]["source"], "paper");
    assert_eq!(map["paper"]["found"], "in_code_folder");
    assert_eq!(map["paper"]["root"], "paper/main.tex");

    let table = item(&map, "table-1");
    assert_eq!(table["name"], "Table 1");
    assert_eq!(table["status"], "tied");
    assert_eq!(table["script"]["path"], "code/analysis.do");
    assert_eq!(table["script"]["line"], 4);
    assert_eq!(table["script"]["linked_by"], "check");
    assert_eq!(table["script"]["matched"], "path");
    // The paper's side: the notes printed with the table and the sentence
    // that refers to it, each with its file and line.
    let notes = table["paper"]["notes"].as_array().unwrap();
    assert!(
        notes.iter().any(|note| note["text"]
            .as_str()
            .unwrap()
            .contains("clustered by state")
            && note["path"] == "paper/main.tex"
            && note["line"] == 14),
        "{notes:?}"
    );
    let mentions = table["paper"]["mentions"].as_array().unwrap();
    assert!(mentions[0]["text"]
        .as_str()
        .unwrap()
        .contains("reports the effect of the minimum wage"));
    // The code's side: the lines above the command that writes the table,
    // where the sample and the standard errors are set.
    let excerpt = table["excerpt"]["text"].as_str().unwrap();
    assert!(excerpt.contains("age <= 64"), "{excerpt}");
    assert!(excerpt.contains("vce(robust)"), "{excerpt}");
    assert_eq!(table["excerpt"]["path"], "code/analysis.do");
    assert_eq!(table["excerpt"]["line_start"], 1);

    assert_eq!(item(&map, "table-2")["status"], "typed");
    let figure = item(&map, "figure-1");
    assert_eq!(figure["status"], "not_tied");
    assert!(figure["reason"]
        .as_str()
        .unwrap()
        .contains("output/figures/trends.pdf"));
    assert_eq!(item(&map, "table-3")["appendix"], true);

    assert_eq!(map["coverage"]["items"], 4);
    assert_eq!(map["coverage"]["tied"], 2);
    assert_eq!(map["coverage"]["not_tied"], 1);
    assert_eq!(map["coverage"]["typed"], 1);
    // The figure and the typed table need the model.
    assert_eq!(map["orientation_needed"], true);
    assert_eq!(map["orientation"]["not_tied"].as_array().unwrap().len(), 2);
    let scripts: Vec<&str> = map["code_index"]["scripts"]
        .as_array()
        .unwrap()
        .iter()
        .map(|script| script["path"].as_str().unwrap())
        .collect();
    assert!(scripts.contains(&"code/figures.do"), "{scripts:?}");
}

/// A Word paper whose one figure is a copy of the picture a script writes.
fn word_paper(picture: &[u8]) -> Vec<u8> {
    use std::io::Write as _;
    const DOCUMENT: &str = r#"<?xml version="1.0" encoding="UTF-8"?><w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" xmlns:wp="http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:pic="http://schemas.openxmlformats.org/drawingml/2006/picture"><w:body><w:p><w:pPr><w:pStyle w:val="Heading1"/></w:pPr><w:r><w:t>Results</w:t></w:r></w:p><w:p><w:r><w:t>Figure 1 shows teen wages, for workers aged 16 to 19.</w:t></w:r></w:p><w:p><w:r><w:drawing><wp:inline><wp:docPr id="1" name="Picture 1"/><a:graphic><a:graphicData><pic:pic><pic:blipFill><a:blip r:embed="rId10"/></pic:blipFill></pic:pic></a:graphicData></a:graphic></wp:inline></w:drawing></w:r></w:p><w:p><w:pPr><w:pStyle w:val="Caption"/></w:pPr><w:r><w:t>Figure 1: Teen wages</w:t></w:r></w:p></w:body></w:document>"#;
    const RELATIONS: &str = r#"<?xml version="1.0" encoding="UTF-8"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId10" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/image" Target="media/image1.png"/></Relationships>"#;
    const STYLES: &str = r#"<?xml version="1.0" encoding="UTF-8"?><w:styles xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:style w:type="paragraph" w:styleId="Heading1"><w:name w:val="heading 1"/><w:pPr><w:outlineLvl w:val="0"/></w:pPr></w:style><w:style w:type="paragraph" w:styleId="Caption"><w:name w:val="caption"/></w:style></w:styles>"#;
    let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    for (name, bytes) in [
        ("word/document.xml", DOCUMENT.as_bytes()),
        ("word/_rels/document.xml.rels", RELATIONS.as_bytes()),
        ("word/styles.xml", STYLES.as_bytes()),
        ("word/media/image1.png", picture),
    ] {
        zip.start_file(name, zip::write::SimpleFileOptions::default())
            .unwrap();
        zip.write_all(bytes).unwrap();
    }
    zip.finish().unwrap().into_inner()
}

#[test]
fn a_word_paper_ties_its_pictures_to_the_scripts_that_wrote_them() {
    let picture = b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR\0\0\x02\x80\0\0\x01\xe0\x08\x02\0\0\0wages";
    let package = tempfile::tempdir().unwrap();
    write(
        package.path(),
        &[(
            "code/figures.R",
            "teens <- subset(cps, age >= 16 & age <= 21)\nggsave(\"output/fig_wages.png\")\n",
        )],
    );
    std::fs::create_dir_all(package.path().join("output")).unwrap();
    std::fs::write(package.path().join("output/fig_wages.png"), picture).unwrap();
    // The paper as a review stages it: on its own, outside the package.
    let staged = tempfile::tempdir().unwrap();
    let paper = staged.path().join("paper.docx");
    std::fs::write(&paper, word_paper(picture)).unwrap();

    let map = run_map(&paper, Some(package.path())).unwrap();
    assert_eq!(map["paper"]["source"], "paper", "{map:#}");
    assert_eq!(map["paper"]["format"], "docx");
    let figure = item(&map, "figure-1");
    assert_eq!(figure["status"], "tied", "{figure:#}");
    assert_eq!(figure["script"]["path"], "code/figures.R");
    assert_eq!(figure["script"]["line"], 2);
    assert_eq!(figure["script"]["linked_by"], "check");
    let excerpt = figure["excerpt"]["text"].as_str().unwrap();
    assert!(excerpt.contains("age <= 21"), "{excerpt}");
}

#[test]
fn a_paper_outside_the_code_folder_is_listed_beside_it() {
    let package = tempfile::tempdir().unwrap();
    write(
        package.path(),
        &[
            ("code/analysis.do", ANALYSIS),
            ("output/tables/table2.tex", "x"),
        ],
    );
    let paper = tempfile::tempdir().unwrap();
    write(
        paper.path(),
        &[
            ("main.tex", &PAPER.replace("../output/tables/", "tables/")),
            ("tables/table2.tex", "x"),
        ],
    );
    let map = run_map(paper.path(), Some(package.path())).unwrap();
    assert_eq!(map["paper"]["found"], "beside_code_folder");
    assert_eq!(map["paper"]["root"], "paper-source/main.tex");
    assert_eq!(item(&map, "table-1")["script"]["path"], "code/analysis.do");
    let notes = map["coverage"]["notes"].to_string();
    assert!(notes.contains("not in the code folder"), "{notes}");
    // A second code-side output makes a name-only link ambiguous.
    write(package.path(), &[("pilot/tables/table2.tex", "other")]);
    let map = run_map(paper.path(), Some(package.path())).unwrap();
    assert!(item(&map, "table-1")["script"].is_null());
}

#[test]
fn the_check_keeps_its_links_and_labels_the_models() {
    let fixture = fixture();
    let map = run_map(&fixture.paper, Some(&fixture.code)).unwrap();
    let links = json!({"links": [
        // The check tied this table; its link stands.
        {"item_id": "table-1", "kind": "table", "number": "1", "script": "code/figures.do", "line": 1, "reason": "guess"},
        {"item_id": "figure-1", "kind": "figure", "number": "1", "script": "code/figures.do", "line": 3, "output_file": "output/figures/trends.pdf", "reason": "It draws earnings by year."},
        {"kind": "table", "number": "2", "script": "code/missing.do", "line": 1, "reason": "A guess."},
        {"kind": "figure", "number": "2", "caption": "Earnings by state", "script": "", "reason": "No script draws a map."},
    ]});
    let plan = run_plan(
        &fixture.paper,
        Some(&fixture.code),
        &[report(map), report(links)],
        Some(2),
    )
    .unwrap();
    assert_eq!(plan["limit"], 2);
    let compared: Vec<&str> = plan["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|item| item["id"].as_str().unwrap())
        .collect();
    // Main text first, up to the limit; the appendix table waits.
    assert_eq!(compared, ["table-1", "figure-1"]);
    let rows = plan["rows"].as_array().unwrap();
    let row = |id: &str| rows.iter().find(|row| row["id"] == id).unwrap();
    assert_eq!(row("table-1")["script"], "code/analysis.do:4");
    assert_eq!(row("table-1")["linked_by"], "check");
    assert_eq!(row("figure-1")["script"], "code/figures.do:3");
    assert_eq!(row("figure-1")["linked_by"], "model");
    assert_eq!(row("table-2")["outcome"], "typed");
    assert!(row("table-2")["reason"]
        .as_str()
        .unwrap()
        .contains("code/missing.do, which is not in the code folder"));
    assert_eq!(row("table-3")["outcome"], "over_limit");
    assert_eq!(row("figure-2")["listed_by"], "model");
    assert_eq!(row("figure-2")["outcome"], "not_tied");
    let notes = plan["notes"].to_string();
    assert!(notes.contains("Pipeline's links were kept"), "{notes}");
    assert!(notes.contains("compares at most 2"), "{notes}");
    let figure = &plan["items"][1];
    assert!(figure["excerpt"]["text"]
        .as_str()
        .unwrap()
        .contains("twoway line"));
}

fn finding(category: &str, code_line: u64) -> Value {
    json!({
        "rank": 1, "id": "clustering-differs", "title": "Standard errors are not clustered by state",
        "category": category, "severity": "high", "confidence": "high",
        "verification_status": "unverified", "reviewer_ids": ["compare/item_001"],
        "problem": "The notes say clustered by state; the command uses robust errors.",
        "consequence": "The reported standard errors are not the ones described.",
        "recommended_action": "Cluster by state or correct the notes.",
        "evidence": [
            {"evidence_type": "document", "verification_status": "unverified", "page": 3, "description": "Table 1 notes", "quote": "Standard errors clustered by state in parentheses."},
            {"evidence_type": "source", "verification_status": "unverified", "source_path": "code/analysis.do", "line_start": code_line, "line_end": code_line, "description": "Regression", "quote": "reg earnings minwage, vce(robust)"}
        ]
    })
}

#[test]
fn the_report_leads_with_coverage_and_quotes_both_sides() {
    let fixture = fixture();
    let map = run_map(&fixture.paper, Some(&fixture.code)).unwrap();
    let links = json!({"links": [
        {"item_id": "figure-1", "kind": "figure", "number": "1", "script": "code/figures.do", "line": 3, "reason": "It draws earnings by year."},
    ]});
    let plan = run_plan(
        &fixture.paper,
        Some(&fixture.code),
        &[report(map), report(links)],
        Some(2),
    )
    .unwrap();
    // The model echoed another id; the item the unit ran for decides.
    let comparison = UpstreamReport {
        item: Some("table-1".into()),
        value: json!({
            "item_id": "Table 1",
            "checked": ["Sample", "Standard errors and clustering"],
            "could_not_check": [{"what": "Weights", "why": "The data are not in the package."}],
            "findings": [finding("Standard errors and clustering", 3)],
        }),
    };
    let checked = report(json!({
        "schema_version": 2,
        "findings": [finding("Standard errors and clustering", 3)],
        "validation_dispositions": [{"finding_id": "clustering-differs", "disposition": "retained", "reason": "Both quotes hold."}],
    }));
    let combined = report(json!({"schema_version": 2, "findings": []}));
    let out = run_report(&[report(plan), comparison, combined, checked]).unwrap();
    assert_eq!(out["analyzer"], REPORT);
    assert_eq!(out["findings"], 1);
    let markdown = out[crate::pipeline::analyzers::REPORT_MARKDOWN_KEY]
        .as_str()
        .unwrap();
    assert!(markdown.starts_with("## Coverage"), "{markdown}");
    assert!(
        markdown.contains("| Table 1: Minimum wages and earnings | `code/analysis.do:4` | Pipeline, by path | Partly checked: 1 thing could not be checked |"),
        "{markdown}"
    );
    assert!(
        markdown.contains("| Figure 1: Earnings trends | `code/figures.do:3` | Model | Not checked: The comparison did not finish. |"),
        "{markdown}"
    );
    assert!(markdown.contains("| Table 2: Summary statistics | — | — | Typed in the paper |"));
    assert!(markdown.contains("Not checked: This review compares at most 2"));
    assert!(
        markdown.contains("0 of 4 tables and figures checked; 1 partly checked"),
        "{markdown}"
    );
    assert!(markdown.contains("1 link made by the model"));
    assert!(markdown.contains("Could not check: Weights (The data are not in the package.)"));
    let coverage = markdown.find("## Coverage").unwrap();
    let findings = markdown.find("## Findings").unwrap();
    assert!(coverage < findings);
    assert!(
        markdown.contains("** (high · Standard errors and clustering)\n\n"),
        "{markdown}"
    );
    assert!(markdown.contains(
        "- Paper (page 3): \u{201c}Standard errors clustered by state in parentheses.\u{201d}"
    ));
    assert!(markdown
        .contains("- Code (`code/analysis.do`, line 3): `reg earnings minwage, vce(robust)`"));
}

#[test]
fn nothing_tied_without_a_readable_paper_and_the_model_links_are_marked() {
    let package = tempfile::tempdir().unwrap();
    write(
        package.path(),
        &[
            (
                "clean.py",
                "import pandas as pd\ndf = pd.read_csv('raw.csv')\nprint(df.describe())\n",
            ),
            ("raw.csv", "a,b\n1,2\n"),
        ],
    );
    let staged = tempfile::tempdir().unwrap();
    let pdf = staged.path().join("paper.pdf");
    std::fs::write(&pdf, "%PDF-1.4 not readable source").unwrap();

    let map = run_map(&pdf, Some(package.path())).unwrap();
    assert_eq!(map["paper"]["source"], "none");
    assert_eq!(map["orientation_needed"], true);
    assert_eq!(map["coverage"]["items"], 0);
    assert_eq!(map["coverage"]["tied"], 0);
    let notes = map["coverage"]["notes"][0].as_str().unwrap();
    assert!(notes.starts_with("The paper is a PDF"), "{notes}");
    assert!(notes.contains("marks every link the model made"));

    // Without the model's links there is nothing to compare, and the
    // report says so.
    let alone = run_plan(&pdf, Some(package.path()), &[report(map.clone())], None).unwrap();
    assert_eq!(alone["items"], json!([]));
    assert!(alone["notes"]
        .to_string()
        .contains("only Pipeline's own links"));
    let empty = run_report(&[report(alone)]).unwrap();
    let text = empty[crate::pipeline::analyzers::REPORT_MARKDOWN_KEY]
        .as_str()
        .unwrap();
    assert!(
        text.contains("No table or figure was found in the paper."),
        "{text}"
    );
    assert!(text.contains("The paper is a PDF"), "{text}");

    // With them, every row is the model's, and says so.
    let links = json!({"links": [
        {"kind": "table", "number": "1", "caption": "Descriptive statistics", "script": "clean.py", "line": 3, "reason": "It prints the summary."},
        {"kind": "figure", "number": "1", "caption": "Trends", "script": "", "reason": "No script draws a figure."},
    ]});
    let plan = run_plan(
        &pdf,
        Some(package.path()),
        &[report(map), report(links)],
        None,
    )
    .unwrap();
    assert_eq!(plan["items"].as_array().unwrap().len(), 1);
    let out = run_report(&[report(plan)]).unwrap();
    let text = out[crate::pipeline::analyzers::REPORT_MARKDOWN_KEY]
        .as_str()
        .unwrap();
    assert!(
        text.contains(
            "| Table 1: Descriptive statistics (listed by the model) | `clean.py:3` | Model |"
        ),
        "{text}"
    );
    assert!(
        text.contains("| Figure 1: Trends (listed by the model) | — | — | Not tied to code: The model found no script that writes it: No script draws a figure. |"),
        "{text}"
    );
    assert!(text.contains("1 link made by the model"));
}

#[test]
fn a_pdf_paper_uses_the_latex_paper_in_the_code_folder_and_asks_the_model() {
    let fixture = fixture();
    let pdf = fixture.paper.join("paper.pdf");
    std::fs::write(&pdf, "%PDF-1.4").unwrap();
    let map = run_map(&pdf, Some(&fixture.code)).unwrap();
    assert_eq!(map["paper"]["source"], "code_folder");
    assert_eq!(item(&map, "table-1")["status"], "tied");
    assert_eq!(map["orientation_needed"], true);
    let notes = map["coverage"]["notes"][0].as_str().unwrap();
    assert!(
        notes.contains("paper/main.tex in the code folder"),
        "{notes}"
    );
}

#[test]
fn the_map_says_how_much_of_what_was_left_out_is_code() {
    let fixture = fixture();
    let mut omissions = crate::pipeline::extract::FolderOmissions::default();
    omissions.record_too_large(Path::new("code/simulate.py"), 9_000);
    omissions.record_too_large(Path::new("data/draws.csv"), 4);
    omissions.save(&fixture.code).unwrap();
    let map = run_map(&fixture.paper, Some(&fixture.code)).unwrap();
    let notes = map["coverage"]["notes"].as_array().unwrap();
    assert!(
        notes.iter().any(|note| note
            == "2 files or folders were left out of the review's copy of the code folder, including 1 code file: code/simulate.py, data/draws.csv."),
        "{notes:?}"
    );
}

#[test]
fn the_map_needs_a_code_folder() {
    let staged = tempfile::tempdir().unwrap();
    let pdf = staged.path().join("paper.pdf");
    std::fs::write(&pdf, "%PDF-1.4").unwrap();
    let error = run_map(&pdf, None).unwrap_err();
    assert!(error.contains("needs the code folder"), "{error}");
    let empty = tempfile::tempdir().unwrap();
    let error = run_map(&pdf, Some(empty.path())).unwrap_err();
    assert!(error.contains("no files"), "{error}");
}

/// The shipped design with its prompts filled in, as the gallery fills them.
fn design() -> String {
    let mut value: Value =
        serde_json::from_str(include_str!("../../../../prompts/paper_code/workflow.json")).unwrap();
    value["parallel_context_template"] = json!(include_str!(
        "../../../../prompts/paper_code/parallel_context.md"
    ));
    for step in value["steps"].as_array_mut().unwrap() {
        let prompt = match step["id"].as_str().unwrap() {
            "orient" => include_str!("../../../../prompts/paper_code/orient.md"),
            "compare" => include_str!("../../../../prompts/paper_code/compare.md"),
            "combine" => include_str!("../../../../prompts/paper_code/combine.md"),
            "check" => include_str!("../../../../prompts/paper_code/check.md"),
            _ => continue,
        };
        step["prompt"] = json!(prompt);
    }
    value.to_string()
}

#[test]
fn the_design_validates_and_its_steps_fit_together() {
    use crate::pipeline_config::{RunCondition, StepKind};
    let document = crate::pipeline_config::parse_workflow_document_strict(&design()).unwrap();
    let config = &document.config;
    assert_eq!(document.name, "Paper and Code Check");
    assert_eq!(config.outputs.primary_step, "report");
    assert_eq!(config.outputs.findings_step, "check");
    let code = &config.extraction.extra_inputs[0];
    assert_eq!(
        (code.key.as_str(), code.mode.as_str(), code.required),
        ("code", "folder", true)
    );
    let step = |id: &str| config.steps.iter().find(|step| step.id == id).unwrap();
    let ids: Vec<&str> = config.steps.iter().map(|step| step.id.as_str()).collect();
    assert_eq!(
        ids,
        ["map", "orient", "plan", "compare", "combine", "check", "report"]
    );
    for (id, analyzer) in [("map", MAP), ("plan", PLAN), ("report", REPORT)] {
        assert_eq!(step(id).kind, StepKind::Analyzer);
        assert_eq!(step(id).analyzer.as_ref().unwrap().id, analyzer);
    }

    // The comparisons run over the plan's list, and the plan reads their cap.
    let for_each = step("compare").for_each.as_ref().unwrap();
    let source = for_each.artifact.as_ref().unwrap();
    assert_eq!(
        (source.step.as_str(), source.pointer.as_str()),
        ("plan", "/items")
    );
    assert_eq!(for_each.max, plan::DEFAULT_LIMIT as u32);

    // The model links what Pipeline could not, and only then.
    let Some(condition @ RunCondition::OutputMatches { step: guard, .. }) = &step("orient").run_if
    else {
        panic!("the orientation step has no output condition");
    };
    assert_eq!(guard, "map");
    let fixture = fixture();
    let mapped = run_map(&fixture.paper, Some(&fixture.code)).unwrap();
    let output = |value: &Value| crate::models::StepOutput {
        step_id: "map".into(),
        raw_text: serde_json::to_string_pretty(value).unwrap(),
        ..Default::default()
    };
    let met = |value: &Value| {
        crate::pipeline::conditions::condition_met(condition, &Value::Null, &[output(value)])
    };
    assert!(met(&mapped));
    assert!(!met(&json!({"analyzer": MAP, "orientation_needed": false})));

    // Each model step reads what its prompt names.
    assert!(step("orient").prompt.contains("{step:map#/orientation}"));
    assert!(step("orient").prompt.contains("{step:map#/code_index}"));
    assert!(step("compare").prompt.contains("{item}"));
    assert!(step("combine").prompt.contains("{step:compare}"));
    assert!(step("check").prompt.contains("{step:combine}"));
    assert!(config.parallel_context_template.contains("{step_prompt}"));
}

#[test]
fn an_identical_main_file_does_not_substitute_the_replication_manuscript() {
    let selected = tempfile::tempdir().unwrap();
    let code = tempfile::tempdir().unwrap();
    let main =
        r"\documentclass{article}\begin{document}\section{Results}\input{results}\end{document}";
    for (folder, caption) in [
        (selected.path(), "Selected version"),
        (code.path(), "Old version"),
    ] {
        write(
            folder,
            &[
                ("main.tex", main),
                (
                    "results.tex",
                    &format!(
                        r"\begin{{table}}\caption{{{caption}}}\label{{tab:main}}\begin{{tabular}}{{lc}}A & 0.1 \\\end{{tabular}}\end{{table}}"
                    ),
                ),
            ],
        );
    }
    let map = run_map(selected.path(), Some(code.path())).unwrap();
    assert_eq!(map["items"][0]["caption"], "Selected version");
    assert_eq!(map["paper"]["source"], "paper");
    assert_eq!(map["paper"]["root"], "paper-source/main.tex");
    assert_eq!(map["items"][0]["paper"]["path"], "paper-source/results.tex");
    assert_eq!(
        map["orientation"]["not_tied"][0]["caption"],
        "Selected version"
    );
    assert_eq!(map["orientation_needed"], true);
}

#[test]
fn an_empty_comparison_cannot_pass_as_checked() {
    let rows = [super::plan::Row {
        id: "table-1".into(),
        name: "Table 1".into(),
        outcome: "compare".into(),
        ..Default::default()
    }];
    let comparisons = [
        serde_json::json!({"item_id":"table-1","checked":[],"could_not_check":[{"what":"Sample","why":"No source"}],"findings":[]}),
    ];
    let coverage = super::report::covered(&rows, &comparisons);
    let text = super::report::markdown(&rows, &coverage, &comparisons, Some(&[]), &[]);
    assert_eq!(coverage[0].status, "not_checked");
    assert!(text.contains("0 of 1") && text.contains("inconclusive") && text.contains("No source"));
}
