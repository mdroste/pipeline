//! The copying before a pass copies stored files within its budget and
//! remembers each as it lands; the pass itself reads no file. A computer that
//! received files never reads them to export them, and refuses a received
//! source folder whose names macOS or Windows would treat as one.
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
    export_files(&a.store).unwrap();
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

/// The pass holds the database and every conversation, so it copies nothing
/// that the copying before it left for later: those records wait.
#[test]
fn a_pass_reads_no_file_that_was_not_copied_ahead() {
    let folder = tempfile::tempdir().unwrap();
    let a = Device::new(folder.path(), "A");
    seed(&a);
    for id in ["one", "three", "two"] {
        add_artifact(&a, id, id.repeat(10_000).as_bytes());
    }
    // The copying ahead has room for the first two files only.
    let connection = a.store.connection().unwrap();
    let mut exporter = Exporter::new(&a.store, &root(&a)).unwrap();
    exporter.spent = MAX_EXPORT_BYTES - 100_000;
    records::export_files(&mut exporter, &connection).unwrap();
    drop(connection);
    assert_eq!(count(&a, "SELECT COUNT(*) FROM sync_blob_exports"), 2);

    let result = cycle(&a.store, json!({}), None).unwrap();
    assert_eq!(count(&a, "SELECT COUNT(*) FROM sync_blob_exports"), 2);
    let two = super::super::protocol::digest("two".repeat(10_000).as_bytes());
    assert!(!root(&a).join("blobs").join(&two).exists());
    // Routine catching up is progress, not a problem needing attention.
    assert!(result.pending.is_empty(), "{:?}", result.pending);
    assert!(
        result
            .progress
            .iter()
            .any(|p| p.contains("1 records will sync once their files are copied")),
        "{:?}",
        result.progress
    );
    assert_eq!(
        count(
            &a,
            "SELECT COUNT(*) FROM sync_versions WHERE kind='artifacts'"
        ),
        2
    );

    // The next Sync now copies it ahead, and its pass sends the record.
    let result = a.run();
    assert!(result.progress.is_empty(), "{:?}", result.progress);
    assert!(root(&a).join("blobs").join(&two).exists());
    assert_eq!(
        count(
            &a,
            "SELECT COUNT(*) FROM sync_versions WHERE kind='artifacts'"
        ),
        3
    );
}

/// A file the copying ahead could not read is reported by the pass with its
/// reason, not left looking like routine waiting.
#[cfg(unix)]
#[test]
fn a_file_that_could_not_be_copied_ahead_is_reported_by_the_pass() {
    use std::os::unix::fs::PermissionsExt as _;
    let folder = tempfile::tempdir().unwrap();
    let a = Device::new(folder.path(), "A");
    seed(&a);
    add_artifact(&a, "locked", b"unreadable here");
    let blob = a.store.root_path().join("blobs/locked.bin");
    fs::set_permissions(&blob, fs::Permissions::from_mode(0o000)).unwrap();
    if fs::read(&blob).is_ok() {
        // A superuser reads it anyway; nothing to prove.
        return;
    }
    let result = a.run();
    fs::set_permissions(&blob, fs::Permissions::from_mode(0o644)).unwrap();
    let pending = result.pending.join("\n");
    assert!(pending.contains("can't be read"), "{pending}");
    assert!(result.progress.is_empty(), "{:?}", result.progress);
    // Readable again, the next Sync now copies and sends it.
    let result = a.run();
    assert!(result.pending.is_empty(), "{:?}", result.pending);
}

/// The pass reports only what the latest copying into its Dropbox folder found:
/// a file that copying left for a later budget waits, rather than showing the
/// reason an earlier copying failed, and another folder never inherits it.
#[cfg(unix)]
#[test]
fn an_old_copy_failure_is_not_reported_for_a_file_the_copying_did_not_reach() {
    use std::os::unix::fs::PermissionsExt as _;
    let folder = tempfile::tempdir().unwrap();
    let a = Device::new(folder.path(), "A");
    seed(&a);
    add_artifact(&a, "locked", b"unreadable here");
    let blob = a.store.root_path().join("blobs/locked.bin");
    let text = blob.to_string_lossy().into_owned();
    let lock = |mode| fs::set_permissions(&blob, fs::Permissions::from_mode(mode)).unwrap();
    lock(0o000);
    if fs::read(&blob).is_ok() {
        // A superuser reads it anyway; nothing to prove.
        lock(0o644);
        return;
    }
    let connection = a.store.connection().unwrap();
    let reported = |root: &Path| {
        Exporter::remembered_only(&a.store, root)
            .unwrap()
            .reference(&connection, &text)
            .unwrap_err()
    };
    export_files(&a.store).unwrap();
    assert!(reported(&root(&a)).message.contains("can't be read"));
    // Readable again, but this copying runs out of budget before the file.
    lock(0o644);
    let mut exporter = Exporter::new(&a.store, &root(&a)).unwrap();
    exporter.spent = MAX_EXPORT_BYTES;
    records::export_files(&mut exporter, &connection).unwrap();
    assert_eq!(reported(&root(&a)).code, WAITING);

    // Another Dropbox folder starts with no reasons of its own, and copying
    // into it drops the old folder's.
    lock(0o000);
    export_files(&a.store).unwrap();
    assert!(reported(&root(&a)).message.contains("can't be read"));
    let other = tempfile::tempdir().unwrap();
    fs::create_dir(other.path().join("blobs")).unwrap();
    assert_eq!(reported(other.path()).code, WAITING);
    Exporter::new(&a.store, other.path()).unwrap();
    lock(0o644);
    assert_eq!(reported(&root(&a)).code, WAITING);
}

/// Writes a source folder manifest and its files into `root`'s blobs folder,
/// returning the manifest's hash.
fn received_tree(root: &Path, paths: &[&str]) -> String {
    let blobs = root.join("blobs");
    fs::create_dir_all(&blobs).unwrap();
    let files = paths
        .iter()
        .map(|path| {
            let bytes = path.as_bytes();
            let sha256 = super::super::protocol::digest(bytes);
            fs::write(blobs.join(&sha256), bytes).unwrap();
            json!({"path": path, "sha256": sha256, "size": bytes.len()})
        })
        .collect::<Vec<_>>();
    let manifest = serde_json::to_vec(&json!({ "files": files })).unwrap();
    let hash = super::super::protocol::digest(&manifest);
    fs::write(blobs.join(&hash), manifest).unwrap();
    hash
}

#[test]
fn a_received_source_folder_with_names_differing_only_by_case_is_refused_by_name() {
    let temp = tempfile::tempdir().unwrap();
    let store = Store::open_at(&temp.path().join("library")).unwrap();
    let connection = store.connection().unwrap();
    let root = temp.path().join("dropbox");
    let destination = temp.path().join("synced");
    fs::create_dir_all(&destination).unwrap();
    for paths in [
        ["Results", "results/table.tex"],
        ["notes/r\u{e9}sum\u{e9}.md", "notes/re\u{301}sume\u{301}.md"],
        ["\u{212a}.tex", "k.tex"],
    ] {
        let hash = received_tree(&root, &paths);
        let error = import_tree(&connection, &root, &destination, &hash).unwrap_err();
        assert!(
            error.message.contains("differ only by letter case"),
            "{paths:?}: {}",
            error.message
        );
        assert!(!destination.join(format!("source-tree-{hash}")).exists());
    }
    let hash = received_tree(&root, &["main.tex", "main.tex"]);
    let error = import_tree(&connection, &root, &destination, &hash).unwrap_err();
    assert!(
        error.message.contains("unsafe or repeated"),
        "{}",
        error.message
    );
    let hash = received_tree(&root, &["Results.tex", "results/table.tex"]);
    let local = import_tree(&connection, &root, &destination, &hash).unwrap();
    assert!(Path::new(&local).join("results/table.tex").is_file());
}
