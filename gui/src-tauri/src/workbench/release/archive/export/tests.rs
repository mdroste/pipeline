//! Publication no longer needs any live data after the storage gate opens, and
//! a backup holds and counts only the saved files in use.
use super::super::format::{MAX_ARCHIVE_ENTRIES, MAX_ENTRY_BYTES};
use super::super::{import_archive, inspect_archive, missing_backup_files, ImportArchiveRequest};
use super::{export_archive, export_archive_without, ExportArchiveRequest};
use crate::workbench::store::{CreateSessionRequest, Store};
use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::Read;
use std::path::Path;

#[test]
fn publishing_a_staged_backup_never_reopens_the_live_store() {
    let root = tempfile::tempdir().unwrap();
    let store = Store::open_at(root.path()).unwrap();
    let session = store
        .create_session(CreateSessionRequest {
            workspace_id: None,
            title: "Research".into(),
            operation_id: "create".into(),
        })
        .unwrap()
        .record
        .id;
    let dir = root.path().join("jobs/conversations").join(&session);
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("note.txt"), "snapshot").unwrap();
    fs::write(root.path().join("blobs/sample.txt"), "saved").unwrap();
    let output = tempfile::tempdir().unwrap();
    let path = output.path().join("backup.pwrx");
    let request = ExportArchiveRequest {
        path: path.to_string_lossy().into_owned(),
    };
    let pending = super::stage_archive(&store, request.clone(), &[]).unwrap();
    drop(store);
    root.close().unwrap();
    let report = std::thread::spawn(move || pending.finish())
        .join()
        .unwrap()
        .unwrap();
    assert_eq!(report.session_count, 1);
    inspect_archive(request).unwrap();
    let mut zip = zip::ZipArchive::new(File::open(path).unwrap()).unwrap();
    let mut text = String::new();
    zip.by_name(&format!("conversation-files/{session}/note.txt"))
        .unwrap()
        .read_to_string(&mut text)
        .unwrap();
    assert_eq!(text, "snapshot");
}

/// A store with one project that has no folder, as another computer's project
/// has before one is chosen, so a restore needs no choices.
fn store_with_project(root: &Path) -> (Store, String) {
    let store = Store::open_at(root).unwrap();
    store
        .connection()
        .unwrap()
        .execute(
            "INSERT INTO workspaces(id,name,created_at,updated_at) VALUES('workspace_research','Research','now','now')",
            [],
        )
        .unwrap();
    (store, "workspace_research".into())
}

/// Records `reference` as a saved file or folder of the project.
fn record(store: &Store, workspace: &str, id: &str, reference: &Path) {
    store
        .connection()
        .unwrap()
        .execute(
            "INSERT INTO artifacts(id,workspace_id,content_hash,media_kind,size_bytes,origin,storage_reference,original_path,created_at) VALUES(?1,?2,?1,'text',1,'test',?3,'/work/notes.txt','now')",
            rusqlite::params![id, workspace, reference.to_string_lossy()],
        )
        .unwrap();
}

fn request(path: &Path) -> ExportArchiveRequest {
    ExportArchiveRequest {
        path: path.to_string_lossy().into_owned(),
    }
}

fn archived_blobs(path: &Path) -> Vec<String> {
    let mut zip = zip::ZipArchive::new(File::open(path).unwrap()).unwrap();
    let manifest: serde_json::Value =
        serde_json::from_reader(zip.by_name("manifest.json").unwrap()).unwrap();
    manifest["blobs"]
        .as_array()
        .unwrap()
        .iter()
        .map(|blob| blob["archivePath"].as_str().unwrap().to_string())
        .collect()
}

#[test]
fn files_nothing_uses_neither_count_toward_a_backup_nor_travel_in_it() {
    let root = tempfile::tempdir().unwrap();
    let (store, workspace) = store_with_project(root.path());
    let blobs = root.path().join("blobs");
    for index in 0..=MAX_ARCHIVE_ENTRIES {
        fs::write(blobs.join(format!("page-{index}.jpg")), "x").unwrap();
    }
    fs::create_dir(blobs.join("source-tree-unused")).unwrap();
    fs::write(blobs.join("source-tree-unused/main.tex"), "old").unwrap();
    fs::write(blobs.join("half.pdf.pending"), "half").unwrap();
    fs::write(blobs.join("kept.txt"), "kept").unwrap();
    record(&store, &workspace, "kept", &blobs.join("kept.txt"));
    fs::create_dir(blobs.join("source-tree-used")).unwrap();
    fs::write(blobs.join("source-tree-used/main.tex"), "paper").unwrap();
    record(
        &store,
        &workspace,
        "folder",
        &blobs.join("source-tree-used"),
    );

    assert!(missing_backup_files(&store).unwrap().is_empty());
    let output = tempfile::tempdir().unwrap();
    let path = output.path().join("backup.pwrx");
    let report = super::stage_archive(&store, request(&path), &[])
        .unwrap()
        .finish()
        .unwrap();
    assert_eq!(report.blob_count, 2);
    assert_eq!(
        archived_blobs(&path),
        ["blobs/kept.txt", "blobs/source-tree-used/main.tex"]
    );

    let destination = tempfile::tempdir().unwrap();
    let restored = Store::open_at(destination.path()).unwrap();
    import_archive(
        &restored,
        ImportArchiveRequest {
            path: path.to_string_lossy().into_owned(),
            root_mappings: BTreeMap::new(),
        },
    )
    .unwrap();
    assert_eq!(
        fs::read_to_string(destination.path().join("blobs/kept.txt")).unwrap(),
        "kept"
    );
    assert!(!destination.path().join("blobs/page-0.jpg").exists());
}

#[test]
fn a_backup_past_the_file_limit_says_which_limit_and_by_how_much() {
    let root = tempfile::tempdir().unwrap();
    let (store, workspace) = store_with_project(root.path());
    let folder = root.path().join("blobs/source-tree-large");
    fs::create_dir(&folder).unwrap();
    for index in 0..MAX_ARCHIVE_ENTRIES + 12 {
        fs::write(folder.join(format!("{index}.tex")), "x").unwrap();
    }
    record(&store, &workspace, "folder", &folder);
    let output = tempfile::tempdir().unwrap();
    let path = output.path().join("backup.pwrx");
    let expected =
        "Your research uses 20,012 saved files and a backup can hold 20,000, which is 12 too many.";
    let message = export_archive(&store, request(&path)).unwrap_err().message;
    assert!(message.contains(expected), "{message}");
    assert!(
        message.contains("nothing uses are not counted"),
        "{message}"
    );
    assert!(!path.exists());
    // The check the screen makes first gives the same answer.
    let message = missing_backup_files(&store).unwrap_err().message;
    assert!(message.contains(expected), "{message}");
}

#[test]
fn a_backup_whose_list_of_files_is_too_long_is_refused_with_the_reason() {
    let root = tempfile::tempdir().unwrap();
    let (store, workspace) = store_with_project(root.path());
    let folder = root.path().join("blobs/source-tree-large");
    fs::create_dir(&folder).unwrap();
    // Under the limit on files, but not on what their names and checksums take.
    let count = MAX_ARCHIVE_ENTRIES - 1_000;
    for index in 0..count {
        fs::write(folder.join(format!("{index}.tex")), "x").unwrap();
    }
    record(&store, &workspace, "folder", &folder);
    let output = tempfile::tempdir().unwrap();
    let path = output.path().join("backup.pwrx");
    let message = export_archive(&store, request(&path)).unwrap_err().message;
    assert!(
        message.starts_with("No backup was saved. Its list of files would take ")
            && message
                .contains("Saved files your research uses: 19,000. Assistant edit copies: 0."),
        "{message}"
    );
    assert!(!path.exists());
}

#[test]
fn conversations_past_the_file_limit_are_counted_apart_from_saved_files() {
    let root = tempfile::tempdir().unwrap();
    let (store, workspace) = store_with_project(root.path());
    let kept = root.path().join("blobs/kept.txt");
    fs::write(&kept, "kept").unwrap();
    record(&store, &workspace, "kept", &kept);
    store
        .connection()
        .unwrap()
        .execute(
            "WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i+1 FROM n WHERE i<?1) INSERT INTO sessions(id,title,created_at,updated_at) SELECT 'session_'||i,'Chat','now','now' FROM n",
            [(MAX_ARCHIVE_ENTRIES / 2) as i64],
        )
        .unwrap();
    let output = tempfile::tempdir().unwrap();
    let path = output.path().join("backup.pwrx");
    let message = export_archive(&store, request(&path)).unwrap_err().message;
    assert!(
        message.contains("It would hold 20,003 files and a backup can hold 20,000, which is 3 too many. Saved files your research uses: 1. Conversation transcripts: 20,000. Assistant edit copies: 0."),
        "{message}"
    );
    assert!(!path.exists());
}

#[test]
fn a_saved_file_too_large_for_a_backup_is_named() {
    let root = tempfile::tempdir().unwrap();
    let (store, workspace) = store_with_project(root.path());
    let large = root.path().join("blobs/large.txt");
    File::create(&large)
        .unwrap()
        .set_len(MAX_ENTRY_BYTES + 1)
        .unwrap();
    record(&store, &workspace, "large", &large);
    let output = tempfile::tempdir().unwrap();
    let path = output.path().join("backup.pwrx");
    let message = export_archive(&store, request(&path)).unwrap_err().message;
    assert!(
        message
            .contains("File “notes.txt” is 513 MB and one file in a backup can be at most 512 MB."),
        "{message}"
    );
}

#[test]
fn every_file_is_kept_while_a_record_names_a_place_outside_the_folder() {
    let root = tempfile::tempdir().unwrap();
    let (store, workspace) = store_with_project(root.path());
    let blobs = root.path().join("blobs");
    fs::write(blobs.join("unmatched.txt"), "whose?").unwrap();
    fs::write(blobs.join("half.pdf.pending"), "half").unwrap();
    record(
        &store,
        &workspace,
        "elsewhere",
        Path::new("/elsewhere/blobs/gone.txt"),
    );
    let approved = missing_backup_files(&store)
        .unwrap()
        .into_iter()
        .map(|file| file.reference)
        .collect::<Vec<_>>();
    assert_eq!(approved.len(), 1);
    let output = tempfile::tempdir().unwrap();
    let path = output.path().join("backup.pwrx");
    export_archive_without(&store, request(&path), &approved).unwrap();
    assert_eq!(archived_blobs(&path), ["blobs/unmatched.txt"]);
}
