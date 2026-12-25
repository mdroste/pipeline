//! Staging a LaTeX project's referenced files into the private source view.

use super::super::latex::STAGING_NOTES_FILE;
use super::super::stage_latex_project;
use std::fs;

#[test]
fn an_unreadable_figure_or_bibliography_is_skipped_but_unreadable_text_stops_the_review() {
    use std::os::unix::fs::PermissionsExt as _;
    // Permissions do not stop root, so the files would stage.
    if unsafe { libc::geteuid() } == 0 {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let project = dir.path().join("project");
    fs::create_dir_all(project.join("fig")).unwrap();
    fs::write(
        project.join("main.tex"),
        "\\documentclass{article}\n\\begin{document}\nText.\n\\includegraphics{fig/old_plot}\n\\input{sec}\n\\end{document}\n",
    )
    .unwrap();
    fs::write(project.join("sec.tex"), "Section text.\n").unwrap();
    // An unreadable figure, such as an offline cloud placeholder, and a stale
    // compiled bibliography that nothing names.
    for name in ["fig/old_plot.pdf", "main.bbl"] {
        fs::write(project.join(name), "unreadable").unwrap();
        fs::set_permissions(project.join(name), fs::Permissions::from_mode(0o000)).unwrap();
    }
    let staged = dir.path().join("staged");
    fs::create_dir(&staged).unwrap();

    stage_latex_project(&project.join("main.tex"), &project, &staged).unwrap();

    assert!(staged.join("sec.tex").is_file());
    assert!(!staged.join("fig/old_plot.pdf").exists());
    assert!(!staged.join("main.bbl").exists());
    let notes = fs::read_to_string(staged.join(STAGING_NOTES_FILE)).unwrap();
    assert!(notes.contains("old_plot.pdf"), "{notes}");
    assert!(notes.contains("main.bbl"), "{notes}");
    assert!(
        notes.contains("Skipped a referenced file that could not be staged"),
        "{notes}"
    );

    // Text the Review reads still has to stage.
    fs::set_permissions(project.join("sec.tex"), fs::Permissions::from_mode(0o000)).unwrap();
    let staged = dir.path().join("staged_again");
    fs::create_dir(&staged).unwrap();
    let error = stage_latex_project(&project.join("main.tex"), &project, &staged).unwrap_err();
    assert!(error.contains("sec.tex"), "{error}");
    for name in ["fig/old_plot.pdf", "main.bbl", "sec.tex"] {
        fs::set_permissions(project.join(name), fs::Permissions::from_mode(0o644)).unwrap();
    }
}
