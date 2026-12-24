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

/// The first file each one-line script writes, or `-`.
fn first_write(language: &str, source: &str) -> String {
    let scan = scanned(&[(language, source)]);
    match written_by(&scan, language).first() {
        Some((_, code::Shape::Path(path) | code::Shape::Tail(path))) => path.clone(),
        Some((_, code::Shape::Pattern { folder, name })) => format!("{folder}/{name}"),
        None => "-".into(),
    }
}

#[test]
fn stata_adds_the_extension_a_command_leaves_out() {
    for (source, written) in [
        (
            "esttab using \"tables/t1\", booktabs replace",
            "tables/t1.tex",
        ),
        ("outreg2 using tables/t1, tex replace", "tables/t1.tex"),
        (
            "outreg2 [m1 m2] using tables/t1, tex(frag)",
            "tables/t1.tex",
        ),
        ("texsave * using \"tables/t1\", replace", "tables/t1.tex"),
        ("esttab using \"tables/t1\", rtf", "tables/t1.rtf"),
        ("export delimited id year using \"x\"", "x.csv"),
        ("export excel using x, replace", "x.xls"),
        ("putdocx save \"out/a\", replace", "out/a.docx"),
        ("estimates save est/m1, replace", "est/m1.ster"),
        // The title names an option, and `fragment` alone adds nothing.
        ("esttab using \"tables/t1\", title(\"tex\") fragment", "-"),
        ("estout using tables/t1, replace", "-"),
    ] {
        assert_eq!(first_write("t.do", source), written, "{source}");
    }
}

#[test]
fn stata_commands_that_name_their_file_after_other_words() {
    for (source, written) in [
        ("export delimited id year using \"x.csv\", replace", "x.csv"),
        ("export delimited \"x.csv\", replace", "x.csv"),
        (
            "export excel id if inlist(year, 2000, 2001) using \"x.xlsx\", replace",
            "x.xlsx",
        ),
        ("file open fh using \"n.tex\", write replace", "n.tex"),
        ("listtab a b using \"t.tex\", replace", "t.tex"),
        ("balancetable t x using \"t.tex\", replace", "t.tex"),
        ("iebaltab x, grpvar(t) savetex(\"t.tex\")", "t.tex"),
        ("qui: graph export \"f.pdf\"", "f.pdf"),
        ("file open fh using \"n.tex\", read", "-"),
    ] {
        assert_eq!(first_write("t.do", source), written, "{source}");
    }
}

#[test]
fn python_and_r_calls_that_write_a_file() {
    for (language, source, written) in [
        (
            "t.py",
            "OUT = \"out\"\n(OUT / \"t.tex\").write_text(s)",
            "out/t.tex",
        ),
        ("t.py", "Path(\"t.tex\").write_text(df.to_latex())", "t.tex"),
        (
            "t.py",
            "path = Path(\"out\") / \"t.tex\"\npath.write_text(s)",
            "out/t.tex",
        ),
        (
            "t.py",
            "OUT = Path(\"out\")\nOUT.joinpath(\"t.tex\").write_text(s)",
            "out/t.tex",
        ),
        (
            "t.py",
            "OUT = Path(\"out\")\nwith (OUT / \"t.tex\").open(\"w\") as f:\n    f.write(s)",
            "out/t.tex",
        ),
        (
            "t.py",
            "with (OUT / \"t.tex\").open() as f:\n    s = f",
            "-",
        ),
        ("t.py", "s = Path(\"t.tex\").read_text()", "-"),
        (
            "t.py",
            "Path(\"t.tex\").with_suffix(\".csv\").write_text(s)",
            "-",
        ),
        ("t.R", "cowplot::save_plot(\"f.pdf\", p)", "f.pdf"),
        ("t.R", "ragg::agg_png(\"f.png\")", "f.png"),
        ("t.R", "readr::write_file(tab, \"t.tex\")", "t.tex"),
        ("t.R", "rio::export(d, \"d.csv\")", "d.csv"),
        ("t.R", "fixest::esttex(m, file = \"t.tex\")", "t.tex"),
        ("t.R", "CairoPDF(\"f.pdf\")", "f.pdf"),
        ("t.py", "pf.etable([m], file_name=\"t.tex\")", "t.tex"),
    ] {
        assert_eq!(first_write(language, source), written, "{source}");
    }
}

#[test]
fn a_script_that_was_not_read_leaves_a_table_not_compared() {
    let files = [
        (
            "main.tex",
            r"\documentclass{article}\begin{document}
\begin{table}\caption{Main}\label{tab:t}\input{t.tex}\end{table}
\end{document}",
        ),
        ("t.tex", TABLE),
    ];
    let mut inputs = memory(&files);
    // Listed, but its text can't be had, as for a file kept online only.
    inputs.files.push(SourceFile {
        path: "make.do".into(),
        size: 20,
    });
    let (map, _) = read_with(&inputs, &Context::default());
    assert_eq!(exhibit(&map, "tab:t").state.state, "unknown");
    let found = checks::from_map(&map);
    let named = found
        .iter()
        .find(|check| check.id == "not_in_code")
        .unwrap();
    assert_eq!(named.status, "unknown");
    let (map, _) = read_with(&memory(&files), &Context::default());
    assert_eq!(exhibit(&map, "tab:t").state.state, "not_in_code");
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

#[test]
fn only_what_a_script_writes_and_nothing_shows_is_an_unused_output() {
    let map = map_of(&[
        (
            "main.tex",
            r"\documentclass{article}\usepackage{graphicx}\begin{document}
\includegraphics[width=5cm]{figures/logo.pdf}
\begin{figure}\includegraphics{figures/event.pdf}\caption{Event}\label{fig:e}\end{figure}
\end{document}",
        ),
        ("figures/event.pdf", "%PDF"),
        // The same figure in another format.
        ("figures/event.png", "png"),
        ("figures/logo.pdf", "%PDF"),
        ("figures/drawn_by_hand.pdf", "%PDF"),
        ("figures/spare.pdf", "%PDF"),
        ("figures/spare.png", "png"),
        (
            "plots.R",
            r#"for (one in 1) {
  ggsave("figures/event.pdf")
  ggsave("figures/event.png")
  ggsave("figures/logo.pdf")
  ggsave("figures/spare.pdf")
  ggsave("figures/spare.png")
}"#,
        ),
    ]);
    assert_eq!(map.unused_outputs, ["figures/spare.pdf"]);
}

#[test]
fn a_deck_shows_a_figure_on_some_overlays() {
    let map = map_of(&[
        ("main.tex", TEX_PAPER),
        (
            "talk.tex",
            r"\documentclass{beamer}\begin{document}
\includegraphics<2>[width=5cm]{b}
\includegraphics<1-3>{c.pdf}
\end{document}",
        ),
        ("b.pdf", "%PDF"),
        ("c.pdf", "%PDF"),
    ]);
    let files: Vec<&str> = map.decks[0]
        .files
        .iter()
        .map(|file| file.path.as_str())
        .collect();
    assert_eq!(files, ["b.pdf", "c.pdf"]);
}

const TEX_PAPER: &str = r"\documentclass{article}\begin{document}Text.\end{document}";
