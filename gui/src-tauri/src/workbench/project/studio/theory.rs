//! Theory notes written before version 1.4.6, when theory had its own view.
//!
//! They are still read, shown among a project's earlier records and exchanged
//! between projects. Nothing creates new ones.
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Promotion {
    pub checkpoint_id: String,
    pub path: String,
    pub note_revision: i64,
    pub promoted_at: String,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct TheoryNote {
    pub kind: String,
    pub title: String,
    pub statement: String,
    #[serde(default)]
    pub body: String,
    #[serde(default)]
    pub assumptions: Vec<String>,
    #[serde(default)]
    pub assumption_ids: Vec<String>,
    #[serde(default)]
    pub anchor_ids: Vec<String>,
    #[serde(default)]
    pub related_ids: Vec<String>,
    #[serde(default)]
    pub unresolved_steps: Vec<String>,
    pub status: String,
    #[serde(default)]
    pub rejection_reason: String,
    #[serde(default = "manual")]
    pub origin: String,
    /// Host-owned; client-supplied values are replaced by the stored list.
    #[serde(default)]
    pub promotions: Vec<Promotion>,
    /// Host-owned: the package this note came from, until its status is decided here.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub imported_from: Option<String>,
    /// Host-owned: the status its sender gave it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub imported_status: Option<String>,
}
fn manual() -> String {
    "manual".into()
}
