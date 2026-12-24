//! Saved project task, checkpoint, and application records.

use crate::workbench::project::FileEntry;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;

/// Who made an edit.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Author {
    /// Saved in Files or Editor.
    Researcher,
    Assistant,
    /// A direct save from before authors were recorded, in a restored backup.
    Unknown,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ResearchTask {
    pub objective: String,
    pub anchor_id: Option<String>,
    pub expected_outputs: Vec<String>,
    pub expected_checks: Vec<String>,
    pub status: String,
    /// Created for an Edit conversation's automatic working copy. Pipeline
    /// closes it when that edit settles; the researcher's own tasks stay theirs.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub automatic: bool,
    /// Set when the task only stands behind a file the researcher saved, which
    /// is no action item. Lists of action items leave those out.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub origin: Option<Author>,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Checkpoint {
    #[serde(default)]
    pub copy_discarded: bool,
    /// Who made the edit. One without an author is an assistant's.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub origin: Option<Author>,
    pub task_id: String,
    pub backend: String,
    pub root_identity: String,
    pub task_root: String,
    pub task_root_identity: String,
    pub base: BTreeMap<String, FileEntry>,
    pub proposed: BTreeMap<String, FileEntry>,
    pub state: String,
    pub instruction: String,
    pub git: Option<Value>,
    pub limitations: Vec<String>,
    /// Project files this copy doesn't hold.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub left_out: Vec<LeftOut>,
    /// Files whose version in the project folder is newer than this copy's, and
    /// which the edit changed too, so the copy keeps its own.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub newer_in_folder: Vec<String>,
    pub checked_execution_ids: Vec<String>,
    pub captured_at: String,
}
/// A project file or folder that a copy leaves out.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LeftOut {
    pub path: String,
    /// `link` (or another special file), `large` (over the size of one file),
    /// `space` (the copy is full), `online` (not downloaded) or `unreadable`.
    pub reason: String,
}
/// Whether an edit in this state is over, so that nothing needs its copy. One
/// accepted in part takes no further changes, and Undo works from snapshots.
pub(in crate::workbench) fn is_settled(state: &str) -> bool {
    matches!(
        state,
        "accepted" | "partially_accepted" | "rejected" | "undone"
    )
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppliedFile {
    pub path: String,
    pub before: Option<String>,
    pub after: Option<String>,
    pub before_executable: bool,
    pub after_executable: bool,
    pub claim: String,
    pub state: String,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Application {
    pub checkpoint_id: String,
    pub root_identity: String,
    pub state: String,
    pub files: Vec<AppliedFile>,
    pub direction: String,
    pub error: Option<String>,
    pub checks_valid: bool,
}
