//! Publication no longer needs any live data after the storage gate opens.
use super::super::inspect_archive;
use super::ExportArchiveRequest;
use crate::workbench::store::{CreateSessionRequest, Store};
use std::fs::{self, File};
use std::io::Read;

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
