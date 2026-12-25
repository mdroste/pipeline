//! Deleting an ended discovery with what only it owned in the project.
use super::*;
use crate::orchestration::coordinator::deletion::Kind;

#[tokio::test]
async fn a_deleted_discovery_takes_its_hidden_conversations_and_folders_with_it() {
    let _turn = crate::orchestration::tests::exclusive_turn_state().await;
    let temp = tempfile::tempdir().unwrap();
    let c = coordinator(&temp);
    let (w, mut p, mut child, _) = author_turn(&c, "codex-app-server-v1");
    let id = p.run.id.clone();
    let (paper, _) = workspace::role(
        &w,
        &p.run.source_scope,
        &id,
        "writer",
        true,
        p.run.deadline_at,
    )
    .unwrap();
    let role = child.scope.session_id.clone().unwrap();
    let writer = paper.session_id.clone().unwrap();
    let folder = std::path::PathBuf::from(paper.runtime_root.unwrap());
    std::fs::write(folder.join("paper.md"), "A paper").unwrap();
    let delete = || c.delete_automation(Kind::Discovery, id.clone());
    assert!(delete().await.unwrap_err().contains("Stop this"));

    // It ends while its last step is still recorded as running.
    p.run.state = "cancelled".into();
    p.run.due_at = None;
    storage::save(&c.store, &mut p, "stop", None).unwrap();
    assert!(delete().await.unwrap_err().contains("still stopping"));
    assert!(w.has_session(&writer).unwrap() && folder.is_dir());

    let journal = c
        .store
        .root
        .join("actions")
        .join(&child.progress.receipts["action"].operation);
    std::fs::create_dir_all(&journal).unwrap();
    child.progress.receipts.get_mut("action").unwrap().state = "failed".into();
    child.state = "cancelled".into();
    c.store.save(&mut child, "stop", "Stopped").unwrap();
    delete().await.unwrap();

    assert_eq!(
        storage::get(&c.store, &id).unwrap_err(),
        store::DELETED,
        "a page still showing it can tell"
    );
    let db = c.store.connection().unwrap();
    for table in [
        "discovery_runs",
        "discovery_records",
        "discovery_events",
        "discovery_children",
        "discovery_selections",
        "runs",
        "events",
    ] {
        let left: i64 = db
            .query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |r| r.get(0))
            .unwrap();
        assert_eq!(left, 0, "{table}");
    }
    assert!(!journal.exists());
    assert!(!folder.exists());
    for session in [&role, &writer] {
        assert!(!w.has_session(session).unwrap());
        assert!(!workspace::is_role(&w, session).unwrap());
    }
    // The project and the conversation it was started from are the researcher's.
    assert!(w.has_session(&p.run.source_session_id).unwrap());
    assert!(w.workspace(&p.run.workspace_id).is_ok());
}
