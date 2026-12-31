//! Sync keeps working when one record can't travel, and what arrives is usable.
use super::tests::{seed, Device};
use super::*;
use crate::workbench::research::{self, ImportPaperRequest, PaperReadRequest};
use serde_json::json;
use std::fs;
use std::path::PathBuf;

fn root(device: &Device) -> PathBuf {
    PathBuf::from(status(&device.store).unwrap().config.unwrap().folder)
}
fn count(device: &Device, sql: &str) -> i64 {
    device
        .store
        .connection()
        .unwrap()
        .query_row(sql, [], |r| r.get(0))
        .unwrap()
}
fn text(device: &Device, sql: &str) -> String {
    device
        .store
        .connection()
        .unwrap()
        .query_row(sql, [], |r| r.get(0))
        .unwrap()
}
fn import(device: &Device, path: &Path, role: &str, kind: Option<&str>) -> String {
    research::import_paper(
        &device.store,
        ImportPaperRequest {
            workspace_id: "project".into(),
            paper_id: None,
            title: "Main paper".into(),
            role: role.into(),
            document_type: kind.map(str::to_string),
            path: path.to_string_lossy().into_owned(),
            operation_id: format!("import_{}", role),
        },
    )
    .unwrap()
    .revision
    .unwrap()
    .id
}
fn read(device: &Device, revision: &str) -> String {
    research::paper_read(
        &device.store,
        PaperReadRequest {
            workspace_id: "project".into(),
            revision_id: revision.into(),
            start: None,
            length: None,
        },
    )
    .unwrap()
    .text
}

#[test]
fn stored_document_paths_accept_only_blobs_and_synced_blobs() {
    use crate::workbench::store::is_immutable_blob;
    let root = Path::new("/data");
    assert!(is_immutable_blob(root, Path::new("/data/blobs/a.txt")));
    assert!(is_immutable_blob(
        root,
        Path::new("/data/blobs/synced/a.txt")
    ));
    assert!(!is_immutable_blob(
        root,
        Path::new("/data/blobs/other/a.txt")
    ));
    assert!(!is_immutable_blob(
        root,
        Path::new("/data/blobs/synced/../../x")
    ));
    assert!(!is_immutable_blob(root, Path::new("/data/blobs/../x")));
    assert!(!is_immutable_blob(root, Path::new("/data/context/a.txt")));
}

#[test]
fn synced_papers_can_be_read_searched_and_opened_on_the_other_computer() {
    let folder = tempfile::tempdir().unwrap();
    let a = Device::new(folder.path(), "A");
    let b = Device::new(folder.path(), "B");
    seed(&a);
    let source = folder.path().join("paper.md");
    fs::write(&source, "# Findings\n\nThe synced estimate is 0.42.").unwrap();
    let revision = import(&a, &source, "manuscript", None);
    a.run();
    let result = b.run();
    assert!(result.pending.is_empty(), "{:?}", result.pending);
    assert!(read(&b, &revision).contains("synced estimate"));
    assert!(
        !research::paper_search(&b.store, "project", &revision, "estimate", 5)
            .unwrap()
            .is_empty()
    );
    let view =
        crate::workbench::project::read_document(&b.store, "project", &revision, 0, None).unwrap();
    assert!(view.text.contains("0.42"));
    // A paper imported on A keeps its type, so B's project still has its manuscript.
    assert_eq!(text(&b, "SELECT document_type FROM papers"), "paper");
    assert_eq!(a.run().conflict_count, 0);
    assert_eq!(b.run().received, 0);
}

#[test]
fn latex_source_folders_sync_file_by_file() {
    let folder = tempfile::tempdir().unwrap();
    let a = Device::new(folder.path(), "A");
    let b = Device::new(folder.path(), "B");
    seed(&a);
    let project = folder.path().join("draft");
    fs::create_dir_all(project.join("sections")).unwrap();
    fs::write(
        project.join("main.tex"),
        "\\documentclass{article} Hello tree",
    )
    .unwrap();
    fs::write(project.join("sections/intro.tex"), "Introduction text").unwrap();
    let revision = import(&a, &project, "manuscript", None);
    let status = a.run();
    assert!(status.pending.is_empty(), "{:?}", status.pending);
    b.run();
    assert!(read(&b, &revision).contains("Hello tree"));
    let stored = PathBuf::from(text(&b, "SELECT storage_reference FROM artifacts"));
    assert!(stored.starts_with(b.store.root_path().join("blobs").join("synced")));
    assert_eq!(
        fs::read_to_string(stored.join("sections").join("intro.tex")).unwrap(),
        "Introduction text"
    );
    assert_eq!(b.run().conflict_count, 0);
    assert_eq!(a.run().conflict_count, 0);
}

#[test]
fn one_unexportable_record_is_reported_and_everything_else_still_syncs() {
    let folder = tempfile::tempdir().unwrap();
    let a = Device::new(folder.path(), "A");
    let b = Device::new(folder.path(), "B");
    seed(&a);
    let blobs = a.store.root_path().join("blobs");
    let big = fs::File::create(blobs.join("big.bin")).unwrap();
    big.set_len(blobs::MAX_BLOB_BYTES + 1).unwrap();
    drop(big);
    let insert = "INSERT INTO artifacts(id,workspace_id,content_hash,media_kind,size_bytes,origin,storage_reference,created_at) VALUES(?1,'project',?1,'bin',1,'import',?2,'2026-12-01')";
    let connection = a.store.connection().unwrap();
    for (id, reference) in [
        ("big", blobs.join("big.bin").to_string_lossy().into_owned()),
        (
            "missing",
            blobs.join("gone.txt").to_string_lossy().into_owned(),
        ),
        ("moved", "/an/old/library/blobs/x.txt".to_string()),
        ("leftout", "unavailable://blobs/lost.pdf".to_string()),
    ] {
        connection
            .execute(insert, rusqlite::params![id, reference])
            .unwrap();
    }
    drop(connection);
    let result = a.run();
    let pending = result.pending.join("\n");
    assert!(pending.contains("larger than the 256 MiB"), "{pending}");
    assert!(pending.contains("missing"), "{pending}");
    assert!(
        pending.contains("outside portable blob storage"),
        "{pending}"
    );
    b.run();
    assert_eq!(b.title(), "Analysis");
    // A placeholder for a file a backup left out travels as the same placeholder.
    assert_eq!(
        text(
            &b,
            "SELECT storage_reference FROM artifacts WHERE id='leftout'"
        ),
        "unavailable://blobs/lost.pdf"
    );
    assert_eq!(count(&b, "SELECT COUNT(*) FROM artifacts"), 1);
    // The skipped records were not published as deletions or changes.
    a.sql("UPDATE sessions SET title='Still syncing' WHERE id='chat'");
    fs::remove_file(blobs.join("big.bin")).unwrap();
    fs::write(blobs.join("gone.txt"), "back").unwrap();
    a.run();
    b.run();
    assert_eq!(b.title(), "Still syncing");
    assert_eq!(
        count(&b, "SELECT COUNT(*) FROM artifacts WHERE id='missing'"),
        1
    );
    assert_eq!(b.run().conflict_count, 0);
}

#[test]
fn a_document_whose_name_has_a_colon_reaches_the_other_computer() {
    let folder = tempfile::tempdir().unwrap();
    let a = Device::new(folder.path(), "A");
    let b = Device::new(folder.path(), "B");
    seed(&a);
    let source = folder.path().join("paper.md");
    fs::write(&source, "The colon draft").unwrap();
    // Set rather than saved under that name, which Windows refuses.
    let place = |revision: &str, path: &str| {
        a.store
            .connection()
            .unwrap()
            .execute(
                "UPDATE paper_revisions SET entrypoint=?2 WHERE id=?1",
                [revision, path],
            )
            .unwrap();
    };
    let colon = import(&a, &source, "manuscript", None);
    place(&colon, "/tmp/x/Draft 12:30.pdf");
    let windows = import(&a, &source, "appendix", None);
    place(&windows, r"C:\Users\a\p.pdf");
    let sent = a.run();
    assert!(sent.pending.is_empty(), "{:?}", sent.pending);
    let received = b.run();
    assert!(received.pending.is_empty(), "{:?}", received.pending);
    let name = |revision: &str| {
        text(
            &b,
            &format!("SELECT entrypoint FROM paper_revisions WHERE id='{revision}'"),
        )
    };
    assert_eq!(name(&colon), "Draft 12:30.pdf");
    assert_eq!(name(&windows), "p.pdf");
    assert!(read(&b, &colon).contains("colon draft"));
    // Each computer keeps its own path, and neither has anything left to send.
    assert_eq!(
        text(
            &a,
            &format!("SELECT entrypoint FROM paper_revisions WHERE id='{colon}'")
        ),
        "/tmp/x/Draft 12:30.pdf"
    );
    for device in [&a, &b, &a] {
        let again = device.run();
        assert_eq!((again.received, again.published), (0, 0));
        assert_eq!(again.conflict_count, 0);
    }
}

#[test]
fn a_document_version_that_cannot_sync_is_named_by_its_document() {
    let folder = tempfile::tempdir().unwrap();
    let a = Device::new(folder.path(), "A");
    seed(&a);
    let source = folder.path().join("paper.md");
    fs::write(&source, "Body").unwrap();
    let revision = import(&a, &source, "manuscript", None);
    a.sql("UPDATE paper_revisions SET entrypoint='/tmp/x/..'");
    let pending = a.run().pending.join("\n");
    assert!(
        pending.contains("Document version · Main paper was not synced: "),
        "{pending}"
    );
    assert!(!pending.contains(&revision), "{pending}");
}

#[test]
fn a_received_document_name_never_points_at_a_place() {
    let version = |entrypoint: &str| json!({"id":"r","paper_id":"p","input_kind":"pdf","entrypoint":entrypoint,"dependency_manifest_json":{},"content_hash":"h","text_reference":null,"compiled_artifact_id":null,"extraction_json":{},"capture_complete":1,"captured_at":"2026-12-01"});
    for name in ["paper.pdf", "Draft 12:30.pdf", "a:b", "draft/main.tex"] {
        records::validate("paper_revisions", "r", &version(name)).unwrap();
    }
    for place in [
        "/Users/a/p.pdf",
        r"C:\Users\a\p.pdf",
        "c:/Users/a/p.pdf",
        r"\\server\share\p.pdf",
        "../p.pdf",
        r"drafts\..\p.pdf",
    ] {
        assert!(
            records::validate("paper_revisions", "r", &version(place)).is_err(),
            "{place}"
        );
    }
}

#[test]
fn a_missing_conversation_or_document_revision_waits_without_blocking_the_cycle() {
    let folder = tempfile::tempdir().unwrap();
    let a = Device::new(folder.path(), "A");
    let b = Device::new(folder.path(), "B");
    seed(&a);
    a.run();
    b.run();
    b.sql("DELETE FROM sessions WHERE id='chat'");
    b.run();
    a.sql("INSERT INTO session_bindings(id,session_id,runtime_namespace,provider_thread_id,incarnation,created_at) VALUES('binding','chat','claude','thread',1,'2026-12-01'); INSERT INTO turns(id,binding_id,client_submission_id,state,created_at,updated_at,terminal_at) VALUES('turn','binding','submission','completed','2026-12-01','2026-12-01','2026-12-01'); INSERT INTO transcript_items(id,binding_id,turn_id,provider_item_id,item_kind,payload_json,is_final,created_at,updated_at) VALUES('message','binding','turn','native','agentMessage','{\"text\":\"later\"}',1,'2026-12-01','2026-12-01');");
    let source = folder.path().join("paper.md");
    fs::write(&source, "Document body").unwrap();
    let revision = import(&a, &source, "manuscript", None);
    a.run();
    // Dropbox hasn't delivered the document's contents to B yet.
    let remote = root(&a).join("blobs");
    let aside = folder.path().join("aside");
    fs::rename(&remote, &aside).unwrap();
    fs::create_dir(&remote).unwrap();
    b.sql("UPDATE workspaces SET name='Renamed on B'");
    let result = b.run();
    let pending = result.pending.join("\n");
    assert!(pending.contains("conversation"), "{pending}");
    assert!(pending.contains("complete revision"), "{pending}");
    assert_eq!(count(&b, "SELECT COUNT(*) FROM papers"), 0);
    a.run();
    assert_eq!(text(&a, "SELECT name FROM workspaces"), "Renamed on B");
    // A restores the contents Dropbox lost from its own copies.
    assert!(fs::read_dir(&remote).unwrap().count() > 0);
    b.run();
    assert!(read(&b, &revision).contains("Document body"));
}

#[test]
fn paper_type_pin_and_archive_state_sync_and_older_sync_points_do_not_conflict() {
    let folder = tempfile::tempdir().unwrap();
    let a = Device::new(folder.path(), "A");
    let b = Device::new(folder.path(), "B");
    seed(&a);
    let source = folder.path().join("slides.md");
    fs::write(&source, "Slide text").unwrap();
    import(&a, &source, "other", Some("slides"));
    a.sql("UPDATE papers SET pinned=1");
    a.run();
    b.run();
    assert_eq!(text(&b, "SELECT document_type FROM papers"), "slides");
    assert_eq!(count(&b, "SELECT pinned FROM papers"), 1);
    a.sql("UPDATE papers SET archived=1");
    a.run();
    b.run();
    assert_eq!(count(&b, "SELECT archived FROM papers"), 1);
    // A sync point Pipeline 1.7.0 saved has no type fields; it is not a change.
    b.sql("UPDATE sync_applied SET value_json=json_remove(value_json,'$.document_type','$.pinned','$.archived'),value_hash=NULL WHERE kind='papers'; UPDATE papers SET document_type='other',pinned=0,archived=0");
    let before = count(&b, "SELECT COUNT(*) FROM sync_versions");
    b.run();
    assert_eq!(count(&b, "SELECT COUNT(*) FROM sync_versions"), before);
}

#[test]
fn layouts_keep_only_the_newest_revision_and_never_block_research() {
    let folder = tempfile::tempdir().unwrap();
    let a = Device::new(folder.path(), "Laptop");
    let b = Device::new(folder.path(), "Desktop");
    seed(&a);
    cycle(
        &a.store,
        json!({"pipeline.workspace.workspaceId":"one"}),
        None,
    )
    .unwrap();
    let first: String = text(&a, "SELECT id FROM sync_versions WHERE kind='layout'");
    // A changing layout is republished at most every few minutes.
    cycle(
        &a.store,
        json!({"pipeline.workspace.workspaceId":"two"}),
        None,
    )
    .unwrap();
    assert_eq!(
        count(&a, "SELECT COUNT(*) FROM sync_versions WHERE kind='layout'"),
        1
    );
    a.sql("UPDATE sync_versions SET body_json=json_set(body_json,'$.createdAt','2020-01-01T00:00:00+00:00') WHERE kind='layout'");
    cycle(
        &a.store,
        json!({"pipeline.workspace.workspaceId":"three"}),
        None,
    )
    .unwrap();
    assert_eq!(
        count(&a, "SELECT COUNT(*) FROM sync_versions WHERE kind='layout'"),
        1
    );
    assert!(!root(&a)
        .join("revisions")
        .join(format!("{first}.json"))
        .exists());
    let status = b.run();
    let devices = status
        .devices
        .iter()
        .filter(|d| d.device_name == "Laptop")
        .collect::<Vec<_>>();
    assert_eq!(devices.len(), 1);
    assert_eq!(
        read_version(&b.store, &devices[0].version_id).unwrap()["pipeline.workspace.workspaceId"],
        "three"
    );
    // An oversized layout is reported; research records still sync.
    let large = (0..1001)
        .map(|i| (format!("pipeline.desk.{i}"), json!("x")))
        .collect::<serde_json::Map<_, _>>();
    a.sql("UPDATE sessions SET title='After layout' WHERE id='chat'");
    let result = cycle(&a.store, Value::Object(large), None).unwrap();
    assert!(result
        .pending
        .iter()
        .any(|p| p.contains("layout is too large")));
    b.run();
    assert_eq!(b.title(), "After layout");
}

#[test]
fn a_moved_sync_folder_can_be_reconnected_but_another_library_cannot() {
    let folder = tempfile::tempdir().unwrap();
    let a = Device::new(folder.path(), "A");
    seed(&a);
    a.run();
    let moved = folder.path().join("Moved Dropbox");
    fs::create_dir(&moved).unwrap();
    fs::rename(root(&a), moved.join("Pipeline Sync")).unwrap();
    assert!(cycle(&a.store, json!({}), None)
        .unwrap_err()
        .message
        .contains("Reconnect folder"));
    let versions = count(&a, "SELECT COUNT(*) FROM sync_versions");
    configure(
        &a.store,
        ConfigureRequest {
            folder: Some(moved.to_string_lossy().into_owned()),
            device_name: "A".into(),
            enabled: true,
            join_existing: false,
        },
    )
    .unwrap();
    a.sql("UPDATE sessions SET title='After move' WHERE id='chat'");
    a.run();
    assert_eq!(
        count(&a, "SELECT COUNT(*) FROM sync_versions"),
        versions + 1
    );
    let b = Device::new(&moved, "B");
    b.run();
    assert_eq!(b.title(), "After move");
    let other = tempfile::tempdir().unwrap();
    let c = Device::new(other.path(), "C");
    seed(&c);
    c.run();
    let error = configure(
        &a.store,
        ConfigureRequest {
            folder: Some(other.path().to_string_lossy().into_owned()),
            device_name: "A".into(),
            enabled: true,
            join_existing: false,
        },
    )
    .unwrap_err();
    assert!(error
        .message
        .contains("doesn't hold this computer's sync library"));
}

#[test]
fn joining_a_folder_that_holds_a_library_needs_a_yes() {
    let folder = tempfile::tempdir().unwrap();
    let a = Device::new(folder.path(), "A");
    seed(&a);
    a.run();
    let temp = tempfile::tempdir().unwrap();
    let store = Store::open_at(&temp.path().join("library")).unwrap();
    let request = |join_existing| ConfigureRequest {
        folder: Some(folder.path().to_string_lossy().into_owned()),
        device_name: "Coauthor's laptop".into(),
        enabled: true,
        join_existing,
    };
    let error = configure(&store, request(false)).unwrap_err();
    assert_eq!(error.code, EXISTING_LIBRARY);
    assert!(error.message.contains("use Git or Share project"));
    // Nothing was set up, so nothing syncs.
    assert!(status(&store).unwrap().config.is_none());
    configure(&store, request(true)).unwrap();
    cycle(&store, json!({}), None).unwrap();
    let title: String = store
        .connection()
        .unwrap()
        .query_row("SELECT title FROM sessions WHERE id='chat'", [], |r| {
            r.get(0)
        })
        .unwrap();
    assert_eq!(title, "Analysis");
    // Pausing and resuming choose no folder, so they never ask.
    for enabled in [false, true] {
        configure(
            &store,
            ConfigureRequest {
                folder: None,
                device_name: "Coauthor's laptop".into(),
                enabled,
                join_existing: false,
            },
        )
        .unwrap();
    }
    // An empty folder starts a new library without asking.
    let empty = tempfile::tempdir().unwrap();
    let fresh = tempfile::tempdir().unwrap();
    let store = Store::open_at(&fresh.path().join("library")).unwrap();
    configure(
        &store,
        ConfigureRequest {
            folder: Some(empty.path().to_string_lossy().into_owned()),
            device_name: "New".into(),
            enabled: true,
            join_existing: false,
        },
    )
    .unwrap();
}

#[cfg(any(windows, target_os = "macos"))]
#[test]
fn a_library_folder_renamed_only_by_case_keeps_syncing() {
    let folder = tempfile::tempdir().unwrap();
    let a = Device::new(folder.path(), "A");
    seed(&a);
    a.run();
    let renamed = folder.path().join("pipeline sync");
    fs::rename(root(&a), &renamed).unwrap();
    a.sql("UPDATE sessions SET title='Renamed folder' WHERE id='chat'");
    a.run();
    assert!(root(&a).ends_with("pipeline sync"));
    let b = Device::new(folder.path(), "B");
    b.run();
    assert_eq!(b.title(), "Renamed folder");
}

#[test]
fn merges_of_identical_heads_are_the_same_revision_on_every_device() {
    let first = protocol::Version::new("sessions", "chat", vec![], json!(null), "a", "A").unwrap();
    let second = protocol::Version::new("sessions", "chat", vec![], json!(null), "b", "B").unwrap();
    let one = protocol::Version::merge(&[first.clone(), second.clone()], json!(null)).unwrap();
    let two = protocol::Version::merge(&[second, first], json!(null)).unwrap();
    assert_eq!(one.id, two.id);
}

#[test]
fn exported_files_are_remembered_and_restored_to_dropbox_when_removed() {
    let folder = tempfile::tempdir().unwrap();
    let a = Device::new(folder.path(), "A");
    seed(&a);
    let blob = a.store.root_path().join("blobs/document.txt");
    fs::write(&blob, b"remembered").unwrap();
    a.store.connection().unwrap().execute("INSERT INTO artifacts(id,workspace_id,content_hash,media_kind,size_bytes,origin,storage_reference,created_at) VALUES('artifact','project','hash','txt',10,'import',?1,'2026-12-01')",[blob.to_string_lossy().as_ref()]).unwrap();
    a.run();
    assert_eq!(count(&a, "SELECT COUNT(*) FROM sync_blob_exports"), 1);
    let remote = root(&a)
        .join("blobs")
        .join(crate::sha256::hex(b"remembered"));
    fs::remove_file(&remote).unwrap();
    a.run();
    assert_eq!(fs::read(&remote).unwrap(), b"remembered");
    let b = Device::new(folder.path(), "B");
    b.run();
    let local = text(&b, "SELECT storage_reference FROM artifacts");
    assert!(local.ends_with(".txt"), "{local}");
}

#[test]
fn the_same_document_imported_on_both_computers_syncs_without_a_stuck_record() {
    let folder = tempfile::tempdir().unwrap();
    let a = Device::new(folder.path(), "A");
    let b = Device::new(folder.path(), "B");
    seed(&a);
    a.run();
    b.run();
    let source = folder.path().join("paper.md");
    fs::write(&source, "# Findings\n\nThe same bytes on both computers.").unwrap();
    import(&a, &source, "manuscript", None);
    import(&b, &source, "manuscript", None);
    a.run();
    let status = b.run();
    assert!(status.pending.is_empty(), "{:?}", status.pending);
    // B keeps its own copy of the content; A's id for it is known, not missing.
    assert_eq!(count(&b, "SELECT COUNT(*) FROM artifacts"), 1);
    assert_eq!(count(&b, "SELECT COUNT(*) FROM papers"), 2);
    let status = a.run();
    assert!(status.pending.is_empty(), "{:?}", status.pending);
    assert_eq!(status.conflict_count, 0);
    for device in [&b, &a] {
        let status = device.run();
        assert!(status.pending.is_empty(), "{:?}", status.pending);
        assert_eq!(status.conflict_count, 0);
        assert_eq!(status.received, 0);
    }
}

#[test]
fn a_deleted_conversation_is_one_review_item_and_keeping_it_restores_its_messages() {
    let folder = tempfile::tempdir().unwrap();
    let a = Device::new(folder.path(), "A");
    let b = Device::new(folder.path(), "B");
    seed(&a);
    a.sql("INSERT INTO session_bindings(id,session_id,runtime_namespace,provider_thread_id,incarnation,created_at) VALUES('binding','chat','claude','thread',1,'2026-12-01'); INSERT INTO turns(id,binding_id,client_submission_id,state,created_at,updated_at,terminal_at) VALUES('turn','binding','submission','completed','2026-12-01','2026-12-01','2026-12-01'); INSERT INTO transcript_items(id,binding_id,turn_id,provider_item_id,item_kind,payload_json,is_final,created_at,updated_at) VALUES('question','binding','turn','native-1','userMessage','{\"text\":\"Which estimate?\"}',1,'2026-12-01','2026-12-01'),('answer','binding','turn','native-2','agentMessage','{\"text\":\"The estimate is 0.5\"}',1,'2026-12-01','2026-12-01');");
    a.run();
    b.run();
    assert_eq!(count(&b, "SELECT COUNT(*) FROM transcript_items"), 2);
    a.sql("DELETE FROM transcript_items; DELETE FROM turns; DELETE FROM session_bindings; DELETE FROM sessions WHERE id='chat';");
    a.run();
    let status = b.run();
    assert_eq!(status.conflict_count, 1, "{:?}", status.conflicts);
    let conflict = &status.conflicts[0];
    assert_eq!(conflict.kind, "sessions");
    cycle(
        &b.store,
        json!({}),
        Some(ResolveRequest {
            kind: conflict.kind.clone(),
            entity_id: conflict.entity_id.clone(),
            expected_heads: conflict.heads.clone(),
            version_id: None,
        }),
    )
    .unwrap();
    a.run();
    assert_eq!(
        count(&a, "SELECT COUNT(*) FROM sessions WHERE id='chat'"),
        1
    );
    assert_eq!(count(&a, "SELECT COUNT(*) FROM turns"), 1);
    assert_eq!(count(&a, "SELECT COUNT(*) FROM transcript_items"), 2);
    assert_eq!(b.run().conflict_count, 0);
    assert_eq!(a.run().conflict_count, 0);
}

#[test]
fn every_sync_entry_point_checks_the_bound_library_identity() {
    let folder = tempfile::tempdir().unwrap();
    let a = Device::new(folder.path(), "Laptop");
    let base = root(&a);
    let path = base.join("library-id");
    let original = fs::read(&path).unwrap();
    seed(&a);
    for replacement in [Some("op_00000000000000000000000000000000"), None] {
        match replacement {
            Some(id) => fs::write(&path, id).unwrap(),
            None => fs::remove_file(&path).unwrap(),
        };
        assert!(export_files(&a.store).is_err());
        assert!(cycle(&a.store, json!({}), None).is_err());
        assert_eq!(fs::read_dir(base.join("revisions")).unwrap().count(), 0);
        assert_eq!(fs::read_dir(base.join("blobs")).unwrap().count(), 0);
        fs::write(&path, &original).unwrap();
    }
    assert!(a.run().published > 0);
}

#[test]
fn a_legacy_library_acquires_one_stable_identity_from_its_published_history() {
    let folder = tempfile::tempdir().unwrap();
    let device = Device::new(folder.path(), "Laptop");
    seed(&device);
    assert!(device.run().published > 0);
    let marker = root(&device).join("library-id");
    fs::remove_file(&marker).unwrap();
    device
        .store
        .connection()
        .unwrap()
        .execute("UPDATE sync_config SET library_id=NULL", [])
        .unwrap();
    device.run();
    let migrated = fs::read_to_string(&marker).unwrap();
    assert_eq!(
        text(&device, "SELECT library_id FROM sync_config"),
        migrated
    );
    device.run();
    assert_eq!(fs::read_to_string(marker).unwrap(), migrated);
}

#[test]
fn reconnecting_competing_migration_markers_requires_confirmation_and_shared_history() {
    let first = tempfile::tempdir().unwrap();
    let other = tempfile::tempdir().unwrap();
    let a = Device::new(first.path(), "Laptop");
    seed(&a);
    a.run();
    let b = Device::new(other.path(), "Desktop");
    for e in fs::read_dir(root(&a).join("revisions")).unwrap() {
        let e = e.unwrap();
        fs::copy(e.path(), root(&b).join("revisions").join(e.file_name())).unwrap();
    }
    b.run();
    assert_eq!(b.title(), "Analysis");
    for d in [&a, &b] {
        fs::remove_file(root(d).join("library-id")).unwrap();
        d.sql("UPDATE sync_config SET library_id=NULL");
        d.run();
    }
    let ma = root(&a).join("library-id");
    let mb = root(&b).join("library-id");
    assert_ne!(fs::read(&ma).unwrap(), fs::read(&mb).unwrap());
    b.sql("UPDATE sessions SET title='Pending local edit' WHERE id='chat'");
    fs::copy(&ma, &mb).unwrap();
    assert!(cycle(&b.store, json!({}), None).is_err());
    let refused = configure(
        &b.store,
        ConfigureRequest {
            folder: Some(other.path().to_string_lossy().into_owned()),
            device_name: "Desktop".into(),
            enabled: true,
            join_existing: false,
        },
    )
    .unwrap_err();
    assert_eq!(refused.code, EXISTING_LIBRARY);
    assert!(cycle(&b.store, json!({}), None).is_err());
    let reconnect = configure(
        &b.store,
        ConfigureRequest {
            folder: Some(other.path().to_string_lossy().into_owned()),
            device_name: "Desktop".into(),
            enabled: true,
            join_existing: true,
        },
    );
    assert!(
        reconnect.is_ok(),
        "reconnect: {:?}",
        reconnect.err().map(|e| e.message)
    );
    b.run();
    assert_eq!(b.title(), "Pending local edit");
}

#[test]
fn a_synced_revision_invalidates_only_the_evidence_it_supersedes() {
    use crate::workbench::research::*;
    let folder = tempfile::tempdir().unwrap();
    let a = Device::new(folder.path(), "A");
    let b = Device::new(folder.path(), "B");
    seed(&a);
    let path = folder.path().join("paper.md");
    fs::write(&path, "# Results\n\nOutput rises.").unwrap();
    let first = import(&a, &path, "manuscript", None);
    a.run();
    b.run();
    let paper = text(&b, "SELECT id FROM papers");
    let support = |device: &Device, statement: &str, revisions: &[&str]| {
        let claim = propose_claim(
            &device.store,
            ProposeClaimRequest {
                workspace_id: "project".into(),
                paper_id: Some(paper.clone()),
                claim: statement.into(),
                kind: "mechanism".into(),
                origin: "user".into(),
                operation_id: "test-claim".into(),
            },
            false,
        )
        .unwrap();
        for (index, revision) in revisions.iter().enumerate() {
            let link = propose_evidence(
                &device.store,
                ProposeEvidenceRequest {
                    workspace_id: "project".into(),
                    claim_version_id: claim.version_id.clone(),
                    target_type: "paper_revision".into(),
                    target_id: (*revision).into(),
                    locator: None,
                    relation: "supports".into(),
                    assessor: "user".into(),
                    operation_id: format!("test-evidence-{index}"),
                },
                false,
            )
            .unwrap();
            confirm_evidence(
                &device.store,
                ConfirmEvidenceRequest {
                    evidence_id: link.id,
                    operation_id: format!("test-confirm-{index}"),
                },
            )
            .unwrap();
        }
        set_claim_state(
            &device.store,
            SetClaimStateRequest {
                claim_id: claim.id.clone(),
                state: "accepted".into(),
                operation_id: "test-accept".into(),
            },
        )
        .unwrap();
        claim.id
    };
    let claim_b = support(&b, "Output rises.", &[&first]);
    fs::write(&path, "# Results\n\nOutput falls.").unwrap();
    let next = import_paper(
        &a.store,
        ImportPaperRequest {
            workspace_id: "project".into(),
            paper_id: Some(paper.clone()),
            title: "Main paper".into(),
            role: "manuscript".into(),
            document_type: None,
            path: path.to_string_lossy().into(),
            operation_id: "new-version".into(),
        },
    )
    .unwrap()
    .revision
    .unwrap()
    .id;
    a.run();

    // Metadata was delivered, but the file is still on its way. The old
    // selection and the local assessment must survive the same rollback.
    let remote = root(&a).join("blobs");
    let aside = folder.path().join("aside");
    fs::rename(&remote, &aside).unwrap();
    fs::create_dir(&remote).unwrap();
    assert!(!b.run().pending.is_empty());
    assert_eq!(text(&b, "SELECT current_revision_id FROM papers"), first);
    let ledger = research_ledger(&b.store, "project").unwrap();
    assert_eq!(ledger.evidence[0].freshness, "current");
    assert!(ledger.unsupported_accepted_claims.is_empty());
    assert!(ledger.stale_claims.is_empty());
    a.run();
    assert_eq!(b.run().conflict_count, 0);
    assert_eq!(text(&b, "SELECT current_revision_id FROM papers"), next);
    let ledger = research_ledger(&b.store, "project").unwrap();
    assert_eq!(ledger.evidence[0].freshness, "stale");
    assert_eq!(
        ledger.stale_claims.as_slice(),
        std::slice::from_ref(&claim_b)
    );
    assert_eq!(ledger.unsupported_accepted_claims, [claim_b]);

    // B selects the earlier revision again. On A this invalidates the second
    // revision, while independent support from another paper remains valid.
    let appendix = folder.path().join("appendix.md");
    fs::write(
        &appendix,
        "The alternative estimator also gives a decrease.",
    )
    .unwrap();
    let other = import(&a, &appendix, "appendix", None);
    let claim_a = support(&a, "Output falls.", &[&next, &other]);
    update_document(
        &b.store,
        UpdateDocumentRequest {
            workspace_id: "project".into(),
            paper_id: paper,
            expected_revision: count(&b, "SELECT revision FROM papers"),
            title: None,
            document_type: None,
            pinned: None,
            archived: None,
            current_revision_id: Some(first.clone()),
            operation_id: "reselect".into(),
        },
    )
    .unwrap();
    b.run();
    assert_eq!(a.run().conflict_count, 0);
    assert_eq!(
        text(
            &a,
            "SELECT current_revision_id FROM papers WHERE role='manuscript'"
        ),
        first
    );
    let ledger = research_ledger(&a.store, "project").unwrap();
    assert_eq!(ledger.stale_claims, [claim_a]);
    assert!(ledger.unsupported_accepted_claims.is_empty());
    assert!(ledger
        .evidence
        .iter()
        .any(|e| e.target_id == other && e.freshness == "current"));
    assert!(ledger
        .evidence
        .iter()
        .any(|e| e.target_id == next && e.freshness == "stale"));
}

#[test]
fn deferred_documents_arrive_independently_without_partial_papers() {
    let folder = tempfile::tempdir().unwrap();
    let a = Device::new(folder.path(), "A");
    let b = Device::new(folder.path(), "B");
    seed(&a);
    let first = folder.path().join("first.md");
    fs::write(&first, "First document").unwrap();
    let revision = import(&a, &first, "manuscript", None);
    a.run();
    let remote = root(&a).join("blobs");
    let aside = folder.path().join("aside");
    fs::rename(&remote, &aside).unwrap();
    fs::create_dir(&remote).unwrap();
    b.run();
    assert_eq!(count(&b, "SELECT COUNT(*) FROM papers"), 0);
    let second = folder.path().join("second.md");
    fs::write(&second, "Second document").unwrap();
    let other = import(&a, &second, "other", None);
    a.run();
    // A repaired the missing files. Hold back just those in the first delivery.
    for entry in fs::read_dir(&aside).unwrap() {
        let path = remote.join(entry.unwrap().file_name());
        if path.exists() {
            fs::remove_file(path).unwrap();
        }
    }
    b.run();
    assert_eq!(count(&b, "SELECT COUNT(*) FROM papers"), 1);
    assert!(read(&b, &other).contains("Second document"));
    for entry in fs::read_dir(&aside).unwrap() {
        let entry = entry.unwrap();
        fs::copy(entry.path(), remote.join(entry.file_name())).unwrap();
    }
    b.run();
    assert_eq!(count(&b, "SELECT COUNT(*) FROM papers"), 2);
    assert!(read(&b, &revision).contains("First document"));
}

#[test]
fn a_merged_paper_invalidates_open_edits_even_if_its_activity_date_stays_put() {
    for first_a in [true, false] {
        let folder = tempfile::tempdir().unwrap();
        let a = Device::new(folder.path(), "A");
        let b = Device::new(folder.path(), "B");
        seed(&a);
        let src = folder.path().join("paper.md");
        fs::write(&src, "test").unwrap();
        let version = import(&a, &src, "manuscript", None);
        a.run();
        b.run();
        let request = |device: &Device, op: &str| research::UpdateDocumentRequest {
            workspace_id: "project".into(),
            paper_id: text(device, "SELECT id FROM papers"),
            expected_revision: count(device, "SELECT revision FROM papers"),
            title: None,
            document_type: None,
            pinned: None,
            archived: None,
            current_revision_id: None,
            operation_id: op.into(),
        };
        let mut rename = request(&a, "rename");
        rename.title = Some("New title".into());
        research::update_document(&a.store, rename).unwrap();
        let mut pin = request(&b, "pin");
        pin.pinned = Some(true);
        research::update_document(&b.store, pin).unwrap();
        let old = request(&b, "old").expected_revision;
        let stamp = text(&b, "SELECT updated_at FROM papers");
        let (first, second) = if first_a { (&a, &b) } else { (&b, &a) };
        first.run();
        second.run();
        first.run();
        assert_eq!(text(&b, "SELECT title FROM papers"), "New title");
        assert_eq!(text(&b, "SELECT updated_at FROM papers"), stamp);
        for action in ["pin", "archive", "type", "version", "title"] {
            let mut stale = request(&b, &format!("stale-{action}"));
            stale.expected_revision = old;
            match action {
                "archive" => stale.archived = Some(true),
                "pin" => stale.pinned = Some(false),
                "version" => stale.current_revision_id = Some(version.clone()),
                "type" => stale.document_type = Some("slides".into()),
                _ => stale.title = Some("Main paper".into()),
            }
            let error = research::update_document(&b.store, stale).unwrap_err();
            assert_eq!(error.code, "storage_conflict");
        }
        let mut archive = request(&b, "archive");
        archive.archived = Some(true);
        let paper = research::update_document(&b.store, archive).unwrap().paper;
        assert_eq!(paper.title, "New title");
        assert!(paper.pinned && paper.archived);
    }
}

#[test]
fn second_model_turns_keep_their_roles_and_search_hides_duplicate_questions_after_sync() {
    use crate::workbench::store::MessageSearchRequest;
    let folder = tempfile::tempdir().unwrap();
    let a = Device::new(folder.path(), "A");
    let b = Device::new(folder.path(), "B");
    seed(&a);
    a.sql("INSERT INTO session_bindings(id,session_id,runtime_namespace,provider_thread_id,incarnation,created_at) VALUES('binding','chat','claude','thread',1,'2026-12-01');");
    let kinds = ["ordinary", "independent", "opinion", "reply"];
    for kind in kinds {
        let submission = if kind == "ordinary" {
            "local-secret".into()
        } else {
            format!("second-{kind}-local-secret")
        };
        let message = match kind {
            "opinion" => "Second opinion on the answer above.",
            "reply" => "Show the calculation",
            _ => "Which estimate?",
        };
        a.sql(&format!(r#"INSERT INTO turns(id,binding_id,client_submission_id,state,created_at,updated_at,terminal_at) VALUES('turn_{kind}','binding','{submission}','completed','2026-12-01','2026-12-01','2026-12-01');
           INSERT INTO transcript_items(id,binding_id,turn_id,provider_item_id,item_kind,payload_json,is_final,created_at,updated_at) VALUES('question_{kind}','binding','turn_{kind}','native-{kind}','userMessage','{{"text":"{message}"}}',1,'2026-12-01','2026-12-01');"#));
    }
    a.run();
    b.run();
    assert_eq!(count(&b, "SELECT COUNT(*) FROM transcript_items"), 4);
    for kind in kinds {
        let got = text(
            &b,
            &format!("SELECT client_submission_id FROM turns WHERE id='turn_{kind}'"),
        );
        assert!(!got.contains("local-secret"));
        if kind == "ordinary" {
            assert_eq!(got, "turn_ordinary");
        } else {
            assert!(got.starts_with(&format!("second-{kind}-")));
        }
    }
    for device in [&a, &b] {
        for (query, n) in [
            ("Which estimate", 1),
            ("Second opinion", 0),
            ("Show the calculation", 1),
        ] {
            let page = device
                .store
                .search_messages(&MessageSearchRequest {
                    query: query.into(),
                    workspace_id: None,
                    cursor: None,
                    limit: None,
                })
                .unwrap();
            assert_eq!(page.hits.len(), n, "{query}");
        }
    }
    assert_eq!(b.run().published, 0);
    let mut ordinary = json!({"id":"turn","session_id":"chat","state":"completed","error_json":null,"created_at":"t","terminal_at":"t"});
    records::validate("turns", "turn", &ordinary).unwrap();
    ordinary["second_kind"] = json!("unknown");
    assert!(records::validate("turns", "turn", &ordinary).is_err());
}
