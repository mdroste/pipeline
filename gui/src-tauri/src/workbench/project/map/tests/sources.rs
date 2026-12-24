//! What is and is not the paper's own text: files that also compile alone,
//! text LaTeX leaves out, macros that stand for an `\input`, panels of a
//! figure, and numbers written as mathematics.

use super::*;

const SUBFILE: &str = r"\documentclass[../main.tex]{subfiles}
\newcommand{\units}{thousands}
\begin{document}
\section{Data}\label{sec:data}
Table~\ref{tab:summ} shows them.
\begin{table}\caption{Summary}\label{tab:summ}
\input{../out/summary}
\end{table}
\end{document}
Notes to self, never printed.
";

#[test]
fn a_file_that_also_compiles_alone_gives_only_its_own_body() {
    let map = map_of(&[
        (
            "paper/main.tex",
            r"\documentclass{article}
\begin{document}
\section{Introduction}
We begin.
\subfile{sections/data}
\begin{figure}\input{../out/plot}\caption{Plot}\label{fig:plot}\end{figure}
\section{Conclusion}
We conclude, as Section~\ref{sec:data} and Figure~\ref{fig:plot} show.
\end{document}
",
        ),
        ("paper/sections/data.tex", SUBFILE),
        ("out/summary.tex", "a & 1.5 \\\\"),
        (
            "out/plot.tex",
            r"\documentclass{standalone}
\begin{document}
\begin{tikzpicture}\draw (0,0);\end{tikzpicture}
\end{document}
",
        ),
    ]);
    let sections: Vec<(&str, &str, &str, usize)> = map
        .sections
        .iter()
        .map(|s| (s.number.as_str(), s.title.as_str(), s.path.as_str(), s.line))
        .collect();
    assert_eq!(
        sections,
        [
            ("1", "Introduction", "paper/main.tex", 3),
            ("2", "Data", "paper/sections/data.tex", 4),
            ("3", "Conclusion", "paper/main.tex", 7),
        ]
    );
    let table = exhibit(&map, "tab:summ");
    assert_eq!(
        (table.path.as_str(), table.line),
        ("paper/sections/data.tex", 6)
    );
    assert_eq!(table.files[0].path, "out/summary.tex");
    assert_eq!(exhibit(&map, "fig:plot").files[0].path, "out/plot.tex");
    assert!(map.references.is_empty(), "{:?}", map.references);
    assert!(map.coverage.complete);
    // What follows the part's own end is not the paper's.
    assert_eq!(map.sections[1].words, 4);
}

#[test]
fn text_latex_leaves_out_has_no_references() {
    let map = map_of(&[(
        "paper.tex",
        r"\documentclass{article}
\begin{document}
\section{Model}\label[section]{sec:model}
\begin{comment}
Old text citing \ref{tab:gone}. \begin{table}\caption{Old}\end{table}
\end{comment}
\iffalse
More citing \ref{tab:gone_too}, \ifx\a\b one \else two \fi and $a \iff b$.
\else
Kept, see \ref{sec:model}.
\fi
\begin{verbatim}
Write \ref{like:this}.
\end{verbatim}
Or \verb|\ref{like:that}|, and \Cref{app:proofs}. Here \ref{really:missing}.
\appendix
\section{Proofs}\label[appendix]{app:proofs}
\end{document}
",
    )]);
    let broken: Vec<(&str, usize)> = map
        .references
        .iter()
        .map(|reference| (reference.label.as_str(), reference.line))
        .collect();
    assert_eq!(broken, [("really:missing", 15)]);
    assert!(map.exhibits.is_empty());
}

const ESTTAB: &str = r#"esttab using "tables/t1.tex", replace"#;

#[test]
fn a_macro_that_stands_for_an_input_is_followed_where_it_is_used() {
    // The widely copied wrappers for esttab, with an alias for `\input`.
    let map = map_of(&[
        (
            "main.tex",
            r"\documentclass{article}
\newcommand{\tabdir}{tables}
\let\estinput=\input % so that the document can still be flattened
\newcommand{\estauto}[3]{
  \vspace{.75ex}{
    \begin{tabular}{l*{#2}{#3}}
    \toprule
    \estinput{#1}
    \bottomrule
    \end{tabular}
  }
}
\newcommand{\estinputtwo}[1]{\input{#1}}
\makeatletter\newcommand*\raw[1]{\@@input#1 }\makeatother
\newcommand{\shown}[2][8cm]{\includegraphics[width=#1]{figs/#2.pdf}}
\newcommand{\whole}[3]{\begin{table}\caption{#1}\label{#2}\estinput{#3}\end{table}}
\begin{document}
\section{Results}
See Table~\ref{tab:main}, Table~\ref{tab:whole} and Figure~\ref{fig:map}.
\begin{table}\caption{Main}\label{tab:main}
\estauto{\tabdir/t1}{3}{c}
\end{table}
\whole{Robust}{tab:whole}{tables/t2}
\begin{table}\caption{Raw}\label{tab:raw}\raw{tables/t3}\end{table}
\begin{figure}\shown[5cm]{map}\caption{Map}\label{fig:map}\end{figure}
\end{document}
",
        ),
        ("a.do", ESTTAB),
        ("tables/t1.tex", "a & 1.5 \\\\"),
        ("tables/t2.tex", "b & 2.5 \\\\"),
        ("tables/t3.tex", "c & 3.5 \\\\"),
        ("figs/map.pdf", "%PDF"),
    ]);
    let files = |label: &str| {
        let shown = exhibit(&map, label);
        let paths: Vec<&str> = shown.files.iter().map(|file| file.path.as_str()).collect();
        (paths, shown.line, shown.caption.as_deref())
    };
    assert_eq!(files("tab:main"), (vec!["tables/t1.tex"], 20, Some("Main")));
    assert_eq!(
        files("tab:whole"),
        (vec!["tables/t2.tex"], 23, Some("Robust"))
    );
    assert_eq!(files("tab:raw"), (vec!["tables/t3.tex"], 24, Some("Raw")));
    assert_eq!(files("fig:map"), (vec!["figs/map.pdf"], 25, Some("Map")));
    assert_eq!(
        exhibit(&map, "tab:main").files[0].producers[0].script,
        "a.do"
    );
    assert_eq!(map.reference_coverage, None);
    assert!(map.references.is_empty(), "{:?}", map.references);
    assert!(map.coverage.complete, "{:?}", map.coverage);
}

#[test]
fn a_wrapper_that_is_never_used_leaves_the_reading_complete() {
    let map = map_of(&[(
        "main.tex",
        r"\documentclass{article}
\newcommand{\estinput}[1]{\input{#1}}
\newenvironment{panel}[1]{\input{#1}}{}
\begin{document}
\section{Results}\label{sec:results}
See \ref{sec:results} and \ref{sec:lost}.
\end{document}
",
    )]);
    assert_eq!(map.reference_coverage, None);
    assert!(map.coverage.complete);
    assert_eq!(map.references.len(), 1);
}

#[test]
fn a_float_shown_by_an_unknown_macro_is_not_called_typed() {
    let map = map_of(&[(
        "main.tex",
        r"\documentclass{article}
\usepackage{house}
\begin{document}
\begin{table}\caption{House style}\housetable{t1}\end{table}
\begin{table}\caption{Typed}\begin{tabular}{ll}a & 1 \\\end{tabular}\end{table}
\end{document}
",
    )]);
    let states = |map: &ProjectMap| -> Vec<String> {
        map.exhibits
            .iter()
            .map(|exhibit| exhibit.state.state.clone())
            .collect()
    };
    assert_eq!(states(&map), ["unknown", "in_paper"]);
    // The states are set again once the files' times are known.
    let mut again = map;
    assess(&mut again, &Context::default());
    assert_eq!(states(&again), ["unknown", "in_paper"]);
}

#[test]
fn a_macro_that_uses_itself_ends() {
    let map = map_of(&[(
        "main.tex",
        r"\documentclass{article}
\newcommand{\loop}[1]{\label{#1}\loop{#1}\loop{#1}}
\begin{document}
\section{A}\loop{x}
Text.
\end{document}
",
    )]);
    assert_eq!(map.sections.len(), 1);
}

const PANELS: &str = r"\documentclass{article}
\begin{document}
\section{Results}
See Figure~\ref{fig:event}.
\begin{figure}
\begin{subfigure}{.5\textwidth}\includegraphics{men.pdf}\caption{Men}\label{fig:men}\end{subfigure}
\begin{subfigure}{.5\textwidth}\includegraphics{women.pdf}\caption{Women}\label{fig:women}\end{subfigure}
\caption{Entry around the reform}\label{fig:event}
\end{figure}
\begin{figure}
\subfloat[Low \label{fig:low}]{\includegraphics{low.pdf}}
\subfloat[High]{\includegraphics{high.pdf}\label{fig:high}}
\caption{By wage}
\end{figure}
\begin{table}
\begin{minipage}{\textwidth}\caption{Laid out}\label{tab:laid}\begin{tabular}{l}a\\\end{tabular}\end{minipage}
\end{table}
\end{document}
";

#[test]
fn a_figure_with_panels_goes_by_its_own_caption_label_and_number() {
    let read = |files: &[(&str, &str)]| -> Vec<(String, String, String)> {
        map_of(files)
            .exhibits
            .iter()
            .map(|exhibit| {
                (
                    exhibit.number.clone().unwrap_or_default(),
                    exhibit.caption.clone().unwrap_or_default(),
                    exhibit.label.clone().unwrap_or_default(),
                )
            })
            .collect()
    };
    let expected = |numbers: [&str; 3]| -> Vec<(String, String, String)> {
        numbers
            .into_iter()
            .zip([
                ("Entry around the reform", "fig:event"),
                // No label of its own: a panel's names it, not its number.
                ("By wage", "fig:low"),
                ("Laid out", "tab:laid"),
            ])
            .map(|(number, (caption, label))| (number.into(), caption.into(), label.into()))
            .collect()
    };
    assert_eq!(read(&[("paper.tex", PANELS)]), expected(["1", "2", "1"]));
    let aux = r"\newlabel{fig:men}{{4a}{3}}
\newlabel{fig:women}{{4b}{3}}
\newlabel{fig:event}{{4}{3}}
\newlabel{fig:low}{{5a}{4}}
\newlabel{tab:laid}{{7}{5}}
";
    assert_eq!(
        read(&[("paper.tex", PANELS), ("paper.aux", aux)]),
        expected(["4", "5", "7"])
    );
}

const PANEL_TABLE: &str = r"\begin{tabular}{lcc}
 & (1) & (2) \\
 & Entry & Exit \\ \hline
\multicolumn{3}{l}{\textbf{Panel A. Small firms}} \\
Minimum wage & 0.047 & 0.021 \\
Observations & 48,999 & 48,999 \\
\multicolumn{3}{l}{\textbf{Panel B. Large firms}} \\
Minimum wage & 0.112 & 0.301 \\
Observations & 21,000 & 21,000 \\ \hline
\end{tabular}
";

const PANEL_PAPER: &str = r"\documentclass{article}
\begin{document}
\section{Results}
Table~\ref{tab:main} has 48,210 small firms, and an effect of 0.301 on exit.
\begin{table}\caption{Main}\label{tab:main}\input{out/main}\end{table}
\end{document}
";

fn changed(now: &str, before: &str) -> Vec<NumberNote> {
    let files = [("paper.tex", PANEL_PAPER), ("out/main.tex", now)];
    let context = Context {
        earlier_tables: HashMap::from([(
            "out/main.tex".to_owned(),
            vec![tables::parse("main.tex", before).unwrap()],
        )]),
        ..Context::default()
    };
    let mut notes = read_with(&memory(&files), &context).0.numbers;
    notes.retain(|note| note.status == "changed");
    notes
}

#[test]
fn a_changed_cell_is_looked_up_in_its_own_panel() {
    let before = PANEL_TABLE.replace("48,999", "48,210");
    let notes = changed(PANEL_TABLE, &before);
    assert_eq!(notes.len(), 1);
    assert_eq!(notes[0].value, "48,210");
    assert_eq!(notes[0].now.as_deref(), Some("48,999"));
    assert_eq!(notes[0].row, "Panel A. Small firms, Observations");

    // Without headings the order of the rows tells them apart.
    let plain = |table: &str| {
        table
            .lines()
            .filter(|line| !line.contains("Panel"))
            .collect::<Vec<_>>()
            .join("\n")
    };
    let notes = changed(&plain(PANEL_TABLE), &plain(&before));
    assert_eq!(notes[0].now.as_deref(), Some("48,999"));

    // A panel dropped since: the value is gone, and no other stands for it.
    let without_a = PANEL_TABLE
        .lines()
        .enumerate()
        .filter(|(line, _)| !(3..6).contains(line))
        .map(|(_, line)| line)
        .collect::<Vec<_>>()
        .join("\n");
    let notes = changed(&without_a, &before);
    assert_eq!(notes.len(), 1);
    assert_eq!(notes[0].now, None);
}

#[test]
fn a_row_with_a_name_of_its_own_is_found_under_another_heading() {
    let before = PANEL_TABLE
        .replace("48,999", "48,210")
        .replace("Observations & 21,000", "Firms & 21,000")
        .replace("Panel A. Small firms", "Panel A");
    let now = PANEL_TABLE.replace("Observations & 21,000", "Firms & 21,000");
    let notes = changed(&now, &before);
    assert_eq!(notes[0].now.as_deref(), Some("48,999"));
    assert_eq!(notes[0].row, "Observations");
}

#[test]
fn numbers_in_mathematics_are_tied_like_any_other() {
    let table = r"\begin{tabular}{lcc}
 & (1) & (2) \\ \hline
Effect & -0.062*** & 0.145 \\
N & 48,210 & 12{,}345 \\
Half & 0.5 & 0.333 \\
\end{tabular}
";
    let paper = r"\documentclass{article}
\begin{document}
\section{Results}
In Table~\ref{tab:t}, entry changes by $-0.062$ and exit by $0.145^{***}$.

Entry falls by $0.062$ in $N = 48{,}210$ firms, or \(12{,}345\) of them.

Not tied: $\beta = 0.5$, $p < 0.333$, $x_{0.333}$, $0.333 + y$ and $$0.333$$.
\begin{table}\caption{T}\label{tab:t}\input{t}\end{table}
\end{document}
";
    let map = map_of(&[("paper.tex", paper), ("t.tex", table)]);
    let tied: Vec<(&str, &str, &str, usize)> = map
        .numbers
        .iter()
        .map(|note| {
            (
                note.value.as_str(),
                note.row.as_str(),
                note.column.as_str(),
                note.line,
            )
        })
        .collect();
    assert_eq!(
        tied,
        [
            ("-0.062", "Effect", "(1)", 4),
            ("0.145", "Effect", "(2)", 4),
            ("0.062", "Effect", "(1)", 6),
            ("48,210", "N", "(1)", 6),
            ("12,345", "N", "(2)", 6),
        ]
    );
    // Mathematics is still no part of the word count.
    assert_eq!(map.sections[0].words, 20);

    let quarto = "---\ntitle: T\n---\n\n# Results\n\nEntry changes by $-0.062$ (@tbl-t).\n\n| X | (1) |\n|---|---|\n| Effect | -0.062 |\n\n: T {#tbl-t}\n";
    let map = map_of(&[("paper.qmd", quarto)]);
    assert_eq!(map.numbers.len(), 1);
    assert_eq!(map.numbers[0].value, "-0.062");
}

#[test]
fn a_paper_with_an_unread_include_does_not_vouch_for_its_references() {
    let quarto = "---\ntitle: T\n---\n\n# Results\n\nSee @fig-gone.\n\n{{< include _lost.qmd >}}\n";
    let map = map_of(&[("paper.qmd", quarto)]);
    assert_eq!(map.reference_coverage.as_deref(), Some("missing_source"));
    let check = checks::from_map(&map)
        .into_iter()
        .find(|check| check.id == "references")
        .unwrap();
    assert_eq!(check.status, "attention");
    assert!(check.detail.contains("could not all be verified"));
}

#[test]
fn a_changed_cell_is_never_looked_up_in_another_column_or_panel() {
    let before = PANEL_TABLE;
    let with = |entry: &str, value: &str| {
        PANEL_TABLE
            .replace(" & Entry", &format!(" & {entry} & Entry"))
            .replace(" & (1) & (2)", " & (1) & (2) & (3)")
            .replace("wage & 0.047", "wage & 0.900 & 0.047")
            .replace("wage & 0.112", "wage & 0.901 & 0.112")
            .replace("0.301", value)
    };
    // A column put in front of the others.
    let notes = changed(&with("Size", "0.305"), before);
    assert_eq!(notes.len(), 1);
    assert_eq!(notes[0].value, "0.301");
    assert_eq!(notes[0].column, "(2) Exit");
    assert_eq!(notes[0].now.as_deref(), Some("0.305"));
    // Another of the same name: nothing says which it was.
    let notes = changed(&with("Exit", "0.305"), before);
    assert_eq!(notes[0].now, None);

    // The names of the columns may stand in a row with a label.
    let labelled = |table: &str| table.replace(" & Entry", "Outcome & Entry");
    let swapped = labelled(PANEL_TABLE)
        .replace("Entry & Exit", "Exit & Entry")
        .replace("0.112 & 0.301", "0.305 & 0.112");
    let notes = changed(&swapped, &labelled(before));
    assert_eq!(notes[0].now.as_deref(), Some("0.305"));

    // A row that is in the other panel now is another row.
    let firms = |table: &str, panel: &str| {
        let row = format!("{panel}. Large firms}}}} \\\\\nFirms & 48,210 & 48,210 \\\\");
        table.replace(&format!("{panel}. Large firms}}}} \\\\"), &row)
    };
    let small = |table: &str, count: &str| {
        table.replace(
            "Small firms}} \\\\",
            &format!("Small firms}}}} \\\\\nFirms & {count} & {count} \\\\"),
        )
    };
    let notes = changed(&small(before, "51,377"), &firms(before, "Panel B"));
    assert_eq!(notes.len(), 1, "{notes:?}");
    assert_eq!(notes[0].now, None);
}

#[test]
fn labels_a_macro_sets_out_of_sight_are_not_called_undefined() {
    let read = |preamble: &str, body: &str| {
        let text = format!(
            "\\documentclass{{article}}\n{preamble}\n\\begin{{document}}\nSee \\ref{{fig:x}}.\n{body}\n\\end{{document}}\n"
        );
        let map = map_of(&[("paper.tex", &text)]);
        (map.reference_coverage, map.references.len())
    };
    let hidden = |preamble: &str, body: &str| {
        let (coverage, broken) = read(preamble, body);
        assert_eq!(coverage.as_deref(), Some("unfollowed_labels"), "{preamble}");
        assert_eq!(broken, 0);
    };
    hidden(
        r"\newenvironment{myfig}[2]{\begin{figure}\caption{#1}\label{#2}}{\end{figure}}",
        r"\begin{myfig}{A}{fig:x}x\end{myfig}",
    );
    hidden(
        r"\NewDocumentCommand{\fig}{s m m}{\includegraphics{#2}\label{#3}}",
        r"\fig{a}{fig:x}",
    );
    hidden(r"\def\fig#1;{\label{#1}}", r"\fig fig:x;");
    // Defined and never used, they hide nothing.
    let unused = r"\newenvironment{myfig}[1]{\label{#1}}{}\def\fig#1;{\label{#1}}";
    assert_eq!(read(unused, ""), (None, 1));
    // A listing's label is an option.
    let listing = "\\begin{lstlisting}[caption=Code, label=fig:x]\n\\ref{typed}\n\\end{lstlisting}";
    assert_eq!(read("", listing), (None, 0));
}

#[test]
fn a_heading_that_also_sets_a_label_is_still_a_heading() {
    let map = map_of(&[(
        "main.tex",
        r"\documentclass{article}
\let\oldsection\section
\renewcommand{\section}[1]{\oldsection{#1}\label{sec:#1}}
\begin{document}
\section{Data}
Text.
\end{document}
",
    )]);
    assert_eq!(map.sections.len(), 1);
    assert_eq!(map.sections[0].title, "Data");
}

#[test]
fn a_long_paper_of_many_macros_is_read_line_for_line() {
    let mut text = String::from(
        "\\documentclass{article}\n\\newcommand{\\eqlab}[1]{\\label{eq:#1}}\n\\newcommand{\\both}[2]{\\eqlab{#1}%\n  \\eqlab{#2}}\n\\begin{document}\n",
    );
    for n in 0..4_000 {
        text.push_str(&format!(
            "We write $x_{{{n}}}$ here.\n\\both{{a{n}}}\n  {{b{n}}} % a note\nAs \\ref{{eq:a{n}}} says.\n\n"
        ));
    }
    text.push_str("\\section{Last}\\ref{gone}\n\\end{document}\n");
    let line = text
        .lines()
        .position(|line| line.contains("{Last}"))
        .unwrap()
        + 1;
    let from = std::time::Instant::now();
    let map = map_of(&[("main.tex", &text)]);
    assert!(from.elapsed().as_secs() < 20, "{:?}", from.elapsed());
    assert_eq!(map.sections[0].line, line);
    assert_eq!(map.references.len(), 1);
    assert_eq!(map.references[0].line, line);
}
