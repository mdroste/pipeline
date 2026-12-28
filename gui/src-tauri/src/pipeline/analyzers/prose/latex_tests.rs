use super::latex;
use super::passages::{self, Passage};
use super::text::Document;

const PAPER: &str = r"\documentclass{article}
\newcommand{\hidden}{This macro is not part of the paper at all.}
\begin{document}
\title{Buses and Ports\thanks{We thank many people for their very kind help.}}
\maketitle
\begin{abstract}
\noindent We study a bus line that opened between the hills and the port.
\end{abstract}

\section{Introduction}\label{sec:intro}
\noindent The line cut the trip in half.\footnote{The old trip took 50\% longer. It was dear.} % a comment
% A comment that stands on a line of its own.
Women gained the most\footnote{See the survey. It covers every town.} from it. \citet{card1994} studied a line like this one.

\textbf{Result 1.} Fares fell by a third in the first year.
\begin{table}[h]
\caption{Fares that nobody checks in this test}

Harbor & 1,204 \\
\floatfoot{\textit{Notes:} Each row is one of the harbors, in {\small dollars} of 1994.}
\end{table}

\subsection{How the \emph{hills} changed in Table \ref{tab:one}}
We write the household's choice of a trip as
\begin{equation}
y_{it} = \beta x_{it}. \label{eq:one}
\end{equation}
where the last term is the fare that a household pays.

\begin{enumerate}[label=(\alph*)]
\item Every household knows the fare before it leaves
\item Nobody walks to the port when the bus runs. \\
\end{enumerate}

\begin{proposition}[Fares]
A lower fare raises the number of trips to the port.
\end{proposition}
\iffalse
This paragraph was taken out of the paper long ago.
\fi
\paragraph{Data.} We use the ticket records of the bus company. \[ a = b \]
\section{Conclusion} The line helped the hills. It did little for the port.
\bibliography{refs}
\end{document}
";

fn texts(passages: &[Passage]) -> Vec<&str> {
    passages
        .iter()
        .map(|passage| passage.text.as_str())
        .collect()
}

#[test]
fn every_paragraph_of_a_latex_paper_is_read() {
    let passages = passages::read(PAPER);
    assert_eq!(
        texts(&passages),
        [
            "We study a bus line that opened between the hills and the port.",
            "The line cut the trip in half. Women gained the most\\footnote{See the survey. It covers every town.} from it. \\citet{card1994} studied a line like this one.",
            "The old trip took 50\\% longer. It was dear.",
            "\\textbf{Result 1.} Fares fell by a third in the first year.",
            "Each row is one of the harbors, in {\\small dollars} of 1994.",
            "We write the household's choice of a trip as",
            "where the last term is the fare that a household pays.",
            "Every household knows the fare before it leaves",
            "Nobody walks to the port when the bus runs.",
            "A lower fare raises the number of trips to the port.",
            "We use the ticket records of the bus company.",
            "The line helped the hills. It did little for the port.",
        ]
    );
    assert_eq!(passages[1].sentences.len(), 3);
    assert!(passages[2].footnote && passages[4].note);
    let sections: Vec<&str> = [0, 1, 5, 11]
        .map(|index| passages[index].section.as_str())
        .to_vec();
    assert_eq!(
        sections,
        [
            "Abstract",
            "Introduction",
            "How the hills changed in Table",
            "Conclusion"
        ]
    );
    assert_eq!(passages[5].chapter, "Introduction");
}

#[test]
fn a_sentence_is_the_files_own_at_the_place_it_says() {
    let source =
        format!("# Document bundle\n\n## Extracted document\n\nThe view follows.\n\n{PAPER}");
    let document = Document::read(&source);
    let all: Vec<_> = document
        .sentences
        .iter()
        .chain(&document.footnotes)
        .collect();
    assert_eq!(all.len(), 17, "{all:#?}");
    for sentence in all {
        assert!(
            source[sentence.start..].starts_with(&sentence.text),
            "{sentence:?}"
        );
    }
    let (copy, _) = latex::read(PAPER).unwrap();
    assert_eq!(copy.len(), PAPER.len());
    assert_eq!(
        latex::read("# Data\n\nPrices rose by $5.\n").map(|_| ()),
        None
    );
}

#[test]
fn a_file_with_unclosed_braces_or_environments_is_still_read() {
    let open = "\\begin{document}\nThé line cut the trip to the port. ";
    for rest in [
        "\\footnote{It ran daily",
        "\\begin{equation} a",
        "\\begin{table} Notes: ",
        "\\section{",
        "\\section{é",
        "\\textbf{",
        "\\[ a",
        "$$ a",
        "$a",
        "\\begin",
        "\\begin{",
        "\\iffalse",
        "\\",
        "%",
    ] {
        let source = format!("{open}{rest}");
        assert_eq!(
            latex::read(&source).unwrap().0.len(),
            source.len(),
            "{rest}"
        );
        assert!(
            passages::read(&source)[0]
                .text
                .starts_with("Thé line cut the trip to the port."),
            "{rest}"
        );
    }
    for command in ["\\footnote{", "\\section{", "\\paragraph{", "\\textbf{"] {
        let source = format!("{open}{}", command.repeat(20_000));
        assert_eq!(latex::read(&source).unwrap().0.len(), source.len());
    }
}

#[test]
fn words_that_lead_into_an_equation_or_a_list_are_read() {
    let paper = "# 1 Model\n\nThe household's problem in every period is:\n\n<!-- PAGE 2 -->\n\n$$ \\max u(c) $$\n\nwhere the first term is what the household eats.\n\nThe price of a house in a town is then given by\n\n$$ p = c $$\n\nWe use three sources for the prices of houses:\n\n- The first is the survey of buyers in each town\n- The second is the tax record.\n\nThe third source has the price of\n\n<!-- PAGE 3 -->\n\nevery house that was sold twice.\n\n## References\n\n- Card, D. 1994. Wages in the towns of the coast.\n";
    assert_eq!(
        texts(&passages::read(paper)),
        [
            "The household's problem in every period is:",
            "where the first term is what the household eats.",
            "The price of a house in a town is then given by",
            "We use three sources for the prices of houses:",
            "The first is the survey of buyers in each town",
            "The second is the tax record.",
            // A page break is no reason to end a sentence.
            "The third source has the price of every house that was sold twice.",
        ]
    );
}

#[test]
fn optional_stars_preserve_source_offsets() {
    for star in ["", "*"] {
        for tail in ["", " Text.", "Économie."] {
            let source = format!("\\begin{{document}}\\appendix{star}{tail}");
            let copy = latex::read(&source).unwrap().0;
            assert_eq!(copy.len(), source.len());
            assert_eq!(copy.find("#Appendix"), source.find("\\appendix"));
            assert_eq!(copy.find(tail.trim()), source.find(tail.trim()));
        }
        for name in [
            "begin",
            "end",
            "item",
            "chapter",
            "section",
            "subsection",
            "subsubsection",
            "bibliography",
            "printbibliography",
            "paragraph",
            "subparagraph",
            "footnote",
            "footnotetext",
            "iffalse",
            "newpage",
            "noindent",
            "caption",
        ] {
            let source = format!("\\begin{{document}}\\{name}{star}{{Thé}} Text.\\end{{document}}");
            assert_eq!(
                latex::read(&source).unwrap().0.len(),
                source.len(),
                "{source}"
            );
        }
    }
}
