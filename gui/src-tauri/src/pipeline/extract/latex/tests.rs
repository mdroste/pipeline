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
