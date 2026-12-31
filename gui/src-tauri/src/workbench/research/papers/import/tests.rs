use super::*;
use crate::workbench::store::CreateWorkspaceRequest;

#[test]
fn the_same_import_sent_twice_adds_one_document() {
    let temp = tempfile::tempdir().unwrap();
    let store = Store::open_at(&temp.path().join("store")).unwrap();
    let workspace_id = store
        .create_legacy_workspace(CreateWorkspaceRequest {
            name: "Paper".into(),
            root: None,
            operation_id: "workspace".into(),
        })
        .unwrap()
        .record
        .id;
    let path = temp.path().join("draft.txt");
    std::fs::write(&path, "The argument").unwrap();
    let import = || {
        import_paper(
            &store,
            ImportPaperRequest {
                workspace_id: workspace_id.clone(),
                paper_id: None,
                title: "Draft".into(),
                role: "manuscript".into(),
                document_type: None,
                path: path.to_string_lossy().into_owned(),
                operation_id: "import".into(),
            },
        )
    };
    let first = import().unwrap();
    let again = import().unwrap();
    assert_eq!(again.paper.id, first.paper.id);
    assert_eq!(again.revision.unwrap().id, first.revision.unwrap().id);
    std::fs::write(&path, "Another argument").unwrap();
    let error = import().err().unwrap();
    assert!(error.message.contains("changed after it was imported"));
    let papers: i64 = store
        .connection()
        .unwrap()
        .query_row("SELECT count(*) FROM papers", [], |row| row.get(0))
        .unwrap();
    assert_eq!(papers, 1);
}
