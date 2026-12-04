//! Where a document's reference list ends and how a block splits into
//! entries, for the text that may leave the computer in a lookup.

use super::super::bibliography::{self, Block};
use super::MAIN_LIST;

const APPENDIX: &str = "We build the sample from the 2010 American Community Survey, which the authors have not yet released.\n\nHowever, the unpublished estimator is consistent for the sample of 2019 under the stated conditions.";

#[test]
fn letter_numbered_appendix_sections_end_the_list() {
    for heading in [
        "A Proofs",
        "B Data",
        "## A Proofs",
        "A Appendix",
        "B Online Appendix",
        "A.1 Sample Construction",
        "C Data Construction",
    ] {
        for glue in ["\n\n", "\n"] {
            let text = format!("{MAIN_LIST}{heading}{glue}{APPENDIX}");
            let entries = bibliography::entries(&bibliography::text_blocks(&text));
            assert_eq!(entries.len(), 3, "{heading:?} {glue:?}: {entries:#?}");
            assert!(
                entries[2].text.ends_with("A third paper here."),
                "{heading}: {}",
                entries[2].text
            );
        }
    }
}

#[test]
fn an_initial_or_a_title_is_not_read_as_an_appendix_section() {
    let text = "References\n\nD. Card and A. B. Krueger\n1994. Minimum wages and employment.\n\nNeumark, David. 2000. Another paper.\n\nAutor, David. 2013. A third paper here.";
    assert_eq!(
        bibliography::entries(&bibliography::text_blocks(text)).len(),
        3
    );
}

fn block<'a>(node_id: &'a str, kind: &'a str, text: &'a str) -> Block<'a> {
    Block {
        node_id,
        kind,
        text,
    }
}

#[test]
fn parser_sections_and_captions_end_the_list_and_page_headers_are_skipped() {
    for (kind, text) in [
        ("section", "Online Supplement"),
        ("caption", "Sample construction by wave"),
        ("table", "Wave | Households"),
    ] {
        let blocks = [
            block("n1", "section", "References"),
            block("n2", "text_block", "Card, David. 1994. A paper on wages."),
            block("n3", "text_block", "Neumark, David. 2000. Another paper."),
            block("n4", "page_header", "Working Paper, December 2023"),
            block(
                "n5",
                "text_block",
                "Autor, David. 2013. A third paper here.",
            ),
            block("n6", kind, text),
            block(
                "n7",
                "text_block",
                "We build the sample from the 2010 American Community Survey.",
            ),
        ];
        let lists = bibliography::lists(&blocks);
        let ids: Vec<_> = lists
            .entries
            .iter()
            .map(|entry| entry.node_id.as_str())
            .collect();
        assert_eq!(ids, ["n2", "n3", "n5"], "{kind}");
        assert!(lists.last_cut_short, "{kind}");
    }
    // A list that runs to the end of the document was read whole.
    let blocks = [
        block("n1", "section", "References"),
        block("n2", "text_block", "Card, David. 1994. A paper on wages."),
        block("n3", "text_block", "Neumark, David. 2000. Another paper."),
        block("n4", "list", "Autor, David. 2013. A third paper here."),
    ];
    let lists = bibliography::lists(&blocks);
    assert_eq!(lists.entries.len(), 3);
    assert!(!lists.last_cut_short);
}

#[test]
fn a_cut_short_list_is_named_in_the_limitations() {
    let text = format!(
        "{MAIN_LIST}# Proofs\n\nWe build the sample from the 2010 American Community Survey."
    );
    let (references, checks) = super::collect(None, &text, "paper.pdf");
    assert_eq!(references.len(), 3);
    assert!(
        checks
            .limitations
            .iter()
            .any(|limitation| limitation.starts_with("The reference list ended at a heading")),
        "{:?}",
        checks.limitations
    );
}

#[test]
fn years_that_start_a_wrapped_line_are_not_reference_numbers() {
    let text = "Card, David, and Alan B. Krueger.\n1994. \"Minimum Wages and Employment.\" American Economic Review 84 (4): 772-\n93.\nKatz, Lawrence F., and Kevin M. Murphy. 1992. \"Changes in Relative Wages.\" QJE 107 (1): 35-78.\nNeumark, David, and William Wascher.\n2000. \"Minimum Wages and Employment: Comment.\" AER 90 (5): 1362-96.";
    let blocks = [block("", "", "References"), block("", "", text)];
    let entries = bibliography::entries(&blocks);
    let families: Vec<_> = entries
        .iter()
        .map(|entry| bibliography::first_family(&entry.text).unwrap_or_default())
        .collect();
    assert_eq!(families, ["Card", "Katz", "Neumark"], "{entries:#?}");
    assert!(entries[0].text.contains("1994"));
    assert!(entries[2].text.contains("2000"));
}

#[test]
fn numbered_lists_split_only_where_the_numbers_count_up() {
    // "93." ends a page range, and 4 was lost at a page break.
    let text = "1. Card, D. and Krueger, A. 1994. Minimum wages. AER 84: 772-\n93.\n2. Neumark, D. 2000. Comment on minimum wages. AER 90.\n3. Autor, D. 2013. The China syndrome. AER 103.\n5. Katz, L. 1992. Changes in relative wages. QJE 107.";
    let blocks = [block("", "", "References"), block("", "", text)];
    let entries = bibliography::entries(&blocks);
    assert_eq!(entries.len(), 4, "{entries:#?}");
    assert!(
        entries[0].text.ends_with("772-\n93."),
        "{}",
        entries[0].text
    );
    assert!(entries[3].text.starts_with("5. Katz"));

    // Text before the first number continues the entry before the block.
    let next_page = "Journal of Labor Economics 12 (3): 1-20.\n4. Lee, D. 2008. Randomized experiments. JoE 142.\n5. Pei, Z. 2019. Another paper here. JPE 127.";
    let blocks = [
        block("", "", "References"),
        block("", "", "1. Card, D. 1994. A paper on wages. AER 84.\n2. Neumark, D. 2000. Another paper. AER 90.\n3. Autor, D. 2013. A third paper with a long title."),
        block("", "", next_page),
    ];
    let entries = bibliography::entries(&blocks);
    assert_eq!(entries.len(), 5, "{entries:#?}");
    assert!(entries[2]
        .text
        .ends_with("long title. Journal of Labor Economics 12 (3): 1-20."));
}

#[test]
fn only_entry_shaped_text_may_be_searched() {
    for entry in [
        "Rivera, Ana. 2013. Wage Effects of the Regional Minimum Standard.",
        "Card, D., & Krueger, A. B. (1994). Minimum wages and employment.",
        "[2] Card D, Krueger AB. Minimum Wages and Employment: A Case Study of the Fast-Food Industry in New Jersey and Pennsylvania. American Economic Review. 1994.",
        "D. Card and A. Krueger. Minimum wages and employment. AER, 1994.",
        "World Bank. 2020. World Development Report.",
        "Lee, David. Forthcoming. A paper that is not out yet.",
        "Unsigned commentary with a link doi:10.1257/aer.84.4.772",
    ] {
        assert!(bibliography::may_search(entry), "{entry}");
    }
    for prose in [
        "However, the unpublished estimator is consistent for the sample of 2019 under the stated conditions.",
        "We build the sample from the 2010 American Community Survey.",
        "Moreover, the results hold.",
    ] {
        assert!(!bibliography::may_search(prose), "{prose}");
    }
}
