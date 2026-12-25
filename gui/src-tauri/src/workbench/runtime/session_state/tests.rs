use super::*;
use crate::workbench::store::CreateSessionRequest;
use crate::workbench::store::WorkbenchError;

fn draft_fixture(draft: &str) -> (tempfile::TempDir, Store, String) {
    let temp = tempfile::tempdir().unwrap();
    let store = Store::open_at(&temp.path().join("store")).unwrap();
    let session = store
        .create_session(CreateSessionRequest {
            workspace_id: None,
            title: "Draft".into(),
            operation_id: "draft-session".into(),
        })
        .unwrap()
        .record
        .id;
    set_draft(&store, &session, draft, "draft-first");
    (temp, store, session)
}

fn set_draft(store: &Store, session: &str, draft: &str, operation: &str) {
    let revision = store.session_snapshot(session).unwrap().session.revision;
    store
        .update_session(UpdateSessionRequest {
            draft: Some(draft.into()),
            ..UpdateSessionRequest::at(session.to_string(), revision, operation)
        })
        .unwrap();
}

#[test]
fn a_sent_message_is_cleared_but_a_newer_draft_survives_the_acknowledgement() {
    let (_temp, store, session) = draft_fixture("Sent message");
    assert!(clear_sent_draft(&store, &session, "Sent message\n", "one").unwrap());
    assert_eq!(store.session_snapshot(&session).unwrap().session.draft, "");

    let (_temp, store, session) = draft_fixture("Sent message");
    set_draft(&store, &session, "Typed while sending", "draft-newer");
    assert!(!clear_sent_draft(&store, &session, "Sent message", "two").unwrap());
    assert_eq!(
        store.session_snapshot(&session).unwrap().session.draft,
        "Typed while sending"
    );
}

#[test]
fn a_revision_conflict_on_the_acknowledgement_gets_one_more_attempt() {
    let (_temp, store, session) = draft_fixture("Sent message");
    let mut attempts = 0;
    let cleared = clear_sent_draft_with(&store, &session, "Sent message", "one", |request| {
        attempts += 1;
        if attempts == 1 {
            let title_write = store.session_snapshot(&session).unwrap().session.revision;
            store
                .update_session(UpdateSessionRequest {
                    title: Some("A new title".into()),
                    ..UpdateSessionRequest::at(session.clone(), title_write, "title-write")
                })
                .unwrap();
        }
        store.update_session(request).map(|_| ())
    })
    .unwrap();
    assert!(cleared);
    assert_eq!(attempts, 2);
    assert_eq!(store.session_snapshot(&session).unwrap().session.draft, "");

    let (_temp, store, session) = draft_fixture("Sent message");
    let mut attempts = 0;
    let repeated = clear_sent_draft_with(&store, &session, "Sent message", "two", |_| {
        attempts += 1;
        Err(WorkbenchError::conflict("Another write came first"))
    });
    assert_eq!(repeated.unwrap_err().code, "storage_conflict");
    assert_eq!(attempts, 2);
}
