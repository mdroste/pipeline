//! Storage migration, concurrency, persistence, and projection tests.

use super::*;
use rusqlite::params;
use rusqlite::{OptionalExtension, TransactionBehavior};
use serde_json::json;
#[path = "tests/conversation_indexes.rs"]
mod conversation_indexes;
#[path = "tests/conversations.rs"]
mod conversations;
#[path = "tests/integration_migration.rs"]
mod integration_migration;
#[path = "tests/migration_retries.rs"]
mod migration_retries;
#[path = "tests/migrations.rs"]
mod migrations;
#[path = "tests/opening.rs"]
mod opening;
#[path = "tests/performance.rs"]
mod performance;
#[path = "tests/retired_bindings.rs"]
mod retired_bindings;
#[path = "tests/transcripts.rs"]
mod transcripts;

fn fixture() -> (tempfile::TempDir, Store, PathBuf) {
    let temporary = tempfile::tempdir().unwrap();
    let store_root = temporary.path().join("workbench-store");
    let workspace_root = temporary.path().join("research-workspace");
    std::fs::create_dir(&workspace_root).unwrap();
    let store = Store::open_at(&store_root).unwrap();
    (temporary, store, workspace_root)
}
