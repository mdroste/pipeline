//! Short, isolated native turns. Titles and idea teams each get their own process and temporary home.
use super::{
    event_thread_id, last_agent_message, required_string, AppServerSupervisor, NormalizedEvent,
    RequestError, SideAccountUse, SideThreadRegistration, SideTurnRequest, StartThreadRequest,
    TextTurnStart, MAX_SIDE_TURN_TEXT_BYTES,
};
use serde_json::{json, Value};
use std::path::Path;
use std::time::Duration;
use tokio::sync::broadcast;

/// Temporary side homes carry this prefix, so those that earlier versions left
/// in the system temporary folder can be recognized and removed.
const SIDE_HOME_PREFIX: &str = "pipeline-codex-side-";

/// The home of one side process. A thread that will be forked keeps its record
/// in it, with the brief and the answers, so it is the app's own content.
fn side_home() -> std::io::Result<tempfile::TempDir> {
    crate::private_temp::dir(SIDE_HOME_PREFIX)
}

fn validate_side_text(text: &str) -> Result<(), RequestError> {
    if text.is_empty() || text.len() > MAX_SIDE_TURN_TEXT_BYTES {
        return Err(RequestError::invalid(format!(
            "Side turn text must contain 1 to {MAX_SIDE_TURN_TEXT_BYTES} bytes"
        )));
    }
    Ok(())
}

/// Removes side homes an earlier version left behind. Only homes untouched for a
/// day are removed, so one still open keeps the ones it uses.
fn remove_stale_side_homes(root: &Path, older_than: Duration) {
    let cutoff = std::time::SystemTime::now()
        .checked_sub(older_than)
        .unwrap_or(std::time::UNIX_EPOCH);
    let Ok(entries) = std::fs::read_dir(root) else {
        return;
    };
    for entry in entries.flatten().take(1_000) {
        if !entry
            .file_name()
            .to_string_lossy()
            .starts_with(SIDE_HOME_PREFIX)
        {
            continue;
        }
        let Ok(metadata) = entry.metadata() else {
            continue;
        };
        if metadata.is_dir() && metadata.modified().is_ok_and(|time| time < cutoff) {
            let _ = std::fs::remove_dir_all(entry.path());
        }
    }
}

impl AppServerSupervisor {
    /// Runs one bounded, tool-free turn in an ephemeral thread and returns the
    /// final assistant text. Server requests are declined and the turn is
    /// interrupted, so a side call can never wait on the user.
    pub async fn run_side_turn(&self, request: SideTurnRequest) -> Result<String, RequestError> {
        // Side calls own a separate process. Their teardown must never interrupt
        // the foreground conversation, even on an ambiguous acknowledgement.
        validate_side_text(&request.text)?;
        let (side, guard) = self.isolated_process().await?;
        side.run_owned_side_turn(request, Some(guard)).await
    }

    /// Launches a side App Server in a temporary home. The returned guard owns
    /// the home from the moment the process exists, so every early return
    /// terminates the process before the directory is removed.
    pub(super) async fn isolated_process(&self) -> Result<(Self, SideAccountUse), RequestError> {
        static SWEEP: std::sync::Once = std::sync::Once::new();
        SWEEP.call_once(|| {
            std::thread::spawn(|| {
                remove_stale_side_homes(&std::env::temp_dir(), Duration::from_secs(24 * 60 * 60))
            });
        });
        let account = self.account.as_ref().ok_or_else(|| {
            RequestError::unavailable("A managed account is required for a side turn")
        })?;
        // Before the launch: a sign-in that works closes every App Server.
        let permit = account.hold().await.map_err(RequestError::unavailable)?;
        let home = side_home().map_err(|e| RequestError::unavailable(e.to_string()))?;
        let mut side = Self::launch_with_codex_home(self.epoch, home.path().join("codex")).await?;
        let guard = SideAccountUse {
            permit: Some(permit),
            native: side.native.clone(),
            completed: false,
            submitted: false,
            home: Some(home),
        };
        account.attach(&side.native.client).await;
        side.account = Some(account.clone());
        side.projection_enabled = false;
        Ok((side, guard))
    }

    pub(super) async fn run_owned_side_turn(
        &self,
        request: SideTurnRequest,
        guard: Option<SideAccountUse>,
    ) -> Result<String, RequestError> {
        let mut account_use = guard.unwrap_or_else(|| SideAccountUse {
            permit: None,
            native: self.native.clone(),
            completed: false,
            submitted: false,
            home: None,
        });
        validate_side_text(&request.text)?;
        account_use.permit = self.account_lease().await?;
        let mut events = self.native.client.subscribe();
        let connection = self
            .start_thread_unbound(
                StartThreadRequest {
                    approval_mode: crate::workbench::capabilities::ApprovalMode::Sandbox,
                    workbench_session_id: "side-turn".to_string(),
                    base_instructions: None,
                    cwd: request.cwd.clone(),
                    runtime_workspace_roots: vec![request.cwd],
                    permissions: request.permissions,
                    developer_instructions: request.developer_instructions,
                    model: request.model.clone(),
                    effort: request.effort.clone(),
                    dynamic_tools: Vec::new(),
                    config: Some(json!({"web_search":"disabled"})),
                },
                true,
            )
            .await?;
        let thread_id = connection.thread_id;
        let _registration = SideThreadRegistration::register(&self.side_threads, &thread_id);
        account_use.submitted = true;
        let result = self
            .native
            .client
            .start_text_turn(TextTurnStart {
                thread_id: &thread_id,
                text: &request.text,
                client_user_message_id: None,
                model: request.model.as_deref(),
                effort: request.effort.as_deref(),
                output_schema: None,
            })
            .await?;
        let turn_id = required_string(&result, &["turn", "id"], "turn/start response")?;
        let collected = tokio::time::timeout(
            request.timeout,
            self.collect_side_turn(&mut events, &thread_id, &turn_id),
        )
        .await;
        match collected {
            Ok(Ok(text)) => {
                account_use.completed = true;
                Ok(text)
            }
            Ok(Err(error)) => Err(error),
            Err(_) => {
                let _ = self.interrupt_turn(&thread_id, &turn_id).await;
                Err(RequestError::unavailable(
                    "The side call did not finish within its time budget",
                ))
            }
        }
    }

    async fn collect_side_turn(
        &self,
        events: &mut broadcast::Receiver<NormalizedEvent>,
        thread_id: &str,
        turn_id: &str,
    ) -> Result<String, RequestError> {
        let mut streamed = String::new();
        let mut final_text: Option<String> = None;
        let mut lagged = false;
        loop {
            match events.recv().await {
                Ok(NormalizedEvent::ConnectionClosed { reason, .. }) => {
                    return Err(RequestError::unavailable(format!(
                        "Workspace connection closed during the side call: {reason}"
                    )));
                }
                Ok(NormalizedEvent::ServerRequest {
                    request_id, params, ..
                }) if params.get("threadId").and_then(Value::as_str) == Some(thread_id) => {
                    let _ = self
                        .native
                        .client
                        .respond_to_server_request(
                            request_id,
                            Err(RequestError::invalid(
                                "Side calls cannot request approvals or input",
                            )),
                        )
                        .await;
                    let _ = self.interrupt_turn(thread_id, turn_id).await;
                    return Err(RequestError::unavailable(
                        "The side call tried to use a tool and was stopped",
                    ));
                }
                Ok(event) => {
                    if event_thread_id(&event) != Some(thread_id) {
                        continue;
                    }
                    match event {
                        NormalizedEvent::AgentMessageDelta { delta, .. } => {
                            streamed.push_str(&delta)
                        }
                        NormalizedEvent::ItemCompleted {
                            item_kind, item, ..
                        } if item_kind == "agentMessage" => {
                            if let Some(text) = item.get("text").and_then(Value::as_str) {
                                final_text = Some(text.to_string());
                            }
                        }
                        NormalizedEvent::TurnCompleted {
                            turn_id: completed,
                            status,
                            turn,
                            ..
                        } if completed == turn_id => {
                            if status != "completed" {
                                return Err(RequestError::unavailable(format!(
                                    "The side call ended with status {status}"
                                )));
                            }
                            if final_text.is_none() {
                                final_text = last_agent_message(&turn);
                            }
                            if final_text.is_none() && lagged {
                                if let Ok(snapshot) = self.read_thread(thread_id).await {
                                    final_text = snapshot
                                        .get("thread")
                                        .and_then(|thread| thread.get("turns"))
                                        .and_then(Value::as_array)
                                        .and_then(|turns| {
                                            turns.iter().rev().find_map(last_agent_message)
                                        });
                                }
                            }
                            let text = final_text.unwrap_or(streamed);
                            if text.trim().is_empty() {
                                return Err(RequestError::unavailable(
                                    "The side call returned no assistant text",
                                ));
                            }
                            return Ok(text);
                        }
                        _ => {}
                    }
                }
                Err(broadcast::error::RecvError::Lagged(_)) => lagged = true,
                Err(broadcast::error::RecvError::Closed) => {
                    return Err(RequestError::unavailable(
                        "Workspace event stream closed during the side call",
                    ));
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_side_home_is_out_of_reach_of_conversation_commands() {
        let home = side_home().unwrap();
        assert!(home
            .path()
            .starts_with(crate::storage::local_root().unwrap()));
    }

    #[test]
    fn only_old_side_homes_are_swept() {
        let root = tempfile::tempdir().unwrap();
        let stale = root.path().join(format!("{SIDE_HOME_PREFIX}stale"));
        let other = root.path().join("pipeline-workbench-probe-stale");
        std::fs::create_dir_all(stale.join("codex")).unwrap();
        std::fs::create_dir_all(&other).unwrap();
        remove_stale_side_homes(root.path(), Duration::from_secs(3600));
        assert!(stale.exists(), "a recent home may belong to an open window");
        std::thread::sleep(Duration::from_millis(20));
        remove_stale_side_homes(root.path(), Duration::from_millis(1));
        assert!(!stale.exists());
        assert!(other.exists());
    }
}
