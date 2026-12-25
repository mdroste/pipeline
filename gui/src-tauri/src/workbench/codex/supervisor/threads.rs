//! Starting, resuming and reading a conversation's thread. A thread is bound to
//! its conversation before any of its events are recorded.
use super::{
    approval_settings, parse_thread_connection, projection, same_path, same_roots, turns,
    validate_cwd, validate_identifier, validate_thread_contract, validate_thread_request,
    AppServerSupervisor, NativeThreadStart, RequestError, ResumeThread, StartThreadRequest,
    ThreadConnection, DEFAULT_REQUEST_TIMEOUT,
};
use serde_json::{json, Value};
use std::path::Path;

impl AppServerSupervisor {
    pub async fn start_thread(
        &self,
        request: StartThreadRequest,
    ) -> Result<ThreadConnection, RequestError> {
        validate_identifier("Workbench session id", &request.workbench_session_id)?;
        let workbench_session_id = request.workbench_session_id.clone();
        let mut connection = self.start_thread_unbound(request, false).await?;
        self.bind_and_attach(&workbench_session_id, &mut connection)
            .await?;
        Ok(connection)
    }

    /// `thread/start` with the qualified safety defaults, validated against
    /// the request, but without any Workspace binding or projection.
    pub(super) async fn start_thread_unbound(
        &self,
        request: StartThreadRequest,
        ephemeral: bool,
    ) -> Result<ThreadConnection, RequestError> {
        validate_thread_request(&request)?;
        if let Some(model) = request.model.as_deref() {
            self.validate_model_selection(model, request.effort.as_deref())
                .await?;
        }
        let expected_cwd = request.cwd.clone();
        let expected_roots = request.runtime_workspace_roots.clone();
        let expected_permissions = request.permissions.clone();
        let approval = approval_settings(&expected_permissions, request.approval_mode);
        let expected_model = request.model.clone();
        let result = self
            .native
            .client
            .start_native_thread(NativeThreadStart {
                cwd: Path::new(&request.cwd),
                runtime_workspace_roots: &request.runtime_workspace_roots,
                permissions: &request.permissions,
                approval_policy: approval.policy,
                approvals_reviewer: approval.reviewer,
                developer_instructions: Some(&request.developer_instructions),
                base_instructions: request.base_instructions.as_deref(),
                dynamic_tools: &request.dynamic_tools,
                model: request.model.as_deref(),
                reasoning_effort: request.effort.as_deref(),
                ephemeral,
                service_name: "pipeline_workbench",
                config: request.config,
            })
            .await?;
        let connection = parse_thread_connection(result)?;
        validate_thread_contract(
            &connection,
            Some(&expected_cwd),
            &expected_roots,
            &expected_permissions,
            approval,
            expected_model.as_deref(),
        )?;
        Ok(connection)
    }

    /// Reopens a bound thread at the project's current folder. `None` means
    /// the thread can't continue here, so the caller must move to a successor:
    /// Codex kept it at another folder, as it does for a thread it already has
    /// loaded, or holds no history for it, as after a first send that never
    /// became a turn. A folder or history problem is settled before anything
    /// is sent, so moving on can't repeat a message.
    pub(crate) async fn resume_thread(
        &self,
        thread: ResumeThread<'_>,
    ) -> Result<Option<ThreadConnection>, RequestError> {
        let ResumeThread {
            workbench_session_id,
            thread_id,
            permissions,
            approval_mode,
            cwd,
            runtime_workspace_roots,
            config,
        } = thread;
        let approval = approval_settings(permissions, approval_mode);
        validate_identifier("Workbench session id", workbench_session_id)?;
        validate_identifier("thread id", thread_id)?;
        validate_identifier("permissions profile", permissions)?;
        validate_cwd(cwd, &runtime_workspace_roots)?;
        let expected_roots = runtime_workspace_roots.clone();
        let result = match self
            .native
            .client
            .request(
                "thread/resume",
                json!({
                    "threadId": thread_id,
                    "permissions": permissions,
                    "approvalPolicy": approval.policy,
                    "approvalsReviewer": approval.reviewer,
                    "cwd": cwd,
                    "runtimeWorkspaceRoots": runtime_workspace_roots,
                    "modelProvider": crate::agent_runtime::codex::chatgpt::provider::PROVIDER,
                    // Only thread metadata is read here. History is paged
                    // separately so its size never reaches the frame limit.
                    "excludeTurns": true,
                    "config": config
                }),
                DEFAULT_REQUEST_TIMEOUT,
            )
            .await
        {
            Err(error) if has_no_history(&error) => return Ok(None),
            result => result?,
        };
        let mut connection = parse_thread_connection(result)?;
        if !same_path(Path::new(&connection.cwd), Path::new(cwd))
            || !same_roots(&connection, &expected_roots)
        {
            return Ok(None);
        }
        validate_thread_contract(
            &connection,
            Some(cwd),
            &expected_roots,
            permissions,
            approval,
            None,
        )?;
        self.bind_and_attach(workbench_session_id, &mut connection)
            .await?;
        Ok(Some(connection))
    }

    pub async fn read_thread(&self, thread_id: &str) -> Result<Value, RequestError> {
        validate_identifier("thread id", thread_id)?;
        self.native
            .client
            .request(
                "thread/read",
                json!({"threadId": thread_id, "includeTurns": true}),
                DEFAULT_REQUEST_TIMEOUT,
            )
            .await
    }

    /// The newest turns of a thread with their status but no items.
    pub async fn recent_turns(&self, thread_id: &str) -> Result<Value, RequestError> {
        validate_identifier("thread id", thread_id)?;
        turns::recent(&self.native.client, thread_id).await
    }

    pub async fn reconcile_thread(
        &self,
        workbench_binding_id: &str,
        thread_id: &str,
    ) -> Result<(), RequestError> {
        validate_identifier("Workbench binding id", workbench_binding_id)?;
        validate_identifier("thread id", thread_id)?;
        turns::reconcile(
            &self.native.client,
            self.epoch,
            workbench_binding_id,
            thread_id,
        )
        .await?;
        Ok(())
    }

    /// Binds the thread to its conversation, then records its events there.
    async fn bind_and_attach(
        &self,
        workbench_session_id: &str,
        connection: &mut ThreadConnection,
    ) -> Result<(), RequestError> {
        if self.projection_enabled {
            let binding = bind_session_projection(
                workbench_session_id.to_string(),
                self.runtime_namespace(),
                connection.thread_id.clone(),
            )
            .await?;
            connection.workbench_binding_id = Some(binding.id.clone());
            self.attach_projection(
                workbench_session_id,
                connection.thread_id.clone(),
                binding.id,
            );
        }
        Ok(())
    }

    /// Projects a bound thread's events. A session's previous thread stops
    /// being projected once it moves to a successor.
    pub(super) fn attach_projection(
        &self,
        workbench_session_id: &str,
        thread_id: String,
        binding_id: String,
    ) {
        if self.projector.is_routed(&thread_id, &binding_id) {
            return;
        }
        let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
        let worker = tokio::spawn(projection::project_thread(
            self.native.client.clone(),
            binding_id.clone(),
            thread_id.clone(),
            rx,
        ));
        self.projector.route(
            || self.native.client.subscribe(),
            thread_id,
            workbench_session_id,
            binding_id,
            tx,
            Some(worker),
        );
    }
}

pub(super) async fn bind_session_projection(
    session_id: String,
    runtime_namespace: String,
    provider_thread_id: String,
) -> Result<crate::workbench::store::SessionBinding, RequestError> {
    crate::workbench::store::run_store(move |store| {
        store.bind_session(&session_id, &runtime_namespace, &provider_thread_id)
    })
    .await
    .map_err(|error| RequestError::unavailable(error.message))
}

/// Codex's definite answer that it holds nothing to resume. A timeout or a
/// dropped connection says nothing about the thread and stays an error.
fn has_no_history(error: &RequestError) -> bool {
    error.rpc_code == Some(-32600) && error.message.contains("no rollout found")
}
