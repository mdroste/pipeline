//! What callers ask of a conversation's App Server, and what it says about
//! itself and a thread it opened.
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::time::Duration;

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SupervisorStatus {
    pub connected: bool,
    pub epoch: u64,
    pub pid: Option<u32>,
    pub executable: Option<String>,
    pub user_agent: Option<String>,
    pub platform_family: Option<String>,
    pub platform_os: Option<String>,
    pub codex_home: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StartThreadRequest {
    pub workbench_session_id: String,
    pub cwd: String,
    pub runtime_workspace_roots: Vec<String>,
    pub permissions: String,
    #[serde(skip)]
    pub(crate) approval_mode: crate::workbench::capabilities::ApprovalMode,
    pub developer_instructions: String,
    #[serde(default)]
    pub base_instructions: Option<String>,
    pub model: Option<String>,
    pub effort: Option<String>,
    #[serde(default)]
    pub dynamic_tools: Vec<Value>,
    #[serde(skip_deserializing)]
    pub(crate) config: Option<Value>,
}

/// One host-owned side call: an ephemeral thread without dynamic tools or
/// a Workspace binding, run to completion and discarded. Its events never
/// reach conversation projections or the frontend event bridge.
#[derive(Debug, Clone)]
pub struct SideTurnRequest {
    pub cwd: String,
    pub permissions: String,
    pub developer_instructions: String,
    pub text: String,
    pub model: Option<String>,
    pub effort: Option<String>,
    pub timeout: Duration,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StartTurnRequest {
    pub workbench_binding_id: String,
    pub thread_id: String,
    pub text: String,
    pub client_user_message_id: String,
    pub model: Option<String>,
    pub effort: Option<String>,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ThreadConnection {
    pub workbench_binding_id: Option<String>,
    pub thread_id: String,
    pub provider_session_id: String,
    pub model: String,
    pub model_provider: String,
    pub cwd: String,
    pub instruction_sources: Vec<String>,
    pub runtime_workspace_roots: Vec<String>,
    pub active_permission_profile: Option<String>,
    pub approval_policy: Option<String>,
    pub approvals_reviewer: Option<String>,
}

/// A bound thread to reopen, and the folders and permissions it must open with.
pub(crate) struct ResumeThread<'a> {
    pub(crate) workbench_session_id: &'a str,
    pub(crate) thread_id: &'a str,
    pub(crate) permissions: &'a str,
    pub(crate) approval_mode: crate::workbench::capabilities::ApprovalMode,
    pub(crate) cwd: &'a str,
    pub(crate) runtime_workspace_roots: Vec<String>,
    pub(crate) config: Option<Value>,
}
