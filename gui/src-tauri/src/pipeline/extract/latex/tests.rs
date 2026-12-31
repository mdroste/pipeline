//! LaTeX staging and expansion regression coverage.
use super::*;
use std::fs;

#[test]
fn a_bare_input_is_expanded_and_staged_like_a_braced_one() {
    let project = tempfile::tempdir().unwrap();
    fs::create_dir(project.path().join("tables")).unwrap();
    fs::write(
        project.path().join("main.tex"),
        "Start\n\\input tables/t1\nMiddle\n% \\input stale\n\\input missing.tex\n{\\input t2.tex}\n",
    )
    .unwrap();
    fs::write(project.path().join("tables/t1.tex"), "TABLE ONE\n").unwrap();
    fs::write(project.path().join("t2.tex"), "TABLE TWO\n").unwrap();
    fs::write(project.path().join("stale.tex"), "STALE\n").unwrap();

    let mut warnings = Vec::new();
    let root = project.path().canonicalize().unwrap();
    let text = extract_latex(&project.path().join("main.tex"), &root, &mut warnings).unwrap();
    assert!(text.contains("TABLE ONE"), "{text}");
    assert!(text.contains("TABLE TWO"), "{text}");
    assert!(!text.contains("STALE"), "{text}");
    assert!(
        warnings
            .iter()
            .any(|warning| warning.contains("missing.tex") && warning.contains("not found")),
        "{warnings:?}"
    );

    let staged = tempfile::tempdir().unwrap();
    stage_latex_project(&project.path().join("main.tex"), &root, staged.path()).unwrap();
    assert!(staged.path().join("tables/t1.tex").is_file());
    assert!(staged.path().join("t2.tex").is_file());
    assert!(!staged.path().join("stale.tex").exists());
}

#[test]
fn a_quoted_include_is_expanded_from_the_captured_project() {
    let project = tempfile::tempdir().unwrap();
    fs::create_dir(project.path().join("chapters")).unwrap();
    fs::write(
        project.path().join("main.tex"),
        "\\documentclass{article}\n\\input{\"chapters/Chapter 1\"}\n",
    )
    .unwrap();
    fs::write(
        project.path().join("chapters/Chapter 1.tex"),
        "CHAPTER ONE TEXT\n",
    )
    .unwrap();
    let captured = tempfile::tempdir().unwrap();
    let root = project.path().canonicalize().unwrap();
    stage_latex_project(&root.join("main.tex"), &root, captured.path()).unwrap();
    let captured = captured.path().canonicalize().unwrap();
    let main = staged::main_file(&captured).unwrap().unwrap();
    let mut warnings = Vec::new();
    let text = extract_latex(&main, &captured, &mut warnings).unwrap();
    assert!(text.contains("CHAPTER ONE TEXT"), "{text}");
    assert!(
        !warnings.iter().any(|warning| warning.contains("not found")),
        "{warnings:?}"
    );
}

#[test]
fn include_fan_out_stops_at_the_visit_budget() {
    let project = tempfile::tempdir().unwrap();
    for level in 0..10 {
        let include = format!("\\input{{f{}}}", level + 1);
        fs::write(
            project.path().join(format!("f{level}.tex")),
            include.repeat(4),
        )
        .unwrap();
    }
    fs::write(project.path().join("f10.tex"), "leaf").unwrap();
    let root = project.path().canonicalize().unwrap();
    let started = std::time::Instant::now();
    let mut warnings = Vec::new();
    let text = extract_latex(&root.join("f0.tex"), &root, &mut warnings).unwrap();
    assert!(started.elapsed() < std::time::Duration::from_secs(30));
    assert!(text.contains("leaf"));
    assert!(
        warnings
            .iter()
            .any(|warning| warning.contains("stopped after 4096 included files")),
        "{warnings:?}"
    );
}

#[test]
fn a_chapter_input_reads_the_root_relative_file_as_tex_does() {
    let project = tempfile::tempdir().unwrap();
    let dir = project.path();
    for folder in ["chapters/tables", "tables", "parts/sub"] {
        fs::create_dir_all(dir.join(folder)).unwrap();
    }
    fs::write(
        dir.join("main.tex"),
        "\\documentclass{article}\n\\begin{document}\n\\input{chapters/intro}\n\\import{parts/}{part}\n\\end{document}\n",
    )
    .unwrap();
    fs::write(dir.join("chapters/intro.tex"), "\\input{tables/t1}\n").unwrap();
    fs::write(dir.join("tables/t1.tex"), "CURRENT TABLE\n").unwrap();
    fs::write(dir.join("chapters/tables/t1.tex"), "STALE TABLE\n").unwrap();
    // A file brought in by the import package reads names from its folder.
    fs::write(dir.join("parts/part.tex"), "\\input{sub/s}\n").unwrap();
    fs::write(dir.join("parts/sub/s.tex"), "IMPORTED SECTION\n").unwrap();
    fs::write(dir.join("sub.tex"), "").unwrap();
    let root = dir.canonicalize().unwrap();

    let captured = tempfile::tempdir().unwrap();
    stage_latex_project(&root.join("main.tex"), &root, captured.path()).unwrap();
    let captured = captured.path().canonicalize().unwrap();
    let main = staged::main_file(&captured).unwrap().unwrap();
    let mut notes = staged::notes(&captured);
    let text = extract_latex(&main, &captured, &mut notes).unwrap();
    assert!(text.contains("CURRENT TABLE"), "{text}");
    assert!(!text.contains("STALE TABLE"), "{text}");
    assert!(text.contains("IMPORTED SECTION"), "{text}");
    assert!(
        notes.iter().any(|note| note
            == "Two files match 'tables/t1' in chapters/intro.tex: the Review reads tables/t1.tex, as TeX does, not chapters/tables/t1.tex."),
        "{notes:?}"
    );

    // Uncaptured expansion follows the same order.
    let mut notes = Vec::new();
    let text = extract_latex(&root.join("main.tex"), &root, &mut notes).unwrap();
    assert!(text.contains("CURRENT TABLE"), "{text}");
    assert!(!text.contains("STALE TABLE"), "{text}");
}

#[test]
fn figure_paths_follow_the_include_and_survive_name_reuse_in_the_bundle() {
    let project = tempfile::tempdir().unwrap();
    let root = project.path();
    for dir in ["prior", "later", "chapters"] {
        fs::create_dir(root.join(dir)).unwrap();
    }
    fs::write(root.join("prior/irf.png"), b"first").unwrap();
    fs::write(root.join("later/irf.png"), b"second").unwrap();
    fs::write(
        root.join("main.tex"),
        r"\documentclass{article}
\graphicspath{{prior/}{later/}}
\begin{document}
\input{chapters/model}
\input{chapters/results}
\end{document}",
    )
    .unwrap();
    fs::write(root.join("chapters/model.tex"), r"\input{charts}").unwrap();
    fs::write(
        root.join("chapters/charts.tex"),
        r"% \includegraphics{irf}
\begin{figure}\includegraphics{irf}\caption{First}\end{figure}
\includegraphics{missing}",
    )
    .unwrap();
    fs::write(
        root.join("chapters/results.tex"),
        r"\graphicspath{{later/}}
\begin{figure}\includegraphics{irf}\includegraphics{irf.png}\caption{Second}\end{figure}",
    )
    .unwrap();
    let private = tempfile::tempdir().unwrap();
    let staged_root = stage_selected_source(root, "document", private.path())
        .unwrap()
        .source_path
        .unwrap()
        .canonicalize()
        .unwrap();
    let notes = staged::notes(&staged_root);
    assert!(
        notes
            .iter()
            .any(|n| n.contains("Two files match") && n.contains("prior/irf")),
        "{notes:?}"
    );
    assert!(notes.iter().any(|n| n.contains("missing")), "{notes:?}");
    for dir in ["prior", "later"] {
        assert!(staged_root.join(dir).join("irf.png").is_file());
    }
    let captured = staged::open(&staged_root);
    assert_eq!(
        captured.reference(staged::Resource::Graphic, &staged_root, &staged_root, "irf"),
        Some(Some(staged_root.join("prior/irf.png")))
    );
    let main = staged_root.join("main.tex");
    let extraction = crate::models::ExtractionResult {
        text: extract_latex(&main, &staged_root, &mut Vec::new()).unwrap(),
        method: "latex".into(),
        source_path: main.display().to_string(),
        paper_hash: "0123456789abcdef".into(),
        quality_notes: vec![],
    };
    let run = tempfile::tempdir().unwrap();
    let built = crate::document_bundle::build(&extraction, run.path()).unwrap();
    assert_eq!(built.added_artifacts.len(), 2);
    for (caption, expected) in [("First", "first"), ("Second", "second")] {
        let node = built
            .bundle
            .nodes
            .iter()
            .find(|n| n.kind == "figure" && n.text == caption)
            .unwrap();
        assert_eq!(node.asset_ids.len(), 1);
        let asset = built
            .bundle
            .assets
            .iter()
            .find(|a| a.id == node.asset_ids[0])
            .unwrap();
        assert_eq!(
            fs::read_to_string(run.path().join(&asset.rel_path)).unwrap(),
            expected
        );
    }
}

#[test]
fn repeated_graphics_and_paths_do_not_multiply_references_or_searches() {
    let project = tempfile::tempdir().unwrap();
    let root = project.path();
    fs::create_dir(root.join("figures")).unwrap();
    fs::write(root.join("figures/irf.png"), b"image").unwrap();
    let paths = format!(
        "{}{}",
        "{figures/}".repeat(100),
        (0..100)
            .map(|i| format!("{{folder{i}/}}"))
            .collect::<String>()
    );
    let content = format!(
        "\\graphicspath{{{paths}}}\n{}",
        "\\includegraphics{irf}\n".repeat(100)
    );
    assert!(latex_references(&content).is_empty());
    assert!(resolved_source_includes(&content, root).is_empty());
    fs::write(root.join("main.tex"), content).unwrap();
    let staged = tempfile::tempdir().unwrap();
    // Repeating even the distinct paths for all uses would exceed the
    // probe budget. Only one lookup of this name is needed.
    stage_latex_project(&root.join("main.tex"), root, staged.path()).unwrap();
    assert!(staged.path().join("figures/irf.png").is_file());
}

#[test]
fn too_many_unmatched_figure_candidates_report_the_lookup_limit() {
    let project = tempfile::tempdir().unwrap();
    let root = project.path();
    let paths = (0..200).map(|i| format!("{{d{i}/}}")).collect::<String>();
    let images = (0..100)
        .map(|i| format!("\\includegraphics{{g{i}}}\n"))
        .collect::<String>();
    let main = root.join("main.tex");
    fs::write(&main, format!("\\graphicspath{{{paths}}}\n{images}")).unwrap();
    let staged = tempfile::tempdir().unwrap();
    let error = stage_latex_project(&main, root, staged.path()).unwrap_err();
    assert!(error.contains("figure lookup exceeded"), "{error}");
}

#[test]
fn every_literal_and_nested_include_counts_against_one_expansion_budget() {
    let project = tempfile::tempdir().unwrap();
    let root = project.path().canonicalize().unwrap();
    let main = root.join("main.tex");
    let chapter = root.join("chapter.tex");
    fs::write(&main, r"\input{chapter}").unwrap();
    fs::write(root.join("large.tex"), "x".repeat(MAX_LATEX_SIZE - 2)).unwrap();
    fs::write(root.join("empty.tex"), "").unwrap();
    for body in [
        r"é\input{large}",
        r"\input{large}é\input{empty}",
        r"\input{large}é",
    ] {
        fs::write(&chapter, body).unwrap();
        let result = extract_latex(&main, &root, &mut Vec::new()).unwrap();
        assert_eq!(result.len(), MAX_LATEX_SIZE);
        fs::write(&chapter, body.replace('é', "é!")).unwrap();
        let error = extract_latex(&main, &root, &mut Vec::new()).unwrap_err();
        assert!(error.contains("byte limit"), "{error}");
    }
    // The file itself exceeds the reader's limit. An ordinary unreadable
    // include is left in place with a warning, but a size error must stop.
    fs::write(&chapter, "x".repeat(MAX_LATEX_SIZE + 1)).unwrap();
    assert!(extract_latex(&main, &root, &mut Vec::new())
        .unwrap_err()
        .contains("byte limit"));
}

/// A project of `files`, as a Review reads it.
struct Read {
    _folders: [tempfile::TempDir; 2],
    text: String,
    notes: Vec<String>,
    bundle: crate::document_bundle::DocumentBundle,
}

/// Capture `files`, whose `paper/main.tex` is the document, and read them.
fn read_project(files: &[(&str, &str)]) -> Read {
    let project = tempfile::tempdir().unwrap();
    for (name, content) in files {
        let path = project.path().join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, content).unwrap();
    }
    let private = tempfile::tempdir().unwrap();
    let root = stage_selected_source(&project.path().join("paper"), "document", private.path())
        .unwrap()
        .source_path
        .unwrap()
        .canonicalize()
        .unwrap();
    let main = root.join("main.tex");
    let mut notes = staged::notes(&root);
    let extraction = crate::models::ExtractionResult {
        text: extract_latex(&main, &root, &mut notes).unwrap(),
        method: "latex".into(),
        source_path: main.display().to_string(),
        paper_hash: "0123456789abcdef".into(),
        quality_notes: vec![],
    };
    let run = private.path().join("run");
    fs::create_dir(&run).unwrap();
    let bundle = crate::document_bundle::build(&extraction, &run)
        .unwrap()
        .bundle;
    Read {
        _folders: [project, private],
        text: extraction.text,
        notes,
        bundle,
    }
}

impl Read {
    /// The files attached to `caption`'s figure.
    fn attached(&self, caption: &str) -> Vec<&str> {
        let figure = self
            .bundle
            .nodes
            .iter()
            .find(|node| node.kind == "figure" && node.text == caption)
            .unwrap();
        let label = |id: &String| {
            let asset = self.bundle.assets.iter().find(|asset| asset.id == *id);
            // A copied figure is named by its place in the paper: `001_map.png`.
            asset.unwrap().label.split_once('_').unwrap().1
        };
        figure.asset_ids.iter().map(label).collect()
    }
}

#[test]
fn files_named_through_a_macro_are_read_as_tex_reads_them() {
    // The folders are named in a preamble that the main file includes, and
    // one table is reached only through a file that is itself named that way.
    let read = read_project(&[
        (
            "paper/main.tex",
            r"\documentclass{article}
\input{preamble}
\graphicspath{{\figdir/maps/}}
\begin{document}
\input{\tabdir/t1}
\begin{figure}\includegraphics{\figdir/f1}\caption{Event study}\end{figure}
\begin{figure}\includegraphics{map}\caption{Map}\end{figure}
\input{\numbersfile}
\bibliography{\bibdir/refs}
\end{document}",
        ),
        (
            "paper/preamble.tex",
            r"\newcommand{\outdir}{../output}
\newcommand*{\tabdir}{\outdir/tables}
\def\figdir{\outdir/figures}
\newcommand{\bibdir}{bib}
\newcommand{\numbersfile}{numbers.txt}",
        ),
        ("output/tables/t1.tex", "TABLE ONE\n\\input{\\tabdir/t2}\n"),
        ("output/tables/t2.tex", "TABLE TWO\n"),
        ("output/figures/f1.pdf", "event study"),
        ("output/figures/maps/map.png", "map"),
        ("paper/numbers.txt", "0.042"),
        ("paper/bib/refs.bib", "@book{a,title={A}}"),
    ]);
    for found in ["TABLE ONE", "TABLE TWO", "0.042"] {
        assert!(read.text.contains(found), "{found}: {}", read.text);
    }
    assert_eq!(read.attached("Event study"), ["f1.pdf"]);
    assert_eq!(read.attached("Map"), ["map.png"]);
    assert_eq!(read.bundle.assets.len(), 2);
    assert!(
        !read
            .notes
            .iter()
            .any(|note| note.contains("not found") || note.contains("ould not")),
        "{:?}",
        read.notes
    );
    let root = read._folders[1].path().join("source");
    assert_eq!(
        staged::reference(&root, &root, "\\bibdir/refs"),
        Some(Some(root.canonicalize().unwrap().join("bib/refs.bib")))
    );
}

#[test]
fn each_file_an_unresolved_macro_names_is_reported() {
    let read = read_project(&[
        (
            "paper/main.tex",
            r"\documentclass{article}
\newcommand{\tabdir}{/Users/someone/tables}
\newcommand{\tab}[1]{\input{tables/#1}}
\newcommand{\fig}[1]{\includegraphics{\figdir/#1}}
\graphicspath{{\plotdir/}}
\begin{document}
\input{\tabdir/t1}
\begin{figure}\includegraphics{\figdir/f1}\caption{First}\end{figure}
\begin{figure}\includegraphics{f2}\caption{Second}\end{figure}
\fig{f3}
\bibliography{\bibdir/refs}
\input{absent}
\end{document}",
        ),
        ("paper/tables/t1.tex", "TABLE ONE"),
        ("paper/figures/f1.pdf", "first"),
        ("paper/f2.pdf", "second"),
    ]);
    assert!(read.text.contains("\\input{\\tabdir/t1}"), "{}", read.text);
    assert!(read.attached("First").is_empty());
    // A figure that could not be found keeps its place, so later ones do too.
    assert_eq!(read.attached("Second"), ["f2.pdf"]);
    for named in [
        "\\input{\\tabdir/t1}",
        "figure '\\figdir/f1'",
        "graphics path '\\plotdir'",
        "bibliography '\\bibdir/refs'",
    ] {
        assert!(
            read.notes
                .iter()
                .any(|note| note.contains(named) && note.contains("macro that Pipeline could not")),
            "{named}: {:?}",
            read.notes
        );
    }
    assert!(
        read.notes
            .iter()
            .any(|note| note.starts_with("\\input{tables/#1}") && note.contains("an argument")),
        "{:?}",
        read.notes
    );
    assert_eq!(
        read.notes
            .iter()
            .filter(|note| note.contains("The images placed with \\fig were left out"))
            .count(),
        1,
        "{:?}",
        read.notes
    );
    assert!(!read.notes.iter().any(|note| note.contains("figdir/#1")));
    // The folder was selected, so selecting it is no advice.
    assert!(read
        .notes
        .contains(&"\\input{absent} — file not found.".to_string()));
}

#[test]
fn a_dot_in_a_file_name_does_not_hide_its_extension() {
    let read = read_project(&[
        (
            "paper/main.tex",
            r"\documentclass{article}
\begin{document}
\input{sec/results_v1.2}
\begin{figure}\includegraphics{fig/fig_3.1}\caption{Dotted}\end{figure}
\begin{figure}\includegraphics[width=1in]{{fig/beta0.5}.pdf}\caption{Braced}\end{figure}
\input{numbers.txt}
\input{../shared/notes.v2}
\bibliography{refs.v3}
\end{document}",
        ),
        ("paper/sec/results_v1.2.tex", "RESULTS SECTION"),
        ("paper/fig/fig_3.1.pdf", "dotted"),
        ("paper/fig/beta0.5.pdf", "braced"),
        ("paper/numbers.txt", "0.042"),
        ("paper/numbers.txt.tex", "NOT THIS ONE"),
        ("paper/refs.v3.bib", "@book{a,title={A}}"),
        ("shared/notes.v2.tex", "SHARED NOTES"),
    ]);
    for found in ["RESULTS SECTION", "0.042", "SHARED NOTES"] {
        assert!(read.text.contains(found), "{found}: {}", read.text);
    }
    assert!(!read.text.contains("NOT THIS ONE"));
    assert_eq!(read.attached("Dotted"), ["fig_3.1.pdf"]);
    assert_eq!(read.attached("Braced"), ["beta0.5.pdf"]);
    assert_eq!(read.bundle.assets.len(), 2);
    assert!(
        !read
            .notes
            .iter()
            .any(|note| note.contains("not found") || note.contains("ould not")),
        "{:?}",
        read.notes
    );
    let root = read._folders[1].path().join("source");
    assert!(root.join("refs.v3.bib").is_file());

    // The same names are found in a source that was not captured.
    let project = read._folders[0].path().canonicalize().unwrap();
    let paper = project.join("paper");
    let mut notes = Vec::new();
    let text = extract_latex(&paper.join("main.tex"), &paper, &mut notes).unwrap();
    for found in ["RESULTS SECTION", "0.042", "SHARED NOTES"] {
        assert!(text.contains(found), "{found}: {text}");
    }
}

#[test]
fn a_file_with_a_dotted_name_and_no_usable_one_is_still_reported() {
    let read = read_project(&[(
        "paper/main.tex",
        r"\documentclass{article}
\begin{document}
\input{sec/results_v1.2}
\includegraphics{fig/fig_3.1}
\end{document}",
    )]);
    assert!(read
        .notes
        .contains(&"\\input{sec/results_v1.2} — file not found.".to_string()));
    assert!(read.notes.contains(
        &"Could not find the referenced figure 'fig/fig_3.1' in the captured project.".to_string()
    ));
}

#[test]
fn an_included_file_ends_where_tex_stops_reading_it() {
    let read = read_project(&[
        (
            "paper/main.tex",
            r"\documentclass{article}
\begin{document}
\input{first}
\input{guarded}
\begin{figure}\includegraphics{last}\caption{Last}\end{figure}
\end{document}",
        ),
        (
            "paper/first.tex",
            "KEPT\n\\endinput % the rest is notes\nOLD DRAFT \\input{gone}\n\\includegraphics{old}\n",
        ),
        (
            "paper/guarded.tex",
            "\\ifdefined\\once\n\\endinput\n\\fi\nALSO KEPT\n",
        ),
        ("paper/old.pdf", "old"),
        ("paper/last.pdf", "last"),
    ]);
    assert!(read.text.contains("KEPT\n\\endinput"), "{}", read.text);
    assert!(read.text.contains("ALSO KEPT"), "{}", read.text);
    assert!(!read.text.contains("OLD DRAFT"), "{}", read.text);
    assert_eq!(read.attached("Last"), ["last.pdf"]);
    assert!(
        !read.notes.iter().any(|note| note.contains("gone")),
        "{:?}",
        read.notes
    );
}

#[test]
fn a_comment_that_ends_an_included_file_does_not_reach_past_it() {
    let read = read_project(&[
        (
            "paper/main.tex",
            r"\documentclass{article}
\begin{document}
\input{table} \includegraphics{one}
\begin{figure}\includegraphics{two}\caption{Two}\end{figure}
\end{document}",
        ),
        ("paper/table.tex", "TABLE\n% made by esttab"),
        ("paper/one.pdf", "one"),
        ("paper/two.pdf", "two"),
    ]);
    assert!(
        read.text
            .contains("% made by esttab\n \\includegraphics{one}"),
        "{}",
        read.text
    );
    assert_eq!(read.attached("Two"), ["two.pdf"]);
    assert_eq!(read.bundle.assets.len(), 2);
}
