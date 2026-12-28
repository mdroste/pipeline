//! Opening the right place in a paper of several files after its text changed.
use crate::workbench::project::review_edits::{
    locate, plan, AcceptedChange, Located, Near, Reason,
};

const FIRST: &str = "The village has nine wells, and most families draw their water from the two nearest the market square.";
const WELLS: &str = "We measured the depth of every well in the dry season, when the water table falls and buckets come up half empty.";
const PUMPS: &str = "Electric pumps arrived in the northern hamlets a decade earlier, which lets us compare farms with and without them.";
const NOTES: &str = "Bars give the mean harvest of barley by hamlet, and whiskers mark the poorest and richest farm in each.";

/// A main file that only includes others, as papers often do.
fn paper(wells: &str) -> Vec<(String, String)> {
    let file = |path: &str, text: String| (path.to_string(), text);
    vec![
        file(
            "main.tex",
            "\\documentclass{article}\n\\begin{document}\n\\input{intro}\n\\input{data}\n\\input{figures}\n\\end{document}\n".into(),
        ),
        file("intro.tex", format!("\\section{{Introduction}}\n\n{FIRST}\n")),
        file(
            "data.tex",
            format!("\\section{{Data}}\n\n{FIRST} It never rains in August.\n\n{wells}{PUMPS}\n"),
        ),
        file(
            "figures.tex",
            format!("\\begin{{figure}}\n\\caption{{Harvests}}\n\\begin{{exhibitnotes}}\n\t{NOTES}\n\\end{{exhibitnotes}}\n\\end{{figure}}\n"),
        ),
    ]
}

fn passage(original: &str, before: &str, after: &str) -> AcceptedChange {
    AcceptedChange {
        original: original.into(),
        before: before.into(),
        after: after.into(),
        copies: 1,
        whole: true,
        ..Default::default()
    }
}

fn place(found: &Located) -> (&str, usize, Option<Near>) {
    (&found.path, found.line, found.near)
}

fn wells(files: &[(String, String)]) -> Result<Located, Reason> {
    let before = format!("{FIRST} It never rains in August.\n\n");
    locate(
        files,
        &passage(WELLS, &before, &format!("\n\n{PUMPS}")),
        false,
    )
}

#[test]
fn a_paragraph_is_found_in_the_file_that_has_it() {
    let found = wells(&paper(&format!("{WELLS}\n\n"))).unwrap();
    assert_eq!(place(&found), ("data.tex", 5, None));
    assert_eq!(found.text.as_deref(), Ok(WELLS));
}

#[test]
fn a_paragraph_put_another_way_opens_where_it_is_now() {
    let now = "% Checked in May.\nIn the dry season we measured how deep every well was, since the water table falls then and buckets come up half empty.\n\n";
    let found = wells(&paper(now)).unwrap();
    assert_eq!(place(&found), ("data.tex", 6, Some(Near::Reworded)));
    // It is a place to look and not text to write from.
    assert_eq!(found.text, Err(Reason::NotFound));

    // Hardly a word is the same, and what is around it tells.
    let found = wells(&paper("Nobody had gauged the wells before our visit.\n\n")).unwrap();
    assert_eq!((found.path.as_str(), found.line), ("data.tex", 5));
}

#[test]
fn a_paragraph_that_is_gone_opens_where_it_was() {
    let found = wells(&paper("")).unwrap();
    assert_eq!(place(&found), ("data.tex", 5, Some(Near::Missing)));
    // Only what came after it is left.
    let mut files = paper("");
    files[2].1 = format!("\\section{{Data}}\n\n{PUMPS}\n");
    files[1].1 = "\\section{Introduction}\n\nNothing is left of this.\n".into();
    let found = wells(&files).unwrap();
    assert_eq!(place(&found), ("data.tex", 3, Some(Near::Missing)));
}

#[test]
fn another_paper_has_no_place_for_it() {
    let other = "Interest rates rose twice that year, and banks passed the increase on to firms within a quarter.\n\nWe match loans to balance sheets and follow each firm until its debt is repaid.\n";
    let files = [("main.tex".to_string(), other.to_string())];
    assert_eq!(wells(&files), Err(Reason::NotFound));
    assert_eq!(wells(&[]), Err(Reason::NotFound));
}

#[test]
fn notes_are_found_without_the_label_their_environment_prints() {
    let files = paper("");
    for label in ["Notes:", "Note:", "Source."] {
        let found = locate(&files, &passage(&format!("{label} {NOTES}"), "", ""), false).unwrap();
        assert_eq!(place(&found), ("figures.tex", 4, None), "{label}");
        assert_eq!(found.text.as_deref(), Ok(NOTES), "{label}");
    }

    // What the author writes from them goes in without a second label.
    let mut change = passage(&format!("Notes: {NOTES}"), "", "");
    change.source = Some(NOTES.into());
    change.replacement = "Bars give the mean barley harvest of each hamlet.".into();
    let made = plan(&files, &[change.clone()], false);
    assert_eq!(made.files.len(), 1);
    assert_eq!(
        made.files[0].content,
        files[3].1.replace(NOTES, &change.replacement)
    );
}

#[test]
fn a_few_words_say_nothing_of_where_they_were() {
    let found = locate(&paper(""), &passage("Rain in August.", "", ""), false);
    assert_eq!(found, Err(Reason::NotFound));
}

#[test]
fn a_formula_written_another_way_is_not_called_different() {
    let written = "The deepest well loses 0.021 meters a year, with an interval of [$-0.041$, 0.022], and the others lose too little for our gauge to tell.";
    let printed = written.replace("[$-0.041$, 0.022]", " $ [-0.041, 0.022] $");
    let found = locate(
        &paper(&format!("{written}\n\n")),
        &passage(&printed, "", ""),
        false,
    )
    .unwrap();
    assert_eq!(place(&found), ("data.tex", 5, None));
}

#[test]
fn one_of_several_copies_opens_and_says_so() {
    let now = WELLS.replace("half empty", "nearly dry");
    let mut files = paper("");
    files[1].1 = format!("{now}\n");
    files[2].1 = format!("{now}\n");
    let found = locate(&files, &passage(WELLS, "", ""), false).unwrap();
    assert_eq!(found.near, Some(Near::Several));
}
