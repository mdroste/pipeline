use super::*;

const PAPER: &str = "\\section{Introduction}\\label{sec:intro}\n\nSmall schools are a central feature of rural life. They teach 84\\% of pupils in the region, up from 60\\% a decade ago \\citep{lee-2020,park-2021}.\\footnote{Small schools enroll fewer than 100 pupils. We drop private schools.} Yet little is known about them.\n\n% Results\nFunding fell by \\Result{drop}\\% after the reform, as Figure \\ref{fig:main} shows.\nTeachers---most of them \\emph{part time}---left first. In what one principal called ``a real shock,'' scores fell too.\nThe effect is $\\beta = -0.4$ in the largest towns.\n";

fn change(original: &str, replacement: &str) -> AcceptedChange {
    AcceptedChange {
        edit: "e".into(),
        original: original.into(),
        replacement: replacement.into(),
        copies: 1,
        ..Default::default()
    }
}

fn paper() -> Vec<(String, String)> {
    vec![("main.tex".into(), PAPER.into())]
}

/// The paper after one change, or why it was refused.
fn after(original: &str, replacement: &str) -> Result<String, Reason> {
    let plan = plan(&paper(), &[change(original, replacement)], false);
    match plan.unplaced.first() {
        Some(row) => Err(row.reason),
        None => Ok(plan
            .files
            .into_iter()
            .next()
            .map_or(PAPER.to_string(), |file| file.content)),
    }
}

#[test]
fn only_the_words_that_differ_change() {
    // The PDF prints the citations as question marks, or in full.
    for citation in ["(??)", "(Lee 2020; Park and Kim 2021)"] {
        let edited = after(
            &format!("Small schools are a central feature of rural life. They teach 84% of pupils in the region, up from 60% a decade ago {citation}."),
            &format!("Small schools teach 84% of pupils in the region, up from 60% a decade ago {citation}."),
        )
        .unwrap();
        assert_eq!(
            edited,
            PAPER.replace(
                "Small schools are a central feature of rural life. They teach",
                "Small schools teach"
            )
        );
    }
}

#[test]
fn new_text_is_written_as_latex() {
    let edited = after(
        "Teachers—most of them part time—left first.",
        "Teachers left first: 40% went within a year, “for good” – at a cost of $3 million.",
    );
    // The dashes go with an emphasized phrase, which the PDF doesn't show.
    assert_eq!(edited, Err(Reason::Formatting));
    let edited = after(
        "scores fell too.",
        "scores fell 5% & “never recovered” – at a cost of $3 million.",
    )
    .unwrap();
    assert!(edited.contains(
        "scores fell 5\\% \\& ``never recovered'' -- at a cost of \\$3 million.\nThe effect"
    ));
}

#[test]
fn what_the_text_does_not_spell_out_is_left_to_the_author() {
    // A macro's number, a new reference, a footnote, and a formula.
    assert_eq!(
        after(
            "Funding fell by 12% after the reform, as Figure 1 shows.",
            "Funding fell by 15% after the reform, as Figure 1 shows."
        ),
        Err(Reason::Macro)
    );
    // A cross-reference typed by hand would go stale.
    assert_eq!(
        after(
            "Funding fell by 12% after the reform, as Figure 1 shows.",
            "Funding fell by 12% after the reform, as Figure 2 shows."
        ),
        Err(Reason::Reference)
    );
    assert_eq!(
        after(
            "a decade ago (??). Yet little is known about them.",
            "a decade ago (??), yet little is known about them."
        ),
        Err(Reason::Note)
    );
    assert_eq!(
        after(
            "The effect is $ \\beta = -0.4 $ in the largest towns.",
            "The effect is $ \\gamma = -0.4 $ in the largest towns."
        ),
        Err(Reason::Formula)
    );
    assert_eq!(
        after("Nothing like this is there.", ""),
        Err(Reason::NotFound)
    );
}

#[test]
fn text_around_a_macro_a_formula_or_a_quotation_still_changes() {
    let edited = after(
        "Funding fell by 12% after the reform, as Figure 1 shows.",
        "Funding fell by 12% once the reform began (Figure 1).",
    );
    assert_eq!(
        edited.unwrap(),
        PAPER.replace(
            "\\% after the reform, as Figure \\ref{fig:main} shows.",
            "\\% once the reform began (Figure \\ref{fig:main})."
        )
    );
    let edited = after(
        "In what one principal called “a real shock,” scores fell too. The effect is $ \\beta = -0.4 $ in the largest towns.",
        "Scores fell too, in what one principal called “a real shock.” The effect is $ \\beta = -0.4 $ in large towns.",
    )
    .unwrap();
    assert!(edited.contains("Scores fell too, in what one principal called ``a real shock.''"));
    assert!(edited.contains("The effect is $\\beta = -0.4$ in large towns."));
}

#[test]
fn references_macros_and_formulas_move_with_their_words() {
    for figure in ["1", "??"] {
        let edited = after(
            &format!("Funding fell by 12% after the reform, as Figure {figure} shows."),
            &format!("Figure {figure} shows that a 12% fall in funding followed the reform."),
        );
        assert_eq!(
            edited.unwrap(),
            PAPER.replace(
                "Funding fell by \\Result{drop}\\% after the reform, as Figure \\ref{fig:main} shows.",
                "Figure \\ref{fig:main} shows that a \\Result{drop}\\% fall in funding followed the reform."
            )
        );
    }
    // A formula the paper has elsewhere is written as it is there.
    let edited = after(
        "Yet little is known about them.",
        "Yet little is known about $ \\beta = -0.4 $.",
    );
    assert!(edited.unwrap().contains("known about $\\beta = -0.4$.\n"));
}

#[test]
fn a_deleted_sentence_takes_its_space_or_its_line_along() {
    let edited = after("Small schools are a central feature of rural life.", "").unwrap();
    assert!(edited.contains("\n\nThey teach 84\\%"));
    let edited = after("The effect is $ \\beta = -0.4 $ in the largest towns.", "").unwrap();
    assert!(edited.ends_with("scores fell too.\n"));
    // A citation goes when the whole sentence it is in does.
    let edited = after(
        "Funding fell by 12% after the reform, as Figure 1 shows.",
        "",
    )
    .unwrap();
    assert!(edited.contains("% Results\nTeachers---most"));
    // Inside a footnote.
    let edited = after("We drop private schools.", "").unwrap();
    assert!(edited.contains("\\footnote{Small schools enroll fewer than 100 pupils.} Yet"));
    // A footnote left empty goes too, whether or not its number is quoted.
    let edited = after(
        "$ ^{1} $Small schools enroll fewer than 100 pupils. We drop private schools.",
        "",
    )
    .unwrap();
    assert!(edited.contains("park-2021}. Yet little"));
}

#[test]
fn neighboring_sentences_can_both_go() {
    let texts = |body: &str| vec![("main.tex".to_string(), body.to_string())];
    let body = "Schools closed in 2019. Pupils moved to larger ones. Costs also reflect transport. The estimates describe towns.\n\nScores fell.\n";
    let cut = |sentences: &[&str]| {
        let changes: Vec<_> = sentences
            .iter()
            .enumerate()
            .map(|(index, sentence)| AcceptedChange {
                edit: format!("e{index}"),
                ..change(sentence, "")
            })
            .collect();
        let made = plan(&texts(body), &changes, false);
        assert!(made.unplaced.is_empty(), "{:?}", made.unplaced);
        // LaTeX ignores a space left at the end of a line.
        made.files[0].content.replace(" \n", "\n")
    };
    let last = [
        "Costs also reflect transport.",
        "The estimates describe towns.",
    ];
    let expected =
        "Schools closed in 2019. Pupils moved to larger ones.\n\nScores fell.\n".to_string();
    assert_eq!(cut(&last), expected);
    assert_eq!(cut(&[last[1], last[0]]), expected);
    assert_eq!(
        cut(&["Pupils moved to larger ones.", last[0]]),
        "Schools closed in 2019. The estimates describe towns.\n\nScores fell.\n"
    );
}

#[test]
fn copies_are_told_apart_by_the_text_around_them() {
    let files = vec![
        (
            "a.tex".to_string(),
            "We study rural towns over a decade. Small schools lose most of the funding. Next we turn to prices.\n".to_string(),
        ),
        (
            "b.tex".to_string(),
            "Wages rose for every teacher we follow. Small schools lose most of the funding. This concludes the paper.\n".to_string(),
        ),
    ];
    let mut second = change("Small schools lose most of the funding.", "");
    second.copies = 2;
    second.before = "Wages rose for every teacher we follow.".into();
    second.after = "This concludes the paper.".into();
    let made = plan(&files, std::slice::from_ref(&second), false);
    assert_eq!(made.placed[0].path, "b.tex");
    assert_eq!(made.files.len(), 1);

    second.before.clear();
    second.after.clear();
    let made = plan(&files, &[second], false);
    assert_eq!(made.unplaced[0].reason, Reason::Several);
    assert!(made.files.is_empty());
}

#[test]
fn a_set_goes_in_whole_or_not_at_all_and_edits_do_not_overlap() {
    let mut found = change("Yet little is known about them.", "");
    let mut lost = change("This sentence is not in the paper.", "");
    lost.place = 1;
    (found.together, lost.together) = (true, true);
    let made = plan(&paper(), &[found.clone(), lost], false);
    assert_eq!((made.placed.len(), made.unplaced.len()), (0, 2));
    assert!(made.files.is_empty());

    let mut other = change(
        "Yet little is known about them.",
        "Little is known about them.",
    );
    other.edit = "f".into();
    let made = plan(&paper(), &[found, other], false);
    assert_eq!(made.placed.len(), 1);
    assert_eq!(made.unplaced[0].reason, Reason::Overlap);
}

#[test]
fn a_review_of_the_latex_itself_keeps_its_commands() {
    let made = plan(
        &paper(),
        &[change(
            "They teach 84\\% of pupils in the region, up from 60\\% a decade ago \\citep{lee-2020,park-2021}.",
            "They teach 84\\% of the region's pupils \\citep{lee-2020,park-2021}, up from 60\\% a decade ago.",
        )],
        true,
    );
    assert!(made.unplaced.is_empty(), "{:?}", made.unplaced);
    assert!(made.files[0].content.contains(
        "They teach 84\\% of the region's pupils \\citep{lee-2020,park-2021}, up from 60\\% a decade ago.\\footnote{"
    ));
}
