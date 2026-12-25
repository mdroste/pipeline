//! Deleting an ended investigation.
use super::*;
use crate::orchestration::coordinator::deletion::Kind;

#[tokio::test]
async fn a_deleted_investigation_archives_the_conversations_its_project_lists() {
    let w = crate::orchestration::tests::disposable_workspace();
    let source =
        crate::workbench::discovery::legacy_source(&w, &store::id(), "Study", false).unwrap();
    let binding = crate::workbench::tasks::binding(&w, &source).unwrap();
    let (scopes, _, _) = workspace::roles(
        &w,
        &binding,
        &store::id(),
        "Investigation",
        &Policy::default(),
    )
    .unwrap();
    let (_temp, s, mut m) = fixture();
    let mut scopes = scopes.into_iter();
    m.scope = scopes.next().unwrap();
    m.planner_scope = scopes.next().unwrap();
    // The researcher already deleted this one.
    m.challenger_scope.session_id = Some("session_00000000000000000000000000000000".into());
    let child = completed(&s, &mut m, serde_json::json!({"text":"Agenda"}));
    m.active_child = None;
    let c = coordinator(s);
    let id = m.id.clone();
    let delete = || c.delete_automation(Kind::Research, id.clone());
    assert!(delete().await.unwrap_err().contains("Stop this"));

    m.state = "completed".into();
    storage::save(&c.store, &mut m, "completed", "Done").unwrap();
    delete().await.unwrap();

    assert_eq!(storage::get(&c.store, &id).unwrap_err(), store::DELETED);
    assert!(c.store.get(&child.id).is_err());
    let left: i64 = c
        .store
        .connection()
        .unwrap()
        .query_row(
            "SELECT (SELECT COUNT(*) FROM mission_events)+(SELECT COUNT(*) FROM mission_children)+(SELECT COUNT(*) FROM events)",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(left, 0);
    let archived = |id: &str| w.session_snapshot(id).unwrap().session.archived_at;
    for scope in [&m.scope, &m.planner_scope] {
        assert!(archived(scope.session_id.as_deref().unwrap()).is_some());
    }
    assert!(archived(&source).is_none());
}
