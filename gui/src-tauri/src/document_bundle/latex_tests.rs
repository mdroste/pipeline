//! The overview of a LaTeX paper.
use super::*;

#[test]
fn the_overview_has_every_float_and_heading_of_the_paper_and_no_comments() {
    let source = concat!(
        "\\section{Results for $x_{it}$}\\label{sec:r}\n",
        "\\subsection*[Short]{A \\emph{long} title}\n",
        "% \\section{Old plan}\n",
        "\\begin{figure*}\\caption{Effect of $x_{it}$}\\label{fig:a}\\end{figure*}\n",
        "\\begin{table*}\\caption[Short]{Long \\textbf{title}\\label{tab:b}}\\end{table*}\n",
        "\\begin{longtable}{ll}\\caption{Counts}\\end{longtable}\n",
        "\\begin{sidewaystable}\\caption{Turned}\\end{sidewaystable}\n",
        "\\begin{figure}\\includegraphics{x}\\end{figure}\n",
        "% \\begin{figure}\\caption{Old draft figure}\\end{figure}\n",
    );
    let run = tempfile::tempdir().unwrap();
    let bundle = build(
        &ExtractionResult {
            text: source.into(),
            method: "latex".into(),
            source_path: "main.tex".into(),
            paper_hash: "0123456789abcdef".into(),
            quality_notes: Vec::new(),
        },
        run.path(),
    )
    .unwrap()
    .bundle;
    let labels = |kind: &str| -> Vec<(String, Option<String>)> {
        bundle
            .nodes
            .iter()
            .filter(|node| node.kind == kind)
            .map(|node| (node.label.clone().unwrap(), node.number.clone()))
            .collect()
    };
    let named = |label: &str, number: Option<&str>| (label.into(), number.map(Into::into));
    assert_eq!(
        labels("figure"),
        [
            named("Effect of $x_{it}$", Some("fig:a")),
            named("Figure", None)
        ]
    );
    assert_eq!(
        labels("table"),
        [
            named(r"Long \textbf{title}", Some("tab:b")),
            named("Counts", None),
            named("Turned", None)
        ]
    );
    assert_eq!(
        labels("section"),
        [
            named("Results for $x_{it}$", None),
            named(r"A \emph{long} title", None)
        ]
    );
}
