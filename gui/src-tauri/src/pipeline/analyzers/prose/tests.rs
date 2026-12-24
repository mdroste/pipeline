use super::*;

/// A paper with enough prose in each part to be divided.
fn paper(introduction: &str, body: &str, conclusion: &str, back: &str) -> String {
    let filler = |topic: &str, count: usize| {
        (0..count)
            .map(|index| {
                format!("Estimate {index} of {topic} uses firm records from every state and year in the sample.")
            })
            .collect::<Vec<_>>()
            .join(" ")
    };
    format!(
        "<!-- PAGE 1 -->\n\n# A Title\n\n## Abstract\n\n{}\n\n## 1. Introduction\n\n{introduction}\n\n{}\n\n### Related literature\n\n{}\n\n<!-- PAGE 2 -->\n\n## 2. Introduction of the Policy\n\n{body}\n\n{}\n\n<!-- PAGE 3 -->\n\n## 3. Conclusion\n\n{conclusion}\n\n{}\n\n<!-- PAGE 4 -->\n\nFigure 1. Sales\n\n![](figure.jpg)\n\nNotes: {back}\n\n## A. Data Appendix\n\n{}\n",
        filler("wages", 4),
        filler("sales", 40),
        filler("prior work", 20),
        filler("policy", 120),
        filler("welfare", 20),
        filler("records", 60),
    )
}

fn part<'a>(scan: &'a Scan, name: &str) -> &'a Part {
    scan.parts.iter().find(|part| part.part == name).unwrap()
}

#[test]
fn a_paper_divides_into_opening_with_conclusion_body_and_back_matter() {
    let source = paper("We study firms.", "Rates fell.", "Rates matter.", "Sales.");
    let scan = scan(&source);
    let names: Vec<_> = scan.parts.iter().map(|part| part.part.as_str()).collect();
    assert_eq!(names, PARTS);
    let opening = part(&scan, "opening");
    assert_eq!(opening.ranges.len(), 2);
    // The literature review is part of the introduction it sits in, and a
    // section about an introduction isn't one.
    assert_eq!(opening.ranges[0].until, "2. Introduction of the Policy");
    assert_eq!(opening.ranges[1].from, "3. Conclusion");
    // Exhibits after the conclusion start the back matter without a heading.
    let back = part(&scan, "back");
    assert!(source[back.ranges[0].start..].starts_with("Figure 1. Sales"));
    assert_eq!(back.ranges[0].first_page, Some(4));
    // Every byte has one editor.
    let mut ranges: Vec<_> = scan
        .parts
        .iter()
        .flat_map(|part| &part.ranges)
        .map(|range| (range.start, range.end))
        .collect();
    ranges.sort_unstable();
    assert_eq!(ranges[0].0, 0);
    assert!(ranges.windows(2).all(|pair| pair[0].1 == pair[1].0));
    assert_eq!(ranges.last().unwrap().1, source.len());
}

#[test]
fn short_and_unstructured_documents_stay_whole() {
    let short = scan("# Memo\n\nWe should hire one analyst. She would start in May.\n");
    assert_eq!(short.parts.len(), 1);
    assert_eq!(short.parts[0].part, PARTS[0]);
    let long = "Plain text without any headings goes on for a long while here. ".repeat(500);
    assert_eq!(scan(&long).parts.len(), 1);
}

#[test]
fn latex_headings_divide_a_paper_and_the_editors_preamble_is_skipped() {
    let filler = "Firms in the sample report wages, sales, and tax in each year. ".repeat(120);
    let source = format!(
        "# Document bundle\n\n- Pages: 3\n\n## Structural inventory\n\n- table: 4\n\n## Extracted document\n\nThe exact verified extraction view follows.\n\n\\section{{Introduction}}\\label{{s}}\n{filler}\n\n\\section*{{Model}}\n{filler}\n\n\\section{{Discussion and Conclusion}}\n{filler}\n\n\\appendix\n\\section{{Proofs}}\n{filler}\n"
    );
    let scan = scan(&source);
    assert_eq!(scan.parts.len(), 3);
    let opening = part(&scan, "opening");
    assert!(source[opening.ranges[0].start..].starts_with("\n\\section{Introduction}"));
    assert_eq!(opening.ranges[0].until, "Model");
    assert_eq!(part(&scan, "back").ranges[0].from, "Appendix");
    assert!(scan
        .leads
        .iter()
        .all(|lead| !lead.note.contains("exact verified")));
}

#[test]
fn repeated_sentences_are_counted_across_sections_and_page_breaks() {
    let claim = "We estimate that small schools lose most of the funding and large ones little.";
    let source = format!(
        "<!-- PAGE 1 -->\n\n## Abstract\n\nScores did not rise. {claim}\n\n<!-- PAGE 2 -->\n\nClasses grew (e.g. in Ohio). {claim} Figure 1 shows why.\n\n $ ^{{1}} $A footnote about this page.\n\nWe estimate that small\n\n<!-- PAGE 3 -->\n\nschools lose most of the funding and large ones little.\n"
    );
    let rows = repeated_sentences(&source);
    assert_eq!(rows.len(), 1);
    assert_eq!((rows[0].text.as_str(), rows[0].count), (claim, 3));
    // The third copy starts on page 2 and ends on page 3.
    assert_eq!(rows[0].pages, [1, 2, 2]);
}

#[test]
fn a_copied_passage_is_one_repeat() {
    let passage = "When a shock starts in prices, wages respond slowly at first. It is small. Firms that reset their wage wait for their competitors to move.";
    let rows = repeated_sentences(&format!(
        "{passage}\n\nSomething else sits between the two copies here.\n\n{passage}"
    ));
    assert_eq!(rows.len(), 1);
    assert_eq!((rows[0].count, rows[0].following), (2, 2));
}

#[test]
fn exhibit_notes_tables_headings_and_short_sentences_are_not_repeats() {
    let note = "Notes: Each panel plots the baseline estimates for one of the outcomes.";
    let source = format!(
        "# The same long heading appears here twice for no reason.\n\n{note}\n\n<table><tr><td>The same long cell appears here twice for no reason.</td></tr></table>\n\nSee Section 2 for details.\n\n{note}\n\n# The same long heading appears here twice for no reason.\n\n<table><tr><td>The same long cell appears here twice for no reason.</td></tr></table>\n\nSee Section 2 for details."
    );
    assert!(repeated_sentences(&source).is_empty());
}

#[test]
fn leads_go_to_the_editor_of_the_part_that_states_them_first() {
    let claim = "Small schools lose most of the funding and large ones see little change.";
    let source = paper(
        &format!("{claim} The gap is a price effect, not a quality effect; it does not rely on the sample."),
        &format!("We turn to prices. {claim} The budget block governs the response."),
        "Small schools lose.",
        "The figure shows exactly the object of interest.",
    );
    let scan = scan(&source);
    let find = |kind: &str, part: &str| {
        scan.leads
            .iter()
            .filter(|lead| lead.kind == kind && lead.part == part)
            .collect::<Vec<_>>()
    };
    // The repeated claim is one lead, for the opening, naming both places.
    let repeats = find("Repetition", "opening");
    assert!(repeats
        .iter()
        .any(|lead| lead.places.len() == 2 && lead.places[1].page == Some(2)));
    assert!(find("Repetition", "body")
        .iter()
        .all(|lead| lead.places[0].quote != claim));
    // A sentence with several signs is one lead that names them.
    let marked = find("Marked sentence", "opening");
    assert_eq!(marked.len(), 1);
    for sign in ["“X, not Y”", "a denial", "a semicolon joining sentences"] {
        assert!(marked[0].note.contains(sign), "{}", marked[0].note);
    }
    assert_eq!(find("Marked sentence", "body").len(), 1);
    // Exhibit notes are marked too.
    assert_eq!(find("Marked sentence", "back")[0].places[0].page, Some(4));
    // Ids are unique and in order.
    let ids: Vec<_> = scan.leads.iter().map(|lead| lead.id.clone()).collect();
    let expected: Vec<_> = (1..=ids.len()).map(|index| format!("L{index}")).collect();
    assert_eq!(ids, expected);
}

#[test]
fn a_sign_is_a_habit_only_when_the_document_overuses_it() {
    let semicolons = |count: usize| {
        let body = (0..count)
            .map(|index| format!("Group {index} gained; the others kept their old rate."))
            .collect::<Vec<_>>()
            .join(" ");
        scan(&paper("We study firms.", &body, "Rates matter.", "Sales."))
            .leads
            .into_iter()
            .filter(|lead| lead.kind == "Habit")
            .collect::<Vec<_>>()
    };
    assert!(semicolons(4).is_empty());
    let habit = semicolons(20);
    assert_eq!(habit.len(), 1);
    assert_eq!((habit[0].part.as_str(), habit[0].places.len()), ("body", 6));
    assert!(habit[0]
        .note
        .starts_with("The document has a semicolon joining sentences in 20 sentences"));
    assert!(habit[0]
        .note
        .ends_with("14 more like these are not listed."));
}

#[test]
fn ordinary_usage_is_not_a_lead() {
    let source = paper(
        "Robust standard errors are clustered by state (Lee 2010; Moretti 2011). Rates rise with income, not only at the top. Prices are set by firms rather than by the state.",
        "First, the rate is $x; y$ in each block. The estimate is not significant.",
        "Rates matter.",
        "Sales.",
    );
    let leads = scan(&source).leads;
    assert!(
        leads.iter().all(|lead| lead.kind == "Repetition"),
        "{leads:?}"
    );
}

#[test]
fn a_reference_list_is_not_prose() {
    let source = format!(
        "{}\n## References\n\nLee, A. The object of trade; exactly why it governs prices. Journal, 2010.\n\n## B. More Data\n\nThe wage block governs exactly the object of interest.\n",
        paper("We study firms.", "Rates fell.", "Rates matter.", "Sales.")
    );
    let marked: Vec<_> = scan(&source)
        .leads
        .into_iter()
        .filter(|lead| lead.kind == "Marked sentence")
        .collect();
    assert_eq!(marked.len(), 1);
    assert!(marked[0].places[0].quote.starts_with("The wage block"));
}

#[test]
fn a_scan_survives_the_notes_it_is_saved_in() {
    let scan = scan(&paper(
        "We study firms.",
        "Rates fell.",
        "Rates matter.",
        "Sales.",
    ));
    let saved = serde_json::to_string_pretty(&scan).unwrap();
    assert_eq!(serde_json::from_str::<Scan>(&saved).unwrap(), scan);
    // The workflow reads these names to decide who runs.
    assert_eq!(scan.present, PARTS);
}

#[test]
fn only_what_the_chat_window_left_is_found() {
    let left = |text: &str| -> Vec<String> {
        leftovers::find(text)
            .into_iter()
            .map(|at| text[at].to_string())
            .collect()
    };
    // The whole text is one.
    for text in [
        "Here is the revised paragraph:",
        "Here’s an improved version of your paragraph:",
        "Here is a polished version of your abstract.",
        "Here is an edited version:",
        "Certainly, here is the updated section of the paper:",
        "Here is the updated section with the changes you asked for:",
        "As an AI language model, I can’t see the table.",
        "Let me know if you’d like me to shorten it.",
        "\u{e200}cite\u{e202}turn0search3\u{e202}turn1news4\u{e201}",
        "fileciteturn0file0L10-L20",
    ] {
        assert_eq!(left(text), [text]);
    }
    // The rest is the author's.
    for (text, found) in [
        (
            "Here is the revised paragraph: Attendance rises by 2.3%.",
            &["Here is the revised paragraph:"][..],
        ),
        (
            "Attendance rises :contentReference[oaicite:3]{index=3}.",
            &[":contentReference[oaicite:3]{index=3}"],
        ),
        (
            "Attendance rises【1†source】【4:0†source】.",
            &["【1†source】【4:0†source】"],
        ),
        (
            "Attendance rises【1†source】 and stays high【2†source】.",
            &["【1†source】", "【2†source】"],
        ),
    ] {
        assert_eq!(left(text), found);
    }
    for own in [
        "Here is the revised estimate for small schools.",
        "Here is the updated text that Congress passed.",
        "Here is a condensed version of the argument: classes shrink.",
        "Here is the updated section of the tax code: rates rose.",
        "Principals let us know if a class was split.",
        "We cite turnover rates.",
    ] {
        assert!(left(own).is_empty(), "{own}");
    }
    // A line this short is no paragraph, unless it is one of these.
    let source = "## 1. Data\n\nHere is the revised paragraph:\n\nWe link the attendance records of every school to its class rosters.\n\nSix large schools.\n";
    let texts: Vec<_> = passages::read(source)
        .into_iter()
        .map(|passage| passage.text)
        .collect();
    assert_eq!(texts.len(), 2, "{texts:?}");
    assert_eq!(texts[0], "Here is the revised paragraph:");
}
