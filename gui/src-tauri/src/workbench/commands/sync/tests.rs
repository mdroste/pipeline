use super::*;
use crate::workbench::runtime::admit_turn;
use crate::workbench::store::CreateSessionRequest;

#[tokio::test]
async fn quitting_sends_the_last_changes_even_after_a_response_was_cut_off() {
    let _turns = crate::test_support::exclusive_turn_state().await;
    let store = crate::test_support::disposable_workspace();
    let dropbox = tempfile::tempdir().unwrap();
    let sent = || {
        std::fs::read_dir(dropbox.path().join("Pipeline Sync/revisions"))
            .map(|files| files.count())
            .unwrap_or_default()
    };
    // Without sync, quitting does nothing.
    sync_before_exit().await;
    assert_eq!(sent(), 0);
    let mut request = crate::workbench::sync::ConfigureRequest {
        folder: Some(dropbox.path().to_string_lossy().into_owned()),
        device_name: "Office".into(),
        enabled: false,
        join_existing: false,
    };
    crate::workbench::sync::configure(&store, request).unwrap();
    store
        .create_session(CreateSessionRequest {
            workspace_id: None,
            title: "Written just before quitting".into(),
            operation_id: "quit-sync-session".into(),
        })
        .unwrap();
    sync_before_exit().await;
    assert_eq!(sent(), 0, "sync is paused");
    request = crate::workbench::sync::ConfigureRequest {
        folder: None,
        device_name: "Office".into(),
        enabled: true,
        join_existing: false,
    };
    crate::workbench::sync::configure(&store, request).unwrap();
    let cut_off = admit_turn("quit-sync-turn").unwrap();
    sync_before_exit().await;
    drop(cut_off);
    assert!(sent() > 0);
    // Other tests share this store.
    store
        .connection()
        .unwrap()
        .execute_batch("DELETE FROM sync_config; DELETE FROM sync_versions; DELETE FROM sync_applied; DELETE FROM sync_devices;")
        .unwrap();
}
