//! Qualified Codex App Server integration boundary.

use crate::agent_runtime::codex::compatibility;
#[cfg(test)]
pub use wire::InitializeResult;
pub mod native_prompts;
mod probe;
mod process;
mod requests;
mod supervisor;
use crate::agent_runtime::codex::transport;
use crate::agent_runtime::codex::wire;

/// Names the bindings of threads under the ChatGPT plan provider, before the
/// number of the App Server connection.
const NAMESPACE: &str = "codex-plan-epoch-";

/// Whether Codex can reopen a bound thread. Threads from before Sign in with
/// ChatGPT belong to another model provider, which Codex refuses to change.
/// They can still be read.
pub(crate) fn reopens(namespace: &str) -> bool {
    namespace.starts_with(NAMESPACE)
}

pub use probe::run_qualification_probe;
pub use requests::{request_details, RequestDetails};
pub(crate) use supervisor::event_thread_id;
pub use supervisor::{
    supervisor_manager, AccountState, AppServerSupervisor, LoginStart, ModelCatalog,
    SideTurnRequest, StartThreadRequest, StartTurnRequest, SupervisorManager, SupervisorStatus,
    ThreadConnection, WorkspaceModel,
};
pub use transport::{AppServerClient, RequestError};
pub use wire::NormalizedEvent;
