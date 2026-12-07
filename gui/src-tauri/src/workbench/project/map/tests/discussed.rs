//! Which section discusses each table and figure.

use super::*;

/// A paper that keeps its tables and figures in a section at the end.
const AT_THE_END: &str = r"\documentclass{article}
\newcommand{\figref}[1]{Figure~\ref{#1}}
\begin{document}
\section{Introduction}
Wages move together, as \figref{fig:wages} previews and
Figure~\ref{fig:twice} hints.
\section{Measurement}
Table~\ref{tab:summary} describes the sample. \figref{fig:wages} plots it,
and \Cref{tab:summary, fig:wages} agree. Table 2 has the detail.
\section{Conclusion}
See again Table~\ref{tab:summary} and Figure~\ref{fig:twice}.
\section*{Figures and Tables}
\begin{table}\caption{Summary}\label{tab:summary}
\begin{tabular}{l} a \ \end{tabular}
\end{table}
\begin{table}\caption{Detail}
\begin{tabular}{l} b \ \end{tabular}
\end{table}
\begin{figure}\caption{Wages}\label{fig:wages}
Sample as in Table~\ref{tab:summary}.
\end{figure}
\begin{figure}\caption{Twice}\label{fig:twice}\end{figure}
\begin{figure}\caption{Never named}\label{fig:alone}\end{figure}
\appendix
\numberwithin{table}{section}
\section{Data appendix}
Table~\ref{tab:defs} defines each variable.
\begin{table}\caption{Definitions}\label{tab:defs}
\begin{tabular}{l} c \ \end{tabular}
\end{table}
\end{document}
";

#[test]
fn an_exhibit_belongs_to_the_section_whose_text_refers_to_it() {
    let map = map_of(&[("paper/main.tex", AT_THE_END)]);
    let titles: Vec<&str> = map
        .sections
        .iter()
        .map(|section| section.title.as_str())
        .collect();
    assert_eq!(
        titles,
        [
            "Introduction",
            "Measurement",
            "Conclusion",
            "Figures and Tables",
            "Data appendix"
        ]
    );
    let places: Vec<(&str, Option<&str>, Option<&str>)> = map
        .exhibits
        .iter()
        .map(|exhibit| {
            (
                exhibit.caption.as_deref().unwrap(),
                exhibit.section.as_deref(),
                exhibit.discussed_in.as_deref(),
            )
        })
        .collect();
    assert_eq!(
        places,
        [
            // Most of its references are in Measurement. The one in the
            // notes under a figure is not the paper's text.
            ("Summary", Some("s4"), Some("s2")),
            // No label: `Table 2` typed out is all there is to go on.
            ("Detail", Some("s4"), Some("s2")),
            // A reference through the paper's own macro counts.
            ("Wages", Some("s4"), Some("s2")),
            // Once each in two sections: the earlier one.
            ("Twice", Some("s4"), Some("s1")),
            ("Never named", Some("s4"), None),
            // Where it sits, when that section's own text refers to it.
            ("Definitions", Some("s5"), Some("s5")),
        ]
    );
}

#[test]
fn numbering_within_sections_starts_where_the_source_says() {
    let map = map_of(&[("paper/main.tex", AT_THE_END)]);
    let numbers: Vec<(&str, &str)> = map
        .exhibits
        .iter()
        .map(|exhibit| (exhibit.kind.as_str(), exhibit.number.as_deref().unwrap()))
        .collect();
    // `\numberwithin` follows `\appendix`, and the section before it has no
    // number of its own to lead with.
    assert_eq!(
        numbers,
        [
            ("table", "1"),
            ("table", "2"),
            ("figure", "1"),
            ("figure", "2"),
            ("figure", "3"),
            ("table", "A1"),
        ]
    );
}
