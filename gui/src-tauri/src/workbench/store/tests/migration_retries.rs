//! A migration that cannot finish is retried without copying the store again,
//! and one that would leave a dangling reference is rolled back.
use super::*;

fn unopened_store(root: &Path) -> Store {
    secure_directory(&root.join("backups")).unwrap();
    Store {
        root: root.to_path_buf(),
        database: root.join("research.sqlite3"),
        backups: root.join("backups"),
        codex_home: root.join("codex"),
    }
}

#[test]
fn a_failing_migration_is_backed_up_once_until_it_succeeds() {
    let temporary = tempfile::tempdir().unwrap();
    let root = temporary.path().join("workbench");
    drop(historical_test_database(&root, 30));
    let store = unopened_store(&root);
    let backups = || std::fs::read_dir(root.join("backups")).unwrap().count();
    for _ in 0..3 {
        store
            .initialize_with(|_, _| Err(WorkbenchError::storage("Injected", "fixture")))
            .unwrap_err();
    }
    assert_eq!(backups(), 1);
    store.initialize_with(migrate).unwrap();
    assert_eq!(backups(), 1);
}

#[test]
fn a_migration_that_leaves_a_dangling_reference_is_not_committed() {
    let temporary = tempfile::tempdir().unwrap();
    let root = temporary.path().join("workbench");
    let connection = historical_test_database(&root, 30);
    connection
        .execute_batch(
            "PRAGMA foreign_keys=OFF;
             CREATE TABLE fixture_parent(id INTEGER PRIMARY KEY);
             CREATE TABLE fixture_child(parent INTEGER REFERENCES fixture_parent(id));
             INSERT INTO fixture_child VALUES (7);",
        )
        .unwrap();
    drop(connection);
    let store = unopened_store(&root);
    for _ in 0..2 {
        let error = store.initialize_with(migrate).unwrap_err();
        assert!(error.message.contains("invalid reference"), "{error:?}");
        let version: u32 = Connection::open(root.join("research.sqlite3"))
            .unwrap()
            .query_row("PRAGMA user_version", [], |row| row.get(0))
            .unwrap();
        assert_eq!(version, 30);
    }
}
