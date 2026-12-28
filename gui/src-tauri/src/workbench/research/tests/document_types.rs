use super::*;
use std::fs;

fn add(
    f: &Fixture,
    paper_id: Option<String>,
    kind: Option<&str>,
    text: &str,
    operation: &str,
) -> PaperWithRevision {
    let path = f.root.join("slides.tex");
    fs::write(&path, text).unwrap();
    import_paper(
        &f.store,
        ImportPaperRequest {
            workspace_id: f.workspace_id.clone(),
            paper_id,
            title: "Seminar".into(),
            role: "manuscript".into(),
            document_type: kind.map(str::to_owned),
            path: path.to_string_lossy().into_owned(),
            operation_id: operation.into(),
        },
    )
    .unwrap()
}
fn edit(f: &Fixture, p: &Paper) -> UpdateDocumentRequest {
    UpdateDocumentRequest {
        workspace_id: f.workspace_id.clone(),
        paper_id: p.id.clone(),
        expected_revision: p.revision,
        title: Some("Conference presentation".into()),
        document_type: Some("slides".into()),
        pinned: Some(true),
        archived: Some(false),
        current_revision_id: None,
        operation_id: "edit-document".into(),
    }
}
#[test]
fn document_types_survive_new_and_reimported_versions() {
    let f = fixture();
    let first = add(&f, None, Some("slides"), "Version one", "first");
    assert_eq!(first.paper.document_type, "slides");
    assert_eq!(first.paper.role, "other");
    let second = add(
        &f,
        Some(first.paper.id.clone()),
        None,
        "Version two",
        "second",
    );
    assert_eq!(second.paper.document_type, "slides");
    let other = add(
        &f,
        None,
        Some("paper"),
        "Same project, another document",
        "other",
    );
    let history = document_versions(&f.store, &f.workspace_id, &first.paper.id).unwrap();
    assert_eq!(history.len(), 2);
    assert!(history.iter().all(|r| r.paper_id == first.paper.id));
    let restored = add(
        &f,
        Some(first.paper.id.clone()),
        None,
        "Version one",
        "restore",
    );
    assert_eq!(restored.revision.unwrap().id, first.revision.unwrap().id);
    assert_eq!(restored.paper.document_type, "slides");
    assert_eq!(
        document_versions(&f.store, &f.workspace_id, &other.paper.id)
            .unwrap()
            .len(),
        1
    );
}
#[test]
fn metadata_edits_preserve_versions_and_reject_stale_or_cross_document_writes() {
    let f = fixture();
    let first = add(&f, None, Some("paper"), "Version one", "first");
    let second = add(
        &f,
        Some(first.paper.id.clone()),
        None,
        "Version two",
        "second",
    );
    assert!(second.paper.revision > first.paper.revision);
    assert!(update_document(&f.store, edit(&f, &first.paper)).is_err());
    let updated = update_document(&f.store, edit(&f, &second.paper)).unwrap();
    assert_eq!(updated.paper.id, first.paper.id);
    assert_eq!(updated.paper.document_type, "slides");
    assert_eq!(updated.paper.role, "other");
    assert!(updated.paper.pinned);
    assert_eq!(
        updated.paper.current_revision_id,
        second.paper.current_revision_id
    );
    assert!(update_document(&f.store, edit(&f, &second.paper)).is_err());
    let other = add(&f, None, Some("slides"), "Another deck", "other");
    let mut request = edit(&f, &updated.paper);
    request.current_revision_id = other.paper.current_revision_id;
    request.operation_id = "wrong-document".into();
    assert!(update_document(&f.store, request).is_err());
    let mut request = edit(&f, &updated.paper);
    request.current_revision_id = first.paper.current_revision_id.clone();
    request.archived = Some(true);
    request.operation_id = "archive-and-select".into();
    let archived = update_document(&f.store, request).unwrap();
    assert!(archived.paper.archived);
    assert_eq!(
        archived.paper.current_revision_id,
        first.paper.current_revision_id
    );
    assert_eq!(
        document_versions(&f.store, &f.workspace_id, &first.paper.id)
            .unwrap()
            .len(),
        2
    );
    assert!(document_versions(&f.store, "another_workspace", &first.paper.id).is_err());
}
#[test]
fn invalid_types_are_rejected_before_importing() {
    let f = fixture();
    let path = f.root.join("document.txt");
    fs::write(&path, "Draft").unwrap();
    let result = import_paper(
        &f.store,
        ImportPaperRequest {
            workspace_id: f.workspace_id.clone(),
            paper_id: None,
            title: "Draft".into(),
            role: "other".into(),
            document_type: Some("unknown".into()),
            path: path.to_string_lossy().into_owned(),
            operation_id: "bad-kind".into(),
        },
    );
    assert!(result.is_err());
    assert!(list_papers(&f.store, &f.workspace_id).unwrap().is_empty());
}

#[test]
fn powerpoint_revisions_reopen_and_use_the_selected_deck_for_review() {
    use crate::workbench::release::{prepare_review_handoff, PrepareReviewHandoffRequest};
    let f = fixture();
    let path = f.root.join("conference.pptx");
    let first = include_bytes!("../../../../tests/fixtures/slides/render.pptx");
    let mut second = first.to_vec();
    // A ZIP archive comment changes the captured revision, preserving all slide contents.
    assert!(second.ends_with(&[0, 0]));
    let end = second.len() - 2;
    second[end..].copy_from_slice(&1u16.to_le_bytes());
    second.push(b'B');
    let capture = |paper_id, bytes: &[u8], operation: &str| {
        fs::write(&path, bytes).unwrap();
        import_paper(
            &f.store,
            ImportPaperRequest {
                workspace_id: f.workspace_id.clone(),
                paper_id,
                title: "Conference slides".into(),
                role: "other".into(),
                document_type: Some("slides".into()),
                path: path.to_string_lossy().into_owned(),
                operation_id: operation.into(),
            },
        )
        .unwrap()
    };
    let deck = capture(None, first, "first-deck");
    let paper_id = deck.paper.id.clone();
    let latest = capture(Some(paper_id.clone()), &second, "revised-deck");
    let revision = latest.revision.unwrap();
    assert_eq!(revision.extraction["method"], "pptx-local");
    assert!(revision.text_reference.is_some());
    assert_eq!(
        document_versions(&f.store, &f.workspace_id, &paper_id)
            .unwrap()
            .len(),
        2
    );
    let mut select_first = edit(&f, &latest.paper);
    select_first.current_revision_id = Some(deck.revision.unwrap().id);
    update_document(&f.store, select_first).unwrap();
    let reopened = Store::open_at(&f._temporary.path().join("store")).unwrap();
    let handoff = prepare_review_handoff(
        &reopened,
        PrepareReviewHandoffRequest {
            workspace_id: f.workspace_id,
            session_id: Some(f.session_id),
            paper_id,
            metadata: serde_json::json!({}),
            operation_id: "review-deck".into(),
        },
    )
    .unwrap();
    assert_eq!(handoff.input_interpretation, "document");
    assert!(handoff.staged_path.ends_with(".pptx"));
    assert_eq!(fs::read(handoff.staged_path).unwrap(), first);
}
