//! Previews that read a document's words: a missing or unreadable text is an
//! error that says why, and line endings and the comment limit don't change
//! what a report split shows.
use super::*;

fn bytes_paper(f: &Fixture, name: &str, bytes: &[u8]) -> research::PaperWithRevision {
    fs::write(f.root.join(name), bytes).unwrap();
    research::import_paper(
        &f.store,
        research::ImportPaperRequest {
            workspace_id: f.ws.clone(),
            paper_id: None,
            title: name.into(),
            role: "other".into(),
            document_type: None,
            path: f.root.join(name).to_string_lossy().into_owned(),
            operation_id: id("paper").unwrap(),
        },
    )
    .unwrap()
}
fn revision_of(p: research::PaperWithRevision) -> String {
    p.revision.unwrap().id
}

#[test]
fn a_latin1_bibliography_is_read_and_says_how() {
    let f = fixture();
    let p = bytes_paper(
        &f,
        "refs.bib",
        b"@article{gr\xfcn, title={Gr\xfcnfeld investment}}\n",
    );
    let revision = p.revision.unwrap();
    assert_eq!(revision.extraction["method"], "latin1");
    let entries = parse_bibtex(&exact_text(&f.store, &f.ws, &revision.id).unwrap()).unwrap();
    assert_eq!(entries[0].key, "grün");
    assert_eq!(entries[0].fields["title"], "Grünfeld investment");
}

#[test]
fn a_file_that_is_not_text_says_so_where_the_preview_was_silent() {
    let f = fixture();
    let revision = revision_of(bytes_paper(&f, "binary.bib", b"\x00\xff\x00\xfe"));
    let error = preview_report(&f.store, &f.ws, &revision).unwrap_err();
    assert!(
        error.message.contains("not text in a known encoding"),
        "{}",
        error.message
    );
}

#[test]
fn a_document_with_only_blank_text_is_refused_by_name() {
    let f = fixture();
    // What pdftotext writes for a scanned PDF with no text layer.
    let revision = revision_of(bytes_paper(&f, "scan.txt", b"\x0c\x0c\n\x0c"));
    let error = preview_report(&f.store, &f.ws, &revision).unwrap_err();
    assert!(error.message.contains("no readable text"), "{error:?}");
}

#[test]
fn a_windows_report_splits_into_comments_with_exact_locators() {
    let f = fixture();
    let revision = revision_of(paper(
        &f,
        "report.txt",
        "First comment.\r\nStill first.\r\n\r\nSecond comment.\r\n\r\nThird.\r\n",
    ));
    let preview = preview_report(&f.store, &f.ws, &revision).unwrap();
    let texts = preview
        .comments
        .iter()
        .map(|c| c.text.trim_end().to_string())
        .collect::<Vec<_>>();
    assert_eq!(
        texts,
        [
            "First comment.\r\nStill first.",
            "Second comment.",
            "Third."
        ]
    );
    assert_eq!(preview.paragraphs, 3);
    let imported = import_report(&f.store, &f.ws, &revision, preview.comments).unwrap();
    assert_eq!(imported.as_array().unwrap().len(), 3);
}

#[test]
fn unix_reports_keep_the_locators_they_were_imported_with() {
    let f = fixture();
    let revision = revision_of(paper(&f, "report.md", "One.\n\n\nTwo.\n\nThree."));
    let preview = preview_report(&f.store, &f.ws, &revision).unwrap();
    let spans = preview
        .comments
        .iter()
        .map(|c| (c.start, c.end))
        .collect::<Vec<_>>();
    assert_eq!(spans, [(0, 4), (6, 11), (13, 19)]);
}

#[test]
fn a_report_past_the_comment_limit_says_how_many_it_holds() {
    let f = fixture();
    let text = (1..=503)
        .map(|n| format!("Comment {n}."))
        .collect::<Vec<_>>()
        .join("\n\n");
    let revision = revision_of(paper(&f, "report.md", &text));
    let preview = preview_report(&f.store, &f.ws, &revision).unwrap();
    assert_eq!(preview.comments.len(), 500);
    assert_eq!(preview.paragraphs, 503);
    assert_eq!(preview.comments[499].text, "Comment 500.");
}
