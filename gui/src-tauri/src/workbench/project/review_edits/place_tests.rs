//! Finding the right place, and leaving nothing behind that belonged to it.
use super::tests::change;
use super::*;

const REGION: &str = "They teach most pupils in the region.";

/// `source` after one change, or why it was refused.
fn applied(source: &str, change: AcceptedChange, tex: bool) -> Result<String, Reason> {
    let files = [("main.tex".to_string(), source.to_string())];
    let plan = plan(&files, &[change], tex);
    match plan.unplaced.first() {
        Some(row) => Err(row.reason),
        None => Ok(plan
            .files
            .into_iter()
            .next()
            .map_or(source.to_string(), |file| file.content)),
    }
}

#[test]
fn a_cut_never_leaves_its_note_to_the_sentence_before() {
    let source = |tail: &str| {
        format!("First sentence of the paragraph. {REGION}{tail} Yet little is known about them.")
    };
    for note in [
        "\\footnote{See the appendix.}",
        "\n\\footnote[3]{See the appendix.}",
        "%\n\\footnote{See the appendix.}",
        "~\\footnotemark",
        "\\footnotemark[2]\\footnotetext[2]{See the appendix.}",
        "\\footnotetext{See the appendix.}",
        "\\endnote{See the appendix.}",
        "\\thanks{We thank the schools.}",
        "\\label{pupils}\\footnote{See the appendix.}",
    ] {
        for tex in [false, true] {
            let cut = applied(&source(note), change(REGION, ""), tex);
            assert_eq!(cut, Err(Reason::Note), "{note} {tex}");
        }
    }
    // Formatting that closes in between changes nothing.
    let bold = format!("First one. \\textbf{{{REGION}}}\\footnote{{See the appendix.}} Yet.");
    assert_eq!(applied(&bold, change(REGION, ""), false), Err(Reason::Note));
    // The next sentence's note is no reason to refuse.
    let next = format!("First one. {REGION} Yet little is known.\\footnote{{See the appendix.}}");
    assert_eq!(
        applied(&next, change(REGION, ""), false).unwrap(),
        "First one. Yet little is known.\\footnote{See the appendix.}"
    );
}

#[test]
fn a_note_is_seen_however_it_is_written() {
    let source = |tail: &str| format!("First one. {REGION}{tail} Yet little is known.");
    for note in [
        // Behind what prints nothing or only space.
        "\\protect\\footnotemark",
        "\\protect\\footnote{See the appendix.}",
        "{}\\footnote{See the appendix.}",
        "\\unskip\\footnote{See the appendix.}",
        "\\hspace{1pt}\\footnote{See the appendix.}",
        "\\hspace*{-0.1em}\\protect \\footnote{See the appendix.}",
        "\\kern-0.1em\\nobreak\\footnote{See the appendix.}",
        "\\mbox{\\footnotemark}",
        "\\!$^{a}$",
        // Other commands for a note.
        "\\tnote{a}",
        "\\tablefootnote{See the appendix.}",
        "\\sidenote{See the appendix.}",
        "\\marginpar{See the appendix.}",
        "\\marginnote{See the appendix.}",
        // A raised letter, number, or symbol.
        "\\textsuperscript{a}",
        "\\textsuperscript{\\dag}",
        "$^{a}$",
        "$^{\\text{a}}$",
        "${}^{a,b}$",
        "\\(^b\\)",
        "$^*$",
        "$^{**}$",
        "$^\\dagger$",
        " $^{\\ddagger}$",
        " $^{12}$",
    ] {
        for tex in [false, true] {
            let cut = applied(&source(note), change(REGION, ""), tex);
            assert_eq!(cut, Err(Reason::Note), "{note} {tex}");
        }
    }
    let caption = format!("\\caption{{Main result. {REGION}\\protect\\footnotemark}} Yet.");
    assert_eq!(
        applied(&caption, change(REGION, ""), false),
        Err(Reason::Note)
    );
    // What only looks like one: an exponent or a formula of the next sentence,
    // and commands and groups around its first words.
    for next in [
        "$^{13}$C levels rise.",
        "$^{2}x$ is the share.",
        "$x^{2}$ is the share.",
        "$^\\circ$ marks a degree.",
        "{\\em Yet} little is known.",
        "\\textbf{Yet} little is known.",
        "\\hspace{1em}Yet little is known.",
        "\\par \\citet{lee2019} find more.",
    ] {
        assert_eq!(
            applied(
                &format!("First one. {REGION} {next}"),
                change(REGION, ""),
                false
            )
            .unwrap(),
            format!("First one. {next}")
        );
    }
    // A space made by a command counts as one.
    for space in ["\\quad", "\\hspace{1em}", "\\par"] {
        let source = format!("First one. {REGION}{space}\\citet{{lee2019}} find more.");
        let cut = applied(&source, change(REGION, ""), false);
        assert_eq!(cut.unwrap(), source.replace(&format!(" {REGION}"), ""));
    }
    let glued = format!("First one. {REGION}\\unskip\\cite{{lee2019}} find more.");
    assert_eq!(
        applied(&glued, change(REGION, ""), false),
        Err(Reason::Reference)
    );
    // A mark that opens the next paragraph is another note's.
    let next = "\n\n$^{b}$ This note is about another column.";
    assert_eq!(
        applied(
            &format!("First one. {REGION}{next}"),
            change(REGION, ""),
            false
        )
        .unwrap(),
        format!("First one.{next}")
    );
    // Quoted with the sentence, the mark goes with it.
    let quoted = change(&format!("{REGION} $ ^{{a}} $"), "");
    assert_eq!(
        applied(&source("$^{a}$"), quoted, false).unwrap(),
        "First one. Yet little is known."
    );
}

#[test]
fn a_cut_that_quotes_its_note_takes_it_along() {
    let source = format!("First one. {REGION}\\footnote{{See the appendix.}} Yet little is known.");
    let expected = "First one. Yet little is known.";
    let quoted = change(&format!("{REGION} $ ^{{1}} $"), "");
    assert_eq!(applied(&source, quoted, false).unwrap(), expected);
    // LaTeX quotes the note itself.
    let quoted = change(&format!("{REGION}\\footnote{{See the appendix.}}"), "");
    assert_eq!(applied(&source, quoted, true).unwrap(), expected);
}

#[test]
fn a_replacement_that_drops_the_sentence_with_the_note_is_refused_too() {
    let first = "Schools close early in the winter.";
    let source = format!("{first} {REGION}\\footnote{{See the appendix.}} Yet little is known.");
    let both = format!("{first} {REGION}");
    let put = |new: &str| applied(&source, change(&both, new), false);
    assert_eq!(put(first), Err(Reason::Note));
    assert_eq!(put("Schools close early when it snows."), Err(Reason::Note));
    // The note stays with a new version of the sentence it is about.
    let joined = "Schools close early in the winter and teach most pupils in the region.";
    assert_eq!(
        put(joined).unwrap(),
        format!("{joined}\\footnote{{See the appendix.}} Yet little is known.")
    );
    assert_eq!(
        applied(&source, change(REGION, "Most local pupils attend them."), false).unwrap(),
        format!(
            "{first} Most local pupils attend them.\\footnote{{See the appendix.}} Yet little is known."
        )
    );
}

#[test]
fn a_cut_leaves_no_citation_or_index_entry_behind() {
    let cut = |source: &str| applied(source, change(REGION, ""), false);
    let words = REGION.trim_end_matches('.');
    // The text of the PDF lost the citation, or it stands after the stop.
    for tail in [
        " \\citep{lee2019}. Yet little is known.",
        ".\\cite{lee2019} Yet little is known.",
        ". \\citep{lee2019} Yet little is known.",
        ". \\citep{lee2019}\n\nYet little is known.",
    ] {
        let source = format!("First one. {words}{tail}");
        assert_eq!(cut(&source), Err(Reason::Reference), "{tail}");
    }
    for tail in ["\\index{region}.", ".\\index{small regions}"] {
        let source = format!("First one. {words}{tail} Yet little is known.");
        assert_eq!(cut(&source), Err(Reason::Formatting), "{tail}");
    }
    // A citation that opens the next sentence stays with it, and a label is
    // the section's.
    assert_eq!(
        cut(&format!(
            "First one. {REGION} \\citet{{lee2019}} find more."
        ))
        .unwrap(),
        "First one. \\citet{lee2019} find more."
    );
    assert_eq!(
        cut(&format!(
            "First one. {REGION}\\label{{sec:a}} Yet little is known."
        ))
        .unwrap(),
        "First one.\\label{sec:a} Yet little is known."
    );
    // The same loss when a new version drops the cited sentence.
    let source = format!("Schools close early. {words} \\citep{{lee2019}}. Yet.");
    let shorter = change(
        &format!("Schools close early. {REGION}"),
        "Schools close early.",
    );
    assert_eq!(applied(&source, shorter, false), Err(Reason::Reference));
    // A change elsewhere in the sentence leaves the citation where it is.
    let source = format!("First one. {words} \\citep{{lee2019}}. Yet little is known.");
    assert_eq!(
        applied(
            &source,
            change(REGION, "They teach many pupils in the region."),
            false
        )
        .unwrap(),
        source.replace("most", "many")
    );
}

/// A change with the document's text on each side of it.
fn amid(before: &str, original: &str, replacement: &str, after: &str) -> AcceptedChange {
    AcceptedChange {
        before: before.into(),
        after: after.into(),
        ..change(original, replacement)
    }
}

const LARGE: &str = "Notes: This table reports OLS estimates for the sample of large schools from 2009 to 2012. Standard errors are clustered by district.";

/// Two tables whose notes differ in one word, as the author wrote them.
fn tables() -> String {
    let table = |caption: &str, note: &str| {
        format!("\\begin{{table}}\n\\caption{{{caption}}}\n\\begin{{tabular}}{{lc}}\nClass size & 0.12 \\\\\n\\end{{tabular}}\n{note}\n\\end{{table}}\n")
    };
    format!(
        "{}\n{}\nWe then turn to prices in the next section.\n",
        table("Large schools", LARGE),
        table("Small schools", &LARGE.replace("large", "small")),
    )
}

#[test]
fn an_exact_passage_wins_over_one_that_nearly_reads_the_same() {
    let source = tables();
    for (size, contexts) in [
        // With no surroundings, with the PDF's own, and with the other's.
        (
            "small",
            [
                "",
                "Table 2. Small schools. Class size 0.12",
                "Table 1. Large schools. Class size 0.12",
            ],
        ),
        (
            "large",
            [
                "",
                "Table 1. Large schools. Class size 0.12",
                "Table 2. Small schools. Class size 0.12",
            ],
        ),
    ] {
        let note = LARGE.replace("large", size);
        let sentence = note.split_inclusive("2012.").next().unwrap();
        for before in contexts {
            let after = if before.is_empty() {
                ""
            } else {
                "Standard errors are clustered by district. We then turn to prices."
            };
            let edited = applied(
                &source,
                amid(
                    before,
                    sentence,
                    &sentence.replace("reports", "gives"),
                    after,
                ),
                false,
            );
            assert_eq!(
                edited.unwrap(),
                source.replace(sentence, &sentence.replace("reports", "gives")),
                "{size} {before}"
            );
        }
    }
}

#[test]
fn a_near_copy_is_left_alone_when_the_passage_is_gone() {
    // The author has since taken out the table on large schools.
    let source = tables().split_once("\\end{table}\n").unwrap().1.to_string();
    let sentence = LARGE.split_inclusive("2012.").next().unwrap();
    let after = "Standard errors are clustered by district. Table 2: Small schools";
    for new in ["", &sentence.replace("reports", "gives")] {
        for (before, after) in [("", ""), ("Table 1. Large schools. Class size 0.12", after)] {
            assert_eq!(
                applied(&source, amid(before, sentence, new, after), false),
                Err(Reason::NotFound),
                "{before}"
            );
        }
    }
    // A longer sentence that has all of the passage's words.
    let sentence = "Schools in towns lose most of the funding.";
    for longer in [
        "Small schools in towns lose most of the funding.",
        "Schools in towns lose most of the funding, and gain it back later.",
    ] {
        assert_eq!(
            applied(longer, change(sentence, ""), false),
            Err(Reason::NotFound),
            "{longer}"
        );
    }
    // Parallel paragraphs, where the text around both reads much the same.
    let paragraph = |size: &str| {
        format!("We now turn to pupils in {size} schools over the same ten years. Attendance rises by two percent a year in the {size} schools of our sample. The change is stable across all of the districts we study.")
    };
    let small = paragraph("small");
    let sentence = "Attendance rises by two percent a year in the large schools of our sample.";
    let large = paragraph("large");
    let (before, after) = large.split_once(sentence).unwrap();
    let cut = amid(before, sentence, "", after);
    assert_eq!(applied(&small, cut.clone(), false), Err(Reason::NotFound));
    // With both there, the right one goes.
    let both = applied(&format!("{small}\n\n{large}"), cut, false).unwrap();
    assert_eq!(both, format!("{small}\n\n{}{}", before, after.trim_start()));
}

#[test]
fn a_number_that_differs_by_one_digit_is_another_passage() {
    let sentence = "Attendance rises by 2.3 percent in the smaller classes of our sample.";
    let edited = "Attendance is 2.3 percent higher in the smaller classes of our sample.";
    let (before, after) = (
        "We begin with the main result for every school.",
        "This is a large effect.",
    );
    for (other, sign) in [("2.4", ""), ("23", ""), ("2.3", "$-$"), ("2.3", "-")] {
        let near = sentence.replace("2.3", &format!("{sign}{other}"));
        let alone = format!("In the appendix we drop two districts. {near} We return to this.");
        for new in ["", edited] {
            assert_eq!(
                applied(&alone, amid(before, sentence, new, after), false),
                Err(Reason::NotFound),
                "{near}"
            );
        }
        let both = format!("{before} {sentence} {after}\n\n{alone}");
        assert_eq!(
            applied(&both, change(sentence, edited), false).unwrap(),
            both.replace(sentence, edited),
            "{near}"
        );
    }
    // Inside a formula too.
    let sentence =
        |effect: &str| format!("The effect is $\\beta = {effect}$ in the largest towns.");
    let source = format!("{} Prices rise. {}", sentence("0.4"), sentence("0.5"));
    let cut = change("The effect is $ \\beta = 0.5 $ in the largest towns.", "");
    assert_eq!(
        applied(&source, cut, false).unwrap(),
        format!("{} Prices rise.", sentence("0.4"))
    );
}

#[test]
fn text_the_author_has_since_reworded_still_changes_where_it_stands() {
    let (before, after) = (
        "We link attendance records to class rosters for the whole state.",
        "The estimates describe public schools in the years before the reform.",
    );
    let source = format!(
        "{before} Pupils miss school when they are sick or when the weather is bad. {after}"
    );
    let sentence = "Pupils miss school when they are ill or when the weather is bad.";
    let edited = "Pupils miss school when they are ill or when it snows.";
    assert_eq!(
        applied(&source, amid(before, sentence, edited, after), false).unwrap(),
        source.replace("the weather is bad", "it snows")
    );
    // A footnote before it is no part of what the text around it says.
    let noted = source.replace(
        "state. ",
        "state.\\footnote{The rosters come from the state office, which keeps every one of them.} ",
    );
    let note = noted.split_once(" Pupils").unwrap().0;
    // So it is found. A review of the LaTeX itself changes only text it read.
    assert_eq!(
        applied(&noted, amid(note, sentence, edited, after), true),
        Err(Reason::Formatting)
    );
    // Only one side of it is the same.
    let moved = "Prices rose in every district that we follow over the period.";
    assert_eq!(
        applied(&source, amid(moved, sentence, edited, after), false),
        Err(Reason::NotFound)
    );
}

#[test]
fn what_reading_a_pdf_does_to_words_is_no_difference() {
    let source = "The efficient outcome differs from the first-best allocation in \\emph{each} of the 1,000 small towns that we follow for ten years after the reform, when the govern\\-ment intervention cut unemployment by \\Result{drop}\\% \\citep{lee-2020}, as Figure~\\ref{fig:a} shows.";
    let passage = "The efﬁcient outcome differs from the ﬁrst-best allocation in each of the 1,000 small towns that we follow for ten years after the reform, when the govern-\nment intervention cut unemployment by 12% (Lee and Kim, 2020), as Figure 3 shows.";
    assert_eq!(
        applied(
            source,
            change(passage, &passage.replace("small towns", "towns")),
            false
        )
        .unwrap(),
        source.replace("small towns", "towns")
    );
    let source = "Caf\\'e owners in Troms\\o{} and Stra\\ss e raised prices in every year.";
    let passage = "Café owners in Tromsø and Straße raised prices in every year.";
    assert_eq!(
        applied(
            source,
            change(passage, &passage.replace("prices", "wages")),
            false
        )
        .unwrap(),
        source.replace("prices", "wages")
    );
}

#[test]
fn a_citation_or_a_macro_does_not_hide_that_the_words_are_others() {
    // Each stands for something, so the words that differ could pass for it.
    let cases = [
        (
            "Small towns closed \\Result{x}\\% of the schools over the period that we study.",
            "Large cities opened 12% of the schools over the period that we study.",
        ),
        (
            "Small schools \\citep{lee-2019} lose most of the funding in each of the years.",
            "Large schools (Lee 2019) lose most of the funding in each of the years.",
        ),
        (
            "\\citet{lee-2019} find that attendance rises when the classes shrink.",
            "Kim (2021) find that attendance rises when the classes shrink.",
        ),
    ];
    for (source, passage) in cases {
        assert_eq!(
            applied(source, change(passage, ""), false),
            Err(Reason::NotFound),
            "{passage}"
        );
    }
    // The command's own name says what it prints.
    let source = "Funding for \\smallschools{} fell in every one of the ten years that we study.";
    let passage = "Funding for small schools fell in every one of the ten years that we study.";
    let edited = passage.replace("every one of the ten years that we study", "all ten years");
    assert_eq!(
        applied(source, change(passage, &edited), false).unwrap(),
        "Funding for \\smallschools{} fell in all ten years."
    );
}

#[test]
fn two_exact_copies_in_different_sections_need_their_surroundings() {
    let sentence = "Small schools lose most of the funding.";
    let source = format!("\\section{{Data}}\nWe study rural towns over a decade. {sentence} Next we turn to prices.\n\n\\section{{Results}}\nWages rose for every teacher we follow. {sentence} This concludes the paper.\n");
    let edited = "Small schools lose the funding.";
    let mut second = amid(
        "Wages rose for every teacher we follow.",
        sentence,
        edited,
        "This concludes the paper.",
    );
    second.copies = 2;
    let made = applied(&source, second.clone(), false).unwrap();
    assert!(made.contains(&format!("we follow. {edited} This")));
    assert!(made.contains(&format!("a decade. {sentence} Next")));
    assert_eq!(
        applied(&source, change(sentence, edited), false),
        Err(Reason::Several)
    );
    // The one that was meant is gone.
    let first = source.split_once("\n\n").unwrap().0;
    assert_eq!(applied(first, second, false), Err(Reason::NotFound));
}

#[test]
fn copies_count_however_their_lines_break() {
    let document = "Small schools lose\nmost of it. Next. Small schools lose most of it.";
    let set = crate::models::EditSet {
        edits: vec![crate::models::DocumentEdit {
            id: "e".into(),
            original: "Small schools lose\nmost of it.".into(),
            ..Default::default()
        }],
        ..Default::default()
    };
    let accepted = [crate::models::EditChoice {
        edit: "e".into(),
        ..Default::default()
    }];
    assert_eq!(
        accepted_changes(&set, Some(document), &accepted)[0].copies,
        2
    );
}
