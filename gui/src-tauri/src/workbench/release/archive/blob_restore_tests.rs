//! Restored blobs land whole, or not at all.
use super::regression_tests::{export, rewrite_entries};
use super::{import_archive, ArchiveReport, ImportArchiveRequest};
use crate::workbench::store::{CreateWorkspaceRequest, Store, WorkbenchResult};
use rusqlite::Connection;
use serde_json::Value;
use sha2::{Digest as _, Sha256};
use std::collections::BTreeMap;
use std::fs::{self, File};
use std::path::Path;

/// Restores with every project folder left out.
fn import(store: &Store, path: &Path) -> WorkbenchResult<ArchiveReport> {
    let mut archive = zip::ZipArchive::new(File::open(path).unwrap()).unwrap();
    let manifest: Value =
        serde_json::from_reader(archive.by_name("manifest.json").unwrap()).unwrap();
    let roots = manifest["workspaceRoots"]
        .as_array()
        .unwrap()
        .iter()
        .map(|root| (root.as_str().unwrap().to_string(), None))
        .collect::<BTreeMap<_, _>>();
    import_archive(
        store,
        ImportArchiveRequest {
            path: path.to_string_lossy().into(),
            root_mappings: roots,
        },
    )
}

/// A store holding one imported paper, and the blob named for its content.
fn source_with_paper() -> (tempfile::TempDir, Store, String, Vec<u8>) {
    let root = tempfile::tempdir().unwrap();
    let store = Store::open_at(&root.path().join("store")).unwrap();
    let folder = root.path().join("research-root");
    fs::create_dir(&folder).unwrap();
    let workspace = store
        .create_workspace(CreateWorkspaceRequest {
            name: "Research".into(),
            root: Some(folder.to_string_lossy().into_owned()),
            operation_id: "create-workspace".into(),
        })
        .unwrap()
        .record;
    let paper = folder.join("paper.tex");
    fs::write(&paper, "Output rises with productivity.\n").unwrap();
    crate::workbench::research::import_paper(
        &store,
        crate::workbench::research::ImportPaperRequest {
            workspace_id: workspace.id,
            paper_id: None,
            title: "Paper".into(),
            role: "manuscript".into(),
            document_type: None,
            path: paper.to_string_lossy().into_owned(),
            operation_id: "paper-one".into(),
        },
    )
    .unwrap();
    let (name, bytes) = fs::read_dir(store.root_path().join("blobs"))
        .unwrap()
        .filter_map(Result::ok)
        .filter(|entry| entry.path().is_file())
        .map(|entry| {
            let bytes = fs::read(entry.path()).unwrap();
            (entry.file_name().to_string_lossy().into_owned(), bytes)
        })
        .find(|(name, bytes)| name.starts_with(&format!("{:x}", Sha256::digest(bytes))))
        .unwrap();
    (root, store, name, bytes)
}

#[test]
fn a_partial_blob_from_an_interrupted_restore_is_replaced() {
    let (_source_root, source, name, bytes) = source_with_paper();
    let output = tempfile::tempdir().unwrap();
    let path = export(&source, output.path());
    let target = tempfile::tempdir().unwrap();
    let store = Store::open_at(target.path()).unwrap();
    let blobs = store.root_path().join("blobs");
    fs::create_dir_all(&blobs).unwrap();
    fs::write(blobs.join(&name), &bytes[..bytes.len() / 2]).unwrap();

    import(&store, &path).unwrap();
    assert_eq!(fs::read(blobs.join(&name)).unwrap(), bytes);
}

#[test]
fn a_restore_that_fails_after_copying_leaves_no_blobs() {
    let (_source_root, source, _name, _bytes) = source_with_paper();
    let output = tempfile::tempdir().unwrap();
    let path = export(&source, output.path());
    let text = source
        .connection()
        .unwrap()
        .query_row("SELECT text_reference FROM paper_revisions", [], |r| {
            r.get::<_, String>(0)
        })
        .unwrap();
    let text_name = Path::new(&text)
        .file_name()
        .unwrap()
        .to_string_lossy()
        .into_owned();
    let target = tempfile::tempdir().unwrap();
    // A reference that climbs out of the blob folder is refused while
    // references are rebased, after every blob is copied.
    let evil = target
        .path()
        .join("blobs")
        .join("..")
        .join("outside.txt")
        .to_string_lossy()
        .into_owned();
    rewrite_entries(&path, |name, bytes| match name {
        "manifest.json" => {
            let mut manifest: Value = serde_json::from_slice(&bytes).unwrap();
            for blob in manifest["blobs"].as_array_mut().unwrap() {
                if blob["originalReference"]
                    .as_str()
                    .is_some_and(|reference| reference.ends_with(&text_name))
                {
                    blob["originalReference"] = Value::String(format!("{evil}/x"));
                }
            }
            serde_json::to_vec(&manifest).unwrap()
        }
        "database/research.sqlite3" => {
            let scratch = output.path().join("scratch.sqlite3");
            fs::write(&scratch, bytes).unwrap();
            let connection = Connection::open(&scratch).unwrap();
            connection
                .execute(
                    "UPDATE paper_revisions SET text_reference=?1",
                    [evil.as_str()],
                )
                .unwrap();
            drop(connection);
            fs::read(&scratch).unwrap()
        }
        _ => bytes,
    });
    let store = Store::open_at(target.path()).unwrap();
    let error = import(&store, &path).unwrap_err();
    assert!(error.message.contains("traversal"), "{}", error.message);
    let left = fs::read_dir(store.root_path().join("blobs"))
        .map(|entries| entries.filter_map(Result::ok).count())
        .unwrap_or(0);
    assert_eq!(left, 0);
}
