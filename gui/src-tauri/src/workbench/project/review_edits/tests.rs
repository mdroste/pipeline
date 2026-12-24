use super::*;

const PAPER: &str = "\\section{Introduction}\\label{sec:intro}\n\nSmall schools are a central feature of rural life. They teach 84\\% of pupils in the region, up from 60\\% a decade ago \\citep{lee-2020,park-2021}.\\footnote{Small schools enroll fewer than 100 pupils. We drop private schools.} Yet little is known about them.\n\n% Results\nFunding fell by \\Result{drop}\\% after the reform, as Figure \\ref{fig:main} shows.\nTeachers---most of them \\emph{part time}---left first. In what one principal called ``a real shock,'' scores fell too.\nThe effect is $\\beta = -0.4$ in the largest towns.\n";

pub(super) fn change(original: &str, replacement: &str) -> AcceptedChange {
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

#[test]
fn a_footnote_keeps_its_sentence() {
    let raw = "Schools opened in 2012.\\footnote{We count new buildings.} Enrollment doubled by 2015.\\footnote{Counts come from the register.}\nCosts rose.\n";
    let files = vec![("main.tex".to_string(), raw.to_string())];
    let after = |original: &str, new: &str, whole: bool, tex: bool| {
        let mut change = change(original, new);
        change.whole = whole;
        // The text of the PDF, or a sentence of the LaTeX.
        let made = plan(&files, &[change], tex);
        match made.unplaced.first() {
            Some(row) => Err(row.reason),
            None => Ok(made.files[0].content.clone()),
        }
    };
    let last = "Enrollment doubled by 2015.";
    let both = "Schools opened in 2012. Enrollment doubled by 2015.";
    for tex in [true, false] {
        // Cut, it would leave the footnote to another sentence.
        assert_eq!(after(last, "", false, tex), Err(Reason::Note));
        assert_eq!(
            after(last, "Enrollment soon doubled.", false, tex),
            Ok(raw.replace(last, "Enrollment soon doubled."))
        );
        assert_eq!(
            after(
                last,
                "Enrollment doubled by 2015. Costs did not.",
                false,
                tex
            ),
            Ok(raw.replace("register.}", "register.} Costs did not."))
        );
    }
    assert_eq!(
        after(
            both,
            &format!("{both} Small towns gained most."),
            true,
            false
        ),
        Ok(raw.replace("register.}", "register.} Small towns gained most."))
    );
    for new in [
        "Schools opened in 2012. Teachers left the largest towns.",
        "Teachers left the largest towns. Enrollment doubled by 2015.",
        "Schools opened in 2012. Teachers left. Nobody knows why they went.",
    ] {
        assert_eq!(after(both, new, true, false), Err(Reason::Note), "{new}");
    }
    assert_eq!(
        after(last, "Teachers left the largest towns.", true, false),
        Err(Reason::Note)
    );
}

#[test]
fn a_footnote_whose_sentences_all_go_leaves_nothing() {
    let cut = |raw: &str, sentences: &[&str], whole: bool| {
        let changes: Vec<_> = sentences
            .iter()
            .enumerate()
            .map(|(index, sentence)| AcceptedChange {
                edit: format!("e{index}"),
                whole,
                ..change(sentence, "")
            })
            .collect();
        let made = plan(&[("main.tex".into(), raw.into())], &changes, true);
        assert!(made.unplaced.is_empty(), "{:?}", made.unplaced);
        made.files[0].content.clone()
    };
    let (one, two) = ("We count new buildings.", "Closed ones are left out.");
    let raw = |before: &str| {
        format!("Schools opened in 2012.{before}\\footnote{{{one} {two}}} Enrollment doubled.\n")
    };
    let gone = "Schools opened in 2012. Enrollment doubled.\n";
    let both = format!("{one} {two}");
    for before in ["", "%\n"] {
        assert_eq!(cut(&raw(before), &[one, two], false), gone);
        assert_eq!(cut(&raw(before), &[&both], true), gone);
    }
    assert_eq!(
        cut(&raw(" % in towns\n"), &[&both], true),
        "Schools opened in 2012. % in towns\n Enrollment doubled.\n"
    );
}

#[test]
fn cut_sentences_leave_no_empty_line() {
    // It would start a paragraph.
    let raw = "Schools closed in 2019.\nPupils moved to larger ones. Costs also reflect\ntransport.\nThe estimates describe towns.\n\nScores fell.\n";
    let changes = [
        change("Pupils moved to larger ones.", ""),
        AcceptedChange {
            edit: "f".into(),
            ..change("Costs also reflect transport.", "")
        },
    ];
    let made = plan(&[("main.tex".into(), raw.into())], &changes, true);
    assert_eq!(
        made.files[0].content,
        "Schools closed in 2019.\nThe estimates describe towns.\n\nScores fell.\n"
    );
}

#[test]
fn a_change_takes_all_or_nothing_of_what_a_reference_prints() {
    let raw = "Small classes help, as in Table~\\ref{tab:main} \\citep{lee-2020} for all towns.\n";
    let files = vec![("main.tex".to_string(), raw.to_string())];
    let change = change(
        "Small classes help, as in Table 1 (Lee, 2020) for all towns.",
        "Small classes help, as in (Lee, 2020) for all towns.",
    );
    let made = plan(&files, &[change], false);
    match made.unplaced.first() {
        Some(row) => assert_eq!(row.reason, Reason::Reference),
        None => assert!(!made.files[0].content.contains("\\ref")),
    }
}

#[test]
fn copies_right_beside_each_other_are_told_apart() {
    let same = "Small schools lose most of the funding.";
    let raw = format!("Wages rose.\n\n{same}\n\n{same}\n\nThis ends the comparison of towns.\n");
    let mut second = change(same, "Funding falls.");
    second.copies = 2;
    second.before = format!("Wages rose. {same}");
    second.after = "This ends the comparison of towns.".into();
    let files = vec![("main.tex".to_string(), raw.clone())];
    for tex in [true, false] {
        let made = plan(&files, std::slice::from_ref(&second), tex);
        let (first, last) = raw.split_at(raw.rfind(same).unwrap());
        assert_eq!(
            made.files[0].content,
            format!("{first}{}", last.replace(same, "Funding falls."))
        );
    }
}

#[test]
fn a_change_to_latex_says_all_it_was_asked_to() {
    let raw = "Teachers left \\emph{most} towns first, in every state we study.\n";
    let after = |new: &str| {
        let old = "Teachers left \\emph{most} towns first, in every state we study.";
        let made = plan(
            &[("main.tex".into(), raw.into())],
            &[change(old, new)],
            true,
        );
        match made.unplaced.first() {
            Some(row) => Err(row.reason),
            None => Ok(made.files[0].content.clone()),
        }
    };
    // A word is kept with its command, once.
    assert_eq!(
        after("Few stayed in \\emph{most} towns, at a cost of $5 & more."),
        Ok("Few stayed in \\emph{most} towns, at a cost of \\$5 \\& more.\n".into())
    );
    // A command that came or went isn't left out in silence.
    assert_eq!(
        after("Teachers left most towns first, in every state we study."),
        Err(Reason::Formatting)
    );
    assert_eq!(
        after("Teachers left \\emph{most} towns first,\n\nin every state we study."),
        Err(Reason::Formatting)
    );
}

#[test]
fn a_sentence_that_is_gone_does_not_change_the_one_beside_it() {
    let (first, last) = (
        "We compare small and large classes in 2015.",
        "Costs rise as well, since more teachers are needed.",
    );
    let rise = |who: &str| format!("{who} scores rise by 3 percent in small classes.");
    let (math, reading) = (rise("Math"), rise("Reading"));
    let gone = |text: &str, sentence: &str, new: &str| {
        let (before, after) = text.split_once(sentence).unwrap();
        let asked = AcceptedChange {
            before: before.into(),
            after: after.into(),
            ..change(sentence, new)
        };
        for tex in [true, false] {
            let once = plan(
                &[("a.tex".into(), text.into())],
                std::slice::from_ref(&asked),
                tex,
            );
            assert_eq!(once.files.len(), 1, "{:?}", once.unplaced);
            // The same edits are planned again when more are accepted.
            let twice = plan(
                &[("a.tex".into(), once.files[0].content.clone())],
                std::slice::from_ref(&asked),
                tex,
            );
            assert!(twice.files.is_empty(), "{}", twice.files[0].content);
            let missed = |row: &Unplaced| row.reason == Reason::NotFound;
            assert!(twice.unplaced.iter().all(missed), "{:?}", twice.unplaced);
        }
    };
    let text = format!("{first} {math} {reading} {last}\n");
    for (sentence, who) in [(&math, "Math"), (&reading, "Reading")] {
        gone(&text, sentence, "");
        gone(&text, sentence, &format!("{who} scores rise too."));
        // Nothing comes before it, or after it.
        gone(&format!("{math} {reading} {last}\n"), sentence, "");
        gone(&format!("{first} {math} {reading}\n"), sentence, "");
        gone(&format!("{math} {reading}\n"), sentence, "");
    }
}

#[test]
fn a_sentence_the_author_has_since_changed_is_found_by_the_text_around_it() {
    let (before, after) = (
        "We follow every school for ten years.",
        "Costs rise in every town that we study.",
    );
    let sentence = "Pupils miss school when they are ill in winter.";
    let put = |there: &str, new: &str, after: &str| {
        let asked = AcceptedChange {
            before: before.into(),
            after: after.into(),
            ..change(sentence, new)
        };
        let files = [("a.tex".into(), format!("{before} {there} {after}\n"))];
        let files = files.map(|(path, text): (String, String)| {
            (
                path,
                text.replace(after, "Costs rise in every town that we study."),
            )
        });
        let made = plan(&files, &[asked], false);
        match made.unplaced.first() {
            Some(row) => Err(row.reason),
            None => Ok(made.files[0].content.clone()),
        }
    };
    let new = "Pupils miss school when they are sick in winter.";
    let often = "Pupils often miss school when they are ill in winter.";
    assert_eq!(
        put(often, new, after),
        Ok(format!(
            "{before} Pupils often miss school when they are sick in winter. {after}\n"
        ))
    );
    // The change would take the author's new word along.
    let skip = "Children skip school when they are ill in winter.";
    assert_eq!(put(often, skip, after), Err(Reason::NotFound));
    // Other text around it, and only a part of a longer sentence.
    let other = "Prices fell in the largest cities of the country.";
    assert_eq!(put(often, new, other), Err(Reason::NotFound));
    for longer in [
        "Some pupils miss school when they are ill in winter.",
        "Pupils miss school when they are ill in winter, and come back.",
    ] {
        for new in ["", new] {
            assert_eq!(put(longer, new, after), Err(Reason::NotFound), "{longer}");
        }
    }
}

#[test]
fn a_passage_that_runs_into_a_footnote_is_not_one_place() {
    let words = |from: usize, count: usize| -> String {
        let words: Vec<_> = (from..from + count).map(|at| format!("w{at}")).collect();
        words.join(" ")
    };
    let (long, note) = (words(100, 55), words(300, 30));
    // The PDF has the note at the foot of the page, in the middle of the text.
    let quoted = change(&format!("{long}. 1 {note}."), "Schools closed.");
    for raw in [
        format!("Schools opened in 1990.\\footnote{{{note}.}}\n\n{long}.\n"),
        format!(
            "{}\\footnote{{{note}.}} {}.\n",
            words(100, 9),
            words(109, 46)
        ),
    ] {
        let files = [("a.tex".to_string(), raw)];
        assert_eq!(source_of(&files, &quoted, false), Err(Reason::NotFound));
        let made = plan(&files, std::slice::from_ref(&quoted), false);
        assert_eq!(made.unplaced[0].reason, Reason::NotFound);
        // Each on its own is there.
        for part in [&long, &note] {
            let shown = source_of(&files, &change(&format!("{part}."), ""), false);
            assert!(shown.unwrap().contains(part.rsplit(' ').next().unwrap()));
        }
    }
}

#[test]
fn an_edit_the_file_already_has_is_done() {
    let raw = "We compare classes in 2015. Math scores rise by 3 percent in small classes. Reading scores rise by 3 percent in small classes. Costs rise as well, since towns need more teachers.\n";
    let file = |text: &str| vec![("main.tex".to_string(), text.to_string())];
    let at = |text: &str, original: &str, new: &str| {
        let start = text.find(original).unwrap();
        AcceptedChange {
            before: text[..start].into(),
            after: text[start + original.len()..].into(),
            ..change(original, new)
        }
    };
    let twice = |change: AcceptedChange, tex: bool| {
        let changes = [change];
        let made = plan(&file(raw), &changes, tex);
        assert_eq!((made.placed.len(), made.done), (1, 0));
        let text = made.files[0].content.clone();
        let next = plan(&file(&text), &changes, tex);
        assert!(next.files.is_empty(), "{}", next.files[0].content);
        assert!(next.unplaced.is_empty(), "{:?}", next.unplaced);
        assert_eq!((next.placed.len(), next.done), (0, 1));
        text
    };
    let reading = "Reading scores rise by 3 percent in small classes.";
    for (new, whole) in [
        (
            "Reading scores rise by 3 percent in small classes. Costs did not.",
            false,
        ),
        (
            "Reading scores rise by 3 percent in small classes. Costs did not.",
            true,
        ),
        (
            "We know why. Reading scores rise by 3 percent in small classes.",
            true,
        ),
        // The sentence before it is nearly the same.
        ("Reading scores rise too.", false),
        ("", false),
    ] {
        for tex in [true, false] {
            let mut change = at(raw, reading, new);
            change.whole = whole;
            assert_eq!(
                twice(change, tex),
                raw.replace(reading, new).replace("  ", " ")
            );
        }
    }
    // One that is neither there nor to be made is still left to the author.
    for tex in [true, false] {
        let elsewhere = file("Reading scores rise too. Nothing else is alike.\n");
        let made = plan(
            &elsewhere,
            &[at(raw, reading, "Reading scores rise too.")],
            tex,
        );
        assert_eq!(made.unplaced[0].reason, Reason::NotFound);
        // The end of a passage doesn't say that its start is gone.
        let both = "Costs rise as well, since towns need more teachers.";
        let old = format!("{reading} {both}");
        let changed = raw.replace(reading, "Reading scores also rise, by 3 points at most.");
        let made = plan(&file(&changed), &[at(raw, &old, both)], tex);
        assert_eq!(made.unplaced[0].reason, Reason::NotFound);
    }
}

#[test]
fn a_cut_that_could_not_be_made_is_not_called_done() {
    // Two paragraphs alike, before and after the ones to cut.
    let same = "Attendance falls in the last two years of school, and small classes help only a few of the pupils who miss it.";
    let cited = "Wages rose (Lee, 2020) after 2015 (Park, 2021) too.";
    let raw = format!("{same}\n\n{same}\n\nWages rose \\citep{{lee-2020}} after 2015 \\citep{{park-2021}} too.\n\n{same}\n");
    let mut cut = change(cited, "");
    cut.before = format!("{same}\n\n{same}\n\n");
    cut.after = format!("\n\n{same}");
    let made = plan(&[("main.tex".into(), raw)], &[cut], false);
    assert_eq!(made.done, 0);
    assert_eq!(made.placed.len() + made.unplaced.len(), 1);
}

#[test]
fn a_copy_that_was_changed_is_not_looked_for_in_another() {
    let same = "Small schools lose most of the funding.";
    let raw = format!("Wages rose in towns.\n\n{same}\n\nPrices fell a year later.\n\n{same}\n\nThis ends the comparison.\n");
    for new in [
        "Funding falls.",
        "Small schools lose most of the funding. Why?",
        "",
    ] {
        let mut second = change(same, new);
        second.copies = 2;
        second.before = format!("Wages rose in towns. {same} Prices fell a year later.");
        second.after = "This ends the comparison.".into();
        for tex in [true, false] {
            let changes = std::slice::from_ref(&second);
            let made = plan(&[("main.tex".into(), raw.clone())], changes, tex);
            let text = made.files[0].content.clone();
            assert!(text.starts_with(&raw[..raw.rfind(same).unwrap()]), "{text}");
            let next = plan(&[("main.tex".into(), text)], changes, tex);
            assert!(next.files.is_empty(), "{}", next.files[0].content);
        }
    }
}
