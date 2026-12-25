//! What a conversation's tools may do, and which tools it is offered.

use super::super::tool_catalog::dynamic_tools;
use super::super::EffectiveHarness;
use super::setup::Setup;
use crate::workbench::capabilities::ConversationCapabilities;
use crate::workbench::store::{Store, WorkbenchError, WorkbenchResult};
use crate::workbench::{conversation_tools, shell};
use serde_json::Value;

/// What a conversation's tools may do and where. A tool call compares this with
/// what its turn started with. The fingerprint can't answer that: it also covers
/// context and instructions, which move with ordinary project activity while a
/// turn runs. Modules are left out because they add research tools with their
/// own admission, and one becomes available the moment an execution profile
/// passes its test.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Access {
    pub workspace_id: Option<String>,
    /// The working copy the tools act in.
    pub project_checkpoint_id: Option<String>,
    pub permission_profile: String,
    pub mode: String,
    pub file_mode: String,
    pub web_search: bool,
    pub command_network: bool,
    pub capabilities: ConversationCapabilities,
}

impl EffectiveHarness {
    pub(crate) fn access(&self) -> Access {
        Access {
            workspace_id: self.workspace_id.clone(),
            project_checkpoint_id: self.project_checkpoint_id.clone(),
            permission_profile: self.permission_profile.clone(),
            mode: self.mode.clone(),
            file_mode: self.file_mode.clone(),
            web_search: self.web_search,
            command_network: self.command_network,
            capabilities: self.capabilities.clone(),
        }
    }
}

/// What a tool call is checked against: the part of a conversation's setup that
/// decides what its tools may do now, without the instructions and sources,
/// which only a new message sends.
pub(crate) struct ToolAccess {
    pub access: Access,
    pub tools: Vec<Value>,
    /// Some of the project's files are locked, which narrows `access`.
    pub(super) files_locked: bool,
}

impl ToolAccess {
    pub(super) fn of(store: &Store, setup: &Setup) -> WorkbenchResult<Self> {
        let files_locked = files_locked(store, setup)?;
        let access = decide(store, setup, files_locked)?;
        Ok(Self {
            tools: tools(setup, &access),
            access,
            files_locked,
        })
    }

    pub(crate) fn offers(&self, tool: &str) -> bool {
        offered(&self.tools, tool)
    }
}

pub(crate) fn offered(tools: &[Value], tool: &str) -> bool {
    tools.iter().any(|spec| spec["name"] == tool)
}

/// Commands write in the folder the conversation works in, so its locks count.
fn files_locked(store: &Store, setup: &Setup) -> WorkbenchResult<bool> {
    match setup.snapshot.working_folder() {
        Some(folder) => {
            Ok(!crate::workbench::project::agent_locks::list(store, &folder.id)?.is_empty())
        }
        None => Ok(false),
    }
}

fn decide(store: &Store, setup: &Setup, locked: bool) -> WorkbenchResult<Access> {
    let edits = setup.mode == "edit";
    let web_search = setup.is_on("webSearch");
    let command_network = setup.is_on("commandNetwork");
    let mut capabilities = ConversationCapabilities::resolve(
        &setup.values,
        setup.private_folder || (edits && setup.in_task_copy),
    )?;
    capabilities.private_folder = setup.private_folder;
    if locked {
        capabilities.shell_write = false;
    }
    let session_id = &setup.snapshot.session.id;
    let permission_profile =
        match crate::workbench::store::discovery_roles::role_policy(store, session_id)? {
            Some((writer, _)) => {
                if command_network || web_search || edits != writer {
                    return Err(WorkbenchError::invalid(
                        "Research discovery access cannot be changed outside its saved scope",
                    ));
                }
                if writer && !locked {
                    "discovery-edit"
                } else {
                    "discovery-inspect"
                }
            }
            None => match (capabilities.shell_write, command_network) {
                (true, true) => "workbench-edit-network",
                (true, false) => "workbench-edit",
                (false, true) => "workbench-inspect-network",
                (false, false) => "workbench-inspect",
            },
        };
    Ok(Access {
        workspace_id: setup.snapshot.session.workspace_id.clone(),
        project_checkpoint_id: setup.copy.clone(),
        permission_profile: permission_profile.to_string(),
        mode: setup.mode.clone(),
        file_mode: setup.file_mode.clone(),
        web_search,
        command_network,
        capabilities,
    })
}

fn tools(setup: &Setup, access: &Access) -> Vec<Value> {
    let mut tools = dynamic_tools(&setup.modules.enabled);
    tools.extend(conversation_tools::catalog(access, setup.connection));
    if setup.writing_tools {
        tools.extend(conversation_tools::writing_catalog());
    }
    // A local model not known to use tools is shown none when its turn starts
    // (`api/guidance.rs`).
    if setup.connection.api().is_some()
        && shell::available()
        && (setup.snapshot.workspace.is_some()
            || access.mode == "edit"
            || setup.private_folder
            || !tools.is_empty())
    {
        tools.push(shell::catalog(setup.private_folder));
    }
    tools
}
