//! Paths in scripts: Stata statements over several lines, and the variables a
//! path is built from.

use super::*;

/// The example project with some of its scripts rewritten.
fn rewritten(scripts: &[(&str, &'static str)]) -> Vec<(&'static str, &'static str)> {
    project()
        .into_iter()
        .map(
            |(path, text)| match scripts.iter().find(|(name, _)| *name == path) {
                Some((_, new)) => (path, *new),
                None => (path, text),
            },
        )
        .collect()
}

/// The project files a script reads.
fn read_by<'a>(map: &'a ProjectMap, path: &str) -> Vec<&'a str> {
    map.scripts
        .iter()
        .find(|script| script.path == path)
        .unwrap_or_else(|| panic!("no script {path}"))
        .reads
        .iter()
        .map(|link| link.path.as_str())
        .collect()
}

/// What the code reader finds in some scripts, with no paper to match.
fn scanned(files: &[(&str, &str)]) -> code::Scan {
    let memory = memory(files);
    let reader = |path: &str| memory.text.get(path).cloned();
    let folder = Folder {
        files: &memory.files,
        read: &reader,
    };
    code::scan(&folder, &mut Coverage::default())
}

/// What a script writes, as each target's line and shape.
fn written_by(scan: &code::Scan, path: &str) -> Vec<(usize, code::Shape)> {
    scan.scripts
        .iter()
        .find(|script| script.path == path)
        .unwrap_or_else(|| panic!("no script {path}"))
        .writes
        .iter()
        .map(|target| (target.line, target.shape.clone()))
        .collect()
}

/// `using` after a `///` break, as long `esttab` lines are often written.
const REGRESSIONS_BROKEN: &str = r#"use "data/derived/panel.dta", clear
reghdfe inv exposure, absorb(firm quarter)
esttab m1 m2 ///
    using "$tables/t3_size.tex", replace booktabs
"#;

const BUILD_BROKEN: &str = r#"use "data/raw/call_reports.dta", clear
merge 1:1 bank quarter ///
    using "data/raw/compustat.dta"
save "data/derived/panel.dta", replace
"#;

/// `use` with a list of variables: the file comes after `using`, and the
/// first variable is not a file.
const LEAVE_BROKEN: &str = r#"use firm quarter exposure ///
    using data/derived/panel, clear
foreach region in west south {
    coefplot, vertical
    graph export "$figs/leave_`region'.pdf", replace
}
"#;

#[test]
fn finds_a_using_on_the_line_after_a_break() {
    let files = rewritten(&[
        ("code/03_regressions.do", REGRESSIONS_BROKEN),
        ("code/01_build_panel.do", BUILD_BROKEN),
        ("code/06_leave_one_out.do", LEAVE_BROKEN),
    ]);
    let map = map_of(&files);
    let table = exhibit(&map, "tab:size");
    assert_ne!(table.state.state, "not_in_code");
    assert_eq!(table.files[0].producers.len(), 1);
    let producer = &table.files[0].producers[0];
    // At the line the statement starts on.
    assert_eq!(
        (
            producer.script.as_str(),
            producer.line,
            producer.matched.as_str()
        ),
        ("code/03_regressions.do", 3, "path")
    );
    assert!(producer.statement.starts_with("esttab m1 m2 using"));
    assert_eq!(
        read_by(&map, "code/01_build_panel.do"),
        ["data/raw/call_reports.dta", "data/raw/compustat.dta"]
    );
    assert_eq!(
        read_by(&map, "code/06_leave_one_out.do"),
        ["data/derived/panel.dta"]
    );
}

/// Under `#delimit ;` a statement runs to its semicolon, over any lines.
const REGRESSIONS_DELIMITED: &str = r#"#delimit ;
use "data/derived/panel.dta", clear;
reghdfe inv exposure,
    absorb(firm quarter);
esttab m1 m2
    using "$tables/t3_size.tex",
    replace booktabs;
#delimit cr
"#;

#[test]
fn reads_a_statement_under_delimit_over_several_lines() {
    let files = rewritten(&[("code/03_regressions.do", REGRESSIONS_DELIMITED)]);
    let map = map_of(&files);
    let producers = &exhibit(&map, "tab:size").files[0].producers;
    assert_eq!(producers.len(), 1);
    assert_eq!(
        (producers[0].script.as_str(), producers[0].line),
        ("code/03_regressions.do", 5)
    );
    assert!(producers[0].statement.starts_with("esttab m1 m2 using"));
    assert_eq!(
        read_by(&map, "code/03_regressions.do"),
        ["data/derived/panel.dta"]
    );
}

/// Two statements of one `#delimit ;` group, on different lines. Counted from
/// where the group began, the second would land inside the two-byte `é`.
const DELIMITED_GROUP: &str = r#"#delimit ;
di "é"
;     esttab m1 m2
    using "$tables/t3_size.tex", replace;
#delimit cr
"#;

#[test]
fn a_statement_under_delimit_is_found_at_its_own_line() {
    let files = rewritten(&[("code/03_regressions.do", DELIMITED_GROUP)]);
    let map = map_of(&files);
    let producers = &exhibit(&map, "tab:size").files[0].producers;
    assert_eq!(producers.len(), 1);
    assert_eq!(
        (producers[0].script.as_str(), producers[0].line),
        ("code/03_regressions.do", 3)
    );
}

#[test]
fn a_files_own_paths_come_before_the_shared_ones() {
    // Read alone, `tables.R` gives `out` an unknown folder, and that is the
    // value every file shares. Read again with `root` known, its own `out`
    // must feed its `tab`, and its own `tab` the call that writes it. Stata
    // macros work the same way.
    let scan = scanned(&[
        ("code/paths.R", "root <- \"analysis\"\n"),
        (
            "code/tables.R",
            r#"out <- file.path(root, "tables")
tab <- file.path(out, "t1.tex")
writeLines(lines, tab)
"#,
        ),
        ("code/figures.R", "ggsave(file.path(out, \"f1.pdf\"))\n"),
        ("code/globals.do", "global root \"analysis\"\n"),
        (
            "code/tables.do",
            r#"global out "$root/tables"
local tab "$out/t2.tex"
esttab using "`tab'", replace
"#,
        ),
        ("code/figures.do", "graph export \"$out/f2.pdf\"\n"),
    ]);
    assert_eq!(
        written_by(&scan, "code/tables.R"),
        [(3, code::Shape::Path("analysis/tables/t1.tex".into()))]
    );
    assert_eq!(
        written_by(&scan, "code/tables.do"),
        [(3, code::Shape::Path("analysis/tables/t2.tex".into()))]
    );
    // A file that sets no `out` of its own sees the shared one.
    assert_eq!(
        written_by(&scan, "code/figures.R"),
        [(1, code::Shape::Tail("tables/f1.pdf".into()))]
    );
    assert_eq!(
        written_by(&scan, "code/figures.do"),
        [(1, code::Shape::Tail("tables/f2.pdf".into()))]
    );
}

#[test]
fn a_ratio_is_not_kept_as_a_path() {
    // `out` is a folder in one script and a quotient in another. The
    // quotient is not a second value for the folder.
    let scan = scanned(&[
        (
            "code/config.R",
            r#"out <- "output/tables"
home_dir <- paste0(home, "/")
"#,
        ),
        ("code/helpers.R", "out <- estimate / std_error\n"),
        (
            "code/tables.R",
            r#"writeLines(lines, file.path(out, "t1.tex"))
writeLines(lines, paste0(home_dir, "t2.tex"))
"#,
        ),
    ]);
    assert_eq!(
        written_by(&scan, "code/tables.R"),
        [
            (1, code::Shape::Path("output/tables/t1.tex".into())),
            // A folder not known until the run is still a folder.
            (2, code::Shape::Tail("t2.tex".into())),
        ]
    );
}

#[test]
fn stata_estimate_exports() {
    for &(source, line) in crate::stata::EXPORT_CASES {
        let scan = scanned(&[("tables.do", source)]);
        let expected: Vec<_> = line
            .into_iter()
            .map(|n| (n, code::Shape::Path("table.tex".into())))
            .collect();
        assert_eq!(written_by(&scan, "tables.do"), expected, "{source}");
    }
}

#[test]
fn an_unrelated_script_with_the_same_output_suffix_does_not_date_a_table() {
    let inputs = memory(&[
        (
            "main.tex",
            r"\documentclass{article}\begin{document}
\begin{table}
\caption{Main estimates}\label{tab:test}\input{final/tables/t.tex}
\end{table}
\end{document}",
        ),
        ("final/tables/t.tex", TABLE),
        ("pilot/tables/t.tex", TABLE),
        ("fit.R", r#"writeLines(x,"final/tables/t.tex")"#),
        ("pilot.R", r#"writeLines(x,"pilot/tables/t.tex")"#),
    ]);
    let (map, _) = read_with(
        &inputs,
        &times(&[("fit.R", 10), ("final/tables/t.tex", 20), ("pilot.R", 30)]),
    );
    let table = exhibit(&map, "tab:test");
    assert_eq!(table.files[0].producers.len(), 1);
    assert_eq!(table.files[0].producers[0].script, "fit.R");
    assert_eq!(table.state.state, "current");
}

#[test]
fn ambiguous_output_suffixes_name_neither_table() {
    let map = map_of(&[
        (
            "main.tex",
            r"\documentclass{article}\begin{document}
\begin{table}\caption{Main estimates}\label{tab:test}\input{final/tables/t.tex}\end{table}
\end{document}",
        ),
        ("final/tables/t.tex", TABLE),
        ("pilot/tables/t.tex", TABLE),
        ("fit.R", r#"writeLines(x,"tables/t.tex")"#),
    ]);
    let table = exhibit(&map, "tab:test");
    assert!(table.files[0].producers.is_empty());
    assert!(map.scripts[0].writes.is_empty());
    assert_eq!(table.state.state, "not_in_code");
}

/// A paper with one figure per path, each labelled by its file's stem.
fn figures_paper(paths: &[&str]) -> String {
    let mut paper =
        String::from("\\documentclass{article}\\usepackage{graphicx}\\begin{document}\n");
    for path in paths {
        let stem = path.rsplit('/').next().unwrap().split('.').next().unwrap();
        paper.push_str(&format!(
            "\\begin{{figure}}\\includegraphics{{{path}}}\\caption{{A figure}}\\label{{fig:{stem}}}\\end{{figure}}\n"
        ));
    }
    paper + "\\end{document}"
}

#[test]
fn a_looped_name_with_no_literal_part_claims_no_file() {
    let paper = figures_paper(&["figures/wage.pdf", "figures/diagram.pdf"]);
    let inputs = memory(&[
        ("main.tex", paper.as_str()),
        ("figures/wage.pdf", "%PDF"),
        ("figures/diagram.pdf", "%PDF"),
        ("data/panel.dta", "x"),
        ("code/old.do", "display 1"),
        (
            "figures.do",
            "foreach v in wage hours {\n    graph export \"figures/`v'.pdf\", replace\n}\nuse \"data/`f'.dta\", clear\ndo \"code/`step'.do\"\n",
        ),
    ]);
    let (map, _) = read_with(
        &inputs,
        &times(&[
            ("figures/diagram.pdf", 10),
            ("figures/wage.pdf", 10),
            ("data/panel.dta", 20),
            ("code/old.do", 20),
            // The loop changed after both figures were made.
            ("figures.do", 30),
        ]),
    );
    let diagram = exhibit(&map, "fig:diagram");
    assert!(diagram.files[0].producers.is_empty());
    assert_eq!(diagram.state.state, "not_in_code");
    let script = map
        .scripts
        .iter()
        .find(|script| script.path == "figures.do")
        .unwrap();
    assert!(script.writes.is_empty());
    assert!(script.reads.is_empty());
    assert!(script.calls.is_empty());
}

#[test]
fn a_looped_name_stays_in_its_own_folder() {
    let paper = figures_paper(&["final/figs/fig_1.pdf"]);
    let inputs = memory(&[
        ("main.tex", paper.as_str()),
        ("final/figs/fig_1.pdf", "%PDF"),
        ("pilot/figs/fig_1.pdf", "%PDF"),
        ("final/data/raw_a.dta", "x"),
        ("pilot/data/raw_a.dta", "x"),
        (
            "final/code/figures.do",
            "use \"../data/raw_`s'.dta\", clear\ngraph export \"../figs/fig_`i'.pdf\", replace\n",
        ),
        (
            "pilot/code/figures.do",
            "graph export \"../figs/fig_`i'.pdf\", replace\n",
        ),
        (
            "everywhere.do",
            "graph export \"figs/fig_`i'.pdf\", replace\n",
        ),
    ]);
    let (map, _) = read_with(
        &inputs,
        &times(&[
            ("final/code/figures.do", 10),
            ("final/figs/fig_1.pdf", 20),
            ("pilot/code/figures.do", 30),
        ]),
    );
    let figure = exhibit(&map, "fig:fig_1");
    let producers: Vec<&str> = figure.files[0]
        .producers
        .iter()
        .map(|producer| producer.script.as_str())
        .collect();
    // `figs/` ends two folders, so the script that names only it means neither.
    assert_eq!(producers, ["final/code/figures.do"]);
    assert_eq!(figure.files[0].producers[0].matched, "pattern");
    // A pattern cannot say which run wrote the file.
    assert_eq!(figure.state.state, "unknown");
    assert_eq!(
        read_by(&map, "final/code/figures.do"),
        ["final/data/raw_a.dta"]
    );
    let writes = |path: &str| -> Vec<String> {
        map.scripts
            .iter()
            .find(|script| script.path == path)
            .unwrap()
            .writes
            .iter()
            .map(|link| link.path.clone())
            .collect()
    };
    assert_eq!(writes("pilot/code/figures.do"), ["pilot/figs/fig_1.pdf"]);
    assert!(writes("everywhere.do").is_empty());
}
