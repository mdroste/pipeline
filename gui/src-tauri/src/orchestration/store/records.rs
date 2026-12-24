//! Durable task and schedule records.
use crate::orchestration::{
    definition::Chain,
    state::{Progress, Receipt},
    triggers::Trigger,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct Scope {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub conversation_title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project_name: Option<String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub review_models: BTreeMap<String, Value>,
    pub session_id: Option<String>,
    pub workspace_id: Option<String>,
    pub session_cursor: Option<String>,
    pub harness_fingerprint: Option<String>,
    #[serde(default)]
    pub connection_id: Option<crate::connections::ConnectionId>,
    pub runtime_root: Option<String>,
    #[serde(default)]
    pub root_identity: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub permission_profile: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub preset_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub access: Option<String>,
    /// What its project allowed the conversation beyond `access`, such as reading
    /// its other folders. Absent on scopes saved before this was recorded.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reach: Option<Vec<String>>,
    #[serde(default)]
    pub profiles: BTreeMap<String, crate::commands::orchestration::PinnedReview>,
    #[serde(default)]
    pub checks: BTreeMap<String, String>,
    #[serde(default)]
    pub captured_checks: BTreeMap<String, String>,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TaskRun {
    pub id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mission_id: Option<String>,
    pub revision: i64,
    pub name: String,
    pub state: String,
    pub reason: Option<String>,
    pub chain: Chain,
    pub scope: Scope,
    pub inputs: Value,
    pub progress: Progress,
    pub created_at: i64,
    pub updated_at: i64,
    pub due_at: Option<i64>,
    pub deadline_at: i64,
    pub schedule_id: Option<String>,
    pub occurrence: Option<i64>,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SummaryScope {
    pub workspace_id: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Summary {
    /// Populated for validated search rows. Older hosts and damaged records
    /// omit this field so consumers can fall back to the detail command.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project_scope: Option<SummaryScope>,
    pub id: String,
    pub revision: i64,
    pub name: String,
    pub state: String,
    pub reason: Option<String>,
    pub created_at: i64,
    pub updated_at: i64,
    pub due_at: Option<i64>,
    pub session_id: Option<String>,
    pub schedule_id: Option<String>,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Schedule {
    pub id: String,
    pub revision: i64,
    pub name: String,
    pub enabled: bool,
    pub chain: Chain,
    pub scope: Scope,
    pub inputs: Value,
    pub trigger: Trigger,
    pub next_due_at: Option<i64>,
    pub created_at: i64,
    pub tzdb_version: String,
    /// What an event schedule's next run answers, while it waits to start.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pending_event: Option<crate::orchestration::triggers::PendingEvent>,
    /// When an event schedule began to wait: at its start, when it was resumed,
    /// or when what it waits for changed. Files saved earlier don't start it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub waiting_since: Option<i64>,
    #[serde(default, skip_serializing_if = "AfterFailure::is_wait")]
    pub after_failure: AfterFailure,
}
/// What a schedule does when its last run needs attention.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum AfterFailure {
    /// Holds the next run until the researcher settles the last one.
    #[default]
    Wait,
    /// Ends the last run as failed and starts the next one.
    Continue,
}
impl AfterFailure {
    pub fn is_wait(&self) -> bool {
        *self == Self::Wait
    }
}
/// The unfinished run a schedule waits for, shown beside it on Schedules.
#[derive(Debug, Clone, Serialize)]
pub struct BlockingRun {
    pub id: String,
    pub state: String,
}
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ScheduleView {
    #[serde(flatten)]
    pub schedule: Schedule,
    pub blocking_run: Option<BlockingRun>,
    pub last_run: Option<LastRun>,
}
/// A schedule's newest run, whatever became of it.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LastRun {
    pub id: String,
    pub state: String,
    pub updated_at: i64,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Event {
    pub sequence: i64,
    pub at: i64,
    pub kind: String,
    pub detail: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub attempts: Vec<Receipt>,
}
