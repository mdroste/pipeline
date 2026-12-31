//! SQLite connection policy and the ordered, atomic schema migration chain.

use super::{WorkbenchError, WorkbenchResult, CURRENT_SCHEMA_VERSION};
use rusqlite::{Connection, OptionalExtension as _, Transaction, TransactionBehavior};
use std::time::Duration;

pub(super) fn configure_timeout(connection: &Connection) -> WorkbenchResult<()> {
    connection
        .busy_timeout(Duration::from_secs(5))
        .map_err(|error| WorkbenchError::storage("Failed to configure database timeout", error))
}

pub(super) fn configure_database(connection: &Connection) -> WorkbenchResult<()> {
    connection
        .execute_batch(
            "PRAGMA foreign_keys = ON; PRAGMA journal_mode = WAL; PRAGMA synchronous = FULL;",
        )
        .map_err(|error| WorkbenchError::storage("Failed to configure Workbench database", error))
}

pub(super) fn configure_connection(connection: &Connection) -> WorkbenchResult<()> {
    connection
        .execute_batch("PRAGMA foreign_keys = ON; PRAGMA synchronous = FULL;")
        .map_err(|error| WorkbenchError::storage("Failed to configure Workbench connection", error))
}

pub(super) fn schema_version(connection: &Connection) -> WorkbenchResult<u32> {
    connection
        .query_row("PRAGMA user_version", [], |row| row.get(0))
        .map_err(|error| WorkbenchError::storage("Failed to read Workbench schema version", error))
}

pub(super) fn database_has_objects(connection: &Connection) -> WorkbenchResult<bool> {
    connection
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE name NOT LIKE 'sqlite_%')",
            [],
            |row| row.get(0),
        )
        .map_err(|error| WorkbenchError::storage("Failed to inspect Workbench database", error))
}

/// The chain in order. A database at version N has applied the first N entries.
const MIGRATIONS: [(&str, &str); CURRENT_SCHEMA_VERSION as usize] = [
    (
        include_str!("../migrations/001_initial.sql"),
        "Failed to apply Workbench migration 1",
    ),
    (
        include_str!("../migrations/002_independent_workspaces.sql"),
        "Failed to apply Workbench migration 2",
    ),
    (
        include_str!("../migrations/003_research_harness.sql"),
        "Failed to apply Workbench migration 3",
    ),
    (
        include_str!("../migrations/004_native_instruction_sources.sql"),
        "Failed to apply Workbench migration 4",
    ),
    (
        include_str!("../migrations/005_release_readiness.sql"),
        "Failed to apply Workbench migration 5",
    ),
    (
        include_str!("../migrations/006_project_surface.sql"),
        "Failed to apply Workbench migration 6",
    ),
    (
        include_str!("../migrations/007_research_studio.sql"),
        "Failed to apply Workbench migration 7",
    ),
    (
        include_str!("../migrations/008_theory_notes.sql"),
        "Failed to apply Workbench migration 8",
    ),
    (
        include_str!("../migrations/009_project_exchange.sql"),
        "Failed to apply Workbench migration 9",
    ),
    (
        include_str!("../migrations/010_preferences.sql"),
        "Failed to apply Workbench migration 10",
    ),
    (
        include_str!("../migrations/011_research_desk.sql"),
        "Failed to apply Workbench migration 11",
    ),
    (
        include_str!("../migrations/012_task_exchanges.sql"),
        "Failed to migrate task exchanges",
    ),
    (
        include_str!("../migrations/013_research_programs.sql"),
        "Failed to migrate research programs",
    ),
    (
        include_str!("../migrations/014_agent_base_prompts.sql"),
        "Failed to migrate agent base prompts",
    ),
    (
        include_str!("../migrations/015_self_discovery.sql"),
        "Failed to migrate self-discovery roles",
    ),
    (
        include_str!("../migrations/016_execution_adapters.sql"),
        "Failed to migrate execution adapters",
    ),
    (
        include_str!("../migrations/017_conversation_tools.sql"),
        "Failed to apply Workbench migration 17",
    ),
    (
        include_str!("../migrations/018_transcript_page_index.sql"),
        "Failed to apply Workbench migration 18",
    ),
    (
        include_str!("../migrations/019_store_location.sql"),
        "Failed to apply Workbench migration 19",
    ),
    (
        include_str!("../migrations/020_clear_finished_job_journals.sql"),
        "Failed to apply Workbench migration 20",
    ),
    (
        include_str!("../migrations/021_search_invalidation.sql"),
        "Failed to narrow research search invalidation",
    ),
    (
        include_str!("../migrations/022_delivered_automation_files.sql"),
        "Failed to add delivered automation files",
    ),
    (
        include_str!("../migrations/023_conversation_index.sql"),
        "Failed to index project conversations",
    ),
    (
        include_str!("../migrations/024_chat_approvals.sql"),
        "Failed to add saved chat approvals",
    ),
    (
        include_str!("../migrations/025_document_types.sql"),
        "Failed to add document types",
    ),
    (
        include_str!("../migrations/026_project_read_indexes.sql"),
        "Failed to index project evidence and note history",
    ),
    (
        include_str!("../migrations/027_project_integrations.sql"),
        "Failed to add project integration and source-context records",
    ),
    (
        include_str!("../migrations/028_conversation_indexes.sql"),
        "Failed to index conversation records and trim inventory history",
    ),
    (
        include_str!("../migrations/029_dropbox_sync.sql"),
        "Failed to add Dropbox synchronization bookkeeping",
    ),
    (
        include_str!("../migrations/030_sync_reliability.sql"),
        "Failed to update Dropbox synchronization bookkeeping",
    ),
    (
        include_str!("../migrations/031_search_history_index.sql"),
        "Failed to index project record history for search",
    ),
    (
        include_str!("../migrations/032_sync_metadata_indexes.sql"),
        "Failed to index Dropbox synchronization metadata",
    ),
    (
        include_str!("../migrations/033_sync_library_identity.sql"),
        "Failed to bind Dropbox sync to its library",
    ),
    (
        include_str!("../migrations/034_active_activity_indexes.sql"),
        "Failed to index active research activity",
    ),
    (
        include_str!("../migrations/035_private_copy_updates.sql"),
        "Failed to add recovery for private edit updates",
    ),
    (
        include_str!("../migrations/036_powerpoint_revisions.sql"),
        "Failed to enable PowerPoint revisions",
    ),
    (
        include_str!("../migrations/037_typst_profiles.sql"),
        "Failed to enable Typst execution profiles",
    ),
    (
        include_str!("../migrations/038_passage_comments.sql"),
        "Failed to create passage comments",
    ),
    (
        include_str!("../migrations/039_agent_file_locks.sql"),
        "Failed to add project assistant file locks",
    ),
    (
        include_str!("../migrations/040_provider_turns.sql"),
        "Failed to index conversation provider turns",
    ),
    (
        include_str!("../migrations/041_latest_snapshots.sql"),
        "Failed to index latest conversation snapshots",
    ),
    (
        include_str!("../migrations/042_sync_export_cursor.sql"),
        "Failed to add Dropbox upload progress",
    ),
    (
        include_str!("../migrations/043_imported_execution_provenance.sql"),
        "Failed to label imported runs in research search",
    ),
    (
        include_str!("../migrations/044_turn_item_updates.sql"),
        "Failed to index conversation item updates",
    ),
    (
        include_str!("../migrations/045_turn_model.sql"),
        "Failed to record the model of conversation turns",
    ),
    (
        include_str!("../migrations/046_sync_devices.sql"),
        "Failed to record which computer sent each synced change",
    ),
    (
        include_str!("../migrations/047_project_folders.sql"),
        "Failed to let projects have several folders",
    ),
    (
        include_str!("../migrations/048_file_lock_changes.sql"),
        "Failed to date assistant file locks",
    ),
    (
        include_str!("../migrations/049_edit_authors.sql"),
        "Failed to record who made each edit",
    ),
    (
        include_str!("../migrations/050_sync_outbox.sql"),
        "Failed to index pending Dropbox revisions",
    ),
    (
        include_str!("../migrations/051_paper_revision.sql"),
        "Failed to version document edits",
    ),
    (
        include_str!("../migrations/052_folder_volumes.sql"),
        "Failed to record the volumes of project folders",
    ),
];

fn apply_migrations(transaction: &Transaction<'_>, from: u32, through: u32) -> WorkbenchResult<()> {
    for (version, (sql, context)) in (1u32..).zip(MIGRATIONS) {
        if from < version && version <= through {
            transaction
                .execute_batch(sql)
                .map_err(|error| WorkbenchError::storage(context, error))?;
        }
    }
    Ok(())
}

/// A private in-memory database with exactly the schema of version `through`,
/// built by the same chain every honest store ran. Restore compares archived
/// databases against it, so it runs under the same constraints as `migrate`.
pub(in crate::workbench) fn reference_schema(through: u32) -> WorkbenchResult<Connection> {
    let mut connection = Connection::open_in_memory()
        .map_err(|error| WorkbenchError::storage("Failed to create reference schema", error))?;
    connection
        .pragma_update(None, "foreign_keys", false)
        .map_err(|error| WorkbenchError::storage("Failed to prepare reference schema", error))?;
    let transaction = connection
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(|error| WorkbenchError::storage("Failed to start reference schema", error))?;
    apply_migrations(&transaction, 0, through)?;
    transaction
        .commit()
        .map_err(|error| WorkbenchError::storage("Failed to finish reference schema", error))?;
    Ok(connection)
}

/// Build an honest historical fixture, rather than relabelling a newer schema.
#[cfg(test)]
pub(in crate::workbench) fn historical_test_database(
    root: &std::path::Path,
    version: u32,
) -> Connection {
    std::fs::create_dir_all(root).unwrap();
    let mut connection = Connection::open(root.join("research.sqlite3")).unwrap();
    let transaction = connection.transaction().unwrap();
    apply_migrations(&transaction, 0, version).unwrap();
    transaction
        .pragma_update(None, "user_version", version)
        .unwrap();
    transaction.commit().unwrap();
    if version < 22 {
        assert!(connection
            .prepare("SELECT files_adopted FROM task_exchanges")
            .is_err());
    }
    connection
}

pub(in crate::workbench) fn migrate(connection: &mut Connection, from: u32) -> WorkbenchResult<()> {
    connection
        .pragma_update(None, "foreign_keys", false)
        .map_err(|error| {
            WorkbenchError::storage("Failed to suspend migration constraints", error)
        })?;
    let migration = (|| {
        let transaction = connection
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(|error| {
                WorkbenchError::storage("Failed to start Workbench migration", error)
            })?;
        apply_migrations(&transaction, from, CURRENT_SCHEMA_VERSION)?;
        transaction
            .pragma_update(None, "user_version", CURRENT_SCHEMA_VERSION)
            .map_err(|error| {
                WorkbenchError::storage("Failed to record Workbench schema version", error)
            })?;
        // Check references before the commit, so a migration that would leave
        // a dangling one rolls back and is checked again on the next open.
        let violation: Option<String> = transaction
            .query_row("PRAGMA foreign_key_check", [], |row| row.get(0))
            .optional()
            .map_err(|error| {
                WorkbenchError::storage("Failed to validate migrated references", error)
            })?;
        if let Some(table) = violation {
            return Err(WorkbenchError::storage(
                "Migrated store contains an invalid reference",
                table,
            ));
        }
        transaction
            .commit()
            .map_err(|error| WorkbenchError::storage("Failed to commit Workbench migration", error))
    })();
    let constraints = connection
        .pragma_update(None, "foreign_keys", true)
        .map_err(|error| WorkbenchError::storage("Failed to restore migration constraints", error));
    migration?;
    constraints
}
