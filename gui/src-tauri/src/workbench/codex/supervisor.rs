//! Lazy persistent App Server ownership and qualified thread operations. Each
//! conversation has its own App Server (`pool`); one shared connection serves
//! account, catalog and side calls and never runs a conversation's turn.

mod idea_team;
mod owed;
mod pool;
mod projection;
mod records;
mod side_turn;
mod thread_contract;
mod threads;
mod turns;
mod validation;

pub(crate) use owed::turns_owed;
pub use pool::{supervisor_manager, SupervisorManager};
pub(crate) use records::ResumeThread;
pub use records::{
    SideTurnRequest, StartThreadRequest, StartTurnRequest, SupervisorStatus, ThreadConnection,
};
use validation::{validate_cwd, validate_identifier, validate_thread_request};

use super::process::write_runtime_config;
#[cfg(test)]
use super::transport::AppServerClient;
use super::transport::{RequestError, DEFAULT_REQUEST_TIMEOUT};
use crate::agent_runtime::codex::invocation::{NativeThreadStart, TextTurnStart};
use crate::agent_runtime::codex::session::{same_existing_path as same_path, NativeSession};
use crate::agent_runtime::codex::wire::required_string;
#[cfg(test)]
use crate::agent_runtime::codex::wire::InitializeResult;
use crate::agent_runtime::events::NormalizedEvent;
use serde_json::{json, Value};
use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::{Arc, Mutex as StdMutex};
use thread_contract::{
    approval_settings, parse_thread_connection, same_roots, validate_thread_contract,
};
use tokio::sync::{broadcast, oneshot};

const MAX_TURN_TEXT_BYTES: usize = 2 * 1024 * 1024;
const MAX_SIDE_TURN_TEXT_BYTES: usize = 64 * 1024;

#[cfg(test)]
use crate::agent_runtime::codex::account::{parse_account_state, MODEL_PAGE_SIZE};
pub use crate::agent_runtime::codex::account::{
    AccountState, LoginStart, ModelCatalog, WorkspaceModel,
};

pub struct AppServerSupervisor {
    epoch: u64,
    native: Arc<NativeSession>,
    account: Option<Arc<crate::agent_runtime::codex::chatgpt::ChatgptAccount>>,
    projector: projection::Projector,
    projection_enabled: bool,
    side_threads: StdMutex<HashSet<String>>,
}

impl AppServerSupervisor {
    pub async fn launch(epoch: u64) -> Result<Self, RequestError> {
        let codex_home = crate::workbench::store::run_store(|store| Ok(store.codex_home_path()))
            .await
            .map_err(|error| RequestError::unavailable(error.message))?;
        let account = crate::agent_runtime::codex::chatgpt::connect()
            .await
            .map_err(RequestError::unavailable)?;
        let mut supervisor = Self::launch_with_codex_home(epoch, codex_home).await?;
        account.attach(&supervisor.native.client).await;
        supervisor.account = Some(account);
        Ok(supervisor)
    }

    async fn launch_with_codex_home(epoch: u64, codex_home: PathBuf) -> Result<Self, RequestError> {
        let resolved = crate::env::resolve_command("codex").ok_or_else(|| {
            RequestError::unavailable("No launchable Codex CLI was found on PATH")
        })?;
        let launcher = resolved
            .canonical_program()
            .map_err(RequestError::unavailable)?;
        write_runtime_config(&codex_home, &launcher).map_err(RequestError::unavailable)?;
        let cwd = std::env::temp_dir();
        let native = NativeSession::launch_resolved(
            &resolved,
            &codex_home,
            &cwd,
            epoch,
            crate::agent_runtime::codex::chatgpt::provider::CLIENT_NAME,
            crate::agent_runtime::codex::chatgpt::provider::CLIENT_TITLE,
            UNREAD_NOTIFICATIONS,
        )
        .await
        .map_err(RequestError::unavailable)?;
        Ok(Self {
            epoch,
            native: Arc::new(native),
            account: None,
            projector: projection::Projector::default(),
            projection_enabled: true,
            side_threads: StdMutex::new(HashSet::new()),
        })
    }

    #[cfg(test)]
    pub(crate) fn from_test_client(
        epoch: u64,
        client: AppServerClient,
        initialize: InitializeResult,
    ) -> Self {
        let mut native = NativeSession::simulated(client);
        native.initialize = initialize;
        Self {
            epoch,
            native: Arc::new(native),
            account: None,
            projector: projection::Projector::default(),
            projection_enabled: false,
            side_threads: StdMutex::new(HashSet::new()),
        }
    }

    pub fn status(&self) -> SupervisorStatus {
        SupervisorStatus {
            connected: !self.native.client.is_closed(),
            epoch: self.epoch,
            pid: self.native.pid(),
            executable: self.native.executable.clone(),
            user_agent: Some(self.native.initialize.user_agent.clone()),
            platform_family: Some(self.native.initialize.platform_family.clone()),
            platform_os: Some(self.native.initialize.platform_os.clone()),
            codex_home: Some(self.native.initialize.codex_home.clone()),
        }
    }

    pub fn subscribe(&self) -> broadcast::Receiver<NormalizedEvent> {
        self.native.client.subscribe()
    }

    /// Server requests on this connection, kept through event-queue lag.
    pub fn request_sink(&self) -> crate::agent_runtime::codex::ServerRequestSink {
        self.native.client.connection_request_sink()
    }

    #[cfg(test)]
    pub async fn account_state(&self, refresh_token: bool) -> Result<AccountState, RequestError> {
        if let Some(account) = &self.account {
            return account
                .status(refresh_token)
                .await
                .map(|status| status.account)
                .map_err(RequestError::unavailable);
        }
        self.native.client.account_state(refresh_token).await
    }

    pub async fn model_catalog(&self) -> Result<ModelCatalog, RequestError> {
        if self.account.is_some() {
            return crate::agent_runtime::codex::chatgpt::chatgpt_model_catalog()
                .await
                .map_err(RequestError::account);
        }
        self.native.client.model_catalog().await
    }

    pub async fn validate_model_selection(
        &self,
        model: &str,
        effort: Option<&str>,
    ) -> Result<WorkspaceModel, RequestError> {
        self.model_catalog().await?.validate_exact(model, effort)
    }

    pub(crate) async fn account_lease(
        &self,
    ) -> Result<Option<tokio::sync::OwnedRwLockReadGuard<()>>, RequestError> {
        match &self.account {
            Some(account) => account
                .lease(&self.native.client)
                .await
                .map(Some)
                .map_err(RequestError::account),
            None => Ok(None),
        }
    }

    /// Whether a thread belongs to a host-owned side call rather than a
    /// Workspace conversation. The event bridge drops such threads' events.
    pub fn is_side_thread(&self, thread_id: &str) -> bool {
        self.side_threads
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .contains(thread_id)
    }

    #[cfg(test)]
    pub async fn start_turn(&self, request: StartTurnRequest) -> Result<String, RequestError> {
        self.validate_turn(&request).await?;
        self.dispatch_turn(request, |_| {}).await.map(|(id, _)| id)
    }

    /// Checks a turn without sending it. At most the model catalog is read,
    /// so a failure here proves App Server never received the message.
    pub(crate) async fn validate_turn(
        &self,
        request: &StartTurnRequest,
    ) -> Result<(), RequestError> {
        validate_identifier("Workbench binding id", &request.workbench_binding_id)?;
        validate_identifier("thread id", &request.thread_id)?;
        validate_identifier("client user message id", &request.client_user_message_id)?;
        if request.text.is_empty() || request.text.len() > MAX_TURN_TEXT_BYTES {
            return Err(RequestError::invalid(format!(
                "Turn text must contain 1 to {MAX_TURN_TEXT_BYTES} bytes"
            )));
        }
        if let Some(model) = request.model.as_deref() {
            self.validate_model_selection(model, request.effort.as_deref())
                .await?;
        }
        Ok(())
    }

    /// Sends a turn that `validate_turn` accepted. Once this starts, a
    /// failure without a turn id leaves delivery uncertain.
    pub(crate) async fn dispatch_turn(
        &self,
        request: StartTurnRequest,
        accepted: impl FnOnce(&str),
    ) -> Result<(String, Option<String>), RequestError> {
        let result = self
            .native
            .client
            .start_text_turn(TextTurnStart {
                thread_id: &request.thread_id,
                text: &request.text,
                client_user_message_id: Some(&request.client_user_message_id),
                model: request.model.as_deref(),
                effort: request.effort.as_deref(),
                output_schema: None,
            })
            .await?;
        let turn_id = required_string(&result, &["turn", "id"], "turn/start response")?;
        // Publish ownership before a fallible projection write.
        accepted(&turn_id);
        if self.projection_enabled {
            record_turn_projection(
                request.workbench_binding_id,
                request.client_user_message_id,
                turn_id.clone(),
            )
            .await?;
        }
        // Prefer a confirmed per-turn model (including a resolved alias)
        // when present. The pinned App Server normally only returns the id.
        let model = result["turn"]["model"]
            .as_str()
            .map(str::trim)
            .filter(|id| !id.is_empty() && id.len() <= 200 && !id.chars().any(char::is_control))
            .map(str::to_owned)
            .or(request.model);
        Ok((turn_id, model))
    }

    /// Adds a message to a running turn. App Server records it in the thread
    /// before answering, and refuses a turn that is no longer the active one.
    pub(crate) async fn steer_turn(
        &self,
        thread_id: &str,
        turn_id: &str,
        text: &str,
        message_id: &str,
    ) -> Result<(), RequestError> {
        validate_identifier("thread id", thread_id)?;
        validate_identifier("turn id", turn_id)?;
        validate_identifier("client user message id", message_id)?;
        self.native
            .client
            .request(
                "turn/steer",
                json!({
                    "threadId": thread_id,
                    "expectedTurnId": turn_id,
                    "clientUserMessageId": message_id,
                    "input": [{"type": "text", "text": text}],
                }),
                DEFAULT_REQUEST_TIMEOUT,
            )
            .await?;
        Ok(())
    }

    pub async fn interrupt_turn(&self, thread_id: &str, turn_id: &str) -> Result<(), RequestError> {
        validate_identifier("thread id", thread_id)?;
        validate_identifier("turn id", turn_id)?;
        self.native
            .client
            .request(
                "turn/interrupt",
                json!({"threadId":thread_id, "turnId":turn_id}),
                DEFAULT_REQUEST_TIMEOUT,
            )
            .await?;
        Ok(())
    }

    pub async fn respond_to_server_request(
        &self,
        request_id: Value,
        result: Result<Value, RequestError>,
    ) -> Result<(), RequestError> {
        self.native
            .client
            .respond_to_server_request(request_id, result)
            .await
    }

    pub(crate) async fn respond_after_claim(
        &self,
        request_id: Value,
        result: Result<Value, RequestError>,
        claim: impl FnOnce() -> Result<(), RequestError>,
    ) -> Result<(), RequestError> {
        self.native
            .client
            .respond_after_claim(request_id, result, claim)
            .await
    }

    /// Keeps App Server from moving the thread's turn on while the researcher
    /// decides, until the returned value is dropped. Its `exec` tool otherwise
    /// returns to the model after about thirty seconds of waiting. The methods
    /// are experimental ones in the pinned reference. A server that refuses
    /// them moves the turn on as before, and the request still waits.
    pub(crate) fn hold_for_person(&self, thread_id: &str) -> oneshot::Sender<()> {
        let (hold, released) = oneshot::channel();
        let client = self.native.client.clone();
        let params = json!({"threadId": thread_id});
        // One task sends both, in order, so every count added is taken back
        // however the wait ends.
        tokio::spawn(async move {
            let count = |method| client.request(method, params.clone(), DEFAULT_REQUEST_TIMEOUT);
            let held = count("thread/increment_elicitation").await;
            if held.is_err_and(|error| error.rpc_code.is_some()) {
                return;
            }
            let _ = released.await;
            let _ = count("thread/decrement_elicitation").await;
        });
        hold
    }

    /// See [`crate::agent_runtime::codex::AppServerClient::respond_to_tool_call`].
    pub async fn respond_to_tool_call(
        &self,
        request_id: Value,
        response: Value,
    ) -> Result<bool, RequestError> {
        self.native
            .client
            .respond_to_tool_call(request_id, response)
            .await
    }

    pub async fn shutdown(&self) {
        self.projector.shutdown();
        self.native.shutdown().await;
    }

    pub(crate) fn runtime_namespace(&self) -> String {
        crate::workbench::runtime_kind::codex_namespace(self.epoch)
    }
}

/// Frequent notifications nothing here reads. Each would otherwise cross the pipe
/// and be parsed, and `turn/diff/updated` repeats the turn's whole diff. Finished
/// work still arrives in `item/completed`, which is what the transcript keeps.
const UNREAD_NOTIFICATIONS: &[&str] = &[
    "item/commandExecution/outputDelta",
    "item/fileChange/outputDelta",
    "item/mcpToolCall/progress",
    "item/plan/delta",
    "item/reasoning/summaryPartAdded",
    "item/reasoning/summaryTextDelta",
    "item/reasoning/textDelta",
    "thread/tokenUsage/updated",
    "turn/diff/updated",
    "turn/plan/updated",
];

async fn record_turn_projection(
    binding_id: String,
    client_submission_id: String,
    provider_turn_id: String,
) -> Result<(), RequestError> {
    crate::workbench::store::run_store(move |store| {
        store.record_turn_submission(&binding_id, &client_submission_id, &provider_turn_id)
    })
    .await
    .map_err(|error| RequestError::unavailable(error.message))
}

/// Removes a side thread from the registry when its call ends on any path.
struct SideThreadRegistration<'a> {
    registry: &'a StdMutex<HashSet<String>>,
    thread_id: String,
}

impl<'a> SideThreadRegistration<'a> {
    fn register(registry: &'a StdMutex<HashSet<String>>, thread_id: &str) -> Self {
        registry
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .insert(thread_id.to_string());
        Self {
            registry,
            thread_id: thread_id.to_string(),
        }
    }
}

impl Drop for SideThreadRegistration<'_> {
    fn drop(&mut self) {
        self.registry
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .remove(&self.thread_id);
    }
}

fn last_agent_message(turn: &Value) -> Option<String> {
    turn.get("items")
        .and_then(Value::as_array)?
        .iter()
        .rev()
        .find(|item| item.get("type").and_then(Value::as_str) == Some("agentMessage"))
        .and_then(|item| item.get("text").and_then(Value::as_str))
        .map(str::to_string)
}

/// The thread an event belongs to, when it carries one. Server requests carry
/// theirs inside `params.threadId`.
pub(crate) fn event_thread_id(event: &NormalizedEvent) -> Option<&str> {
    match event {
        NormalizedEvent::ThreadStarted { thread_id, .. }
        | NormalizedEvent::ThreadStatusChanged { thread_id, .. }
        | NormalizedEvent::TurnStarted { thread_id, .. }
        | NormalizedEvent::TurnCompleted { thread_id, .. }
        | NormalizedEvent::ItemStarted { thread_id, .. }
        | NormalizedEvent::ItemCompleted { thread_id, .. }
        | NormalizedEvent::AgentMessageDelta { thread_id, .. }
        | NormalizedEvent::ServerRequestResolved { thread_id, .. } => Some(thread_id),
        NormalizedEvent::ServerRequest { params, .. } => {
            params.get("threadId").and_then(Value::as_str)
        }
        _ => None,
    }
}

fn string_array(value: &Value, key: &str) -> Result<Vec<String>, RequestError> {
    let values = value
        .get(key)
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    values
        .into_iter()
        .map(|value| {
            value.as_str().map(str::to_string).ok_or_else(|| {
                RequestError::unavailable(format!("thread response {key} contained a non-string"))
            })
        })
        .collect()
}

#[cfg(test)]
mod tests;

/// On dropped/failed background calls, stop the native connection before releasing
/// the shared account lease. An unconfirmed turn must not outlive its account.
struct SideAccountUse {
    permit: Option<tokio::sync::OwnedRwLockReadGuard<()>>,
    native: Arc<NativeSession>,
    completed: bool,
    submitted: bool,
    home: Option<tempfile::TempDir>,
}
impl Drop for SideAccountUse {
    fn drop(&mut self) {
        if self.home.is_some() || (!self.completed && self.submitted) {
            let permit = self.permit.take();
            let home = self.home.take();
            let native = self.native.clone();
            tokio::spawn(async move {
                let _permit = permit;
                let _home = home;
                native.terminate().await;
            });
        }
    }
}

#[cfg(test)]
mod side_ownership_tests;
