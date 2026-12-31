//! Qualified Codex App Server integration boundary.

use crate::agent_runtime::codex::compatibility;
#[cfg(test)]
pub use crate::agent_runtime::codex::wire::InitializeResult;
pub mod native_prompts;
mod probe;
mod process;
mod requests;
mod supervisor;
use crate::agent_runtime::codex::transport;

pub use probe::run_qualification_probe;
pub use requests::{request_details, RequestDetails};
pub(crate) use supervisor::{event_thread_id, turns_owed, ResumeThread};
pub use supervisor::{
    supervisor_manager, AccountState, AppServerSupervisor, LoginStart, ModelCatalog,
    SideTurnRequest, StartThreadRequest, StartTurnRequest, SupervisorManager, SupervisorStatus,
    ThreadConnection, WorkspaceModel,
};
pub use transport::AppServerClient;
