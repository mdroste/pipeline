//! One set of entry and byte limits for project package preview, export and import.
use super::types::{MAX_ENTRIES, MAX_ENTRY_BYTES, MAX_PACKAGE_BYTES};
use crate::workbench::store::{WorkbenchError, WorkbenchResult};

#[derive(Clone, Copy)]
pub(super) struct Limits {
    pub entries: usize,
    pub entry: u64,
    pub expanded: u64,
    pub records: u64,
}

pub(super) const LIMITS: Limits = Limits {
    entries: MAX_ENTRIES,
    entry: MAX_ENTRY_BYTES,
    expanded: MAX_PACKAGE_BYTES,
    // The manifest and all objects are held in memory on import.
    records: 512 * 1024 * 1024,
};

impl Limits {
    /// Charge the serialized entry exactly once. Only the manifest and object
    /// files need to fit in the reader's in-memory record allowance.
    pub(super) fn charge(&mut self, name: &str, bytes: u64) -> WorkbenchResult<bool> {
        self.entries = self
            .entries
            .checked_sub(1)
            .ok_or_else(|| WorkbenchError::invalid("Package contains too many entries"))?;
        if bytes > self.entry {
            return Err(WorkbenchError::invalid("Package entry exceeds 256 MiB"));
        }
        self.expanded = self
            .expanded
            .checked_sub(bytes)
            .ok_or_else(|| WorkbenchError::invalid("Expanded package exceeds 2 GiB"))?;
        let record = name == "manifest.json" || name.starts_with("objects/");
        if record {
            self.records = self
                .records
                .checked_sub(bytes)
                .ok_or_else(|| WorkbenchError::invalid("Package records exceed 512 MiB"))?;
        }
        Ok(record)
    }
}
