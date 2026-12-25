//! What a paper import leaves selected, stored, and reported.
use super::*;
use std::fs;
use std::path::Path;

fn import(
    fixture: &Fixture,
    paper_id: Option<String>,
    title: &str,
    path: &Path,
    operation: &str,
) -> PaperWithRevision {
    import_paper(
        &fixture.store,
        ImportPaperRequest {
            workspace_id: fixture.workspace_id.clone(),
            paper_id,
            title: title.into(),
            role: "manuscript".into(),
            document_type: None,
            path: path.to_string_lossy().into_owned(),
            operation_id: operation.into(),
        },
    )
    .unwrap()
}

#[test]
fn importing_an_earlier_revision_again_selects_it_and_stales_later_evidence() {
    let fixture = fixture();
    let path = fixture.root.join("draft.tex");
    fs::write(&path, "Draft A: output rises.\n").unwrap();
    let a = import(&fixture, None, "Draft", &path, "draft-a");
    let paper = a.paper.id.clone();
    let revision_a = a.revision.unwrap().id;
    fs::write(&path, "Draft B: output falls.\n").unwrap();
    let b = import(&fixture, Some(paper.clone()), "Draft", &path, "draft-b");
    let revision_b = b.revision.unwrap().id;
    let claim = propose_claim(
        &fixture.store,
        ProposeClaimRequest {
            workspace_id: fixture.workspace_id.clone(),
            paper_id: Some(paper.clone()),
            claim: "Output falls.".into(),
            kind: "mechanism".into(),
            origin: "user".into(),
            operation_id: "draft-claim".into(),
        },
        false,
    )
    .unwrap();
    propose_evidence(
        &fixture.store,
        ProposeEvidenceRequest {
            workspace_id: fixture.workspace_id.clone(),
            claim_version_id: claim.version_id,
            target_type: "paper_revision".into(),
            target_id: revision_b.clone(),
            locator: None,
            relation: "supports".into(),
            assessor: "model:test".into(),
            operation_id: "draft-evidence".into(),
        },
        true,
    )
    .unwrap();
    let ledger = research_ledger(&fixture.store, &fixture.workspace_id).unwrap();
    assert_eq!(ledger.evidence[0].freshness, "current");

    fs::write(&path, "Draft A: output rises.\n").unwrap();
    let again = import(
        &fixture,
        Some(paper.clone()),
        "Draft, corrected",
        &path,
        "draft-a2",
    );
    assert_eq!(again.revision.unwrap().id, revision_a);
    assert_eq!(
        again.paper.current_revision_id.as_deref(),
        Some(revision_a.as_str())
    );
    assert_eq!(again.paper.title, "Draft, corrected");
    let papers = list_papers(&fixture.store, &fixture.workspace_id).unwrap();
    assert_eq!(
        papers[0].revision.as_ref().unwrap().id,
        revision_a,
        "later turns read the selected revision"
    );
    let ledger = research_ledger(&fixture.store, &fixture.workspace_id).unwrap();
    assert_eq!(ledger.evidence[0].freshness, "stale");
    assert_eq!(
        ledger.evidence[0].stale_reason.as_deref(),
        Some("Another paper revision was selected")
    );

    // A retried request changes nothing, even after another revision was chosen.
    fs::write(&path, "Draft B: output falls.\n").unwrap();
    let chosen = import(&fixture, Some(paper.clone()), "Draft B", &path, "draft-b2");
    fs::write(&path, "Draft A: output rises.\n").unwrap();
    let retried = import(&fixture, Some(paper), "Draft, corrected", &path, "draft-a2");
    assert_eq!(
        retried.paper.current_revision_id,
        chosen.paper.current_revision_id
    );
    assert_eq!(retried.paper.title, "Draft B");
}

#[test]
fn new_evidence_on_a_superseded_revision_starts_stale() {
    let fixture = fixture();
    let path = fixture.root.join("draft.tex");
    fs::write(&path, "Draft A: output rises.\n").unwrap();
    let a = import(&fixture, None, "Draft", &path, "draft-a");
    let paper = a.paper.id.clone();
    let revision_a = a.revision.unwrap().id;
    fs::write(&path, "Draft B: output falls.\n").unwrap();
    let b = import(&fixture, Some(paper.clone()), "Draft", &path, "draft-b");
    let revision_b = b.revision.unwrap().id;
    let claim = propose_claim(
        &fixture.store,
        ProposeClaimRequest {
            workspace_id: fixture.workspace_id.clone(),
            paper_id: Some(paper),
            claim: "Output rises.".into(),
            kind: "mechanism".into(),
            origin: "user".into(),
            operation_id: "old-claim".into(),
        },
        false,
    )
    .unwrap();
    let propose = |target: &str, operation: &str| {
        propose_evidence(
            &fixture.store,
            ProposeEvidenceRequest {
                workspace_id: fixture.workspace_id.clone(),
                claim_version_id: claim.version_id.clone(),
                target_type: "paper_revision".into(),
                target_id: target.into(),
                locator: None,
                relation: "supports".into(),
                assessor: "model:test".into(),
                operation_id: operation.into(),
            },
            true,
        )
        .unwrap()
    };
    let old = propose(&revision_a, "old-evidence");
    assert_eq!(old.freshness, "stale");
    assert_eq!(
        old.stale_reason.as_deref(),
        Some("Another paper revision was selected")
    );
    let selected = propose(&revision_b, "new-evidence");
    assert_eq!(selected.freshness, "current");
    assert_eq!(selected.stale_reason, None);
}

#[test]
fn folder_import_reads_latin1_and_reports_what_it_leaves_out() {
    let fixture = fixture();
    let tree = fixture.root.join("old-paper");
    fs::create_dir(&tree).unwrap();
    fs::write(tree.join("a-main.tex"), "\\input{b-section}\n").unwrap();
    fs::write(
        tree.join("b-section.tex"),
        b"Caf\xe9 prices rose by 2.5%.\n",
    )
    .unwrap();
    fs::write(tree.join("c-binary.txt"), b"\xff\xfe\x00t\x00").unwrap();
    let paper = import(&fixture, None, "Old", &tree, "old-tree");
    let revision = paper.revision.unwrap();
    assert_eq!(revision.extraction["status"], "partial");
    let notes = revision.extraction["qualityNotes"].as_array().unwrap();
    assert_eq!(
        notes[1],
        "Read as Latin-1 because they are not UTF-8: b-section.tex."
    );
    assert_eq!(notes[2], "Left out of this text: c-binary.txt (not text).");
    let hit = paper_search(
        &fixture.store,
        &fixture.workspace_id,
        &revision.id,
        "Café prices",
        5,
    )
    .unwrap();
    assert_eq!(hit.len(), 1);
    assert!(hit[0].excerpt.contains("Café prices rose by 2.5%."));

    let clean = fixture.root.join("clean");
    fs::create_dir(&clean).unwrap();
    fs::write(clean.join("main.tex"), "Plain text.\n").unwrap();
    let revision = import(&fixture, None, "Clean", &clean, "clean-tree")
        .revision
        .unwrap();
    assert_eq!(revision.extraction["status"], "complete");
    assert_eq!(
        revision.extraction["qualityNotes"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
}

#[test]
fn folder_import_past_the_text_limit_names_the_files_it_stopped_at() {
    let fixture = fixture();
    let tree = fixture.root.join("large-paper");
    fs::create_dir(&tree).unwrap();
    fs::write(tree.join("a.tex"), "x".repeat(MAX_TEXT_BYTES - 1000)).unwrap();
    fs::write(tree.join("b.tex"), "y".repeat(2000)).unwrap();
    fs::write(tree.join("c.tex"), "Short closing section.").unwrap();
    let revision = import(&fixture, None, "Large", &tree, "large-tree")
        .revision
        .unwrap();
    assert_eq!(revision.extraction["status"], "partial");
    assert_eq!(
        revision.extraction["qualityNotes"][1],
        "Left out of this text: b.tex (over the 16 MiB text limit)."
    );
    let hit = paper_search(
        &fixture.store,
        &fixture.workspace_id,
        &revision.id,
        "closing section",
        5,
    )
    .unwrap();
    assert_eq!(hit.len(), 1, "a smaller later file still fits");
}

#[test]
fn a_truncated_text_blob_is_repaired_by_the_next_import() {
    let fixture = fixture();
    let path = fixture.root.join("paper.tex");
    let full = "Output rises with productivity in every sector.\n";
    fs::write(&path, full).unwrap();
    let blob = fixture
        .store
        .root_path()
        .join("blobs")
        .join(format!("{}.txt", crate::sha256::hex(full.as_bytes())));
    fs::write(&blob, &full.as_bytes()[..11]).unwrap();
    let revision = import(&fixture, None, "Paper", &path, "repair")
        .revision
        .unwrap();
    assert_eq!(fs::read_to_string(&blob).unwrap(), full);
    let hit = paper_search(
        &fixture.store,
        &fixture.workspace_id,
        &revision.id,
        "every sector",
        5,
    )
    .unwrap();
    assert_eq!(hit.len(), 1);
}

#[test]
fn a_failed_capture_leaves_no_staged_copy_behind() {
    let fixture = fixture();
    let blobs = fixture.store.root_path().join("blobs");
    let staged = || {
        fs::read_dir(&blobs)
            .map(|entries| {
                entries
                    .flatten()
                    .map(|entry| entry.file_name().to_string_lossy().into_owned())
                    .filter(|name| name.ends_with(".pending"))
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default()
    };
    let tree = fixture.root.join("tree");
    fs::create_dir(&tree).unwrap();
    fs::write(tree.join("main.tex"), "\\input{section}\n").unwrap();
    fs::write(tree.join("section.tex"), "Text.\n").unwrap();
    let request = |path: &Path, operation: &str| ImportPaperRequest {
        workspace_id: fixture.workspace_id.clone(),
        paper_id: None,
        title: "Tree".into(),
        role: "manuscript".into(),
        document_type: None,
        path: path.to_string_lossy().into_owned(),
        operation_id: operation.into(),
    };
    for (path, operation) in [(tree.clone(), "tree"), (tree.join("main.tex"), "file")] {
        super::super::papers::FAIL_NEXT_COPY.with(|fail| fail.set(true));
        assert!(import_paper(&fixture.store, request(&path, operation)).is_err());
        assert_eq!(staged(), Vec::<String>::new(), "{operation}");
    }
    // The next attempt is unaffected.
    import_paper(&fixture.store, request(&tree, "tree-again")).unwrap();
    assert_eq!(staged(), Vec::<String>::new());
}

#[test]
fn saved_office_version_checks_the_head_and_keeps_exact_packages() {
    let f = fixture();
    let original = include_bytes!("../../../../tests/fixtures/slides/render.pptx");
    let path = f.root.join("talk.pptx");
    fs::write(&path, original).unwrap();
    let request = |paper_id, operation: &str| ImportPaperRequest {
        workspace_id: f.workspace_id.clone(),
        title: "Talk".into(),
        role: "other".into(),
        document_type: Some("slides".into()),
        paper_id,
        path: path.to_string_lossy().into_owned(),
        operation_id: operation.into(),
    };
    let talk = import_paper(&f.store, request(None, "first")).unwrap();
    let first = talk.revision.unwrap();
    let capture = |expected, op| {
        import_paper_checked(
            &f.store,
            request(Some(talk.paper.id.clone()), op),
            Some(expected),
        )
    };
    assert_eq!(
        capture(&first.id, "same").unwrap().revision.unwrap().id,
        first.id
    );
    // Change only the ZIP end-of-central-directory comment. This is a native
    // package revision even though all extracted slide text is identical.
    let mut updated = original.to_vec();
    let end = updated
        .windows(4)
        .rposition(|v| v == b"PK\x05\x06")
        .unwrap();
    updated.truncate(end + 22);
    updated[end + 20..end + 22].copy_from_slice(&4_u16.to_le_bytes());
    updated.extend_from_slice(b"edit");
    fs::write(&path, &updated).unwrap();
    let second = capture(&first.id, "second").unwrap().revision.unwrap();
    assert_ne!(second.id, first.id);
    assert!(capture(&first.id, "stale").is_err());
    let blobs = f.store.root_path().join("blobs");
    assert_eq!(
        fs::read(blobs.join(format!("{}.pptx", first.content_hash))).unwrap(),
        original
    );
    assert_eq!(
        fs::read(blobs.join(format!("{}.pptx", second.content_hash))).unwrap(),
        updated
    );
}

#[test]
fn word_recapture_keeps_fields_equations_notes_and_review_markup() {
    use std::io::{Cursor, Write};
    let f = fixture();
    let path = f.root.join("article.docx");
    let package = |body: &str| {
        let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
        let paragraph = format!(
            r#"<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main" xmlns:m="http://schemas.openxmlformats.org/officeDocument/2006/math"><w:body><w:p><w:r><w:t>{body}</w:t></w:r><w:fldSimple w:instr="CITATION Author2020"><w:r><w:t>(Author, 2020)</w:t></w:r></w:fldSimple><w:ins w:id="2" w:author="Editor"><w:r><w:t>addition</w:t></w:r></w:ins><m:oMath><m:r><m:t>x</m:t></m:r></m:oMath><w:r><w:footnoteReference w:id="1"/></w:r></w:p></w:body></w:document>"#
        );
        for (name, xml) in [
            ("word/document.xml", paragraph.as_str()),
            (
                "word/footnotes.xml",
                r#"<w:footnotes xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:footnote w:id="1"><w:p><w:r><w:t>Evidence</w:t></w:r></w:p></w:footnote></w:footnotes>"#,
            ),
        ] {
            zip.start_file(name, zip::write::SimpleFileOptions::default())
                .unwrap();
            zip.write_all(xml.as_bytes()).unwrap();
        }
        zip.finish().unwrap().into_inner()
    };
    let original = package("Earlier text");
    fs::write(&path, &original).unwrap();
    let request = |paper_id, operation: &str| ImportPaperRequest {
        workspace_id: f.workspace_id.clone(),
        title: "Article".into(),
        role: "manuscript".into(),
        document_type: Some("paper".into()),
        paper_id,
        path: path.to_string_lossy().into_owned(),
        operation_id: operation.into(),
    };
    let first = import_paper(&f.store, request(None, "word-first")).unwrap();
    let head = first.revision.unwrap();
    let edited = package("Revised text");
    fs::write(&path, &edited).unwrap();
    let next = import_paper_checked(
        &f.store,
        request(Some(first.paper.id), "word-next"),
        Some(&head.id),
    )
    .unwrap()
    .revision
    .unwrap();
    for (revision, bytes) in [(head, original), (next, edited)] {
        let captured = fs::read(
            f.store
                .root_path()
                .join("blobs")
                .join(format!("{}.docx", revision.content_hash)),
        )
        .unwrap();
        assert_eq!(captured, bytes);
    }
}
