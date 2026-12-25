//! Creating and opening the store, and restoring a backup of it.
use super::*;

#[test]
fn creates_private_versioned_layout() {
    let (_temporary, store, _workspace) = fixture();
    assert!(store.database_path().is_file());
    for child in ["blobs", "jobs", "context", "codex", "backups"] {
        assert!(store.root.join(child).is_dir());
    }
    let connection = store.connection().unwrap();
    assert_eq!(schema_version(&connection).unwrap(), CURRENT_SCHEMA_VERSION);
    assert!(connection
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE name = 'sessions')",
            [],
            |row| row.get::<_, bool>(0)
        )
        .unwrap());
    assert_eq!(
        connection
            .query_row("PRAGMA foreign_keys", [], |row| row.get::<_, i64>(0))
            .unwrap(),
        1
    );

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        assert_eq!(
            std::fs::metadata(&store.root).unwrap().permissions().mode() & 0o777,
            0o700
        );
        assert_eq!(
            std::fs::metadata(&store.database)
                .unwrap()
                .permissions()
                .mode()
                & 0o777,
            0o600
        );
    }
}

#[test]
fn custom_research_storage_keeps_native_credentials_in_the_local_home() {
    let temporary = tempfile::tempdir().unwrap();
    let research = temporary.path().join("Research/workbench");
    let local_codex = temporary.path().join("Local/workbench/codex");
    let store = Store::open_with_codex_home(&research, &local_codex).unwrap();
    assert_eq!(store.database_path(), research.join("research.sqlite3"));
    assert_eq!(store.codex_home_path(), local_codex);
    assert!(local_codex.is_dir());
    assert!(!research.join("codex").exists());
    std::fs::write(local_codex.join("auth-fixture.json"), "local-only").unwrap();
    drop(store);
    let reopened = Store::open_with_codex_home(&research, &local_codex).unwrap();
    assert_eq!(
        schema_version(&reopened.connection().unwrap()).unwrap(),
        CURRENT_SCHEMA_VERSION
    );
    assert_eq!(
        std::fs::read_to_string(local_codex.join("auth-fixture.json")).unwrap(),
        "local-only"
    );
}

#[test]
fn concurrent_first_open_serializes_schema_initialization() {
    let temporary = tempfile::tempdir().unwrap();
    let root = temporary.path().join("concurrent-store");
    let barrier = std::sync::Arc::new(std::sync::Barrier::new(3));
    let threads = (0..2)
        .map(|_| {
            let root = root.clone();
            let barrier = barrier.clone();
            std::thread::spawn(move || {
                barrier.wait();
                let store = Store::open_at(&root).unwrap();
                let connection = store.connection().unwrap();
                assert_eq!(schema_version(&connection).unwrap(), CURRENT_SCHEMA_VERSION);
            })
        })
        .collect::<Vec<_>>();
    barrier.wait();
    for thread in threads {
        thread.join().unwrap();
    }
}

#[test]
fn an_idle_connection_keeps_the_log_until_it_closes() {
    let temp = tempfile::tempdir().unwrap();
    let store = Store::open_at(&temp.path().join("store")).unwrap();
    let log = store.root_path().join("research.sqlite3-wal");
    let idle = store.connection().unwrap();
    store
        .create_session(CreateSessionRequest {
            workspace_id: None,
            title: "kept".into(),
            operation_id: "kept".into(),
        })
        .unwrap();
    assert!(
        log.exists(),
        "the log survives an operation while one is open"
    );
    drop(idle);
    assert!(
        !log.exists(),
        "the last close folds the log into the database"
    );
    let copy = rusqlite::Connection::open(store.root_path().join("research.sqlite3")).unwrap();
    let sessions: i64 = copy
        .query_row("SELECT COUNT(*) FROM sessions", [], |row| row.get(0))
        .unwrap();
    assert_eq!(sessions, 1);
}

#[test]
fn a_backup_restores_past_an_idle_connection() {
    use crate::workbench::release::{
        export_archive, import_archive, ExportArchiveRequest, ImportArchiveRequest,
    };
    let temp = tempfile::tempdir().unwrap();
    let source = Store::open_at(&temp.path().join("source")).unwrap();
    source
        .create_session(CreateSessionRequest {
            workspace_id: None,
            title: "restored".into(),
            operation_id: "restored".into(),
        })
        .unwrap();
    let path = temp.path().join("backup.pwrx");
    export_archive(
        &source,
        ExportArchiveRequest {
            path: path.to_string_lossy().into(),
        },
    )
    .unwrap();
    let target = Store::open_at(&temp.path().join("target")).unwrap();
    let idle = target.connection().unwrap();
    import_archive(
        &target,
        ImportArchiveRequest {
            path: path.to_string_lossy().into(),
            root_mappings: Default::default(),
        },
    )
    .unwrap();
    let sessions: i64 = idle
        .query_row("SELECT COUNT(*) FROM sessions", [], |row| row.get(0))
        .unwrap();
    assert_eq!(sessions, 1);
}
