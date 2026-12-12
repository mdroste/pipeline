//! A pass copies stored files within its budget and remembers each as it
//! lands, and a computer that received files never reads them to export them.
use super::super::tests::{seed, Device};
use super::super::{cycle, export_files, records, status, ResolveRequest};
use super::*;
use crate::workbench::research::{self, ImportPaperRequest};
use serde_json::json;
use std::collections::BTreeMap;

fn count(device: &Device, sql: &str) -> i64 {
    device
        .store
        .connection()
        .unwrap()
        .query_row(sql, [], |r| r.get(0))
        .unwrap()
}

fn root(device: &Device) -> PathBuf {
    PathBuf::from(status(&device.store).unwrap().config.unwrap().folder)
}

/// Gives every file in Dropbox's blobs folder other bytes of the same size, so
/// a pass that reads one finds it no longer matches its name.
fn damage_dropbox_copies(device: &Device) {
    for entry in fs::read_dir(root(device).join("blobs")).unwrap() {
        let path = entry.unwrap().path();
        let size = fs::metadata(&path).unwrap().len() as usize;
        fs::write(&path, vec![0u8; size]).unwrap();
    }
}

fn add_artifact(device: &Device, id: &str, bytes: &[u8]) {
    let blobs = device.store.root_path().join("blobs");
    let blob = blobs.join(format!("{id}.bin"));
    fs::write(&blob, bytes).unwrap();
    device
        .store
        .connection()
        .unwrap()
        .execute(
            "INSERT INTO artifacts(id,workspace_id,content_hash,media_kind,size_bytes,origin,storage_reference,created_at) VALUES(?1,'project',?1,'bin',?2,'import',?3,'2026-12-01')",
            rusqlite::params![id, bytes.len() as i64, blob.to_string_lossy()],
        )
        .unwrap();
}

#[test]
fn received_files_are_remembered_and_never_read_to_export_them() {
    let folder = tempfile::tempdir().unwrap();
    let a = Device::new(folder.path(), "A");
    let b = Device::new(folder.path(), "B");
    seed(&a);
    let project = folder.path().join("draft");
    fs::create_dir_all(project.join("sections")).unwrap();
    fs::write(project.join("main.tex"), "\\documentclass{article} Text").unwrap();
    fs::write(project.join("sections/intro.tex"), "Introduction text").unwrap();
    research::import_paper(
        &a.store,
        ImportPaperRequest {
            workspace_id: "project".into(),
            paper_id: None,
            title: "Main paper".into(),
            role: "manuscript".into(),
            document_type: None,
            path: project.to_string_lossy().into_owned(),
            operation_id: "import_tree".into(),
        },
    )
    .unwrap();
    add_artifact(&a, "figure", b"figure bytes");
    a.run();
    let result = b.run();
    assert!(result.pending.is_empty(), "{:?}", result.pending);
    // At least the folder's two files and the figure, as B verified them.
    assert!(count(&b, "SELECT COUNT(*) FROM sync_blob_exports") >= 3);
    // B's next pass reads no Dropbox copy: any copy it read would fail its check.
    damage_dropbox_copies(&b);
    let result = b.run();
    assert!(result.pending.is_empty(), "{:?}", result.pending);
    assert_eq!(result.conflict_count, 0);
}

#[test]
fn files_copied_before_a_failed_pass_stay_remembered() {
    let folder = tempfile::tempdir().unwrap();
    let a = Device::new(folder.path(), "A");
    seed(&a);
    add_artifact(&a, "figure", b"copied before the pass failed");
    // A stale conflict choice fails the pass after its files were copied.
    let error = cycle(
        &a.store,
        json!({}),
        Some(ResolveRequest {
            kind: "sessions".into(),
            entity_id: "chat".into(),
            expected_heads: vec!["0".repeat(64)],
            version_id: None,
        }),
    )
    .unwrap_err();
    assert!(error.message.contains("changed since"), "{}", error.message);
    assert_eq!(count(&a, "SELECT COUNT(*) FROM sync_blob_exports"), 1);
    // The next pass trusts what it remembered and reads no Dropbox copy.
    damage_dropbox_copies(&a);
    let result = a.run();
    assert!(result.pending.is_empty(), "{:?}", result.pending);
}

#[test]
fn a_pass_copies_files_within_its_budget_and_holds_back_the_rest() {
    let folder = tempfile::tempdir().unwrap();
    let a = Device::new(folder.path(), "A");
    seed(&a);
    // 30,000, 50,000 and 30,000 bytes, exported in this order.
    for id in ["one", "three", "two"] {
        add_artifact(&a, id, id.repeat(10_000).as_bytes());
    }
    let connection = a.store.connection().unwrap();
    let mut exporter = Exporter::new(&a.store, &root(&a)).unwrap();
    // This pass has room left for the first two files only.
    exporter.spent = MAX_EXPORT_BYTES - 100_000;
    records::export_files(&mut exporter, &connection).unwrap();
    assert_eq!(count(&a, "SELECT COUNT(*) FROM sync_blob_exports"), 2);
    let captured = records::capture(&mut exporter, &connection, &BTreeMap::new()).unwrap();
    assert_eq!(captured.waiting, 1);
    let held = ("artifacts".to_string(), "two".to_string());
    assert_eq!(captured.skipped.get(&held).map(String::as_str), Some(""));
    let sent = &captured.changed[&("artifacts".to_string(), "three".to_string())];
    let reference = sent["storage_reference"].as_str().unwrap();
    assert!(reference.starts_with(BLOB_PREFIX), "{reference}");
    // The next pass copies the rest.
    let mut exporter = Exporter::new(&a.store, &root(&a)).unwrap();
    records::export_files(&mut exporter, &connection).unwrap();
    assert_eq!(count(&a, "SELECT COUNT(*) FROM sync_blob_exports"), 3);
    let captured = records::capture(&mut exporter, &connection, &BTreeMap::new()).unwrap();
    assert_eq!(captured.waiting, 0);
    assert!(captured.skipped.is_empty(), "{:?}", captured.skipped);
}

#[test]
fn a_damaged_file_cannot_monopolize_the_upload_budget() {
    let folder = tempfile::tempdir().unwrap();
    let device = Device::new(folder.path(), "A");
    seed(&device);
    let damaged = b"one paper";
    let healthy = b"two plots";
    add_artifact(&device, "a", damaged);
    add_artifact(&device, "b", healthy);
    let remote = root(&device).join("blobs");
    let location = |bytes: &[u8]| remote.join(super::super::protocol::digest(bytes));
    fs::write(location(damaged), b"corrupted").unwrap();
    // Each pass permits one verification. The next pass must start at b
    // even if Pipeline closed and reopened between attempts.
    let pass = |store: &Store| {
        let connection = store.connection().unwrap();
        let mut exporter = Exporter::new(store, &root(&device)).unwrap();
        exporter.spent = MAX_EXPORT_BYTES - damaged.len() as u64;
        records::export_files(&mut exporter, &connection).unwrap();
        assert_eq!(exporter.spent, MAX_EXPORT_BYTES);
        records::capture(&mut exporter, &connection, &BTreeMap::new()).unwrap()
    };
    let first = pass(&device.store);
    assert_eq!(first.waiting, 1);
    assert!(!location(healthy).exists());
    let reopened = Store::open_at(device.store.root_path()).unwrap();
    let second = pass(&reopened);
    assert_eq!(fs::read(location(healthy)).unwrap(), healthy);
    assert_eq!(fs::read(location(damaged)).unwrap(), b"corrupted");
    assert!(second
        .changed
        .contains_key(&("artifacts".into(), "b".into())));
    assert!(second
        .skipped
        .contains_key(&("artifacts".into(), "a".into())));
    let third = pass(&reopened);
    assert!(third.skipped[&("artifacts".into(), "a".into())].contains("different file"));
    assert_eq!(third.waiting, 0);
}

#[test]
fn files_copied_ahead_of_a_pass_are_not_read_by_it() {
    let folder = tempfile::tempdir().unwrap();
    let a = Device::new(folder.path(), "A");
    seed(&a);
    add_artifact(&a, "figure", b"copied ahead of the pass");
    export_files(&a.store).unwrap();
    assert_eq!(count(&a, "SELECT COUNT(*) FROM sync_blob_exports"), 1);
    assert_eq!(fs::read_dir(root(&a).join("blobs")).unwrap().count(), 1);
    // The pass finds the file copied and reads no Dropbox copy.
    damage_dropbox_copies(&a);
    let result = a.run();
    assert!(result.pending.is_empty(), "{:?}", result.pending);
    assert_eq!(
        count(
            &a,
            "SELECT COUNT(*) FROM sync_versions WHERE kind='artifacts'"
        ),
        1
    );
}

#[test]
fn nothing_is_copied_ahead_while_sync_is_unset_or_paused() {
    let temp = tempfile::tempdir().unwrap();
    let unset = Store::open_at(&temp.path().join("library")).unwrap();
    export_files(&unset).unwrap();
    let folder = tempfile::tempdir().unwrap();
    let a = Device::new(folder.path(), "A");
    seed(&a);
    add_artifact(&a, "figure", b"kept here while sync is paused");
    a.sql("UPDATE sync_config SET enabled=0");
    export_files(&a.store).unwrap();
    assert_eq!(count(&a, "SELECT COUNT(*) FROM sync_blob_exports"), 0);
    assert_eq!(fs::read_dir(root(&a).join("blobs")).unwrap().count(), 0);
}
