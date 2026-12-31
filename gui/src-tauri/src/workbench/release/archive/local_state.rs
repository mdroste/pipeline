//! What belongs to one computer and never travels in a backup. A backup is made
//! without it, and a restore removes it again, in case the file was not made by
//! this version of Pipeline. `verify_retired` confirms the restore's side.
use crate::workbench::store::{WorkbenchError, WorkbenchResult};
use rusqlite::Connection;

pub(super) struct LocalState {
    sql: &'static str,
    on_export: &'static str,
    on_restore: &'static str,
}

impl LocalState {
    pub(super) fn leave_out(&self, snapshot: &Connection) -> WorkbenchResult<()> {
        self.remove(snapshot, self.on_export)
    }

    pub(super) fn clear_restored(&self, imported: &Connection) -> WorkbenchResult<()> {
        self.remove(imported, self.on_restore)
    }

    fn remove(&self, database: &Connection, failed: &str) -> WorkbenchResult<()> {
        database
            .execute_batch(self.sql)
            .map_err(|error| WorkbenchError::storage(failed, error))
    }
}

/// The sync identity, folder paths and outbox of this installation, and the
/// volumes its project folders are on. A restored store opts in as a new sync
/// device, and never resumes another computer's connection.
pub(super) const SYNC: LocalState = LocalState {
    sql: "DELETE FROM sync_config; DELETE FROM sync_versions; DELETE FROM sync_applied; DELETE FROM sync_pruned; DELETE FROM sync_blob_exports; DELETE FROM sync_devices; DELETE FROM folder_volumes;",
    on_export: "Failed to remove local sync settings from archive",
    on_restore: "Failed to clear imported sync connection",
};

/// Where each context snapshot's text was kept on this computer.
pub(super) const CONTEXT_PATHS: LocalState = LocalState {
    sql: "UPDATE context_snapshots SET body_reference=NULL",
    on_export: "Failed to remove private context paths from archive",
    on_restore: "Failed to clear nonportable context references",
};

/// Where each Review handoff was staged on this computer.
pub(super) const HANDOFF_PATHS: LocalState = LocalState {
    sql: "UPDATE review_handoffs SET staged_path=''",
    on_export: "Failed to remove private handoff paths from archive",
    on_restore: "Failed to clear imported handoff staging paths",
};

/// What this computer may still restore from Trash.
pub(super) const TRASH: LocalState = LocalState {
    sql: "DELETE FROM storage_trash",
    on_export: "Failed to discard local trash authority",
    on_restore: "Failed to discard imported trash authority",
};

/// Commands approved for a conversation on this computer.
pub(super) const CHAT_APPROVALS: LocalState = LocalState {
    sql: "DELETE FROM chat_approvals",
    on_export: "Failed to discard saved chat approvals from archive",
    on_restore: "Failed to discard imported chat approvals",
};

#[cfg(test)]
mod tests {
    /// Something named here and removed on one side only would travel.
    #[test]
    fn both_sides_remove_all_of_it() {
        let named = include_str!("local_state.rs")
            .split("\npub(super) const ")
            .skip(1)
            .map(|rest| rest.split(':').next().unwrap());
        let mut count = 0;
        for name in named {
            count += 1;
            for (side, code) in [
                ("leave_out", include_str!("export.rs")),
                ("clear_restored", include_str!("restore.rs")),
            ] {
                assert!(
                    code.contains(&format!("local_state::{name}.{side}(")),
                    "{name}"
                );
            }
        }
        assert_eq!(count, 5);
    }
}
