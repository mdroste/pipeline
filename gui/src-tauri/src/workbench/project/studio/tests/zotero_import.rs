//! A Zotero import writes the paper's bibliography through the project's own
//! edit path.
use super::super::super::records;
use super::*;

const ZOTERO: &str = "@article{card_minimum_1994,\n\ttitle = {Minimum Wages},\n}\n\n@book{angrist2009,\n\ttitle = {Mostly Harmless},\n}\n";

#[test]
fn an_import_is_an_edit_the_citation_index_reads_and_can_be_undone() {
    let f = fixture();
    let bib = f.root.join("paper.bib");
    let before = "@article{z, title={Z}}\n";
    fs::write(&bib, before).unwrap();
    let done = add_references(&f.store, &f.ws, None, "paper.bib", ZOTERO).unwrap();
    assert_eq!(done.added.len(), 2);
    let index = crate::workbench::project::citations::inspect(
        &f.store,
        &f.ws,
        crate::workbench::project::citations::CitationRequest {
            bibliographies: vec!["paper.bib".into()],
            source_path: None,
            source_text: None,
            checkpoint_id: None,
        },
    )
    .unwrap();
    assert!(serde_json::to_string(&index)
        .unwrap()
        .contains("card_minimum_1994"));
    let edit = records(&f.store, &f.ws, "application").unwrap().remove(0);
    crate::workbench::project::mutate(
        &f.store,
        crate::workbench::project::ProjectMutation {
            workspace_id: f.ws.clone(),
            operation_id: "undo".into(),
            action: crate::workbench::project::ProjectAction::Undo {
                application_id: edit.id,
            },
        },
    )
    .unwrap();
    assert_eq!(fs::read_to_string(&bib).unwrap(), before);

    let done = add_references(&f.store, &f.ws, None, "new.bib", ZOTERO).unwrap();
    assert_eq!(done.added.len(), 2);
    assert!(fs::read_to_string(f.root.join("new.bib"))
        .unwrap()
        .starts_with("@article{card_minimum_1994,"));
    assert!(add_references(&f.store, &f.ws, None, "paper.tex", ZOTERO).is_err());
}
