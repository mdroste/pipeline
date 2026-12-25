use super::*;
use crate::workbench::store::CreateSessionRequest;

fn save(store: &Store, title: &str) -> String {
    store
        .create_session(CreateSessionRequest {
            workspace_id: None,
            title: title.into(),
            operation_id: format!("create-{title}"),
        })
        .unwrap()
        .record
        .id
}

#[test]
fn saved_defaults_or_a_deleted_project_refuse_restore_in_product_words() {
    let root = tempfile::tempdir().unwrap();
    let defaults = Store::open_at(&root.path().join("defaults")).unwrap();
    defaults
        .connection()
        .unwrap()
        .execute(
            "INSERT INTO workspace_configs(scope_key,workspace_id,schema_version,body_json,revision,updated_at) VALUES('global',NULL,1,'{}',1,'now')",
            [],
        )
        .unwrap();
    let error = require_empty(&defaults).unwrap_err();
    assert_eq!(error.message, NOT_EMPTY);
    assert!(error.message.contains("Research data folder"));
    assert!(!error.message.contains("Workspace"));

    let deleted = Store::open_at(&root.path().join("deleted")).unwrap();
    let folder = root.path().join("project");
    std::fs::create_dir(&folder).unwrap();
    deleted
        .create_workspace(crate::workbench::store::CreateWorkspaceRequest {
            name: "Old".into(),
            root: Some(folder.to_string_lossy().into_owned()),
            operation_id: "create-old".into(),
        })
        .unwrap();
    deleted
        .connection()
        .unwrap()
        .execute("UPDATE workspaces SET archived_at='now'", [])
        .unwrap();
    assert_eq!(require_empty(&deleted).unwrap_err().message, NOT_EMPTY);

    // Settings, a sync connection and files in Trash are replaced too.
    for (name, statement) in [
        (
            "preference",
            "INSERT INTO preferences(key,value_json,updated_at) VALUES('crossref_contact','\"a@b.org\"','now')",
        ),
        (
            "sync",
            "INSERT INTO sync_config(singleton,folder,device_id,device_name,enabled) VALUES(1,'/sync','device','Mac',1)",
        ),
        (
            "trash",
            "INSERT INTO storage_trash(id,category,original_path,trash_path,size_bytes,reason,moved_at,state) VALUES('t','blobs','/a','/b',1,'pruned','now','trashed')",
        ),
    ] {
        let store = Store::open_at(&root.path().join(name)).unwrap();
        store.connection().unwrap().execute(statement, []).unwrap();
        assert_eq!(require_empty(&store).unwrap_err().message, NOT_EMPTY, "{name}");
    }
    // A Trash item already deleted or restored is only history.
    let emptied = Store::open_at(&root.path().join("emptied")).unwrap();
    emptied
        .connection()
        .unwrap()
        .execute(
            "INSERT INTO storage_trash(id,category,original_path,trash_path,size_bytes,reason,moved_at,state) VALUES('t','blobs','/a','/b',1,'pruned','now','deleted')",
            [],
        )
        .unwrap();
    require_empty(&emptied).unwrap();

    // Diagnostics alone leave a folder empty.
    let samples = Store::open_at(&root.path().join("samples")).unwrap();
    samples
        .connection()
        .unwrap()
        .execute(
            "INSERT INTO performance_samples VALUES('sample','startup','ms',100,50,1,'{}','now')",
            [],
        )
        .unwrap();
    require_empty(&samples).unwrap();
}

#[test]
fn a_save_during_archive_staging_refuses_restore() {
    let root = tempfile::tempdir().unwrap();
    let source = Store::open_at(&root.path().join("source")).unwrap();
    let target = Store::open_at(&root.path().join("target")).unwrap();
    let other = Store::open_at(target.root_path()).unwrap();
    let archived = save(&source, "Archived");
    require_empty(&target).unwrap();
    let saved = save(&other, "Concurrent");
    let src = source.connection().unwrap();
    let mut dest = target.connection().unwrap();
    let error = reserve_destination(&target, &src, &mut dest).err().unwrap();
    assert_eq!(error.message, NOT_EMPTY);
    assert!(target.session_snapshot(&saved).is_ok());
    assert!(target.session_snapshot(&archived).is_err());
}

#[test]
fn restore_excludes_preexisting_writers_until_publication() {
    let root = tempfile::tempdir().unwrap();
    let source = Store::open_at(&root.path().join("source")).unwrap();
    let target = Store::open_at(&root.path().join("target")).unwrap();
    let other = Store::open_at(target.root_path()).unwrap();
    let writer = other.connection().unwrap();
    writer.busy_timeout(Duration::ZERO).unwrap();
    let archived = save(&source, "Archived");
    let src = source.connection().unwrap();
    let mut dest = target.connection().unwrap();
    let backup = reserve_destination(&target, &src, &mut dest).unwrap();
    let error = writer.execute_batch("BEGIN IMMEDIATE").unwrap_err();
    assert_eq!(
        error.sqlite_error_code(),
        Some(rusqlite::ErrorCode::DatabaseBusy)
    );
    // Restore finishes updating the staged database while installing files.
    src.execute("UPDATE sessions SET title='Rebased'", [])
        .unwrap();
    copy_database(&backup).unwrap();
    drop(backup);
    writer.execute_batch("BEGIN IMMEDIATE; COMMIT").unwrap();
    let saved = save(&other, "New");
    assert_eq!(
        target.session_snapshot(&archived).unwrap().session.title,
        "Rebased"
    );
    assert!(target.session_snapshot(&saved).is_ok());
}
