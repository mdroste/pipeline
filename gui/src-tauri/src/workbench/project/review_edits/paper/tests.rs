use super::*;
use crate::models::{DocumentEdit, EditChange, EditSet};
use crate::workbench::project::map::prepare;
use crate::workbench::project::review_edits::{accepted_changes, Reason};
use crate::workbench::project::test_support::{copy, fixture, mutation, Fixture};
use crate::workbench::project::{studio_mutate, ProjectAction, StudioAction, StudioMutation};

const INTRO: &str = "Small schools teach most pupils in the region \\citep{lee-2020}. In order to see why, we follow them for ten years.\n";

/// A paper with its introduction in another file, and an old draft of it.
fn project() -> Fixture {
    let f = fixture();
    let write = |path: &str, text: &str| {
        let path = f.root.join(path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    };
    write("draft/schools.tex", &paper("\\input{sections/intro}"));
    write("draft/sections/intro.tex", INTRO);
    write("main.tex", &paper(&format!("An earlier draft.\n\n{INTRO}")));
    f
}

fn paper(body: &str) -> String {
    format!("\\documentclass{{article}}\n\\begin{{document}}\n{body}\n\\end{{document}}\n")
}

fn accept(edit: &str) -> [crate::models::EditChoice; 1] {
    [crate::models::EditChoice {
        edit: edit.into(),
        ..Default::default()
    }]
}

fn changes(original: &str, replacement: &str) -> Vec<AcceptedChange> {
    let document = format!("<!-- PAGE 1 -->\n{original} After it.");
    let set = EditSet {
        edits: vec![
            DocumentEdit {
                id: "opening-1".into(),
                original: original.into(),
                replacement: replacement.into(),
                page: Some(1),
                ..Default::default()
            },
            DocumentEdit {
                id: "opening-2".into(),
                ..Default::default()
            },
        ],
        ..Default::default()
    };
    accepted_changes(&set, Some(&document), &accept("opening-1"))
}

#[test]
fn the_paper_the_review_read_is_changed_and_an_old_draft_is_not() {
    let f = project();
    let prepared = prepare(&f.store, &f.ws).unwrap();
    let changes = changes(
        "In order to see why, we follow them for ten years.",
        "To see why, we follow them for ten years.",
    );
    assert_eq!(changes[0].after, " After it.");
    let plan = |reviewed: &str, root: Option<&str>| {
        review_edit_plan(&prepared, &changes, reviewed, root, false)
    };
    let made = plan("/elsewhere/Schools.pdf", None).unwrap();
    assert_eq!(made.root.as_deref(), Some("draft/schools.tex"));
    assert_eq!(made.roots, ["draft/schools.tex", "main.tex"]);
    assert_eq!(made.files.len(), 1);
    assert_eq!(made.files[0].path, "draft/sections/intro.tex");
    assert_eq!(
        made.files[0].content,
        INTRO.replace("In order to see why", "To see why")
    );
    // The researcher's own choice wins, and must still be there.
    let made = plan("schools.pdf", Some("main.tex")).unwrap();
    assert_eq!(made.files[0].path, "main.tex");
    assert!(plan("schools.pdf", Some("gone.tex")).is_err());
    // Of two drafts with the PDF's name, the one that has the text.
    let other = f.root.join("old");
    std::fs::create_dir(&other).unwrap();
    std::fs::write(
        other.join("schools.tex"),
        "\\documentclass{article}\n\\begin{document}\nNothing alike.\n\\end{document}\n",
    )
    .unwrap();
    let made = plan("schools.pdf", None).unwrap();
    assert_eq!(made.root.as_deref(), Some("draft/schools.tex"));
    std::fs::remove_dir_all(&other).unwrap();
    // Planning wrote nothing.
    let intro = f.root.join("draft/sections/intro.tex");
    assert_eq!(std::fs::read_to_string(&intro).unwrap(), INTRO);

    // The app stages the text in a private copy, and accepting it there
    // is what changes the project.
    let file = &plan("schools.pdf", None).unwrap().files[0];
    let edit = copy(&f, &[&file.path]);
    studio_mutate(
        &f.store,
        StudioMutation {
            workspace_id: f.ws.clone(),
            operation_id: "stage-edits".into(),
            action: StudioAction::SaveText {
                checkpoint_id: Some(edit.id.clone()),
                path: file.path.clone(),
                expected_hash: file.hash.clone(),
                content: file.content.clone(),
            },
        },
    )
    .unwrap();
    let edit = mutation(
        &f,
        ProjectAction::CaptureChanges {
            checkpoint_id: edit.id,
        },
    );
    assert_eq!(std::fs::read_to_string(&intro).unwrap(), INTRO);
    mutation(
        &f,
        ProjectAction::Apply {
            checkpoint_id: edit.id.clone(),
            paths: vec![file.path.clone()],
            expected_revision: edit.revision,
        },
    );
    assert_eq!(std::fs::read_to_string(&intro).unwrap(), file.content);

    // Now it is there, also when a draft that never had it is.
    std::fs::create_dir(&other).unwrap();
    std::fs::write(other.join("schools.tex"), paper(INTRO)).unwrap();
    let made = plan("schools.pdf", None).unwrap();
    assert_eq!(made.root.as_deref(), Some("draft/schools.tex"));
    assert!(made.files.is_empty() && made.placed.is_empty() && made.unplaced.is_empty());
}

#[test]
fn a_paragraph_is_read_from_the_paper_the_review_read() {
    let f = project();
    let prepared = prepare(&f.store, &f.ws).unwrap();
    let passage = &changes(
        "Small schools teach most pupils in the region (Lee, 2020). In order to see why, we follow them for ten years.",
        "",
    )[0];
    let source =
        |root: Option<&str>| paragraph_source(&prepared, passage, "schools.pdf", root, false);
    let made = source(None).unwrap();
    assert_eq!(made.root.as_deref(), Some("draft/schools.tex"));
    assert_eq!(made.text.as_deref(), Some(INTRO.trim()));
    // The file it is in and its line there, for the editor to open.
    let place = |made: &ParagraphSource| (made.path.clone(), made.line);
    assert_eq!(
        place(&made),
        (Some("draft/sections/intro.tex".to_string()), Some(1))
    );
    let other = source(Some("main.tex")).unwrap();
    assert_eq!(other.root.as_deref(), Some("main.tex"));
    assert_eq!(place(&other), (Some("main.tex".to_string()), Some(5)));
    assert!(source(Some("gone.tex")).is_err());

    // What the author writes from it goes into the same file.
    let mut change = passage.clone();
    change.whole = true;
    change.source = made.text;
    change.replacement = "We follow small schools \\citep{lee-2020} for a decade.".into();
    let made = review_edit_plan(&prepared, &[change.clone()], "schools.pdf", None, false).unwrap();
    assert_eq!(made.files[0].path, "draft/sections/intro.tex");
    assert_eq!(made.files[0].content, format!("{}\n", change.replacement));

    // Without the paragraph there is a reason, and without a paper neither.
    std::fs::write(f.root.join("draft/sections/intro.tex"), "Gone.\n").unwrap();
    let made = source(None).unwrap();
    assert_eq!(place(&made), (None, None));
    assert_eq!((made.text, made.reason), (None, Some(Reason::NotFound)));
    // Put another way, it is still opened, in the draft that comes closest.
    let near = "Most pupils in the region go to small schools \\citep{lee-2020}. To see why, we follow them for ten years.\n";
    std::fs::write(f.root.join("draft/sections/intro.tex"), near).unwrap();
    std::fs::create_dir(f.root.join("old")).unwrap();
    std::fs::write(f.root.join("old/schools.tex"), paper("Nothing alike.")).unwrap();
    let made = source(None).unwrap();
    assert_eq!(made.root.as_deref(), Some("draft/schools.tex"));
    assert_eq!(
        place(&made),
        (Some("draft/sections/intro.tex".to_string()), Some(1))
    );
    assert_eq!(made.near, Some(Near::Reworded));
    assert_eq!((made.text, made.reason), (None, Some(Reason::NotFound)));
    let empty = fixture();
    let prepared = prepare(&empty.store, &empty.ws).unwrap();
    let made = paragraph_source(&prepared, passage, "schools.pdf", None, false).unwrap();
    assert!(made.root.is_none() && made.text.is_none() && made.reason.is_none());
}

#[test]
fn a_project_without_latex_has_nothing_to_change() {
    let f = fixture();
    std::fs::write(f.root.join("notes.md"), INTRO).unwrap();
    let prepared = prepare(&f.store, &f.ws).unwrap();
    let made = review_edit_plan(&prepared, &changes("a b c", "d"), "x.pdf", None, false).unwrap();
    assert!(made.root.is_none() && made.roots.is_empty() && made.files.is_empty());
}

#[test]
fn a_file_that_is_not_utf_8_is_left_alone() {
    let f = project();
    let mut latin = b"Caf\xe9s closed. ".to_vec();
    latin.extend_from_slice(INTRO.as_bytes());
    std::fs::write(f.root.join("draft/sections/intro.tex"), latin).unwrap();
    let prepared = prepare(&f.store, &f.ws).unwrap();
    let changes = changes("In order to see why, we follow them for ten years.", "");
    let made = review_edit_plan(&prepared, &changes, "schools.pdf", None, false).unwrap();
    assert!(made.files.is_empty());
    assert_eq!(made.unplaced[0].reason, Reason::NotFound);
}

#[test]
fn every_place_of_an_accepted_edit_comes_with_its_own_surroundings() {
    let document = "One. Same words here. Two. Same words here. Three.";
    let second = document.rfind("Same").unwrap();
    let set = EditSet {
        source_hash: crate::pipeline::editorial::product::source_hash(Some(document)),
        edits: vec![DocumentEdit {
            id: "e".into(),
            original: "One.".into(),
            together: true,
            more: vec![EditChange {
                original: "Same words here.".into(),
                span: Some((second, second + 16)),
                ..Default::default()
            }],
            ..Default::default()
        }],
        ..Default::default()
    };
    let made = accepted_changes(&set, Some(document), &accept("e"));
    assert_eq!(made.len(), 2);
    assert_eq!(
        (made[1].place, made[1].copies, made[1].together),
        (1, 2, true)
    );
    assert!(made[1].before.ends_with("here. Two. "));
    assert_eq!(made[1].after, " Three.");
    assert!(accepted_changes(&set, Some(document), &[]).is_empty());
}
