use super::super::{findings, LocalChecks};
use super::*;
use serde_json::Value;

fn entry(index: usize, key: &str, doi: Option<&str>, text: &str) -> Reference {
    Reference {
        index,
        key: key.into(),
        doi: doi.map(Into::into),
        text: text.into(),
        origin: if key.is_empty() {
            "bibliography"
        } else {
            "bibtex"
        },
        status: "not_found",
        ..Default::default()
    }
}

fn found(references: &[Reference], duplicates: Vec<(usize, usize)>) -> Vec<(String, String)> {
    let checks = LocalChecks {
        duplicates,
        ..Default::default()
    };
    findings(references, &checks)
        .iter()
        .map(|item| {
            let text = |key: &str| item[key].as_str().unwrap().to_string();
            (text("id"), text("title"))
        })
        .collect()
}

const LEE: &str = "Lee, D. S. (2008). Randomized experiments from non-random selection in U.S. House elections. Journal of Econometrics.";
const CARD: &str = "Card, D. (1990). The impact of the Mariel boatlift on the Miami labor market.";

#[test]
fn an_entry_keeps_its_id_when_the_list_moves_and_another_never_takes_it() {
    for (key, doi, name) in [
        (
            "lee:2008",
            Some("10.1/x"),
            "reference-key-lee-2008-not_found",
        ),
        ("12", None, "reference-key-12-not_found"),
        (
            "",
            Some("10.1016/j.jeconom.2007.05.004"),
            "reference-doi-10-1016-j-jeconom-2007-05-004-not_found",
        ),
    ] {
        let id = |index| found(&[entry(index, key, doi, LEE)], vec![])[0].0.clone();
        assert_eq!(id(12), name);
        assert_eq!(id(13), name);
    }
    // Without a key or DOI, the entry's own words name it, however it is
    // numbered or spaced.
    let id = |index, text: &str| found(&[entry(index, "", None, text)], vec![])[0].0.clone();
    let lee = id(12, &format!("[12] {LEE}"));
    assert!(lee.starts_with("reference-text-"), "{lee}");
    assert_eq!(lee, id(13, &format!("13.  {}", LEE.replace(' ', "  "))));
    assert_ne!(lee, id(12, &format!("[12] {CARD}")));
}

#[test]
fn a_title_names_the_work_when_the_entry_has_no_key() {
    let title = |entry| found(&[entry], vec![])[0].1.clone();
    assert_eq!(
        title(entry(12, "lee2008", None, LEE)),
        "Reference 12 (lee2008) could not be found in Crossref"
    );
    assert_eq!(
        title(entry(12, "", None, &format!("[12] {LEE}"))),
        "Reference 12 (“Lee, D. S. (2008). Randomized experiments from non-random selection…”) could not be found in Crossref"
    );
    assert_eq!(
        title(entry(3, "", None, "Card, D. (1990). Boatlift.")),
        "Reference 3 (“Card, D. (1990). Boatlift.”) could not be found in Crossref"
    );
}

#[test]
fn duplicates_are_named_by_their_entries_and_every_id_in_a_report_is_its_own() {
    let mut first = entry(3, "lee2008", None, LEE);
    let mut second = entry(9, "lee2008b", None, LEE);
    for item in [&mut first, &mut second] {
        item.status = "matched";
    }
    let mut list = vec![entry(1, "a", None, CARD), entry(2, "b", None, CARD), first];
    list.extend((4..9).map(|index| Reference {
        status: "matched",
        ..entry(index, &format!("k{index}"), None, CARD)
    }));
    list.push(second);
    let items = found(&list, vec![(3, 9)]);
    assert_eq!(
        items.last().unwrap(),
        &(
            "references-duplicate-key-lee2008-key-lee2008b".to_string(),
            "Reference 3 (lee2008) and Reference 9 (lee2008b) appear to be the same work"
                .to_string()
        )
    );
    // The same key in two files, and the same text twice.
    let items = found(
        &[
            entry(1, "lee", None, LEE),
            entry(2, "lee", None, CARD),
            entry(3, "", None, CARD),
            entry(4, "", None, CARD),
        ],
        vec![],
    );
    let ids = items
        .iter()
        .map(|(id, _)| id)
        .collect::<std::collections::HashSet<_>>();
    assert_eq!(ids.len(), 4, "{items:?}");
}

#[test]
fn a_gap_in_the_check_is_named_by_what_it_is_and_saved_as_its_text() {
    let gap = |kind, title| Limitation::new(kind, title, format!("What {kind} means."));
    let checks = LocalChecks {
        limitations: vec![gap("no-bibliography", "No bibliography was found")],
        lookup_limitations: vec![gap("over-limit", "Only the first were checked")],
        ..Default::default()
    };
    let items = findings(&[], &checks);
    let shown = |item: &Value| {
        (
            item["id"].clone(),
            item["title"].clone(),
            item["problem"].clone(),
        )
    };
    assert_eq!(
        items.iter().map(shown).collect::<Vec<_>>(),
        [
            (
                "references-limitation-no-bibliography".into(),
                "No bibliography was found".into(),
                "What no-bibliography means.".into()
            ),
            (
                "references-not-checked-over-limit".into(),
                "Only the first were checked".into(),
                "What over-limit means.".into()
            ),
        ]
    );
    let saved = serde_json::to_value(&checks).unwrap();
    assert_eq!(saved["limitations"][0], "What no-bibliography means.");
}
