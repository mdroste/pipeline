use super::*;

#[test]
fn database_worker_pool_is_deliberately_bounded() {
    assert_eq!(DATABASE_WORKER_LIMIT, 4);
}

#[tokio::test]
async fn cancelled_store_wait_keeps_gate_until_worker_finishes() {
    let temp = tempfile::tempdir().unwrap();
    let store = Store::open_at(temp.path()).unwrap();
    let (started_tx, started_rx) = tokio::sync::oneshot::channel();
    let (release_tx, release_rx) = std::sync::mpsc::channel();
    let (finished_tx, finished_rx) = tokio::sync::oneshot::channel();
    let task = tokio::spawn(run_store_owned(store, move |_| {
        let _ = started_tx.send(());
        release_rx
            .recv_timeout(std::time::Duration::from_secs(10))
            .unwrap();
        let _ = finished_tx.send(());
        Ok(())
    }));
    started_rx.await.unwrap();
    task.abort();
    let _ = task.await;
    assert!(DATABASE_GATE.try_write().is_err());
    release_tx.send(()).unwrap();
    finished_rx.await.unwrap();
    // Other tests share the gate, so this one waits for theirs too.
    let _gate = tokio::time::timeout(std::time::Duration::from_secs(60), DATABASE_GATE.write())
        .await
        .unwrap();
}
