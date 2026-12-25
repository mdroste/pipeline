//! Imported response_ record ids carry the workspace, and the unscoped ids written by builds up to 1.0.2
//! are still found in their own workspace.
use super::super::super::{put, records};
use super::*;
fn second_workspace(f: &Fixture) -> String {
    let root = f._temp.path().join("other");
    fs::create_dir(&root).unwrap();
    f.store
        .create_workspace(crate::workbench::store::CreateWorkspaceRequest {
            name: "Other".into(),
            root: Some(root.to_string_lossy().into_owned()),
            operation_id: "create-other".into(),
        })
        .unwrap()
        .record
        .id
}
fn package() -> FindingPackage {
    FindingPackage {
        version: 1,
        run_id: "run-1".into(),
        source_step_id: "final".into(),
        findings: vec![crate::models::Finding {
            id: "issue-1".into(),
            title: "Appendix".into(),
            body: "Missing derivation".into(),
            ..Default::default()
        }],
    }
}
#[test]
fn same_item_imported_into_two_workspaces_yields_independent_records() {
    let f = fixture();
    let other = second_workspace(&f);
    let ra = import_findings(&f.store, &f.ws, package(), &["issue-1".into()]).unwrap();
    let rb = import_findings(&f.store, &other, package(), &["issue-1".into()]).unwrap();
    assert_ne!(ra[0]["id"], rb[0]["id"]);
    assert_eq!(records(&f.store, &f.ws, "response").unwrap().len(), 1);
    assert_eq!(records(&f.store, &other, "response").unwrap().len(), 1);
    import_findings(&f.store, &f.ws, package(), &["issue-1".into()]).unwrap();
    assert_eq!(records(&f.store, &f.ws, "response").unwrap().len(), 1);
}
#[test]
fn legacy_unscoped_ids_are_reused_instead_of_duplicated() {
    let f = fixture();
    let legacy_response = format!("response_{}", hash(b"workflow\0run-1\0final\0issue-1"));
    put(
        &f.store,
        &f.ws,
        &legacy_response,
        "response",
        0,
        &ResponseRecord {
            source: json!({"kind":"workflow"}),
            decision: ResponseDecision {
                disposition: "deferred".into(),
                ..Default::default()
            },
            flags: vec![],
        },
    )
    .unwrap();
    let resp = import_findings(&f.store, &f.ws, package(), &["issue-1".into()]).unwrap();
    assert_eq!(resp[0]["id"], legacy_response);
    assert_eq!(resp[0]["revision"], 2);
    assert_eq!(resp[0]["body"]["decision"]["disposition"], "deferred");
    assert_eq!(resp[0]["body"]["source"]["findingId"], "issue-1");
    assert_eq!(records(&f.store, &f.ws, "response").unwrap().len(), 1);
}
