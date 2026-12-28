//! Publisher batches use indexed IDs. Only a new receive scans the folder.
use super::super::tests::{seed, Device};
use super::super::{config, gather, pass, transport};
use super::{publish, publish_for, NEXT};
use crate::workbench::store::Store;
use std::fs;
use std::path::PathBuf;
use std::time::Duration;

#[test]
fn repairing_revisions_reuses_one_inventory_and_survives_reopening() {
    let folder = tempfile::tempdir().unwrap();
    let a = Device::new(folder.path(), "A");
    seed(&a);
    a.run();
    let connection = a.store.connection().unwrap();
    let dir = PathBuf::from(config(&connection).unwrap().unwrap().folder).join("revisions");
    let mut paths = fs::read_dir(&dir)
        .unwrap()
        .map(|e| e.unwrap().path())
        .collect::<Vec<_>>();
    paths.sort();
    let saved = paths
        .iter()
        .map(|p| fs::read(p).unwrap())
        .collect::<Vec<_>>();
    for path in &paths {
        fs::remove_file(path).unwrap();
    }
    let plan = connection
        .query_row(&format!("EXPLAIN QUERY PLAN {NEXT}"), [250], |r| {
            r.get::<_, String>(3)
        })
        .unwrap();
    assert!(plan.contains("sync_outbox"), "{plan}");
    transport::INVENTORIES.set(0);
    let status = pass(&a.store, gather(&a.store).unwrap(), None, None).unwrap();
    assert_eq!(status.unpublished, paths.len());
    let first = publish_for(&a.store, false, Duration::ZERO).unwrap();
    assert_eq!(first.remaining, paths.len() - 1);
    let again = Store::open_at(a.store.root_path()).unwrap();
    let mut left = first.remaining;
    while left > 0 {
        let sent = publish_for(&again, false, Duration::ZERO).unwrap();
        assert_eq!(sent.remaining, left - 1);
        left = sent.remaining;
    }
    assert_eq!(transport::INVENTORIES.get(), 1);
    for (path, expected) in paths.iter().zip(saved) {
        assert_eq!(fs::read(path).unwrap(), expected);
    }
    let b = Device::new(folder.path(), "B");
    b.run();
    b.sql("UPDATE sessions SET title='Changed externally' WHERE id='chat'");
    b.run();
    let incoming = gather(&again).unwrap();
    let status = pass(&again, incoming, None, None).unwrap();
    assert!(status.received > 0);
    assert_eq!(a.title(), "Changed externally");
    assert_eq!(publish(&again, false).unwrap().remaining, 0);
}
