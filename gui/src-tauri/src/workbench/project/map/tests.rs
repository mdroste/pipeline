//! The map read from small folders held in memory.

use super::*;

struct Memory {
    files: Vec<SourceFile>,
    text: HashMap<String, String>,
}

fn memory(files: &[(&str, &str)]) -> Memory {
    Memory {
        // `.aux` is left out of listings, as the project inventory leaves it out.
        files: files
            .iter()
            .filter(|(path, _)| !path.ends_with(".aux"))
            .map(|(path, text)| SourceFile {
                path: (*path).to_owned(),
                size: text.len() as u64,
            })
            .collect(),
        text: files
            .iter()
            .map(|(path, text)| ((*path).to_owned(), (*text).to_owned()))
            .collect(),
    }
}

fn read_with(memory: &Memory, context: &Context) -> (ProjectMap, HashMap<String, Grid>) {
    let reader = |path: &str| memory.text.get(path).cloned();
    read(
        &Folder {
            files: &memory.files,
            read: &reader,
        },
        context,
    )
}

fn map_of(files: &[(&str, &str)]) -> ProjectMap {
    read_with(&memory(files), &Context::default()).0
}

const MAIN: &str = r"\documentclass[12pt]{article}
\usepackage{graphicx}
\newcommand{\tabdir}{../output/tables}
\graphicspath{{../output/figures/}}
\title{Local credit supply and firm investment\footnote{We thank seminar audiences.}}
\author{J. Okafor\thanks{University A} \and A. Rivera \\ University B}
\begin{document}
\maketitle
\begin{abstract}
We study how bank credit supply shapes firm investment.
\end{abstract}

\section{Introduction}\label{sec:intro}
Credit matters for investment. % TODO: cite the new survey
A second sentence with five words.

\input{sections/results}

\section*{Acknowledgments}
We are grateful.

\appendix
\section{Data appendix}
\begin{table}
\caption{Variable definitions}
\begin{tabular}{ll}
Name & Meaning \\
\end{tabular}
\end{table}
Text of the appendix, see Figure~\ref{fig:placebo}.
\end{document}
";

const RESULTS: &str = r"\section{Main results}\label{sec:results}
Table~\ref{tab:size} shows the estimates. A contraction lowers investment by
0.143 for small firms, against 0.062 for large ones, in 48,210 firm-quarters.

\begin{table}[t]
\caption[Heterogeneity]{Heterogeneity by firm size, with a long explanation}
\label{tab:size}
\input{\tabdir/t3_size}
\end{table}

\subsection{Event study}
Figure~\ref{fig:event} shows the path, with $\beta = 0.5$ ignored.

\begin{figure}
\includegraphics[width=\textwidth]{event_study}
\caption{Event study around the shock}\label{fig:event}
\end{figure}

\begin{figure}
\includegraphics{../figures/map.png}
\caption{Credit exposure by county}\label{fig:map}
\end{figure}

\begin{figure}
\includegraphics{leave_west}
\caption{Leave-one-out estimates}\label{fig:placebo_test}
\end{figure}
";

const TABLE: &str = r"\begin{tabular}{l*{2}{c}}
\hline\hline
            &\multicolumn{1}{c}{(1)}&\multicolumn{1}{c}{(2)}\\
            &\multicolumn{1}{c}{Small}&\multicolumn{1}{c}{Large}\\
\hline
Exposure    &      -0.151\sym{***}&      -0.062\sym{**} \\
            &     (0.021)         &     (0.028)         \\
[1em]
Observations&      48,210         &      51,377         \\
\hline\hline
\end{tabular}
";

const GLOBALS: &str = r#"* paths for every script
global root "C:/Users/someone/projects/credit"
global tables "$root/output/tables"
global figs "${root}/output/figures"
"#;

const MASTER: &str = r#"do "code/00_globals.do"
do "code/01_build_panel.do"
do code/03_regressions.do
do "code/06_leave_one_out.do"
"#;

const BUILD: &str = r#"use "data/raw/call_reports.dta", clear
merge 1:1 bank quarter using "data/raw/compustat.dta"
save "data/derived/panel.dta", replace
"#;

const REGRESSIONS: &str = r#"use "data/derived/panel.dta", clear
// FIXME: cluster at the holding-company level
/* esttab using "$tables/old.tex" */
reghdfe inv exposure, absorb(firm quarter)
esttab m1 m2 using "$tables/t3_size.tex", ///
    replace booktabs
"#;

const LEAVE: &str = r#"use data/derived/panel, clear
foreach region in west south {
    coefplot, vertical
    graph export "$figs/leave_`region'.pdf", replace
}
"#;

const EVENT: &str = r#"library(ggplot2)
fig_dir <- file.path("output", "figures")
panel <- haven::read_dta("data/derived/panel.dta")
p <- ggplot(panel)
ggsave(
  file.path(fig_dir, "event_study.pdf"),
  p, width = 6
)
# ggsave("output/figures/never.pdf")
"#;

fn project() -> Vec<(&'static str, &'static str)> {
    vec![
        ("paper/main.tex", MAIN),
        ("paper/sections/results.tex", RESULTS),
        ("output/tables/t3_size.tex", TABLE),
        ("output/figures/event_study.pdf", "%PDF"),
        ("output/figures/leave_west.pdf", "%PDF"),
        ("output/figures/placebo_old.pdf", "%PDF"),
        ("figures/map.png", "PNG"),
        ("code/00_master.do", MASTER),
        ("code/00_globals.do", GLOBALS),
        ("code/01_build_panel.do", BUILD),
        ("code/03_regressions.do", REGRESSIONS),
        ("code/05_event_study.R", EVENT),
        ("code/06_leave_one_out.do", LEAVE),
        ("data/raw/call_reports.dta", "x"),
        ("data/raw/compustat.dta", "x"),
        ("data/derived/panel.dta", "x"),
    ]
}

fn exhibit<'a>(map: &'a ProjectMap, label: &str) -> &'a Exhibit {
    map.exhibits
        .iter()
        .find(|exhibit| exhibit.label.as_deref() == Some(label))
        .unwrap_or_else(|| panic!("no exhibit labelled {label}"))
}

#[test]
fn reads_the_paper_through_its_includes() {
    let map = map_of(&project());
    assert_eq!(map.state, "ready");
    let paper = map.paper.as_ref().unwrap();
    assert_eq!(paper.root, "paper/main.tex");
    assert_eq!(
        paper.files,
        ["paper/main.tex", "paper/sections/results.tex"]
    );
    assert_eq!(
        paper.title.as_deref(),
        Some("Local credit supply and firm investment")
    );
    assert_eq!(paper.authors.as_deref(), Some("J. Okafor, A. Rivera"));
    assert_eq!(
        paper.summary.as_deref(),
        Some("We study how bank credit supply shapes firm investment.")
    );
    let titles: Vec<(&str, &str, u8)> = map
        .sections
        .iter()
        .map(|section| {
            (
                section.number.as_str(),
                section.title.as_str(),
                section.level,
            )
        })
        .collect();
    assert_eq!(
        titles,
        [
            ("1", "Introduction", 1),
            ("2", "Main results", 1),
            ("2.1", "Event study", 2),
            ("", "Acknowledgments", 1),
            ("A", "Data appendix", 1),
        ]
    );
    let results = &map.sections[1];
    assert_eq!(
        (results.path.as_str(), results.line),
        ("paper/sections/results.tex", 1)
    );
    assert!(map.sections[4].appendix);
    assert_eq!(map.sections[2].parent.as_deref(), Some("s2"));
}

#[test]
fn counts_prose_without_floats_mathematics_or_commands() {
    let map = map_of(&project());
    // The heading, "Credit matters for investment." and "A second sentence
    // with five words."
    assert_eq!(map.sections[0].words, 11);
    // The subsection's words are its section's too; the caption's are not.
    let results = &map.sections[1];
    let event = &map.sections[2];
    assert_eq!(event.words, 8);
    assert!(
        results.words > event.words && results.words < 45,
        "{}",
        results.words
    );
    assert!(map.paper.unwrap().words > results.words);
}

#[test]
fn finds_each_float_and_the_files_it_shows() {
    let map = map_of(&project());
    let table = exhibit(&map, "tab:size");
    assert_eq!(table.kind, "table");
    assert_eq!(table.caption.as_deref(), Some("Heterogeneity"));
    assert_eq!(
        (table.path.as_str(), table.line),
        ("paper/sections/results.tex", 5)
    );
    assert_eq!(table.section.as_deref(), Some("s2"));
    assert_eq!(table.discussed_in.as_deref(), Some("s2"));
    // No text refers to the map.
    assert_eq!(exhibit(&map, "fig:map").discussed_in, None);
    // The path macro and the missing extension are both resolved.
    assert_eq!(table.files[0].path, "output/tables/t3_size.tex");
    assert!(table.files[0].exists);
    // `\graphicspath` and a default extension.
    assert_eq!(
        exhibit(&map, "fig:event").files[0].path,
        "output/figures/event_study.pdf"
    );
    // Relative to the main file's folder, not the including file's.
    assert_eq!(exhibit(&map, "fig:map").files[0].path, "figures/map.png");
    // A table typed into the paper has no file.
    let typed = map.exhibits.last().unwrap();
    assert!(typed.files.is_empty());
    assert_eq!(typed.state.state, "in_paper");
    assert_eq!(typed.section.as_deref(), Some("s5"));
}

#[test]
fn numbers_exhibits_in_order_without_a_latex_run() {
    let map = map_of(&project());
    assert_eq!(map.numbering.source, "order");
    let numbers: Vec<(&str, &str)> = map
        .exhibits
        .iter()
        .map(|exhibit| (exhibit.kind.as_str(), exhibit.number.as_deref().unwrap()))
        .collect();
    assert_eq!(
        numbers,
        [
            ("table", "1"),
            ("figure", "1"),
            ("figure", "2"),
            ("figure", "3"),
            ("table", "2")
        ]
    );
    assert!(map.coverage.notes[0].contains("order of appearance"));
}

#[test]
fn takes_numbers_and_pages_from_the_aux_file() {
    let mut files = project();
    files.push((
        "paper/main.aux",
        r"\relax
\newlabel{tab:size}{{3}{21}{Heterogeneity}{table.3}{}}
\newlabel{tab:size@cref}{{[table][3][]3}{[1][21][]21}}
\newlabel{fig:event}{{2}{23}}
\newlabel{fig:placebo}{{B1}{40}}
",
    ));
    let map = map_of(&files);
    assert_eq!(map.numbering.source, "aux");
    assert_eq!(map.numbering.path.as_deref(), Some("paper/main.aux"));
    let table = exhibit(&map, "tab:size");
    assert_eq!(
        (table.number.as_deref(), table.page.as_deref()),
        (Some("3"), Some("21"))
    );
    assert_eq!(exhibit(&map, "fig:event").number.as_deref(), Some("2"));
    // Not in the run: no number is made up beside real ones.
    assert_eq!(exhibit(&map, "fig:map").number, None);
    // The last run supplies numbers, but cannot prove a label still exists.
    assert_eq!(map.references.len(), 1);
    assert_eq!(map.references[0].label, "fig:placebo");
}

#[test]
fn reports_an_undefined_reference_with_the_closest_label() {
    let map = map_of(&project());
    assert_eq!(map.references.len(), 1);
    let broken = &map.references[0];
    assert_eq!(broken.label, "fig:placebo");
    assert_eq!((broken.path.as_str(), broken.line), ("paper/main.tex", 30));
    assert_eq!(broken.closest.as_deref(), Some("fig:placebo_test"));
    assert_eq!(
        broken.closest_path.as_deref(),
        Some("paper/sections/results.tex")
    );
    assert!(broken.snippet.contains("see Figure"));
}

#[test]
fn links_each_exhibit_to_the_script_that_writes_it() {
    let map = map_of(&project());
    // A global set in another file, built on an absolute path, with a
    // continuation line.
    let table = &exhibit(&map, "tab:size").files[0];
    assert_eq!(table.producers.len(), 1);
    let producer = &table.producers[0];
    assert_eq!(
        (producer.script.as_str(), producer.line),
        ("code/03_regressions.do", 5)
    );
    assert_eq!(producer.matched, "path");
    assert!(producer.statement.starts_with("esttab m1 m2 using"));
    assert!(!producer.statement.contains("///"));
    // A call over several lines, through a variable.
    let figure = &exhibit(&map, "fig:event").files[0];
    assert_eq!(
        (
            figure.producers[0].script.as_str(),
            figure.producers[0].line,
            figure.producers[0].matched.as_str()
        ),
        ("code/05_event_study.R", 5, "path")
    );
    // A loop: the file name has a run-time part.
    let looped = &exhibit(&map, "fig:placebo_test").files[0];
    assert_eq!(looped.producers[0].matched, "pattern");
    assert_eq!(looped.producers[0].script, "code/06_leave_one_out.do");
    // Nothing writes the map.
    let drawn = exhibit(&map, "fig:map");
    assert!(drawn.files[0].producers.is_empty());
    assert_eq!(drawn.state.state, "not_in_code");
}

#[test]
fn ignores_code_in_comments() {
    let map = map_of(&project());
    let writes: Vec<&str> = map
        .scripts
        .iter()
        .flat_map(|script| script.writes.iter().map(|link| link.path.as_str()))
        .collect();
    assert!(!writes
        .iter()
        .any(|path| path.contains("never") || path.contains("old")));
    assert!(writes.contains(&"data/derived/panel.dta"));
}

#[test]
fn reads_the_run_order_and_each_scripts_inputs() {
    let map = map_of(&project());
    assert_eq!(map.roles.main_script.as_deref(), Some("code/00_master.do"));
    let script = |path: &str| {
        map.scripts
            .iter()
            .find(|script| script.path == path)
            .unwrap()
    };
    assert_eq!(script("code/00_globals.do").order, Some(0));
    assert_eq!(script("code/01_build_panel.do").order, Some(1));
    assert_eq!(script("code/03_regressions.do").order, Some(2));
    assert_eq!(script("code/06_leave_one_out.do").order, Some(3));
    assert_eq!(script("code/05_event_study.R").order, None);
    let reads: Vec<&str> = script("code/01_build_panel.do")
        .reads
        .iter()
        .map(|link| link.path.as_str())
        .collect();
    assert_eq!(
        reads,
        ["data/raw/call_reports.dta", "data/raw/compustat.dta"]
    );
    // Stata adds `.dta`.
    assert_eq!(
        script("code/06_leave_one_out.do").reads[0].path,
        "data/derived/panel.dta"
    );
    assert_eq!(
        script("code/05_event_study.R").reads[0].path,
        "data/derived/panel.dta"
    );
}

fn times(pairs: &[(&str, u64)]) -> Context {
    Context {
        changed: pairs
            .iter()
            .map(|(path, minutes)| {
                let changed = Changed {
                    file_ms: minutes * 60_000,
                    commit_ms: None,
                };
                ((*path).to_owned(), changed)
            })
            .collect(),
        ..Context::default()
    }
}

#[test]
fn says_which_exhibits_are_behind_and_why() {
    let memory = memory(&project());
    let context = times(&[
        ("data/raw/call_reports.dta", 10),
        ("data/raw/compustat.dta", 10),
        ("code/01_build_panel.do", 20),
        ("code/03_regressions.do", 30),
        ("code/06_leave_one_out.do", 30),
        ("output/figures/leave_west.pdf", 40),
        ("output/figures/event_study.pdf", 40),
        // The panel was rebuilt after the leave-one-out figure was drawn.
        ("data/derived/panel.dta", 50),
        ("output/tables/t3_size.tex", 60),
        // The event study script changed after its figure was written.
        ("code/05_event_study.R", 70),
    ]);
    let (map, _) = read_with(&memory, &context);
    let table = exhibit(&map, "tab:size");
    assert_eq!(table.state.state, "current");
    assert_eq!(table.state.written_ms, Some(60 * 60_000));
    let event = exhibit(&map, "fig:event");
    assert_eq!(event.state.state, "behind_script");
    assert_eq!(
        event.state.because.as_deref(),
        Some("code/05_event_study.R")
    );
    assert_eq!(event.state.basis.as_deref(), Some("file_times"));
    // A loop writes the leave-one-out figure under a file-name pattern, which
    // cannot say which run wrote this file or whether one still does.
    let leave = exhibit(&map, "fig:placebo_test");
    assert_eq!(leave.files[0].producers[0].matched, "pattern");
    assert_eq!(leave.state.state, "unknown");
    assert_eq!(leave.state.written_ms, Some(40 * 60_000));
}

#[test]
fn data_behind_its_own_script_puts_exhibits_behind() {
    let memory = memory(&project());
    let context = times(&[
        ("data/derived/panel.dta", 10),
        ("code/03_regressions.do", 20),
        ("output/tables/t3_size.tex", 30),
        // The script that builds the panel changed; the panel was not rebuilt.
        ("code/01_build_panel.do", 40),
    ]);
    let (map, _) = read_with(&memory, &context);
    let table = exhibit(&map, "tab:size");
    assert_eq!(table.state.state, "behind_data");
    assert_eq!(
        table.state.upstream["code/01_build_panel.do"],
        "data/derived/panel.dta"
    );
    assert_eq!(
        table.state.because.as_deref(),
        Some("code/01_build_panel.do")
    );
}

#[test]
fn without_times_nothing_is_called_behind() {
    let map = map_of(&project());
    assert_eq!(exhibit(&map, "tab:size").state.state, "unknown");
}

#[test]
fn a_file_the_paper_includes_but_is_not_there_is_missing() {
    let mut files = project();
    files.retain(|(path, _)| *path != "output/figures/event_study.pdf");
    let map = map_of(&files);
    let event = exhibit(&map, "fig:event");
    assert!(!event.files[0].exists);
    assert_eq!(event.files[0].path, "paper/event_study.pdf");
    assert_eq!(event.state.state, "missing");
}

#[test]
fn collects_markers_from_the_paper_and_the_code() {
    let map = map_of(&project());
    let found: Vec<(&str, &str, &str, usize)> = map
        .markers
        .iter()
        .map(|marker| {
            (
                marker.kind.as_str(),
                marker.text.as_str(),
                marker.path.as_str(),
                marker.line,
            )
        })
        .collect();
    assert_eq!(
        found,
        [
            ("TODO", "cite the new survey", "paper/main.tex", 14),
            (
                "FIXME",
                "cluster at the holding-company level",
                "code/03_regressions.do",
                2
            ),
        ]
    );
    assert_eq!(map.markers[0].section.as_deref(), Some("s1"));
}

#[test]
fn lists_outputs_no_float_uses() {
    let map = map_of(&project());
    assert_eq!(map.unused_outputs, ["output/figures/placebo_old.pdf"]);
}

#[test]
fn describes_the_folders_layout() {
    let map = map_of(&project());
    assert_eq!(map.roles.code.len(), 1);
    assert_eq!(map.roles.code[0].path, "code");
    assert_eq!(map.roles.code[0].files, 6);
    assert_eq!(map.roles.code[0].languages["stata"], 5);
    let outputs: Vec<&str> = map
        .roles
        .outputs
        .iter()
        .map(|role| role.path.as_str())
        .collect();
    assert_eq!(outputs, ["figures", "output/figures", "output/tables"]);
    let data: Vec<&str> = map
        .roles
        .data
        .iter()
        .map(|role| role.path.as_str())
        .collect();
    assert_eq!(data, ["data/raw", "data/derived"]);
    assert_eq!(map.coverage.tex_files, 2);
    assert_eq!(map.coverage.code_files, 6);
    assert!(map.coverage.complete);
}

#[test]
fn parses_a_generated_table_into_cells() {
    let grid = tables::parse("t3_size.tex", TABLE).unwrap();
    assert_eq!(grid.columns, ["(1) Small", "(2) Large"]);
    let rows: Vec<(&str, usize, Vec<&str>)> = grid
        .rows
        .iter()
        .map(|row| {
            (
                row.label.as_str(),
                row.line,
                row.cells.iter().map(String::as_str).collect(),
            )
        })
        .collect();
    assert_eq!(
        rows,
        [
            ("Exposure", 0, vec!["-0.151", "-0.062"]),
            ("Exposure", 1, vec!["(0.021)", "(0.028)"]),
            ("Observations", 0, vec!["48,210", "51,377"]),
        ]
    );
    assert_eq!(tables::number("(0.021)").unwrap().digits, "0.021");
    assert_eq!(tables::number("48,210").unwrap().value, 48210.0);
    assert!(tables::number("Yes").is_none());
}

#[test]
fn ties_prose_numbers_to_the_cells_they_match() {
    let (map, grids) = read_with(&memory(&project()), &Context::default());
    assert!(grids.contains_key("output/tables/t3_size.tex"));
    let tied: Vec<(&str, &str, &str, &str)> = map
        .numbers
        .iter()
        .map(|note| {
            (
                note.value.as_str(),
                note.status.as_str(),
                note.row.as_str(),
                note.column.as_str(),
            )
        })
        .collect();
    // 0.143 matches nothing now, 0.5 is mathematics, and 0.062 and 48,210 are
    // cells of the table the paragraph cites.
    assert_eq!(
        tied,
        [
            ("0.062", "matches", "Exposure", "(2) Large"),
            ("48,210", "matches", "Observations", "(1) Small"),
        ]
    );
    assert_eq!(map.numbers[0].exhibit, exhibit(&map, "tab:size").id);
    assert_eq!(
        (map.numbers[0].path.as_str(), map.numbers[0].line),
        ("paper/sections/results.tex", 3)
    );
}

#[test]
fn flags_a_number_whose_cell_has_changed() {
    let memory = memory(&project());
    let earlier = tables::parse("t3_size.tex", &TABLE.replace("-0.151", "-0.143")).unwrap();
    let mut context = Context {
        earlier_tables: HashMap::from([("output/tables/t3_size.tex".to_owned(), vec![earlier])]),
        ..Context::default()
    };
    let (map, _) = read_with(&memory, &context);
    let changed: Vec<&NumberNote> = map
        .numbers
        .iter()
        .filter(|note| note.status == "changed")
        .collect();
    assert_eq!(changed.len(), 1);
    let note = changed[0];
    assert_eq!(note.value, "0.143");
    assert_eq!(note.now.as_deref(), Some("-0.151"));
    assert_eq!(
        (note.row.as_str(), note.column.as_str()),
        ("Exposure", "(1) Small")
    );
    assert_eq!(note.line, 3);
    // Changed numbers come first.
    assert_eq!(map.numbers[0].status, "changed");

    // Dismissed once, it stays away.
    context.dismissed = vec![note.key.clone()];
    let (map, _) = read_with(&memory, &context);
    assert!(map.numbers.iter().all(|note| note.status != "changed"));
}

#[test]
fn an_unchanged_table_flags_nothing() {
    let memory = memory(&project());
    let context = Context {
        earlier_tables: HashMap::from([(
            "output/tables/t3_size.tex".to_owned(),
            vec![tables::parse("t3_size.tex", TABLE).unwrap()],
        )]),
        ..Context::default()
    };
    let (map, _) = read_with(&memory, &context);
    assert!(map.numbers.iter().all(|note| note.status == "matches"));
}

#[test]
fn reads_python_and_julia_paths() {
    let map = map_of(&[
        (
            "paper.tex",
            r"\documentclass{article}\begin{document}
\begin{figure}\includegraphics{out/fig_dose.png}\caption{Dose}\label{f1}\end{figure}
\begin{table}\input{out/summary.tex}\caption{Summary}\label{t1}\end{table}
\begin{figure}\includegraphics{out/hist}\caption{Histogram}\label{f2}\end{figure}
\end{document}",
        ),
        ("out/fig_dose.png", "x"),
        ("out/summary.tex", "a & 1.5 \\\\"),
        ("out/hist.pdf", "x"),
        (
            "analysis/plots.py",
            r#"from pathlib import Path
OUT = Path(__file__).parent.parent / "out"
name = "dose"
fig.savefig(OUT / f"fig_{name}.png", dpi=300)
with open(OUT / "summary.tex", "w") as handle:
    handle.write(table.to_latex())
df = pd.read_csv("raw/panel.csv")
"#,
        ),
        (
            "analysis/hist.jl",
            r#"using Plots
outdir = joinpath("out")
savefig(p, joinpath(outdir, "hist.pdf"))
"#,
        ),
        ("raw/panel.csv", "a,b"),
    ]);
    let by = |label: &str| {
        let file = &exhibit(&map, label).files[0];
        (
            file.producers[0].script.clone(),
            file.producers[0].line,
            file.producers[0].matched.clone(),
        )
    };
    assert_eq!(
        by("f1"),
        ("analysis/plots.py".to_owned(), 4, "path".to_owned())
    );
    assert_eq!(
        by("t1"),
        ("analysis/plots.py".to_owned(), 5, "path".to_owned())
    );
    assert_eq!(
        by("f2"),
        ("analysis/hist.jl".to_owned(), 3, "path".to_owned())
    );
    let python = map
        .scripts
        .iter()
        .find(|script| script.language == "python")
        .unwrap();
    assert_eq!(python.reads[0].path, "raw/panel.csv");
}

#[test]
fn a_file_name_alone_is_a_weaker_match() {
    let map = map_of(&[
        (
            "main.tex",
            r"\documentclass{article}\begin{document}
\begin{table}\input{tables/t1}\caption{One}\label{t1}\end{table}
\end{document}",
        ),
        ("tables/t1.tex", "a & 1.5 \\\\"),
        (
            "code/make.R",
            "out <- Sys.getenv(\"OUT\")\nwriteLines(lines, file.path(out, \"t1.tex\"))\n",
        ),
    ]);
    let producer = &exhibit(&map, "t1").files[0].producers[0];
    assert_eq!(producer.matched, "file_name");
}

#[test]
fn chooses_the_paper_among_several_documents() {
    let article = r"\documentclass{article}\begin{document}Text.\end{document}";
    let map = map_of(&[
        (
            "slides/talk.tex",
            r"\documentclass{beamer}\begin{document}Talk.\end{document}",
        ),
        ("response/letter.tex", article),
        ("paper/draft.tex", article),
        (
            "paper/figure.tex",
            r"\documentclass{standalone}\begin{document}x\end{document}",
        ),
        ("notes.tex", "Not a document."),
    ]);
    let paper = map.paper.unwrap();
    assert_eq!(paper.root, "paper/draft.tex");
    assert_eq!(paper.others, ["response/letter.tex"]);
    assert_eq!(map.roles.slides, ["slides/talk.tex"]);
}

#[test]
fn a_named_root_wins() {
    let article = r"\documentclass{article}\begin{document}Text.\end{document}";
    let memory = memory(&[("main.tex", article), ("appendix/online.tex", article)]);
    let context = Context {
        root: Some("appendix/online.tex".into()),
        ..Context::default()
    };
    let (map, _) = read_with(&memory, &context);
    assert_eq!(map.paper.unwrap().root, "appendix/online.tex");
}

#[test]
fn a_folder_without_a_paper_still_lists_its_code() {
    let map = map_of(&[
        ("code/run.py", "df.to_csv(\"out.csv\")\n"),
        ("readme.md", "hello"),
    ]);
    assert_eq!(map.state, "no_paper");
    assert!(map.paper.is_none());
    assert_eq!(map.scripts.len(), 1);
    assert_eq!(map_of(&[]).state, "empty");
}

#[test]
fn a_generated_file_that_holds_its_own_float_is_the_exhibit() {
    let map = map_of(&[
        (
            "main.tex",
            r"\documentclass{article}\begin{document}
\section{Results}
\input{out/t2}
\end{document}",
        ),
        (
            "out/t2.tex",
            r"\begin{table}\caption{Main}\label{t2}
\begin{tabular}{lc} Effect & 0.25 \\ \end{tabular}
\end{table}",
        ),
        ("make.do", "esttab using out/t2.tex, replace\n"),
    ]);
    let table = exhibit(&map, "t2");
    assert_eq!(table.files[0].path, "out/t2.tex");
    assert_eq!(table.files[0].producers[0].script, "make.do");
    assert_eq!(table.section.as_deref(), Some("s1"));
}

#[test]
fn a_missing_include_stops_the_reference_check() {
    let map = map_of(&[(
        "main.tex",
        r"\documentclass{article}\begin{document}
\input{sections/missing}
See \ref{somewhere}.
\end{document}",
    )]);
    assert!(map.references.is_empty());
}

#[test]
fn glob_and_distance() {
    assert!(paths::glob("leave_*.pdf", "leave_west.pdf"));
    assert!(paths::glob("fig_*_*.png", "fig_a_b.png"));
    assert!(!paths::glob("leave_*.pdf", "leave_west.png"));
    assert!(paths::glob("t1.tex", "t1.tex"));
    assert!(!paths::glob("t1.tex", "t11.tex"));
    assert_eq!(paths::distance("fig:event", "fig:evnt", 3), 1);
    assert_eq!(
        paths::normalize("paper/../output/./t.tex").as_deref(),
        Some("output/t.tex")
    );
    assert_eq!(paths::normalize("../t.tex"), None);
    assert_eq!(paths::normalize("C:/x/t.tex"), None);
}

fn committed(pairs: &[(&str, u64, Option<u64>)]) -> Context {
    Context {
        changed: pairs
            .iter()
            .map(|(path, file, commit)| {
                let changed = Changed {
                    file_ms: file * 60_000,
                    commit_ms: commit.map(|minutes| minutes * 60_000),
                };
                ((*path).to_owned(), changed)
            })
            .collect(),
        ..Context::default()
    }
}

#[test]
fn after_a_checkout_commit_times_decide() {
    let memory = memory(&project());
    // Every file was written by the same checkout, at minute 500.
    let context = committed(&[
        ("code/03_regressions.do", 500, Some(30)),
        ("output/tables/t3_size.tex", 500, Some(60)),
        ("output/figures/event_study.pdf", 500, Some(40)),
        ("code/05_event_study.R", 500, Some(70)),
    ]);
    let (map, _) = read_with(&memory, &context);
    assert_eq!(exhibit(&map, "tab:size").state.state, "current");
    assert_eq!(
        exhibit(&map, "tab:size").state.basis.as_deref(),
        Some("git")
    );
    let event = exhibit(&map, "fig:event");
    assert_eq!(event.state.state, "behind_script");
    assert_eq!(event.state.because_ms, Some(70 * 60_000));
    assert_eq!(event.state.written_ms, Some(40 * 60_000));
    assert_eq!(event.state.basis.as_deref(), Some("git"));
}

#[test]
fn a_result_rewritten_after_an_edit_is_current_whatever_its_commit() {
    let memory = memory(&project());
    // The script is being edited; the figure was drawn again afterwards and
    // came out the same, so Git still counts it as its old commit.
    let context = committed(&[
        ("code/05_event_study.R", 600, None),
        ("output/figures/event_study.pdf", 610, Some(40)),
    ]);
    let (map, _) = read_with(&memory, &context);
    let event = exhibit(&map, "fig:event");
    assert_eq!(event.state.state, "current");
    assert_eq!(event.state.basis.as_deref(), Some("file_times"));
}

#[test]
fn times_can_be_added_after_the_first_reading() {
    let memory = memory(&project());
    let (mut map, _) = read_with(&memory, &Context::default());
    let asked = timed_paths(&map);
    for path in [
        "code/05_event_study.R",
        "output/figures/event_study.pdf",
        "data/derived/panel.dta",
        "output/tables/t3_size.tex",
    ] {
        assert!(
            asked.iter().any(|asked| asked == path),
            "{path} is not asked for"
        );
    }
    assert!(!asked.iter().any(|path| path.ends_with("main.tex")));
    let context = times(&[
        ("output/figures/event_study.pdf", 40),
        ("code/05_event_study.R", 70),
    ]);
    assess(&mut map, &context);
    let event = exhibit(&map, "fig:event");
    assert_eq!(event.state.state, "behind_script");
    assert_eq!(event.files[0].changed_ms, Some(40 * 60_000));
    let script = map
        .scripts
        .iter()
        .find(|script| script.path == "code/05_event_study.R")
        .unwrap();
    assert_eq!(script.changed_ms, Some(70 * 60_000));
}

#[test]
fn broken_and_unusual_text_is_read_without_panicking() {
    let pieces = [
        r"\documentclass{article}",
        r"\begin{document}",
        r"\section{Résumé — naïve “quotes” 日本語",
        r"\section[short]{Ünïcode \textbf{bold}}",
        r"\begin{table}\caption{Größe $\beta",
        r"\label{tab:π}\input{out/tä}",
        r"\end{table}",
        r"\begin{figure}\includegraphics[width=\textwidth]{fig/é.pdf",
        r"See \ref{ and \cref{tab:π,} 4.1\% of 1,234 banks $x_1 = 0.5",
        "% TODO — naïve",
        r"\todo{überprüfen",
        r"\input{",
        r"\end{document}",
        "\\",
        "{{{{",
        "}}}}",
        "$$",
        "\u{feff}",
        "\r\n",
    ];
    let code = [
        "esttab using \"out/tä.tex\", replace ///",
        "global out \"$root/résultats",
        "ggsave(file.path(out, \"é.pdf\"",
        "df.to_csv(f\"{out}/tä_{year}.csv\"",
        "save `tmp', replace /* never closed",
        "#delimit ;",
        "x = \"\"\"",
        "'",
        "`",
    ];
    // Every prefix order of a few pieces, so each construct is cut off by each other.
    for skip in 0..pieces.len() {
        let tex: String = pieces
            .iter()
            .cycle()
            .skip(skip)
            .take(pieces.len())
            .flat_map(|piece| [*piece, "\n"])
            .collect();
        let script: String = code
            .iter()
            .cycle()
            .skip(skip % code.len())
            .take(code.len())
            .flat_map(|line| [*line, "\n"])
            .collect();
        let table = r"\begin{tabular}{lc}
Größe & 0,5é \\
 & (0.1)** \\ \multicolumn{2
";
        let map = map_of(&[
            ("main.tex", &tex),
            ("out/tä.tex", table),
            ("fig/é.pdf", ""),
            ("a.do", &script),
            ("b.R", &script),
            ("c.py", &script),
            ("d.jl", &script),
            ("e.m", &script),
            ("data.csv", "a,b\n\"1,5\n"),
        ]);
        assert!(matches!(map.state.as_str(), "ready" | "no_paper"));
        // Cut the text at every byte that starts a character.
        for cut in (0..tex.len())
            .filter(|at| tex.is_char_boundary(*at))
            .step_by(7)
        {
            let end = (0..=table.len().min(cut))
                .rev()
                .find(|at| table.is_char_boundary(*at))
                .unwrap_or(0);
            map_of(&[("main.tex", &tex[..cut]), ("out/tä.tex", &table[..end])]);
        }
    }
}

#[test]
fn restates_the_map_as_checks() {
    let memory = memory(&project());
    let context = times(&[
        ("code/03_regressions.do", 30),
        ("output/tables/t3_size.tex", 60),
        ("output/figures/event_study.pdf", 40),
        ("code/05_event_study.R", 70),
    ]);
    let (map, _) = read_with(&memory, &context);
    let found = checks::from_map(&map);
    let by_id = |id: &str| {
        found
            .iter()
            .find(|check| check.id == id)
            .unwrap_or_else(|| panic!("no {id}"))
    };
    assert_eq!(by_id("references").status, "attention");
    assert_eq!(by_id("references").group, "manuscript");
    assert_eq!(by_id("markers").status, "info");
    let behind = by_id("behind");
    assert_eq!(behind.status, "attention");
    assert_eq!(behind.evidence.len(), 1);
    assert_eq!(
        behind.evidence[0].path.as_deref(),
        Some("code/05_event_study.R")
    );
    assert!(behind.evidence[0].text.starts_with("Figure "));
    assert_eq!(by_id("numbers").status, "pass");
    assert!(checks::from_map(&map_of(&[("run.py", "x = 1\n")])).is_empty());
}

#[test]
fn takes_the_replication_checks_as_they_are() {
    let report = serde_json::json!({"checks": [
        {"id": "absolute_paths", "label": "Paths", "status": "fail", "detail": "C:/Users."},
        {"id": "seeds", "label": "Random seeds", "status": "pass", "detail": "Set.",
         "locations": [{"path": "a.do", "line": 3, "snippet": "set seed 1"}]},
    ]});
    let found = checks::from_replication(&report);
    assert_eq!(found.len(), 2);
    assert_eq!(
        (found[0].id.as_str(), found[0].status.as_str()),
        ("replication_absolute_paths", "attention")
    );
    assert_eq!(found[1].evidence[0].line, Some(3));
    assert!(found.iter().all(|check| check.group == "replication"));
}

#[test]
fn leaves_out_the_deposit_files_a_paper_does_not_need() {
    let report = serde_json::json!({"checks": [
        {"id": "readme_present", "label": "README", "status": "fail", "detail": "None."},
        {"id": "readme_sections", "label": "README sections", "status": "warn", "detail": "Few."},
        {"id": "license", "label": "License file", "status": "warn", "detail": "None."},
        {"id": "seeds", "label": "Random seeds", "status": "pass", "detail": "Set."},
    ]});
    let ids: Vec<String> = checks::from_replication(&report)
        .into_iter()
        .map(|check| check.id)
        .collect();
    assert_eq!(ids, ["replication_seeds"]);
}

#[test]
fn names_each_line_of_the_paper_by_its_section() {
    let map = map_of(&project());
    let extents: Vec<(&str, usize, usize, &str)> = map
        .extents
        .iter()
        .map(|extent| {
            (
                extent.path.as_str(),
                extent.from,
                extent.to,
                extent.section.as_str(),
            )
        })
        .collect();
    // The title and abstract come before any section, and the generated
    // table the results include is not text of theirs.
    assert_eq!(
        extents,
        [
            ("paper/main.tex", 13, 16, "s1"),
            ("paper/main.tex", 17, 18, "s2"),
            ("paper/sections/results.tex", 1, 28, "s2"),
            ("paper/main.tex", 19, 22, "s4"),
            ("paper/main.tex", 23, 30, "s5"),
        ]
    );
}

mod choosing;
mod code_paths;
mod discussed;
mod quarto;
mod theory;
mod word;

#[test]
fn auxiliary_labels_do_not_mask_removals() {
    let map = map_of(&[
        (
            "main.tex",
            r"\documentclass{article}\begin{document}\ref{sec:gone}\end{document}",
        ),
        ("main.aux", r"\newlabel{sec:gone}{{1}{1}}"),
    ]);
    assert_eq!(map.references[0].label, "sec:gone");
}
#[test]
fn freshness_follows_indirect_calls_and_stops_at_cycles() {
    let inputs = memory(&[
        (
            "main.tex",
            r"\documentclass{article}\begin{document}\begin{table}\caption{Results}\label{tab:a}\input{out/t.tex}\end{table}\end{document}",
        ),
        ("out/t.tex", "hello"),
        (
            "analysis.R",
            "source(\"helper.R\")\nwriteLines(\"hello\",\"out/t.tex\")\n",
        ),
        ("helper.R", "source(\"settings.R\")\n"),
        ("settings.R", "source(\"helper.R\")\nseed <- 123\n"),
    ]);
    let map = read_with(
        &inputs,
        &times(&[
            ("out/t.tex", 90),
            ("analysis.R", 10),
            ("helper.R", 20),
            ("settings.R", 200),
        ]),
    )
    .0;
    assert_eq!(map.exhibits[0].state.because.as_deref(), Some("settings.R"));
}
