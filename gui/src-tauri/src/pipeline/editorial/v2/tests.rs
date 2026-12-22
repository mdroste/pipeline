use super::*;
use crate::pipeline::analyzers::prose::{Lead, Part, Place, Range, Scan};
use crate::pipeline::editorial::{Contract, Inputs, EDITS_V2, VERIFIED_V2};
use serde_json::json;

const SOURCE: &str = "<!-- PAGE 1 -->\nOwners bear the tax. Prices “fell” by 2 percent.\n\n<!-- PAGE 2 -->\nIt is important to note that wages may rise. Owners bear the tax.\n\n<!-- PAGE 3 -->\nOwners bear the tax. The end.\n";

fn change(original: &str, replacement: &str, location: &str) -> Change {
    Change {
        location: location.into(),
        original: original.into(),
        point: String::new(),
        prefix: String::new(),
        suffix: String::new(),
        replacement: replacement.into(),
        keeps: vec![],
        said_elsewhere: vec![],
    }
}

fn proposal(title: &str, changes: Vec<Change>) -> Proposal {
    Proposal {
        title: title.into(),
        kind: "Repetition".into(),
        priority: "recommended".into(),
        reason: "Says it once.".into(),
        leads: vec![],
        together: false,
        changes,
    }
}

fn edits(proposals: Vec<Proposal>) -> Edits {
    Edits {
        stage: EDITS_V2.into(),
        coverage: Coverage::default(),
        leads: vec![],
        edits: proposals,
        questions: vec![],
    }
}

fn output(step_id: &str, value: &impl Serialize) -> StepOutput {
    StepOutput {
        step_id: step_id.into(),
        phase: "parallel".into(),
        raw_text: serde_json::to_string(value).unwrap(),
        structured_json: true,
        ..Default::default()
    }
}

fn verdicts(decisions: &[(&str, &str)]) -> Verdicts {
    Verdicts {
        stage: VERIFIED_V2.into(),
        decisions: decisions
            .iter()
            .map(|(change, decision)| Decision {
                change: (*change).into(),
                decision: (*decision).into(),
                reason: "Same claim.".into(),
            })
            .collect(),
        caveats: vec![],
    }
}

fn record(part: &str, proposals: Vec<Proposal>) -> Record {
    Record {
        part: part.into(),
        edits: edits(proposals),
    }
}

fn spans(merged: &Merged) -> Vec<(&str, &str)> {
    merged
        .edits
        .iter()
        .flat_map(|edit| &edit.changes)
        .map(|change| (change.id.as_str(), change.original.as_str()))
        .collect()
}

#[test]
fn small_slips_in_a_quotation_are_repaired_to_the_documents_own_text() {
    let merged = merge(
        Some(SOURCE),
        &[record(
            "opening",
            vec![proposal(
                "Slips",
                vec![change(
                    "Prices \"fell\"  by 2\npercent.",
                    "Prices fell 2 percent.",
                    "p. 1",
                )],
            )],
        )],
    );
    assert_eq!(
        spans(&merged),
        [("opening-1.1", "Prices “fell” by 2 percent.")]
    );
    assert!(merged.dropped.is_empty());
}

#[test]
fn a_sentence_that_runs_onto_the_next_page_is_one_passage() {
    let source = "<!-- PAGE 1 -->\n\nPrices fell. Small schools lost\n\n<!-- PAGE 2 -->\n\nmost of the funding. The end.";
    let merged = merge(
        Some(source),
        &[record(
            "opening",
            vec![proposal(
                "Splits the claim",
                vec![change(
                    "Small schools lost most of the funding.",
                    "Small schools lost most.",
                    "p. 1",
                )],
            )],
        )],
    );
    assert_eq!(
        spans(&merged),
        [("opening-1.1", "Small schools lost most of the funding.")]
    );
    assert_eq!(
        super::merge::apply(source, &merged),
        "<!-- PAGE 1 -->\n\nPrices fell. Small schools lost most. The end."
    );
}

#[test]
fn copies_of_a_sentence_are_told_apart_by_context_or_page() {
    let mut by_context = change("Owners bear the tax.", "", "Results");
    by_context.suffix = "The end.".into();
    let merged = merge(
        Some(SOURCE),
        &[record(
            "opening",
            vec![proposal(
                "Repeats the claim",
                vec![
                    by_context,
                    change("Owners bear the tax.", "Owners bear it.", "Section 2, p. 2"),
                    change("Owners bear the tax.", "", "somewhere"),
                ],
            )],
        )],
    );
    let found: Vec<_> = merged.edits[0]
        .changes
        .iter()
        .map(|change| {
            crate::pipeline::analyzers::prose::page_at(SOURCE, change.span.clone().unwrap().start)
        })
        .collect();
    // The third names no page, so it is left out rather than guessed.
    assert_eq!(found, [Some(3), Some(2)]);
    assert_eq!(merged.dropped.len(), 1);
}

#[test]
fn overlapping_edits_keep_the_recommended_one_whatever_order_editors_finish_in() {
    let mut optional = proposal(
        "Optional",
        vec![change(
            "wages may rise. Owners bear the tax.",
            "wages may rise.",
            "p. 2",
        )],
    );
    optional.priority = "optional".into();
    let opening = edits(vec![optional]);
    let body = edits(vec![proposal(
        "Announces",
        vec![change(
            "It is important to note that wages may rise.",
            "Wages may rise.",
            "p. 2",
        )],
    )]);
    let outputs = [
        output("declaude_edit_body", &body),
        output("declaude_edit_opening", &opening),
    ];
    let records = records(&outputs);
    assert_eq!(records[0].part, "opening");
    let merged = merge(Some(SOURCE), &records);
    assert_eq!(
        spans(&merged),
        [("body-1.1", "It is important to note that wages may rise.")]
    );
    assert!(merged.dropped[0].contains("another edit"));
}

#[test]
fn changes_that_work_only_together_are_kept_or_left_out_as_a_set() {
    let pair = |second: &str| {
        let mut proposal = proposal(
            "Moves the claim",
            vec![
                change("Prices “fell” by 2 percent.", "", "p. 1"),
                change(second, "Prices fell by 2 percent.", "p. 3"),
            ],
        );
        proposal.together = true;
        record("opening", vec![proposal])
    };
    // Half of it can't be placed, so the other half's passage is free again.
    let later = record(
        "body",
        vec![proposal(
            "Drops the scare quotes",
            vec![change("“fell”", "fell", "p. 1")],
        )],
    );
    let merged = merge(Some(SOURCE), &[pair("Not in the document."), later]);
    assert_eq!(spans(&merged), [("body-1.1", "“fell”")]);

    let records = [pair("The end.")];
    let merged = merge(Some(SOURCE), &records);
    let published = |second: &str| {
        build(
            "check",
            &records,
            &merged,
            &verdicts(&[("opening-1.1", "accept"), ("opening-1.2", second)]),
            &json!({}),
            Some(SOURCE),
        )
        .edits
        .len()
    };
    assert_eq!((published("accept"), published("reject")), (1, 0));
}

#[test]
fn deletions_can_not_remove_every_copy_of_a_claim() {
    let cut = |page: &str| {
        let mut change = change("Owners bear the tax.", "", page);
        change.said_elsewhere = vec!["Owners bear the tax.".into()];
        change
    };
    let merged = merge(
        Some(SOURCE),
        &[record(
            "opening",
            vec![proposal(
                "Repeats",
                vec![cut("p. 1"), cut("p. 2"), cut("p. 3")],
            )],
        )],
    );
    // The first cut relies on page 2's copy, so that one can't go; page 3's
    // can, since page 2's stays.
    let pages: Vec<_> = merged.edits[0]
        .changes
        .iter()
        .map(|change| change.location.as_str())
        .collect();
    assert_eq!(pages, ["p. 1", "p. 3"]);
    let text = merge::apply(SOURCE, &merged);
    assert_eq!(text.matches("Owners bear the tax.").count(), 1);
    // A cut sentence takes its space along.
    assert!(text.contains("-->\nPrices “fell”"));
    assert!(text.contains("-->\nThe end."));
}

#[test]
fn the_published_list_groups_places_and_drops_rejected_changes() {
    let mut opening = edits(vec![
        proposal(
            "Repeats the claim.",
            vec![
                change("Owners bear the tax.", "Owners bear it.", "Results, p. 2"),
                change("Owners bear the tax.", "", "Conclusion, p. 3"),
            ],
        ),
        proposal("Rejected", vec![change("The end.", "End.", "p. 3")]),
    ]);
    opening.coverage.not_read = vec!["Appendix B".into()];
    let question = |location: &str, original: &str, question: &str| Question {
        location: location.into(),
        original: original.into(),
        question: question.into(),
    };
    opening.questions = vec![
        question("p. 1", "Prices “fell”", "Which prices?"),
        question("Conclusion, p. 3", "Owners bear the tax.", "All of it?"),
        question("Results, p. 9", "wages may rise", "Whose?"),
    ];
    let outputs = [
        output("declaude_edit_opening", &opening),
        output(
            "declaude_check",
            &verdicts(&[
                ("opening-1.1", "accept"),
                ("opening-1.2", "accept"),
                ("opening-2.1", "reject"),
            ]),
        ),
    ];
    let brief = json!({"document": {"audience": "Economists"}, "style_target": "Plain."});
    let set =
        crate::pipeline::editorial::product::from_outputs(&outputs, &brief, || Some(SOURCE.into()))
            .unwrap();
    assert_eq!(set.source_step_id, "declaude_check");
    assert_eq!(set.edits.len(), 1);
    let edit = &set.edits[0];
    assert_eq!(
        (edit.title.as_str(), edit.page),
        ("Repeats the claim", Some(2))
    );
    assert_eq!(edit.more.len(), 1);
    assert_eq!(
        (edit.more[0].page, edit.more[0].replacement.as_str()),
        (Some(3), "")
    );
    assert_eq!(set.brief.not_read, ["Appendix B"]);
    // The page said picks a copy; one the text isn't on gives way to it.
    let asked: Vec<_> = set
        .questions
        .iter()
        .map(|item| (item.question.as_str(), item.page))
        .collect();
    assert_eq!(
        asked,
        [
            ("Which prices?", Some(1)),
            ("All of it?", Some(3)),
            ("Whose?", Some(2))
        ]
    );

    // Without the document's text the list still opens, without positions.
    let bare =
        crate::pipeline::editorial::product::from_outputs(&outputs, &brief, || None).unwrap();
    assert_eq!(bare.edits.len(), 1);
    assert_eq!((bare.edits[0].span, bare.edits[0].page), (None, Some(2)));

    // An unfinished check publishes nothing.
    assert!(
        crate::pipeline::editorial::product::from_outputs(&outputs[..1], &brief, || None).is_none()
    );
}

struct Call {
    _files: tempfile::TempDir,
    contract: Contract,
}

async fn call(stage: &str, step_id: &str, scan: Option<Scan>, outputs: Vec<StepOutput>) -> Call {
    let files = tempfile::tempdir().unwrap();
    let paper = files.path().join("paper.md");
    std::fs::write(&paper, SOURCE).unwrap();
    let survey = files.path().join("survey.json");
    let mut brief = json!({"document": {"audience": "Economists"}, "style_target": "Plain prose.", "protected_content": ["Rates and bases differ."]});
    if let Some(scan) = scan {
        brief["prose_scan"] = serde_json::to_value(scan).unwrap();
    }
    std::fs::write(&survey, brief.to_string()).unwrap();
    let contract = Contract::load(
        stage,
        step_id,
        Inputs {
            paper_path: paper.to_string_lossy().into_owned(),
            orientation_path: survey.to_string_lossy().into_owned(),
            view_dir: files.path().to_path_buf(),
            prior_outputs: outputs.into(),
        },
    )
    .await
    .unwrap();
    Call {
        _files: files,
        contract,
    }
}

fn scan() -> Scan {
    let part = |name: &str, from: &str| Part {
        part: name.into(),
        words: 900,
        ranges: vec![Range {
            from: from.into(),
            until: "2 Data".into(),
            first_page: Some(1),
            last_page: Some(2),
            ..Default::default()
        }],
    };
    let lead = |id: &str, part: &str| Lead {
        id: id.into(),
        part: part.into(),
        kind: "Repetition".into(),
        note: "Appears three times.".into(),
        places: vec![Place {
            page: Some(3),
            quote: "Owners bear the tax.".into(),
        }],
    };
    Scan {
        present: vec!["opening".into(), "body".into()],
        parts: vec![part("opening", "Abstract"), part("body", "2 Data")],
        leads: vec![lead("L1", "opening"), lead("L2", "body")],
    }
}

#[tokio::test]
async fn an_editor_is_told_its_own_part_and_leads() {
    let editor = call(EDITS_V2, "declaude_edit_opening", Some(scan()), vec![]).await;
    let text = editor.contract.instruction();
    assert!(text.contains("pages 1 to 2, from the heading “Abstract”, up to the heading “2 Data”"));
    assert!(text.contains("L1 · Repetition"));
    assert!(text.contains("p. 3: Owners bear the tax."));
    assert!(!text.contains("L2"));
    // Another provider's pass of the same step has the same part.
    let pass = call(
        EDITS_V2,
        "declaude_edit_opening/claude",
        Some(scan()),
        vec![],
    )
    .await;
    assert_eq!(pass.contract.instruction(), text);
    // Without a scan the editor has the whole document.
    let alone = call(EDITS_V2, "declaude_edit_opening", None, vec![]).await;
    assert!(alone
        .contract
        .instruction()
        .contains("Edit the whole document"));
}

#[tokio::test]
async fn an_editors_answer_is_sent_back_only_when_most_of_it_is_unusable() {
    let editor = call(EDITS_V2, "declaude_edit_opening", None, vec![]).await;
    let check = |edits: &Edits| {
        editor
            .contract
            .check(&serde_json::to_string(edits).unwrap())
            .map(|_| ())
    };
    let good = || proposal("Good", vec![change("The end.", "End.", "p. 3")]);
    let bad = |text: &str| proposal("Bad", vec![change(text, "x", "p. 1")]);
    assert!(check(&edits(vec![])).is_ok());
    // Caveats, unanswered leads, and a misquotation or two cost no retry.
    let mut slips = edits(vec![good(), bad("Not in it."), bad("Nor this.")]);
    slips.coverage.caveats = vec!["Figures not read.".into()];
    assert!(check(&slips).is_ok());
    let error = check(&edits(vec![
        good(),
        bad("Not in it."),
        bad("Nor this."),
        bad("Nor that."),
    ]))
    .unwrap_err();
    assert!(error.contains("3 of 4 passages") && error.contains("“Not in it.”"));
}

#[test]
fn numbers_keep_their_signs_but_not_the_dash_of_a_range() {
    assert_eq!(
        context::numbers("It fell −1.12% and ( -3) in 2000–2020, or 1,902,319 of 3."),
        ["-1.12", "-3", "2000", "2020", "1,902,319", "3"]
    );
}

#[tokio::test]
async fn the_checker_sees_each_change_in_place_and_must_decide_most() {
    let mut cut = change("Owners bear the tax.", "", "p. 1");
    cut.said_elsewhere = vec!["Owners bear the tax.".into(), "Owners pay.".into()];
    let opening = edits(vec![
        proposal("Repeats the claim", vec![cut]),
        proposal(
            "Ends flat",
            vec![change("by 2 percent.", "by 2.5 percent.", "p. 1")],
        ),
    ]);
    let checker = call(
        VERIFIED_V2,
        "declaude_check",
        None,
        vec![output("declaude_edit_opening", &opening)],
    )
    .await;
    let text = checker.contract.instruction();
    assert!(text.contains("Intended style: Plain prose."));
    assert!(text.contains("Protected: Rates and bases differ."));
    assert!(text.contains("Change opening-1.1, p. 1"));
    assert!(text.contains("[[Owners bear the tax.]] Prices"));
    // The first copy is the one that goes, so the claim is made on the next.
    assert!(text.contains("also made on p. 2: Owners bear the tax."));
    assert!(text.contains("no such text elsewhere: Owners pay."));
    assert!(text.contains("After: the bracketed text is deleted."));
    assert!(text.contains("After: [[by 2.5 percent.]]"));
    assert!(text.contains("Numbers it leaves out: 2\nNumbers it adds: 2.5\n"));
    let preview = text.split("in the copy at ").nth(1).unwrap();
    let preview = std::fs::read_to_string(preview.split(". Read it").next().unwrap()).unwrap();
    assert_eq!(preview.matches("Owners bear the tax.").count(), 2);

    let check = |verdicts: &Verdicts| {
        checker
            .contract
            .check(&serde_json::to_string(verdicts).unwrap())
    };
    assert!(check(&verdicts(&[("opening-1.1", "accept")]))
        .unwrap_err()
        .contains("opening-2.1"));
    let report = check(&verdicts(&[
        ("opening-1.1", "accept"),
        ("opening-2.1", "reject"),
        ("invented-9.9", "accept"),
    ]))
    .unwrap()
    .unwrap();
    assert!(report.contains("### 1. Repeats the claim"));
    assert!(!report.contains("Ends flat"));
}

#[tokio::test]
async fn a_check_with_no_proposals_reports_a_clean_document() {
    let checker = call(
        VERIFIED_V2,
        "declaude_check",
        None,
        vec![output("declaude_edit_opening", &edits(vec![]))],
    )
    .await;
    let report = checker
        .contract
        .check(&serde_json::to_string(&verdicts(&[])).unwrap())
        .unwrap()
        .unwrap();
    assert!(report.contains("No edits met"));
}

/// Providers write an answer in the schema's order, and the new text should
/// come from the point.
#[test]
fn an_editor_writes_the_point_before_the_replacement() {
    let schema = crate::pipeline::structured::provider_schema(&schemas::edits()).unwrap();
    let text = schema.to_string();
    let at = |name: &str| text.find(&format!("\"{name}\":{{")).unwrap();
    assert!(at("original") < at("point") && at("point") < at("replacement"));
}
