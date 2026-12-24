//! Statements and proofs in a theory paper, and what slide decks show.

use super::*;

type Read<'a> = (&'a str, Option<&'a str>, Option<&'a str>, usize, usize);

const THEORY: &str = r"\documentclass{article}
\usepackage{amsthm}
\newtheorem{thm}{Theorem}
\newtheorem{lem}[thm]{Lemma}
\newtheorem{assumption}{Assumption}
\theoremstyle{remark}
\newtheorem{remark}{Remark}
\begin{document}
\section{Model}
\begin{assumption}[Monotone costs]\label{as:mono}
Costs rise with output.
\end{assumption}
\begin{lem}\label{lem:single}
Under Assumption~\ref{as:mono}, the best response is single-valued.
\end{lem}
\begin{proof}
Direct.
\end{proof}
\begin{remark}
Nothing relies on this.
\end{remark}
\section{Results}
\begin{thm}[Existence]\label{thm:main}
An equilibrium exists.
\end{thm}
\begin{proof}
By Lemma~\ref{lem:single} and Kakutani.
\end{proof}
\begin{proof}[Proof of Lemma~\ref{lem:single}, second version]
Also uses \cref{as:mono}.
\end{proof}
\end{document}
";

#[test]
fn reads_statements_with_their_proofs_and_what_they_use() {
    let map = map_of(&[("paper.tex", THEORY)]);
    let read: Vec<Read> = map
        .statements
        .iter()
        .map(|item| {
            (
                item.kind.as_str(),
                item.label.as_deref(),
                item.title.as_deref(),
                item.line,
                item.to,
            )
        })
        .collect();
    // The remark is left out: nothing in an argument rests on it.
    assert_eq!(
        read,
        [
            (
                "Assumption",
                Some("as:mono"),
                Some("Monotone costs"),
                10,
                12
            ),
            ("Lemma", Some("lem:single"), None, 13, 15),
            ("Theorem", Some("thm:main"), Some("Existence"), 23, 25),
        ]
    );
    let [assumption, lemma, theorem] = &map.statements[..] else {
        panic!("three statements");
    };
    assert!(assumption.proof.is_none());
    assert_eq!(lemma.proof.as_ref().map(|proof| proof.line), Some(16));
    assert_eq!(lemma.uses, std::slice::from_ref(&assumption.id));
    assert_eq!(
        theorem.proof.as_ref().map(|proof| (proof.line, proof.to)),
        Some((26, 28))
    );
    assert_eq!(theorem.uses, std::slice::from_ref(&lemma.id));
    assert_eq!(
        theorem.section.as_deref(),
        map.sections.get(1).map(|s| s.id.as_str())
    );
}

#[test]
fn numbers_statements_from_the_last_latex_run() {
    let aux = r"\newlabel{thm:main}{{1}{3}}
\newlabel{lem:single}{{2}{2}}";
    let map = map_of(&[("paper.tex", THEORY), ("paper.aux", aux)]);
    let numbers: Vec<Option<&str>> = map
        .statements
        .iter()
        .map(|item| item.number.as_deref())
        .collect();
    assert_eq!(numbers, [None, Some("2"), Some("1")]);
}

const APPENDIX: &str = r"\documentclass{article}
\usepackage{amsthm,thm-restate}
\newtheorem{theorem}{Theorem}
\newtheorem{lemma}[theorem]{Lemma}
\begin{document}
\section{Model}
\begin{theorem}\label{thm:one} One. \end{theorem}
\begin{theorem}\label{thm:two} Two. \end{theorem}
\begin{restatable}[Crossing]{lemma}{single}\label{lem:single} Single crossing. \end{restatable}
\begin{theorem}\label{thm:three} Three. \end{theorem}
\begin{theorem}\label{thm:four} Four. \end{theorem}
\appendix
\section{Proofs}
\subsection*{Proof of Theorem~\ref{thm:one}}
\begin{proof} Trivial. \end{proof}
\begin{proof}[Proof of Theorem 2] By Theorem~\ref{thm:one}. \end{proof}
\subsection*{The lemma}
\single*
\begin{proof} Direct. \end{proof}
\subsection{Proof of Theorem 4}
\begin{proof} By Lemma~\ref{lem:single}. \end{proof}
\subsection{Remaining steps}
\begin{proof} Of nothing in particular. \end{proof}
\end{document}
";

#[test]
fn a_proof_in_the_appendix_goes_to_the_statement_its_heading_names() {
    let proofs = |files: &[(&str, &str)]| -> Vec<(String, Option<usize>)> {
        map_of(files)
            .statements
            .iter()
            .map(|item| {
                (
                    item.label.clone().unwrap(),
                    item.proof.as_ref().map(|proof| proof.line),
                )
            })
            .collect()
    };
    let expected = |lines: [Option<usize>; 5]| -> Vec<(String, Option<usize>)> {
        ["thm:one", "thm:two", "lem:single", "thm:three", "thm:four"]
            .into_iter()
            .map(str::to_owned)
            .zip(lines)
            .collect()
    };
    // A typed number means nothing without a LaTeX run, and no proof is
    // given to a statement by guess.
    assert_eq!(
        proofs(&[("paper.tex", APPENDIX)]),
        expected([Some(15), None, Some(19), None, None])
    );
    let aux = r"\newlabel{thm:one}{{1}{1}}
\newlabel{thm:two}{{2}{1}}
\newlabel{lem:single}{{3}{1}}
\newlabel{thm:three}{{4}{1}}
\newlabel{thm:four}{{5}{1}}
";
    let aux = aux
        .replace("{{4}{1}}", "{{4*}{1}}")
        .replace("{{5}{1}}", "{{4}{1}}");
    assert_eq!(
        proofs(&[("paper.tex", APPENDIX), ("paper.aux", &aux)]),
        expected([Some(15), Some(16), Some(19), None, Some(21)])
    );
    let map = map_of(&[("paper.tex", APPENDIX), ("paper.aux", &aux)]);
    let lemma = &map.statements[2];
    assert_eq!(
        (lemma.kind.as_str(), lemma.title.as_deref()),
        ("Lemma", Some("Crossing"))
    );
    assert_eq!(map.statements[4].uses, std::slice::from_ref(&lemma.id));
}

#[test]
fn lists_what_each_slide_deck_shows() {
    let paper = r"\documentclass{article}
\usepackage{graphicx}
\begin{document}
\section{Results}
\begin{figure}\includegraphics{out/fig1.pdf}\caption{One}\end{figure}
\end{document}
";
    let deck = r"\documentclass{beamer}
\graphicspath{{out/}}
\begin{document}
\begin{frame}\includegraphics[width=\textwidth]{fig1}\end{frame}
\begin{frame}\includegraphics{old/fig1_v2.png}\end{frame}
\begin{frame}\input{out/table2.tex}\end{frame}
\end{document}
";
    let map = map_of(&[
        ("paper.tex", paper),
        ("slides.tex", deck),
        ("out/fig1.pdf", ""),
        ("old/fig1_v2.png", ""),
        ("out/table2.tex", "\\begin{tabular}{l}x\\end{tabular}"),
    ]);
    assert_eq!(map.roles.slides, ["slides.tex"]);
    let [deck] = &map.decks[..] else {
        panic!("one deck");
    };
    let files: Vec<(&str, &str, usize)> = deck
        .files
        .iter()
        .map(|file| (file.path.as_str(), file.kind.as_str(), file.line))
        .collect();
    assert_eq!(
        files,
        [
            ("out/fig1.pdf", "graphics", 4),
            ("old/fig1_v2.png", "graphics", 5),
            ("out/table2.tex", "input", 6),
        ]
    );
}

#[test]
fn maps_twenty_talks_and_keeps_a_deck_only_project_selectable() {
    let names: Vec<String> = (0..20).map(|n| format!("talk{n}.tex")).collect();
    let mut sources: Vec<(&str, &str)> = names.iter().map(|n| (n.as_str(),
        "\\documentclass{beamer}\n\\begin{document}\n\\begin{frame}\\includegraphics{plot.pdf}\\end{frame}\n\\end{document}")).collect();
    sources.push(("plot.pdf", ""));
    let decks_only = map_of(&sources);
    assert_eq!(decks_only.roles.slides.len(), 20);
    sources.push((
        "paper.tex",
        "\\documentclass{article}\n\\begin{document}\nPaper\n\\end{document}",
    ));
    let listing = memory(&sources);
    let map = read_with(
        &listing,
        &Context {
            root: Some("talk19.tex".into()),
            ..Default::default()
        },
    )
    .0;
    assert_eq!(map.paper.unwrap().root, "talk19.tex");
    assert_eq!(map.decks.len(), 20);
    assert!(map
        .decks
        .iter()
        .all(|deck| deck.files[0].path == "plot.pdf"));
}
