//! Round-trip tests for the shareable report formats.

use super::*;
use std::io::{Read, Write};

mod docx;
mod html;
mod pdf;

fn evidence(quote: &str, page: Option<u32>, status: &str) -> ExportEvidence {
    ExportEvidence {
        verification: Verification::from_status(status),
        page,
        locator: page.map(|page| format!("Page {page}")).unwrap_or_default(),
        quote: quote.to_string(),
        suggestion: None,
    }
}

/// A Review whose accepted edits change two places, one of them deleted, and
/// skip a third.
fn edited() -> ReportExport {
    use crate::models::{DocumentEdit, EditChange, EditChoice, EditSet};
    let edit = |id: &str, original: &str, replacement: &str| DocumentEdit {
        id: id.into(),
        title: "Pads the result".into(),
        kind: "Wordiness".into(),
        page: Some(1),
        original: original.into(),
        replacement: replacement.into(),
        reason: "Shorter.".into(),
        ..Default::default()
    };
    let mut first = edit(
        "a",
        "The estimate $ \\hat{\\beta} $ is notably very large.",
        "The estimate is large.",
    );
    first.more = vec![EditChange {
        page: Some(1),
        original: "It is important to note this.".into(),
        ..Default::default()
    }];
    let set = EditSet {
        edits: vec![
            edit("skipped", "This one stays as it is.", ""),
            first,
            edit("lost", "This passage is in no document at all.", "Gone."),
        ],
        ..Default::default()
    };
    ReportExport::default().with_edits(
        &set,
        &["a", "lost"].map(|edit| EditChoice {
            edit: edit.into(),
            ..Default::default()
        }),
    )
}

#[test]
fn a_paragraph_in_the_authors_wording_goes_out_without_its_reading_or_its_latex() {
    use crate::models::{DocumentEdit, EditChoice, EditSet};
    let set = EditSet {
        edits: vec![DocumentEdit {
            id: "P4".into(),
            title: "Reads as AI".into(),
            original: "Attendance rises in smaller classes.".into(),
            reason: "Every sentence restates the one before it.".into(),
            whole: true,
            ..Default::default()
        }],
        ..Default::default()
    };
    let written = |text: &str, source: Option<&str>| {
        let made = ReportExport::default().with_edits(
            &set,
            &[EditChoice {
                edit: "P4".into(),
                text: Some(text.into()),
                source: source.map(str::to_string),
                ..Default::default()
            }],
        );
        let finding = made.findings[0].clone();
        assert!(finding.body.is_empty());
        let note = finding.note_paragraphs(None);
        assert!(
            note.len() == 2 && note[1].starts_with("Suggested: "),
            "{note:?}"
        );
        finding.evidence[0].suggestion.clone().unwrap()
    };
    // Typed for a PDF, it is the text itself.
    assert_eq!(written("Pay is 5% of \\ref.", None), "Pay is 5% of \\ref.");
    for (latex, printed) in [
        (
            "Pay rose by \\$5 and hours by 2\\% \\citep[p.~3]{lee}, as Table~\\ref{tab:pay} shows.",
            "Pay rose by $5 and hours by 2% [lee], as Table [tab:pay] shows.",
        ),
        (
            "We \\emph{do} keep $\\hat{\\beta}_{1}$ here.\\footnote{We use \\textbf{all} of $x_{1}$.} So we stop.",
            "We do keep $\\hat{\\beta}_{1}$ here. (We use all of $x_{1}$.) So we stop.",
        ),
        (
            "Attendance is high.\n% ask Anna: is this still true?\nIt rose by 5\\% \\citep{lee}.",
            "Attendance is high. It rose by 5% [lee].",
        ),
        ("The ``cap'' costs \\$5 or \\$6.", "The “cap” costs $5 or $6."),
    ] {
        assert_eq!(written(latex, Some("Attendance rises.")), printed);
    }
}

fn finding(
    number: usize,
    title: &str,
    severity: &str,
    evidence: Vec<ExportEvidence>,
) -> ExportFinding {
    ExportFinding {
        number,
        title: title.to_string(),
        category: if number.is_multiple_of(2) {
            "Exposition".to_string()
        } else {
            "Correctness".to_string()
        },
        severity: severity.to_string(),
        confidence: "medium".to_string(),
        problem: format!("Problem for finding {number}."),
        consequence: "The conclusion may not follow.".to_string(),
        recommended_action: "Report the corrected estimate.".to_string(),
        body: String::new(),
        evidence,
    }
}

fn export_with(findings: Vec<ExportFinding>) -> ReportExport {
    ReportExport {
        meta: ReportMetadata {
            title: "Review of Minimum Wages & Employment".to_string(),
            input_name: "draft.docx".to_string(),
            workflow: "Paper Review".to_string(),
            date: "2026-10-28".to_string(),
            status: "Done".to_string(),
        },
        findings,
        grouped: true,
        report_first: false,
        report_markdown: "# Referee Report\n\nFull text.".to_string(),
        quality: crate::models::ReportQuality {
            schema_version: 1,
            limitations: vec!["Equations were extracted as text.".to_string()],
            ..Default::default()
        },
    }
}

/// Every part must be well-formed XML with matching end tags.
fn assert_well_formed(xml: &str) {
    let mut reader = quick_xml::Reader::from_str(xml);
    reader.config_mut().check_end_names = true;
    loop {
        match reader.read_event() {
            Ok(quick_xml::events::Event::Eof) => break,
            Ok(_) => {}
            Err(error) => panic!("malformed XML: {error}\n{xml}"),
        }
    }
}

fn zip_parts(bytes: &[u8]) -> Vec<(String, Vec<u8>)> {
    let mut archive = zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();
    (0..archive.len())
        .map(|index| {
            let mut entry = archive.by_index(index).unwrap();
            let mut content = Vec::new();
            entry.read_to_end(&mut content).unwrap();
            (entry.name().unwrap().into_owned(), content)
        })
        .collect()
}

fn zip_raw(bytes: &[u8], name: &str) -> (Vec<u8>, u32, u64) {
    let mut archive = zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();
    let index = archive.index_for_name(name).unwrap();
    let mut entry = archive.by_index_raw(index).unwrap();
    let crc = entry.crc32();
    let size = entry.size();
    let mut raw = Vec::new();
    entry.read_to_end(&mut raw).unwrap();
    (raw, crc, size)
}

fn part(bytes: &[u8], name: &str) -> String {
    let (_, content) = zip_parts(bytes)
        .into_iter()
        .find(|(part, _)| part == name)
        .unwrap_or_else(|| panic!("missing part {name}"));
    String::from_utf8(content).unwrap()
}

fn docx_text(bytes: &[u8]) -> String {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("document.docx");
    std::fs::File::create(&path)
        .unwrap()
        .write_all(bytes)
        .unwrap();
    crate::document_bundle::extract_docx_text(&path).unwrap()
}

#[test]
fn report_model_numbers_findings_like_the_markdown_report() {
    use crate::models::{Finding, FindingEvidence, FindingSet, PipelineReport, RunProducts};
    let raw = |id: &str, category: &str| Finding {
        id: id.to_string(),
        title: format!("Title {id}"),
        category: category.to_string(),
        priority: "high".to_string(),
        body: format!("Body {id}"),
        evidence: vec![FindingEvidence {
            verification_status: "verified_with_normalization".to_string(),
            page: Some(4),
            line_start: Some(10),
            line_end: Some(12),
            artifact_path: "artifacts/by-step/x.json".to_string(),
            node_id: "n-17".to_string(),
            description: "Section 4.2".to_string(),
            quote: " exact words ".to_string(),
            ..Default::default()
        }],
        ..Default::default()
    };
    let report: PipelineReport = serde_json::from_value(serde_json::json!({
        "report_date": "2026-10-28"
    }))
    .unwrap();
    let report = PipelineReport {
        products: RunProducts {
            schema_version: 1,
            findings: Some(FindingSet {
                findings: vec![raw("a", "Second"), raw("b", "First"), raw("c", "Second")],
                ..Default::default()
            }),
            ..Default::default()
        },
        ..report
    };
    let export = ReportExport::from_report(
        &report,
        "# Report\n<!-- PIPELINE RUN DETAILS START -->\nsecret\n<!-- PIPELINE RUN DETAILS END -->\nBody",
        ReportMetadata::default(),
    );
    let order: Vec<(usize, &str)> = export
        .findings
        .iter()
        .map(|finding| (finding.number, finding.title.as_str()))
        .collect();
    assert_eq!(order, vec![(1, "Title a"), (2, "Title c"), (3, "Title b")]);
    let item = &export.findings[0].evidence[0];
    assert_eq!(item.verification, Verification::VerifiedWithNormalization);
    assert_eq!(item.locator, "Page 4 · lines 10–12 · Section 4.2");
    assert_eq!(item.quote, "exact words");
    assert!(!export.report_markdown.contains("secret"));
    assert_eq!(export.categories(), vec!["Second", "First"]);
}

#[test]
fn verification_labels_cover_every_host_status_and_default_to_not_checked() {
    for (status, slug) in [
        ("verified", "verified"),
        ("verified_with_normalization", "verified-normalized"),
        ("partially_verified", "partial"),
        ("not_found", "not-found"),
        ("not_checkable", "not-checkable"),
        ("unverified", "unchecked"),
        ("", "unchecked"),
        ("something else", "unchecked"),
    ] {
        assert_eq!(Verification::from_status(status).slug(), slug);
    }
    assert!(Verification::ALL
        .iter()
        .all(|state| !state.label().is_empty()));
}

/// A run whose main step writes its own report and another lists the findings.
fn separate_report(markdown: &str) -> ReportExport {
    let finding = |id: &str, category: &str, priority: &str| crate::models::Finding {
        id: id.into(),
        title: format!("Title {id}"),
        category: category.into(),
        priority: priority.into(),
        body: "Body.".into(),
        ..Default::default()
    };
    let report: crate::models::PipelineReport = serde_json::from_value(serde_json::json!({
        "orientation": null, "step_outputs": [], "report_date": "2026-12-21", "paper_hash": "h",
        "products": crate::models::RunProducts {
            schema_version: 1,
            primary_step_id: "answer".into(),
            findings: Some(crate::models::FindingSet {
                schema_version: 1,
                source_step_id: "ledger/claude".into(),
                by_importance: true,
                findings: vec![
                    finding("a", "Data", "high"),
                    finding("b", "Prose", "high"),
                    finding("c", "Data", "low"),
                ],
                ..Default::default()
            }),
            ..Default::default()
        }
    }))
    .unwrap();
    ReportExport::from_report(&report, markdown, ReportMetadata::default())
}

#[test]
fn a_report_of_its_own_comes_before_the_findings() {
    let export = separate_report("## Every comment\n\nAnswered.");
    let html = render_html_report(&export);
    let at = |text: &str| html.find(text).unwrap_or_else(|| panic!("{text}: {html}"));
    assert!(at("Every comment") < at(r#"id="findings-heading">Findings</h2>"#));
    assert!(!html.contains("Complete report text"));
    assert_eq!(html.matches("id=\"quality-heading\"").count(), 1);

    let word = docx_text(&render_docx_report(&export).unwrap());
    let at = |text: &str| word.find(text).unwrap_or_else(|| panic!("{text}: {word}"));
    assert!(at("Every comment") < at("Title a"));
    assert_eq!(word.matches("Every comment").count(), 1);
    assert_eq!(word.matches("Quality and limitations").count(), 1);
    assert!(!word.contains("Full report"));
}

#[test]
fn a_category_is_a_label_in_findings_listed_by_importance() {
    let export = separate_report("Answered.");
    assert!(!export.grouped);
    let word = docx_text(&render_docx_report(&export).unwrap());
    assert!(word.contains("Severity: High · Data"), "{word}");
    assert!(word.contains("Severity: High · Prose"), "{word}");
    // Two "Data" findings on either side of "Prose" would repeat a heading.
    assert!(!word.lines().any(|line| line.trim() == "Data"), "{word}");
}

#[test]
fn findings_a_report_already_lists_are_named_for_what_they_add() {
    let export = separate_report("## Coverage\n\n**#1. Title a** (high · Data)\n\nBody.");
    assert!(export.report_lists_findings());
    assert!(render_html_report(&export).contains("Findings with quote checks"));
    assert!(!separate_report("**#1 priority.** Fix it.").report_lists_findings());
}
