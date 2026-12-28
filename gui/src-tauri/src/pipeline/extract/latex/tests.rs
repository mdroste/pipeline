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
