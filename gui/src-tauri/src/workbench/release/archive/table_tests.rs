//! Every table has a decision about what a backup does with it.
use super::super::super::store::Store;
use std::collections::BTreeSet;

/// Copied and restored as saved.
const COPIED: &[&str] = &[
    "acquisition_settings",
    "agent_file_locks",
    "artifacts",
    "change_log",
    "claim_versions",
    "claims",
    "config_snapshots",
    "data_policies",
    "desk_context",
    "desk_note_versions",
    "evidence_links",
    "exchange_bases",
    "exchange_conflicts",
    "exchange_imports",
    "experiment_attempts",
    "paper_revisions",
    "papers",
    "passage_comments",
    "performance_samples",
    "preferences",
    "presets",
    "project_copy_updates",
    "project_record_history",
    "project_records",
    "recipe_definitions",
    "recipe_runs",
    "research_attention",
    "research_evaluations",
    "research_notes",
    "session_context_items",
    "sessions",
    "source_versions",
    "sources",
    "structured_results",
    "task_delivery_files",
    "task_exchanges",
    "transcript_items",
    "verification_records",
    "workspace_configs",
];

/// Restored without what only the computer that made the backup can vouch for,
/// such as a running state, a permission or a path.
const CHANGED: &[&str] = &[
    "context_snapshots",
    "conversation_tool_receipts",
    "desk_records",
    "discovery_roles",
    "execution_jobs",
    "execution_profiles",
    "experiment_runs",
    "research_executions",
    "research_followups",
    "research_index_state",
    "retained_blobs",
    "review_handoffs",
    "scheduled_checks",
    "session_bindings",
    "tool_receipts",
    "turns",
    "workspaces",
];

/// Emptied in the backup or on restore: one computer's own permissions, sync
/// identity, paths and trash, and an index that is built again.
const EMPTIED: &[&str] = &[
    "chat_approvals",
    "execution_authorizations",
    "execution_plan_state",
    "folder_volumes",
    "project_operations",
    "research_fts",
    "storage_trash",
    "store_location",
    "sync_applied",
    "sync_blob_exports",
    "sync_config",
    "sync_devices",
    "sync_pruned",
    "sync_versions",
];

#[test]
fn a_backup_has_a_decision_for_every_table() {
    let folder = tempfile::tempdir().unwrap();
    let store = Store::open_at(folder.path()).unwrap();
    let tables: BTreeSet<String> = store
        .connection()
        .unwrap()
        .prepare("SELECT name FROM pragma_table_list WHERE schema='main' AND type IN ('table','virtual') AND name NOT LIKE 'sqlite_%'")
        .unwrap()
        .query_map([], |row| row.get(0))
        .unwrap()
        .map(Result::unwrap)
        .collect();
    let decided = COPIED
        .iter()
        .chain(CHANGED)
        .chain(EMPTIED)
        .map(|name| name.to_string())
        .collect();
    assert_eq!(
        tables, decided,
        "decide what a backup does with each new table, and say so here"
    );
    let code = [
        include_str!("export.rs"),
        include_str!("local_state.rs"),
        include_str!("restore.rs"),
    ]
    .concat();
    for table in CHANGED {
        let changed = ["", "OR REPLACE "]
            .iter()
            .any(|how| code.contains(&format!("UPDATE {how}{table} ")));
        assert!(changed, "nothing changes {table}");
    }
    for table in EMPTIED {
        let emptied = [";", "\""]
            .iter()
            .any(|end| code.contains(&format!("DELETE FROM {table}{end}")));
        assert!(emptied, "nothing empties {table}");
    }
}
