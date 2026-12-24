//! A paragraph in the author's own wording, put into LaTeX.
use super::*;
use crate::models::{DocumentEdit, EditChoice, EditReading, EditSet, ReadParagraph};

const FIRST: &str = "\\noindent Attendance rises by 4.2 percent when a class loses\nfive pupils \\citep{lee-2020,park-2021}, as Table \\ref{tab:main} shows.\\footnote{We count excused absences. They are rare.}\n% TODO: check the standard errors\nThe estimate, $\\hat\\beta = 0.42$, is larger in \\emph{early grades}. % see the appendix\nIt is close to zero after grade 8.";

/// The same with single spaces and no comment, as the author is shown it.
const SHOWN: &str = "Attendance rises by 4.2 percent when a class loses five pupils \\citep{lee-2020,park-2021}, as Table \\ref{tab:main} shows.\\footnote{We count excused absences. They are rare.} The estimate, $\\hat\\beta = 0.42$, is larger in \\emph{early grades}. It is close to zero after grade 8.";

/// What a review of the PDF read.
const PRINTED: &str = "Attendance rises by 4.2 percent when a class loses five pupils (Lee, 2020; Park, 2021), as Table 2 shows. The estimate, $ \\hat{\\beta} = 0.42 $, is larger in early grades. It is close to zero after grade 8.";

/// What a review of the LaTeX read.
const READ: &str = "Attendance rises by 4.2 percent when a class loses five pupils \\citep{lee-2020,park-2021}, as Table \\ref{tab:main} shows. The estimate, $\\hat\\beta = 0.42$, is larger in \\emph{early grades}. It is close to zero after grade 8.";

fn paper(paragraph: &str) -> String {
    format!("\\section{{Results}}\n\nClasses shrank in every district.\n\n{paragraph}\n\n\\section{{Costs}}\n\nSmaller classes need more teachers.\n")
}

fn change(source: Option<&str>, original: &str, new: &str) -> AcceptedChange {
    AcceptedChange {
        edit: "P2".into(),
        original: original.into(),
        replacement: new.into(),
        copies: 1,
        whole: true,
        source: source.map(str::to_string),
        ..Default::default()
    }
}

/// The paper after one change, or why it was refused.
fn after(raw: &str, change: AcceptedChange, tex: bool) -> Result<String, Reason> {
    let files = vec![("main.tex".to_string(), raw.to_string())];
    let made = plan(&files, &[change], tex);
    match made.unplaced.first() {
        Some(row) => Err(row.reason),
        None => Ok(made
            .files
            .into_iter()
            .next()
            .map_or(raw.to_string(), |file| file.content)),
    }
}

/// `new` written from what the author was shown of `paragraph`.
fn from_shown(paragraph: &str, shown: &str, new: &str) -> Result<String, Reason> {
    after(&paper(paragraph), change(Some(shown), PRINTED, new), false)
}

#[test]
fn a_paragraph_of_the_pdf_is_shown_as_the_latex_has_it() {
    let shown = |paragraph: &str, printed: &str| {
        let files = vec![("main.tex".to_string(), paper(paragraph))];
        source_of(&files, &change(None, printed, ""), false)
    };
    assert_eq!(shown(FIRST, PRINTED).as_deref(), Ok(SHOWN));
    // A command or a group that the passage starts or ends in stays whole.
    let text = "\\textbf{Small classes} fill more seats than \\textcolor{red}{large ones do.}";
    assert_eq!(
        shown(text, "Small classes fill more seats than large ones do.").as_deref(),
        Ok(text)
    );
    assert_eq!(
        shown(
            "The rules changed. {\\small Small classes fill more seats than large ones do.}",
            "changed. Small classes fill more seats than large ones do."
        )
        .as_deref(),
        Ok("changed. {\\small Small classes fill more seats than large ones do.}")
    );
    assert_eq!(
        shown(FIRST, "Nothing in the paper says anything like this."),
        Err(Reason::NotFound)
    );
    // Half of a list can't be put back.
    assert_eq!(
        shown(
            "Pupils stay home for one of two reasons.\n\\begin{itemize}\n\\item They are ill this week.\n\\end{itemize}",
            "for one of two reasons. They are ill this week."
        ),
        Err(Reason::Formatting)
    );
}

#[test]
fn the_authors_paragraph_goes_in_whole() {
    let new = SHOWN
        .replace(
            "when a class loses five pupils",
            "in classes with five fewer pupils",
        )
        .replace(
            "The estimate, $\\hat\\beta = 0.42$, is",
            "We estimate $\\hat\\beta = 0.42$; it is",
        );
    let edited = from_shown(FIRST, SHOWN, &new).unwrap();
    // Its line breaks and comments are the file's own.
    assert_eq!(
        edited,
        paper(
            &FIRST
                .replace(
                    "when a class loses\nfive pupils",
                    "in classes with five fewer pupils"
                )
                .replace(
                    "The estimate, $\\hat\\beta = 0.42$, is",
                    "We estimate $\\hat\\beta = 0.42$; it is"
                )
        )
    );
    // Nothing of the old paragraph is left, and both comments are.
    let edited = from_shown(FIRST, SHOWN, "Pupils in small classes miss fewer days.").unwrap();
    assert_eq!(
        edited,
        paper("\\noindent \n% TODO: check the standard errors\n% see the appendix\nPupils in small classes miss fewer days.")
    );
    // A paragraph can become two.
    let two = SHOWN.replace("rare.} The", "rare.}\n\nThe");
    let edited = from_shown(FIRST, SHOWN, &two).unwrap();
    assert!(edited.contains("% TODO: check the standard errors\n\n\nThe estimate"));
    assert_eq!(from_shown(FIRST, SHOWN, SHOWN), Ok(paper(FIRST)));
}

#[test]
fn a_file_that_has_changed_since_is_left_alone() {
    let new = "Pupils in small classes miss fewer days.";
    let changed = FIRST.replace("five pupils", "six pupils");
    assert_eq!(from_shown(&changed, SHOWN, new), Err(Reason::Changed));
    // New line breaks and comments change nothing that LaTeX prints.
    let wrapped = FIRST.replace("rises by 4.2", "rises\n  by % so far\n  4.2");
    assert!(from_shown(&wrapped, SHOWN, new).unwrap().contains(new));
    // One that is commented out isn't the paper's.
    let hidden = format!("% {SHOWN}");
    assert_eq!(from_shown(&hidden, SHOWN, new), Err(Reason::Changed));
}

#[test]
fn of_two_copies_the_one_meant_is_changed() {
    let raw = format!(
        "Rural schools come first. Many are small.\n\n{FIRST}\n\nUrban schools come next. Few of them are small.\n\n{FIRST}\n\nThis ends the comparison of schools.\n"
    );
    let new = "Pupils in small classes miss fewer days.";
    let mut second = change(Some(SHOWN), PRINTED, new);
    second.copies = 2;
    assert_eq!(after(&raw, second.clone(), false), Err(Reason::Several));
    second.before = "Urban schools come next. Few of them are small.".into();
    second.after = "This ends the comparison of schools.".into();
    let edited = after(&raw, second, false).unwrap();
    let place = edited.find(new).unwrap();
    assert!(edited.find("Urban schools").unwrap() < place);
    assert!(edited.contains(FIRST));
}

#[test]
fn a_review_of_latex_needs_no_project_text() {
    // The footnote and the comments were never part of what it read.
    let new = READ.replace("when a class loses five pupils", "in smaller classes");
    let edited = after(&paper(FIRST), change(None, READ, &new), true).unwrap();
    assert_eq!(
        edited,
        paper(&FIRST.replace("when a class loses\nfive pupils", "in smaller classes"))
    );
    // A new sentence goes after the footnote of the one before it.
    let new = READ.replace("shows. The", "shows. It is not small. The");
    let edited = after(&paper(FIRST), change(None, READ, &new), true).unwrap();
    assert!(edited.contains("rare.}\n% TODO: check the standard errors\nIt is not small. The"));
    // Without its sentence, only the author knows where the footnote goes.
    let new = "Small classes fill more seats. The gain fades by grade 8.";
    assert_eq!(
        after(&paper(FIRST), change(None, READ, new), true),
        Err(Reason::Note)
    );
    // A label is moved, not lost.
    let labeled = "The rule caps classes. \\label{par:rule} Few schools break it.";
    let edited = after(
        &paper(labeled),
        change(
            None,
            "The rule caps classes. Few schools break it.",
            "A cap binds in most schools.",
        ),
        true,
    );
    assert_eq!(
        edited.unwrap(),
        paper("\\label{par:rule} A cap binds in most schools.")
    );
}

#[test]
fn what_would_break_the_paper_is_caught() {
    let text = "Attendance is 94\\% in small classes.";
    let own = |new: &str| from_shown(text, text, new);
    assert_eq!(
        own("In small classes, 94% of pupils attend, and 90 % do elsewhere."),
        Ok(paper(
            "In small classes, 94\\% of pupils attend, and 90 \\% do elsewhere."
        ))
    );
    assert_eq!(
        own("Attendance is 94\\% \n% from the register\nin small classes."),
        Ok(paper(
            "Attendance is 94\\% \n% from the register\nin small classes."
        ))
    );
    assert_eq!(
        own("Attendance is \\emph{94\\% there."),
        Err(Reason::Braces)
    );
    assert_eq!(own("Attendance is 94\\%} there."), Err(Reason::Braces));
}

#[test]
fn a_footnote_in_the_paragraph_can_have_an_edit_of_its_own() {
    let files = vec![("main.tex".to_string(), paper(FIRST))];
    let paragraph = change(
        Some(SHOWN),
        PRINTED,
        &SHOWN.replace("It is close to zero", "It nears zero"),
    );
    let note = AcceptedChange {
        edit: "P3".into(),
        ..change(
            Some("We count excused absences. They are rare."),
            "We count excused absences. They are rare.",
            "We count the few excused absences.",
        )
    };
    let made = plan(&files, &[paragraph, note], false);
    assert!(made.unplaced.is_empty(), "{:?}", made.unplaced);
    assert_eq!(
        made.files[0].content,
        paper(
            &FIRST
                .replace(
                    "We count excused absences. They are rare.",
                    "We count the few excused absences."
                )
                .replace("It is close to zero", "It nears zero")
        )
    );
    assert_eq!(made.placed[1].line, 6);
}

#[test]
fn what_the_author_dropped_is_listed_and_nothing_is_refused() {
    let missing = |keep: &[&str], original: &str, new: &str, tex: bool| {
        let files = vec![("main.tex".to_string(), paper(FIRST))];
        let mut change = change((!tex).then_some(SHOWN), original, new);
        change.keep = keep.iter().map(|item| item.to_string()).collect();
        let made = plan(&files, &[change], tex);
        assert!(made.unplaced.is_empty(), "{:?}", made.unplaced);
        let row = made.placed.into_iter().next();
        row.map_or_else(Vec::new, |row| row.missing)
    };
    let printed = [
        "4.2 percent",
        "Lee, 2020",
        "Park, 2021",
        "Table 2",
        "$ \\hat{\\beta} = 0.42 $",
        "8",
    ];
    // LaTeX says the same in other signs.
    assert!(missing(&printed, PRINTED, SHOWN, false).is_empty());
    let rest = "\\footnote{We count excused absences.}";
    assert!(missing(
        &printed,
        PRINTED,
        &format!("\\citet{{lee-2020}} and \\citet{{park-2021}} expect 4.2\\% more{rest} (Table~\\ref{{tab:main}}), and $\\hat{{\\beta}}=0.42$ until grade 8."),
        false
    )
    .is_empty());
    assert_eq!(
        missing(
            &printed,
            PRINTED,
            "Small classes help, by 42 percent in all 18 grades \\citep{lee-2020}.",
            false
        ),
        [
            "4.2 percent",
            "Park, 2021",
            "Table 2",
            "$ \\hat{\\beta} = 0.42 $",
            "8",
            "a footnote"
        ]
    );
    let read = [
        "4.2 percent",
        "\\citep{lee-2020,park-2021}",
        "\\ref{tab:main}",
        "$\\hat\\beta = 0.42$",
        "8",
    ];
    assert_eq!(
        missing(
            &read,
            READ,
            &READ
                .replace("lee-2020,", "")
                .replace(", as Table \\ref{tab:main} shows", ""),
            true
        ),
        ["lee-2020", "tab:main"]
    );
}

#[test]
fn a_rewritten_paragraph_takes_the_place_of_the_edits_in_it() {
    let edit = |id: &str, paragraph: u32, original: &str| DocumentEdit {
        id: id.into(),
        paragraph: Some(paragraph),
        original: original.into(),
        versions: Some(vec![crate::models::EditVersion {
            id: "1".into(),
            kind: "cut".into(),
            ..Default::default()
        }]),
        ..Default::default()
    };
    let texts = [
        "Schools opened.",
        "Classes shrank. Few noticed.",
        "Costs rose.",
    ];
    let set = EditSet {
        edits: vec![
            DocumentEdit {
                whole: true,
                versions: Some(Vec::new()),
                keep: vec!["8".into()],
                ..edit("P2", 2, texts[1])
            },
            edit("M1", 2, "Few noticed."),
            edit("M2", 3, texts[2]),
        ],
        reading: Some(EditReading {
            paragraphs: texts
                .iter()
                .zip(1..)
                .map(|(text, number)| ReadParagraph {
                    number,
                    text: text.to_string(),
                    ..Default::default()
                })
                .collect(),
            ..Default::default()
        }),
        ..Default::default()
    };
    let accept = |edit: &str, text: Option<&str>| EditChoice {
        edit: edit.into(),
        text: text.map(str::to_string),
        source: Some("Classes shrank.".into()),
        ..Default::default()
    };
    let choices = [
        accept("P2", Some("Classes got smaller.")),
        accept("M1", None),
        accept("M2", None),
    ];
    let made = accepted_changes(&set, None, &choices);
    let edits: Vec<&str> = made.iter().map(|change| &*change.edit).collect();
    assert_eq!(edits, ["P2", "M2"]);
    assert_eq!(made[0].source.as_deref(), Some("Classes shrank."));
    assert_eq!(made[0].keep, ["8"]);
    // Its neighbors tell copies of it apart.
    assert_eq!(
        (made[0].before.trim(), made[0].after.trim()),
        (texts[0], texts[2])
    );
    // A source counts only for text the author wrote.
    assert_eq!(made[1].source, None);
    // Accepted with no text, a paragraph changes nothing.
    let made = accepted_changes(&set, None, &[accept("P2", None), accept("M1", None)]);
    assert_eq!(made.len(), 1);
    assert_eq!(made[0].edit, "M1");
}

const COUNTS: &str = "Schools opened in 2012. Enrollment doubled by 2015.";
const NOTE: &str = "\\footnote{Counts come from the state register of schools.}";

#[test]
fn a_footnote_after_the_last_word_keeps_its_sentence() {
    let own = |between: &str, new: &str, tex: bool| {
        let raw = paper(&format!("{COUNTS}{between}{NOTE}"));
        let source = (!tex).then_some(COUNTS);
        after(&raw, change(source, COUNTS, new), tex)
    };
    for between in ["", "%\n", "\\label{par:counts}", " % from 2016\n"] {
        for tex in [true, false] {
            // New text goes behind it.
            assert_eq!(
                own(between, &format!("{COUNTS} Small towns gained most."), tex),
                Ok(paper(&format!(
                    "{COUNTS}{between}{NOTE} Small towns gained most."
                )))
            );
            assert_eq!(
                own(between, "Enrollment nearly doubled by 2015.", tex),
                Ok(paper(&format!(
                    "Enrollment nearly doubled by 2015.{between}{NOTE}"
                )))
            );
            // Without its sentence, only the author knows where it goes.
            for new in [
                "Towns grew. Nobody knows why.",
                "Schools opened in 2012.",
                "Schools opened in 2012. Attendance rose.",
                "",
            ] {
                assert_eq!(own(between, new, tex), Err(Reason::Note), "{new:?}");
            }
        }
    }
    // One in the next paragraph hangs from nothing here.
    let raw = paper(&format!("{COUNTS}\n\n{NOTE} Costs rose."));
    let edited = after(&raw, change(None, COUNTS, "Towns grew."), true).unwrap();
    assert!(edited.contains(&format!("Towns grew.\n\n{NOTE}")));
    // A citation printed as a number can hang there too.
    let raw = paper(&format!("{COUNTS}\\cite{{lee-2020}}"));
    let files = vec![("main.tex".to_string(), raw.clone())];
    let shown = source_of(&files, &change(None, COUNTS, ""), false).unwrap();
    assert_eq!(shown, format!("{COUNTS}\\cite{{lee-2020}}"));
    let new = |source: &str| change(Some(source), COUNTS, &format!("{source} Towns gained."));
    assert_eq!(
        after(&raw, new(&shown), false),
        Ok(paper(&format!("{shown} Towns gained.")))
    );
    assert_eq!(after(&raw, new(COUNTS), false), Err(Reason::Formatting));
}

#[test]
fn the_author_is_shown_the_last_footnote_too() {
    let files = |between: &str| {
        let raw = paper(&format!("{COUNTS}{between}{NOTE}"));
        vec![("main.tex".to_string(), raw)]
    };
    let shown = |between: &str| source_of(&files(between), &change(None, COUNTS, ""), false);
    assert_eq!(shown(""), Ok(format!("{COUNTS}{NOTE}")));
    assert_eq!(shown("%\n"), Ok(format!("{COUNTS}{NOTE}")));
    assert_eq!(shown("\n\n"), Ok(COUNTS.to_string()));
    // They put it where it belongs, or are told that it is gone.
    let source = shown("").unwrap();
    let new = format!("Schools opened in 2012.{NOTE} Attendance rose.");
    let made = plan(&files(""), &[change(Some(&source), COUNTS, &new)], false);
    assert_eq!(made.files[0].content, paper(&new));
    let dropped = change(Some(&source), COUNTS, "Attendance rose.");
    let made = plan(&files(""), &[dropped], false);
    assert_eq!(made.placed[0].missing, ["a footnote"]);
}

#[test]
fn new_text_right_beside_a_cut_stays_whole() {
    let both = |raw: &str, changes: [AcceptedChange; 2], tex: bool| {
        let files = vec![("main.tex".to_string(), raw.to_string())];
        let mut turned = changes.clone();
        turned.reverse();
        let [made, other] = [&changes, &turned].map(|changes| plan(&files, changes, tex));
        assert!(made.unplaced.is_empty(), "{:?}", made.unplaced);
        assert_eq!(made.files[0].content, other.files[0].content);
        made.files[0].content.clone()
    };
    // A sentence at the end, and the footnote there cut.
    let new = format!("{COUNTS} Small towns gained most: Saint-Élie tripled.");
    let own = change(None, COUNTS, &new);
    let cut = change(None, "Counts come from the state register of schools.", "");
    assert_eq!(
        both(
            &paper(&format!("{COUNTS}{NOTE}")),
            [own.clone(), cut.clone()],
            true
        ),
        paper(&new)
    );
    // The space it leaves is there also where a comment ends the line.
    assert_eq!(
        both(
            &paper(&format!("{COUNTS}%\n{NOTE} Costs rose.")),
            [own.clone(), cut],
            true
        ),
        paper(&format!("{new} Costs rose."))
    );
    // One paragraph of the file that the review read as two.
    let next = "Teachers left the largest towns.";
    let cut = AcceptedChange {
        whole: false,
        ..change(None, next, "")
    };
    assert_eq!(
        both(
            &paper(&format!("{COUNTS} {next}\nCosts rose.")),
            [own, cut],
            true
        ),
        paper(&format!("{new}\nCosts rose."))
    );
}

#[test]
fn two_paragraphs_in_a_row_can_both_be_rewritten() {
    let next = "Teachers left the largest towns. Many retired early.";
    for (between, tex) in [("\n\n", true), (" ", true), ("\n", true), ("\n\n", false)] {
        let files = vec![(
            "main.tex".to_string(),
            paper(&format!("{COUNTS}{between}{next}")),
        )];
        let whole = |original: &str, new: &str| change((!tex).then_some(original), original, new);
        let made = plan(
            &files,
            &[
                whole(COUNTS, "Towns grew fast.\n% by how much?"),
                whole(next, "Few teachers stayed."),
            ],
            tex,
        );
        assert!(made.unplaced.is_empty(), "{:?}", made.unplaced);
        let end = if between == " " { "\n " } else { between };
        assert_eq!(
            made.files[0].content,
            paper(&format!(
                "Towns grew fast.\n% by how much?{end}Few teachers stayed."
            ))
        );
    }
}

/// A finished review of `texts`, one paragraph each, with `edits`.
fn reviewed(texts: &[&str], edits: Vec<DocumentEdit>) -> EditSet {
    let paragraphs = texts.iter().zip(1..).map(|(text, number)| ReadParagraph {
        number,
        text: text.to_string(),
        ..Default::default()
    });
    EditSet {
        edits,
        reading: Some(EditReading {
            paragraphs: paragraphs.collect(),
            ..Default::default()
        }),
        ..Default::default()
    }
}

#[test]
fn of_two_copies_in_the_document_the_one_edited_is_changed() {
    let same = "The sample covers every public school in the state. We drop schools that closed.";
    let texts = [
        "We link two registers of schools.",
        same,
        "Class size comes from the first of them.",
        "The appendix repeats the main results.",
        same,
        "Attendance falls in the last two years.",
    ];
    let edit = |whole: bool, original: &str| DocumentEdit {
        id: "e".into(),
        paragraph: Some(5),
        original: original.into(),
        replacement: "We study all schools.".into(),
        whole,
        ..Default::default()
    };
    let choice = |whole: bool| EditChoice {
        edit: "e".into(),
        text: whole.then(|| "We study all schools.".into()),
        ..Default::default()
    };
    // In the file as it is, and with the second copy on two lines.
    let one_line = texts.join("\n\n");
    let last = one_line.rfind(same).unwrap();
    let wrapped = format!(
        "{}{}",
        &one_line[..last],
        one_line[last..].replace("every public", "every\npublic")
    );
    for raw in [&one_line, &wrapped] {
        for (whole, original) in [(true, same), (false, "We drop schools that closed.")] {
            let set = reviewed(&texts, vec![edit(whole, original)]);
            let changes = accepted_changes(&set, Some(raw), &[choice(whole)]);
            assert_eq!(changes[0].copies, 2);
            let made = plan(&[("main.tex".to_string(), raw.clone())], &changes, true);
            let content = &made.files[0].content;
            assert!(content.starts_with(&raw[..last]), "{content}");
            assert!(content[last..].contains("We study all schools."));
            assert!(!content[last..].contains(original));
        }
    }
    // Where the document doesn't say which one it is, neither is.
    let set = EditSet {
        reading: None,
        ..reviewed(&[], vec![edit(false, same)])
    };
    let changes = accepted_changes(&set, Some(&one_line), &[choice(false)]);
    let made = plan(&[("main.tex".to_string(), one_line)], &changes, true);
    assert_eq!(made.unplaced[0].reason, Reason::Several);
}

#[test]
fn an_earlier_draft_goes_in_as_latex() {
    let text = "Attendance is 94\\% in small classes, with $\\hat\\beta = 0.42$.";
    let raw = paper(text);
    let earlier = |draft: &str| {
        let mut set = reviewed(
            &[text],
            vec![DocumentEdit {
                id: "P1".into(),
                paragraph: Some(1),
                original: text.into(),
                whole: true,
                versions: Some(vec![crate::models::EditVersion {
                    id: "1".into(),
                    kind: "earlier draft".into(),
                    text: draft.into(),
                    ..Default::default()
                }]),
                ..Default::default()
            }],
        );
        set.reading.as_mut().unwrap().paragraphs[0].text = text.into();
        let choice = EditChoice {
            edit: "P1".into(),
            ..Default::default()
        };
        let changes = accepted_changes(&set, Some(&raw), &[choice]);
        let made = plan(&[("main.tex".to_string(), raw.clone())], &changes, true);
        match made.unplaced.first() {
            Some(row) => Err(row.reason),
            None => Ok(made.files[0].content.clone()),
        }
    };
    // One that was a PDF or a Word file.
    assert_eq!(
        earlier("R&D cost $5 per pupil, or 3% of “school_costs” – about ~$2 more for item #4 ($ \\hat{\\beta} = 0.42 $ and $ \\gamma_1 $)."),
        Ok(paper("R\\&D cost \\$5 per pupil, or 3\\% of ``school\\_costs'' -- about $\\sim$\\$2 more for item \\#4 ($\\hat\\beta = 0.42$ and $\\gamma_1$)."))
    );
    // One that was LaTeX.
    let latex = "R\\&D cost \\$5 per pupil \\citep{lee_2020}, or 3\\% of ``costs''~-- see Table~\\ref{tab:main_1} and $x_1$.";
    assert_eq!(earlier(latex), Ok(paper(latex)));
    let plain =
        "Attendance rises in small classes, as Table~3 shows for ``rural'' schools and $x_1$.";
    assert_eq!(earlier(plain), Ok(paper(plain)));
    // The number of a footnote says nothing without its text.
    assert_eq!(
        earlier("Attendance is high in small classes.$ ^{5} $ It fell later."),
        Err(Reason::Note)
    );
}

#[test]
fn a_comment_the_author_typed_hides_nothing_else() {
    let text = "Attendance is 94\\% in small classes.";
    let after = |rest: &str, new: &str| {
        let raw = paper(&format!("{text}{rest}"));
        after(&raw, change(Some(text), text, new), false)
    };
    // Only one at the start of a line is a comment.
    let new = "The % of pupils who attend rose. A share of $x$% is high.\n\nEnrollment doubled.";
    assert_eq!(after("", new), Ok(paper(&new.replace('%', "\\%"))));
    let new = "Attendance is high.\n  % by how much, in %?\nIt rose.\n% check this";
    assert_eq!(after("", new), Ok(paper(new)));
    // What follows on the same line is still printed.
    for rest in [" Costs rose.", "} Costs rose."] {
        assert_eq!(after(rest, new), Ok(paper(&format!("{new}\n{rest}"))));
    }
    // A comment of the file and one of the author's don't start a paragraph.
    let raw = paper("Attendance is high % in 2015\nin small classes.");
    let source = "Attendance is high in small classes.";
    let new = "Attendance is high\n% check this\nin small classes.";
    assert_eq!(
        self::after(&raw, change(Some(source), source, new), false),
        Ok(paper(
            "Attendance is high % in 2015\n% check this\nin small classes."
        ))
    );
}

#[test]
fn latex_typed_over_the_text_of_a_pdf_is_kept_or_refused() {
    let text = "Wages rose in towns last year. Prices fell in villages.";
    let own = |file: &str, printed: &str, new: &str| {
        after(&paper(file), change(None, printed, new), false)
    };
    for new in [
        "Wages rose in towns last year.\n% ask Anna about villages\nPrices fell in villages.",
        "Wages rose in towns last year.\n\nPrices fell in villages.",
        "Wages rose in Bogot\\'a last year \\citep{lee-2020}. Prices fell \\ldots",
        "Wages rose by 3 * 4 = 12 in towns.",
    ] {
        assert_eq!(own(text, text, new), Ok(paper(new)));
        // The text of a PDF has nothing to put in the place of a citation.
        let cited = own(
            &text.replace("year", "year \\citep{lee-2020}"),
            &text.replace("year", "year (Lee, 2020)"),
            new,
        );
        assert_eq!(cited, Err(Reason::Formatting));
    }
    // What a PDF can say goes in as before.
    let new = "Wages *rose* by 5\\%, or \\$5, last year. Prices fell in villages.";
    assert_eq!(own(text, text, new), Ok(paper(&new.replace('*', ""))));
}

#[test]
fn two_paragraphs_become_one() {
    let shown = "Wages rose in towns.\n\nCosts fell in villages.";
    let printed = "Wages rose in towns. Costs fell in villages.";
    let own = |between: &str, new: &str| {
        let raw = paper(&format!(
            "Wages rose in towns.{between}Costs fell in villages."
        ));
        after(&raw, change(Some(shown), printed, new), false)
    };
    for (between, joined) in [
        ("\n\n", "\n"),
        ("\n\n% so far\n", "\n% so far\n"),
        (" % so far\n\n", " % so far\n"),
        ("\n  \n\n", "\n"),
    ] {
        let text = |space: &str| {
            paper(&format!(
                "Wages rose in towns.{space}Costs fell in villages."
            ))
        };
        assert_eq!(own(between, printed), Ok(text(joined)), "{between:?}");
        assert_eq!(own(between, shown), Ok(text(between)));
    }
    // New text goes to the paragraph the author put it in.
    let new = "Wages rose in towns. Few saw it.\n\nCosts fell in villages.";
    assert_eq!(
        own("\n\n", new),
        Ok(paper(&new.replacen(". Few", ".\nFew", 1)))
    );
}

#[test]
fn a_line_break_after_a_sentence_stays() {
    let text = "Wages rose in towns. Costs fell in villages.";
    let own = |new: &str| {
        let raw = paper("Wages rose in towns.\\\\[2pt]\nCosts fell in villages.");
        after(&raw, change(None, text, new), true)
    };
    assert_eq!(
        own("Wages rose in all towns. Costs fell."),
        Ok(paper("Wages rose in all towns.\\\\[2pt]\nCosts fell."))
    );
    // It can't start a paragraph, and ends none.
    for new in ["Costs fell in villages.", "Wages rose in towns."] {
        assert_eq!(own(new), Err(Reason::Formatting));
    }
}
